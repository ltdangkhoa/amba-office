//! A minimal Word 97 writer for synthetic test documents: FIB, piece table (one UTF-16
//! piece, one 8-bit piece, or two out-of-order pieces with a property modifier), CHPX and
//! PAPX formatted disk pages, the style sheet, the font table, sections, tables and lists,
//! wrapped in a compound file.
//!
//! Compiled for tests, with `test-support`, and in debug builds (the app's QA fixtures).

use crate::cfb::Writer;

use super::test_stories::TextBuf;
pub use super::test_stories::{
    comments_doc, notes_doc, revisions_doc, stories_doc, tables_doc, word_layout_doc, Extra,
};

/// Where the text is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pieces {
    /// One UTF-16 piece.
    Unicode,
    /// One 8-bit (Windows-1252) piece.
    EightBit,
    /// A fast-saved file: two UTF-16 pieces stored in reverse order; the second carries a
    /// `Prm` that makes its text italic.
    Complex,
}

#[derive(Clone)]
pub struct Run {
    pub text: String,
    pub chpx: Vec<u8>,
}

#[derive(Clone)]
pub struct Para {
    pub runs: Vec<Run>,
    pub istd: u16,
    pub papx: Vec<u8>,
    /// 0x0D paragraph, 0x07 cell or row, 0x0C section.
    pub end: u16,
}

pub struct Style {
    pub sti: u16,
    /// 1 paragraph, 2 character, 3 table.
    pub kind: u16,
    pub name: &'static str,
    pub base: u16,
    pub next: u16,
    pub papx: Vec<u8>,
    pub chpx: Vec<u8>,
}

pub struct Doc {
    pub paras: Vec<Para>,
    /// Indexed by istd.
    pub styles: Vec<Option<Style>>,
    pub fonts: Vec<&'static str>,
    /// SEPX of each section; a section ends at each paragraph whose `end` is 0x0C, the last at
    /// the end of the text.
    pub sections: Vec<Vec<u8>>,
    /// (lsid, levels) per list: each level is (nfc, level text, papx, chpx).
    pub lists: Vec<(i32, Vec<Level>)>,
    /// Whole-level overrides (`LFOLVL.fFormatting`): (list override index, level, definition).
    pub lfo_levels: Vec<(usize, u8, Level)>,
    pub pieces: Pieces,
    /// Notes, comments, headers, bookmarks and revision authors.
    pub extra: Extra,
}

pub const NIL: u16 = 0x0FFF;

/// One list level: number format, level text, paragraph and character sprms.
pub type Level = (u8, Vec<u16>, Vec<u8>, Vec<u8>);

/// A sprm with a fixed-size operand.
pub fn sprm(op: u16, arg: &[u8]) -> Vec<u8> {
    let mut v = op.to_le_bytes().to_vec();
    v.extend_from_slice(arg);
    v
}

/// A sprm with a variable operand (one size byte).
pub fn var(op: u16, arg: &[u8]) -> Vec<u8> {
    let mut v = op.to_le_bytes().to_vec();
    v.push(arg.len() as u8);
    v.extend_from_slice(arg);
    v
}

pub fn s8(op: u16, v: u8) -> Vec<u8> {
    sprm(op, &[v])
}

pub fn s16(op: u16, v: i16) -> Vec<u8> {
    sprm(op, &v.to_le_bytes())
}

/// `sprmTDefTable`: cell boundaries and one `TC80` per cell (flags, single borders).
pub fn def_table(centers: &[i16], flags: &[u16]) -> Vec<u8> {
    let mut arg = vec![(centers.len() - 1) as u8];
    for c in centers {
        arg.extend_from_slice(&c.to_le_bytes());
    }
    for f in flags {
        arg.extend_from_slice(&f.to_le_bytes());
        arg.extend_from_slice(&0u16.to_le_bytes());
        for _ in 0..4 {
            arg.extend_from_slice(&[4, 1, 1, 0]);
        }
    }
    let mut v = 0xD608u16.to_le_bytes().to_vec();
    v.extend_from_slice(&((arg.len() + 1) as u16).to_le_bytes());
    v.extend_from_slice(&arg);
    v
}

/// `sprmTTableBorders80`: six single half-point black borders.
pub fn table_borders() -> Vec<u8> {
    var(0xD605, &[4, 1, 1, 0].repeat(6))
}

pub(crate) fn cat(parts: &[Vec<u8>]) -> Vec<u8> {
    parts.concat()
}

/// A run without properties.
pub fn run_of(text: &str) -> Run {
    run(text, vec![])
}

pub(crate) fn run(text: &str, chpx: Vec<u8>) -> Run {
    Run {
        text: text.into(),
        chpx,
    }
}

pub(crate) fn para(istd: u16, papx: Vec<u8>, runs: Vec<Run>, end: u16) -> Para {
    Para {
        runs,
        istd,
        papx,
        end,
    }
}

/// The canonical fixture: a heading, formatted text, a 3×3 table with a merged cell, a
/// numbered and a bulleted list, a tab with a PAGE field, and a landscape two-column second
/// section. 8-bit pieces get Windows-1252 text instead of Vietnamese.
pub fn sample(pieces: Pieces) -> Vec<u8> {
    write(&sample_doc(pieces))
}

/// The sample with its Times New Roman renamed "Quillon Book", a family no machine has; the
/// font table marks it roman (BIN38).
pub fn unknown_font_doc() -> Doc {
    let mut doc = sample_doc(Pieces::Unicode);
    doc.fonts[0] = "Quillon Book";
    doc
}

/// The heading of the TOC entry in [`toc_doc`].
pub const TOC_HEADING: &str =
    "Threats to the delivery of the public key infrastructure services in the region and its neighbours";

/// The sample with a TOC entry after the heading (BIN39): a hanging indent, a right indent,
/// a long heading and its page number "13" at a right tab with dots at the text width
/// (9638 twips, past the right indent).
pub fn toc_doc() -> Doc {
    let mut doc = sample_doc(Pieces::Unicode);
    // sprmPChgTabsPapx: no deletions, one right tab (jc 2) with a dot leader (1 << 3).
    let pos = 9638i16.to_le_bytes();
    let tabs = var(0xC60D, &[0, 1, pos[0], pos[1], 2 | 1 << 3]);
    let papx = cat(&[s16(0x840F, 720), s16(0x8411, -720), s16(0x840E, 567), tabs]);
    let text = format!("6.1.4\t{TOC_HEADING}\t13");
    doc.paras
        .insert(1, para(0, papx, vec![run_of(&text)], 0x0D));
    doc
}

pub fn sample_doc(pieces: Pieces) -> Doc {
    let vi = pieces != Pieces::EightBit;
    let t = |v: &'static str, l: &'static str| if vi { v } else { l };
    let cell = || cat(&[s8(0x2416, 1), sprm(0x6649, &1i32.to_le_bytes())]);
    let row = |flags: &[u16]| {
        cat(&[
            s8(0x2416, 1),
            s8(0x2417, 1),
            sprm(0x6649, &1i32.to_le_bytes()),
            def_table(&[0, 3000, 6000, 9000], flags),
            table_borders(),
        ])
    };
    let list = |ilfo: i16| cat(&[s16(0x460B, ilfo), s8(0x260A, 0)]);
    let paras = vec![
        para(
            1,
            vec![],
            vec![run(t("Báo cáo quý", "Quarterly report"), vec![])],
            0x0D,
        ),
        para(
            0,
            vec![],
            vec![
                run(t("Doanh thu ", "Sales "), vec![]),
                run(t("tăng mạnh", "grew strongly"), s8(0x0835, 1)),
                run(t(" trong quý.", " this quarter \u{2013} café."), vec![]),
                run(
                    t(" Màu đỏ", " In red"),
                    cat(&[s8(0x2A42, 6), s8(0x2A3E, 1)]),
                ),
            ],
            0x0D,
        ),
        para(
            0,
            s8(0x2461, 1),
            vec![run(t("Tóm tắt", "Summary"), s16(0x4A43, 28))],
            0x0D,
        ),
        para(2, vec![], vec![run(t("Chi tiết", "Details"), vec![])], 0x0D),
        para(
            0,
            cell(),
            vec![run(t("Mục", "Item"), s16(0x4A30, 13))],
            0x07,
        ),
        para(0, cell(), vec![run("Q1", s16(0x4A30, 13))], 0x07),
        para(0, cell(), vec![run("Q2", s16(0x4A30, 13))], 0x07),
        para(0, row(&[0, 0, 0]), vec![], 0x07),
        para(0, cell(), vec![run(t("Bán hàng", "Sales"), vec![])], 0x07),
        para(0, cell(), vec![run("120", vec![])], 0x07),
        para(0, cell(), vec![run("150", vec![])], 0x07),
        para(0, row(&[0, 0, 0]), vec![], 0x07),
        para(
            0,
            cell(),
            vec![run(t("Tổng", "Total"), s8(0x0835, 1))],
            0x07,
        ),
        para(0, cell(), vec![], 0x07),
        para(0, cell(), vec![run("270", vec![])], 0x07),
        para(0, row(&[1, 2, 0]), vec![], 0x07),
        para(
            14,
            list(1),
            vec![run(t("Mục một", "First item"), vec![])],
            0x0D,
        ),
        para(
            14,
            list(1),
            vec![run(t("Mục hai", "Second item"), vec![])],
            0x0D,
        ),
        para(14, list(2), vec![run(t("Ghi chú", "Note"), vec![])], 0x0D),
        para(
            0,
            var(0xC60D, &[0, 1, 0xE0, 0x10, 2]),
            vec![
                run(t("Trang\t", "Page\t"), vec![]),
                run("\u{13}PAGE\u{14}1\u{15}", vec![]),
            ],
            0x0D,
        ),
        para(
            0,
            vec![],
            vec![run(t("Hết phần một", "End of part one"), vec![])],
            0x0C,
        ),
        para(
            0,
            vec![],
            vec![run(t("Phần hai ngang", "Part two, landscape"), vec![])],
            0x0D,
        ),
        para(
            0,
            vec![],
            vec![run(t("Kết thúc.", "The end."), vec![])],
            0x0D,
        ),
    ];
    let styles = vec![
        Some(Style {
            sti: 0,
            kind: 1,
            name: "Normal",
            base: NIL,
            next: 0,
            papx: s16(0xA414, 120),
            chpx: cat(&[s16(0x4A4F, 0), s16(0x4A43, 24)]),
        }),
        Some(Style {
            sti: 1,
            kind: 1,
            name: "heading 1",
            base: 0,
            next: 0,
            papx: cat(&[s8(0x2406, 1), s16(0xA413, 240), s16(0xA414, 60)]),
            chpx: cat(&[s8(0x0835, 1), s16(0x4A43, 32), s16(0x4A4F, 1)]),
        }),
        Some(Style {
            sti: 2,
            kind: 1,
            name: "heading 2",
            base: 0,
            next: 0,
            papx: s8(0x2406, 1),
            chpx: cat(&[s8(0x0835, 1), s8(0x0836, 1), s16(0x4A43, 28)]),
        }),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        Some(Style {
            sti: 65,
            kind: 2,
            name: "Default Paragraph Font",
            base: NIL,
            next: 10,
            papx: vec![],
            chpx: vec![],
        }),
        Some(Style {
            sti: 105,
            kind: 3,
            name: "Table Normal",
            base: NIL,
            next: 11,
            papx: vec![],
            chpx: vec![],
        }),
        None,
        Some(Style {
            sti: 87,
            kind: 2,
            name: "Strong",
            base: 10,
            next: 13,
            papx: vec![],
            chpx: s8(0x0835, 1),
        }),
        Some(Style {
            sti: 0xFFE,
            kind: 1,
            name: "List Paragraph",
            base: 0,
            next: 14,
            papx: s16(0x845E, 720),
            chpx: vec![],
        }),
    ];
    let decimal: Vec<_> = (0..9u16)
        .map(|i| {
            (
                if i == 1 { 4 } else { 0 },
                vec![i, '.' as u16],
                cat(&[s16(0x845E, 720 * (i as i16 + 1)), s16(0x8460, -360)]),
                vec![],
            )
        })
        .collect();
    let bullet: Vec<_> = (0..9i16)
        .map(|i| {
            (
                23u8,
                vec![0xF0B7],
                cat(&[s16(0x845E, 720 * (i + 1)), s16(0x8460, -360)]),
                s16(0x4A4F, 2),
            )
        })
        .collect();
    let a4 = cat(&[
        s16(0xB01F, 11906),
        s16(0xB020, 16838u16 as i16),
        s16(0xB021, 1134),
        s16(0xB022, 1134),
        s16(0x9023, 1134),
        s16(0x9024, 1134),
    ]);
    let landscape = cat(&[
        s8(0x3009, 2),
        s8(0x301D, 2),
        s16(0xB01F, 16838u16 as i16),
        s16(0xB020, 11906),
        s16(0xB021, 1134),
        s16(0xB022, 1134),
        s16(0x9023, 1134),
        s16(0x9024, 1134),
        s16(0x500B, 1),
        s16(0x900C, 720),
    ]);
    Doc {
        paras,
        styles,
        fonts: vec!["Times New Roman", "Arial", "Symbol", "Courier New"],
        sections: vec![a4, landscape],
        lists: vec![(100, decimal), (200, bullet)],
        lfo_levels: Vec::new(),
        pieces,
        extra: Extra::default(),
    }
}

/// The reverse of `piece::cp1252` (characters outside Windows-1252 become `?`).
fn to_1252(u: u16) -> u8 {
    if u < 0x80 || (0xA0..=0xFF).contains(&u) {
        return u as u8;
    }
    (0x80u8..=0x9F)
        .find(|b| super::piece::cp1252(*b) == u)
        .unwrap_or(b'?')
}

const TEXT: u32 = 0x800;
const PAGE: usize = 512;

fn pad_to(v: &mut Vec<u8>, align: usize) {
    while !v.len().is_multiple_of(align) {
        v.push(0);
    }
}

/// Packs runs (fc, fc_end, data) into 512-byte pages: `head` is the per-run bytes after
/// the FC array (1 for CHPX, 13 for PAPX), `entry` encodes a run's property block.
fn fkp_pages(
    runs: &[(u32, u32, Vec<u8>)],
    head: usize,
    entry: impl Fn(&[u8]) -> Vec<u8>,
) -> Vec<[u8; PAGE]> {
    let mut pages = Vec::new();
    let mut i = 0;
    while i < runs.len() {
        let mut n = 0;
        let mut used = 4;
        while i + n < runs.len() {
            let e = entry(&runs[i + n].2);
            let need = 4
                + head
                + if e.is_empty() {
                    0
                } else {
                    e.len() + 1 + (e.len() + 1) % 2
                };
            if used + need > PAGE - 1 || n == 255 {
                break;
            }
            used += need;
            n += 1;
        }
        let mut page = [0u8; PAGE];
        let mut top = PAGE - 1;
        for k in 0..n {
            let (fc, fc_end, data) = &runs[i + k];
            page[k * 4..k * 4 + 4].copy_from_slice(&fc.to_le_bytes());
            page[k * 4 + 4..k * 4 + 8].copy_from_slice(&fc_end.to_le_bytes());
            let e = entry(data);
            if !e.is_empty() {
                top -= e.len();
                top &= !1;
                page[top..top + e.len()].copy_from_slice(&e);
                page[(n + 1) * 4 + k * head] = (top / 2) as u8;
            }
        }
        page[PAGE - 1] = n as u8;
        pages.push(page);
        i += n;
    }
    pages
}

fn xstz(s: &str) -> Vec<u8> {
    let u: Vec<u16> = s.encode_utf16().collect();
    let mut v = (u.len() as u16).to_le_bytes().to_vec();
    for c in u {
        v.extend_from_slice(&c.to_le_bytes());
    }
    v.extend_from_slice(&[0, 0]);
    v
}

fn stsh(styles: &[Option<Style>]) -> Vec<u8> {
    let mut stshi = Vec::new();
    for v in [styles.len() as u16, 10, 1, 0x5B, 0x0F, 0, 0, 0, 0, 0] {
        stshi.extend_from_slice(&v.to_le_bytes());
    }
    let mut out = (stshi.len() as u16).to_le_bytes().to_vec();
    out.extend_from_slice(&stshi);
    for (istd, s) in styles.iter().enumerate() {
        let Some(s) = s else {
            out.extend_from_slice(&[0, 0]);
            continue;
        };
        let upx: Vec<Vec<u8>> = match s.kind {
            1 => vec![
                cat(&[(istd as u16).to_le_bytes().to_vec(), s.papx.clone()]),
                s.chpx.clone(),
            ],
            2 => vec![s.chpx.clone()],
            _ => vec![vec![], (istd as u16).to_le_bytes().to_vec(), vec![]],
        };
        let mut std = Vec::new();
        std.extend_from_slice(&s.sti.to_le_bytes());
        std.extend_from_slice(&(s.kind | (s.base << 4)).to_le_bytes());
        std.extend_from_slice(&((upx.len() as u16) | (s.next << 4)).to_le_bytes());
        std.extend_from_slice(&[0, 0, 0, 0]);
        std.extend_from_slice(&xstz(s.name));
        pad_to(&mut std, 2);
        for u in upx {
            std.extend_from_slice(&(u.len() as u16).to_le_bytes());
            std.extend_from_slice(&u);
            pad_to(&mut std, 2);
        }
        out.extend_from_slice(&(std.len() as u16).to_le_bytes());
        out.extend_from_slice(&std);
    }
    out
}

fn fonts(names: &[&str]) -> Vec<u8> {
    let mut out = (names.len() as u16).to_le_bytes().to_vec();
    out.extend_from_slice(&[0, 0]);
    for n in names {
        let mut ffn = vec![0u8; 40];
        ffn[1] = 0x16; // TrueType, variable pitch, roman family
        ffn[2..4].copy_from_slice(&400u16.to_le_bytes());
        for c in n.encode_utf16() {
            ffn.extend_from_slice(&c.to_le_bytes());
        }
        ffn.extend_from_slice(&[0, 0]);
        ffn[0] = (ffn.len() - 1) as u8;
        out.extend_from_slice(&ffn);
    }
    out
}

fn lists(lists: &Doc) -> (Vec<u8>, Vec<u8>) {
    let mut lst = (lists.lists.len() as u16).to_le_bytes().to_vec();
    let mut lvls = Vec::new();
    for (lsid, levels) in &lists.lists {
        lst.extend_from_slice(&lsid.to_le_bytes());
        lst.extend_from_slice(&0i32.to_le_bytes());
        for _ in 0..9 {
            lst.extend_from_slice(&NIL.to_le_bytes());
        }
        lst.extend_from_slice(&[0, 0]);
        for l in levels {
            lvls.extend(lvl(l));
        }
    }
    lst.extend_from_slice(&lvls);
    let mut lfo = (lists.lists.len() as i32).to_le_bytes().to_vec();
    let overrides = |i: usize| lists.lfo_levels.iter().filter(move |o| o.0 == i);
    for (i, (lsid, _)) in lists.lists.iter().enumerate() {
        lfo.extend_from_slice(&lsid.to_le_bytes());
        lfo.extend_from_slice(&[0u8; 8]);
        lfo.extend_from_slice(&[overrides(i).count() as u8, 0, 0, 0]);
    }
    for i in 0..lists.lists.len() {
        lfo.extend_from_slice(&0u32.to_le_bytes());
        for (_, ilvl, l) in overrides(i) {
            lfo.extend_from_slice(&1i32.to_le_bytes());
            lfo.extend_from_slice(&[ilvl | 0x20, 0, 0, 0]);
            lfo.extend(lvl(l));
        }
    }
    (lst, lfo)
}

/// One `LVL`: `LVLF`, its paragraph and character sprms, then the level text.
fn lvl((nfc, text, papx, chpx): &Level) -> Vec<u8> {
    let mut f = vec![0u8; 28];
    f[0..4].copy_from_slice(&1i32.to_le_bytes());
    f[4] = *nfc;
    for (k, pos) in text
        .iter()
        .enumerate()
        .filter(|(_, u)| **u < 9)
        .map(|(k, _)| k + 1)
        .enumerate()
    {
        if k < 9 {
            f[6 + k] = pos as u8;
        }
    }
    f[24] = chpx.len() as u8;
    f[25] = papx.len() as u8;
    f.extend_from_slice(papx);
    f.extend_from_slice(chpx);
    f.extend_from_slice(&(text.len() as u16).to_le_bytes());
    for u in text {
        f.extend_from_slice(&u.to_le_bytes());
    }
    f
}

/// Builds the `.doc` bytes.
pub fn write(doc: &Doc) -> Vec<u8> {
    let (wd, table) = streams(doc);
    let mut w = Writer::new();
    w.stream("WordDocument", wd).stream("1Table", table);
    if !doc.extra.art.data.is_empty() {
        w.stream("Data", doc.extra.art.data.clone());
    }
    w.clsid(
        "/",
        [
            0x06, 0x09, 0x02, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46,
        ],
    );
    w.finish().expect("compound file")
}

/// The `WordDocument` and `1Table` streams.
pub fn streams(doc: &Doc) -> (Vec<u8>, Vec<u8>) {
    // The text of every story, with the CHPX of every character and each paragraph mark.
    let mut tb = TextBuf::default();
    tb.emit(&doc.paras);
    let ccp_text = tb.units.len() as u32;
    let lens = doc.extra.emit_stories(&mut tb);
    let TextBuf {
        units,
        chpx_of,
        chpxs,
        marks,
        ..
    } = &tb;
    let n = units.len() as u32;
    let size = if doc.pieces == Pieces::EightBit { 1 } else { 2 };
    // Pieces: (cp, cp_end, fc of the first character, prm).
    let pieces: Vec<(u32, u32, u32, u16)> = match doc.pieces {
        Pieces::Complex => {
            let main = marks.iter().filter(|m| m.cp < ccp_text as usize).count();
            let k = marks[main / 2].cp as u32 + 1;
            let prm = doc.extra.prm0.unwrap_or(1);
            vec![(0, k, TEXT + 2 * (n - k), 0), (k, n, TEXT, prm)]
        }
        _ => vec![(0, n, TEXT, 0)],
    };
    let fc_of = |cp: u32| {
        let p = pieces.iter().find(|p| cp >= p.0 && cp < p.1).unwrap();
        p.2 + (cp - p.0) * size
    };
    let mut wd = vec![0u8; TEXT as usize];
    wd.resize(TEXT as usize + (n * size) as usize, 0);
    for cp in 0..n {
        let at = fc_of(cp) as usize;
        let u = units[cp as usize];
        if size == 1 {
            wd[at] = to_1252(u);
        } else {
            wd[at..at + 2].copy_from_slice(&u.to_le_bytes());
        }
    }

    // CHPX runs in FC order.
    let mut by_fc: Vec<(u32, usize)> = (0..n).map(|cp| (fc_of(cp), chpx_of[cp as usize])).collect();
    by_fc.sort_unstable();
    let mut chp_runs: Vec<(u32, u32, Vec<u8>)> = Vec::new();
    for (fc, id) in by_fc {
        match chp_runs.last_mut() {
            Some(last) if last.1 == fc && last.2 == chpxs[id] => last.1 = fc + size,
            _ => chp_runs.push((fc, fc + size, chpxs[id].clone())),
        }
    }
    // PAPX runs: each ends after its paragraph mark.
    let mut mark_fcs: Vec<(u32, usize)> = marks
        .iter()
        .enumerate()
        .map(|(i, m)| (fc_of(m.cp as u32), i))
        .collect();
    mark_fcs.sort_unstable();
    let mut pap_runs = Vec::new();
    let mut prev = TEXT;
    for (fc, i) in mark_fcs {
        let m = &marks[i];
        pap_runs.push((
            prev,
            fc + size,
            cat(&[m.istd.to_le_bytes().to_vec(), m.papx.clone()]),
        ));
        prev = fc + size;
    }
    let chpx_entry = |g: &[u8]| {
        if g.is_empty() {
            vec![]
        } else {
            cat(&[vec![g.len() as u8], g.to_vec()])
        }
    };
    let papx_entry = |g: &[u8]| {
        if g.len() % 2 == 1 {
            cat(&[vec![g.len().div_ceil(2) as u8], g.to_vec()])
        } else {
            cat(&[vec![0, (g.len() / 2) as u8], g.to_vec()])
        }
    };
    pad_to(&mut wd, PAGE);
    let bte = |pages: Vec<[u8; PAGE]>, runs: &[(u32, u32, Vec<u8>)], wd: &mut Vec<u8>| {
        let mut fcs = Vec::new();
        let mut pns = Vec::new();
        for page in pages {
            let first = u32::from_le_bytes(page[0..4].try_into().unwrap());
            fcs.push(first);
            pns.push((wd.len() / PAGE) as u32);
            wd.extend_from_slice(&page);
        }
        fcs.push(runs.last().map(|r| r.1).unwrap_or(TEXT));
        let mut plc = Vec::new();
        for f in fcs {
            plc.extend_from_slice(&f.to_le_bytes());
        }
        for p in pns {
            plc.extend_from_slice(&p.to_le_bytes());
        }
        plc
    };
    let plc_chpx = bte(fkp_pages(&chp_runs, 1, chpx_entry), &chp_runs, &mut wd);
    let plc_papx = bte(fkp_pages(&pap_runs, 13, papx_entry), &pap_runs, &mut wd);

    // Sections: SEPXs in WordDocument, the PlcfSed in the table stream.
    let mut sect_ends: Vec<u32> = marks
        .iter()
        .filter(|m| m.end == 0x0C && (m.cp as u32) < ccp_text)
        .map(|m| m.cp as u32 + 1)
        .collect();
    sect_ends.push(ccp_text);
    let mut sed = 0u32.to_le_bytes().to_vec();
    for e in &sect_ends {
        sed.extend_from_slice(&e.to_le_bytes());
    }
    for i in 0..sect_ends.len() {
        let sepx = doc.sections.get(i).cloned().unwrap_or_default();
        pad_to(&mut wd, 2);
        let at = wd.len() as u32;
        wd.extend_from_slice(&(sepx.len() as i16).to_le_bytes());
        wd.extend_from_slice(&sepx);
        sed.extend_from_slice(&0i16.to_le_bytes());
        sed.extend_from_slice(&at.to_le_bytes());
        sed.extend_from_slice(&0i16.to_le_bytes());
        sed.extend_from_slice(&u32::MAX.to_le_bytes());
    }

    // The piece table.
    let mut clx = Vec::new();
    if doc.pieces == Pieces::Complex {
        let italic = s8(0x0836, 1);
        clx.push(0x01);
        clx.extend_from_slice(&(italic.len() as i16).to_le_bytes());
        clx.extend_from_slice(&italic);
    }
    let mut plc_pcd = Vec::new();
    for p in &pieces {
        plc_pcd.extend_from_slice(&p.0.to_le_bytes());
    }
    plc_pcd.extend_from_slice(&n.to_le_bytes());
    for p in &pieces {
        let fc = if size == 1 {
            (p.2 * 2) | 0x4000_0000
        } else {
            p.2
        };
        plc_pcd.extend_from_slice(&0u16.to_le_bytes());
        plc_pcd.extend_from_slice(&fc.to_le_bytes());
        plc_pcd.extend_from_slice(&p.3.to_le_bytes());
    }
    clx.push(0x02);
    clx.extend_from_slice(&(plc_pcd.len() as u32).to_le_bytes());
    clx.extend_from_slice(&plc_pcd);

    // Floating shapes: their BLIPs go to the end of the WordDocument stream.
    let art_parts = doc.extra.art.structures(&tb, ccp_text, &mut wd);

    // The table stream and the FIB pairs that locate its parts.
    let (lst, lfo) = lists(doc);
    let lst_head = 2 + 28 * doc.lists.len() as u32;
    let mut table = Vec::new();
    // A Word 97 FIB, or Word 2007's when a structure of a newer Word is present.
    let n_pairs = if doc.extra.raw.iter().any(|r| r.0 >= 93) {
        183
    } else {
        93
    };
    let mut pairs = vec![(0u32, 0u32); n_pairs];
    let mut put = |idx: &[usize], bytes: &[u8], table: &mut Vec<u8>, lcb: Option<u32>| {
        pad_to(table, 2);
        let fc = table.len() as u32;
        table.extend_from_slice(bytes);
        for i in idx {
            pairs[*i] = (fc, lcb.unwrap_or(bytes.len() as u32));
        }
    };
    put(&[0, 1], &stsh(&doc.styles), &mut table, None);
    put(&[6], &sed, &mut table, None);
    put(&[12], &plc_chpx, &mut table, None);
    put(&[13], &plc_papx, &mut table, None);
    put(&[15], &fonts(&doc.fonts), &mut table, None);
    let mut dop = [0u8; 500];
    dop[0] = doc.extra.facing_pages as u8;
    put(&[31], &dop, &mut table, None);
    put(&[33], &clx, &mut table, None);
    if !doc.lists.is_empty() {
        put(&[73], &lst, &mut table, Some(lst_head));
        put(&[74], &lfo, &mut table, None);
    }
    for (idx, bytes) in doc.extra.structures(&tb, ccp_text, &lens) {
        put(&[idx], &bytes, &mut table, None);
    }
    for (idx, bytes) in art_parts {
        put(&[idx], &bytes, &mut table, None);
    }
    for (idx, bytes) in &doc.extra.raw {
        put(&[*idx], bytes, &mut table, None);
    }

    // The FIB.
    let mut fib = Vec::new();
    let flags: u16 = 0x0200
        | 0x1000
        | if doc.pieces == Pieces::Complex {
            0x0004 | 0x0010
        } else {
            0
        };
    for v in [0xA5ECu16, 0x00C1, 0, 0x0409, 0, flags, 0x00BF] {
        fib.extend_from_slice(&v.to_le_bytes());
    }
    fib.resize(32, 0);
    fib.extend_from_slice(&14u16.to_le_bytes());
    fib.resize(fib.len() + 28, 0);
    fib.extend_from_slice(&22u16.to_le_bytes());
    let mut lw = [0u32; 22];
    lw[0] = wd.len() as u32;
    lw[3] = ccp_text;
    lw[4] = lens[0];
    lw[5] = lens[1];
    lw[7] = lens[2];
    lw[8] = lens[3];
    lw[9] = lens[4];
    for v in lw {
        fib.extend_from_slice(&v.to_le_bytes());
    }
    fib.extend_from_slice(&(n_pairs as u16).to_le_bytes());
    for (fc, lcb) in pairs {
        fib.extend_from_slice(&fc.to_le_bytes());
        fib.extend_from_slice(&lcb.to_le_bytes());
    }
    fib.extend_from_slice(&0u16.to_le_bytes());
    wd[..fib.len()].copy_from_slice(&fib);
    (wd, table)
}
