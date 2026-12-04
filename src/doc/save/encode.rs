//! Encoding for the `.doc` writer: property changes as sprms on top of the original `grpprl`
//! (only the sprms of the changed properties are removed and appended), formatted disk pages
//! and the one-piece piece table.

use super::twin::{ParaProps, RunProps};
use super::SaveError;
use crate::doc::plc::u16_at;
use crate::doc::sprm::operand_len;

/// Formatted disk page size.
pub(super) const PAGE: usize = 512;

/// The sprms of `grpprl` as (opcode, byte range).
pub(super) fn spans(grpprl: &[u8]) -> Vec<(u16, std::ops::Range<usize>)> {
    let mut out = Vec::new();
    let mut o = 0usize;
    while let Some(op) = u16_at(grpprl, o) {
        let Some((skip, len)) = grpprl.get(o + 2..).and_then(|r| operand_len(op, r)) else {
            break;
        };
        let end = o + 2 + skip + len;
        if end > grpprl.len() {
            break;
        }
        out.push((op, o..end));
        o = end;
    }
    out
}

/// `grpprl` without the sprms `ops`.
fn without(grpprl: &[u8], ops: &[u16]) -> Vec<u8> {
    let mut out = Vec::with_capacity(grpprl.len());
    for (op, r) in spans(grpprl) {
        if !ops.contains(&op) {
            out.extend_from_slice(&grpprl[r]);
        }
    }
    out
}

fn put(out: &mut Vec<u8>, op: u16, arg: &[u8]) {
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(arg);
}

/// The sprm group (`sgc`) of an opcode: 1 paragraph, 2 character, 3 picture, 4 section,
/// 5 table.
pub(super) fn sgc(op: u16) -> u16 {
    (op >> 10) & 7
}

/// Lookups the encoder needs from the document: font and style names.
pub(super) struct Names<'a> {
    pub fonts: &'a [String],
    /// (docx style id, istd).
    pub styles: Vec<(String, u16)>,
    /// The revision authors (`SttbfRMark`); new authors are appended.
    pub authors: std::cell::RefCell<Vec<String>>,
}

impl Names<'_> {
    fn font(&self, name: &str) -> Result<u16, SaveError> {
        self.fonts
            .iter()
            .position(|f| f == name)
            .map(|i| i as u16)
            .ok_or_else(|| {
                SaveError::new(
                    "doc_font_unsupported",
                    format!("the font {name} is not in this .doc's font table yet"),
                )
            })
    }

    /// The `SttbfRMark` index of revision author `name`, appended when the file lacks it.
    fn author(&self, name: &str) -> Result<u16, SaveError> {
        let mut a = self.authors.borrow_mut();
        let i = match a.iter().position(|x| x == name) {
            Some(i) => i,
            None => {
                a.push(name.to_string());
                a.len() - 1
            }
        };
        u16::try_from(i).map_err(|_| format_err("this many revision authors"))
    }

    pub fn style(&self, id: &str) -> Result<u16, SaveError> {
        self.styles
            .iter()
            .find(|(s, _)| s == id)
            .map(|(_, i)| *i)
            .ok_or_else(|| {
                SaveError::new(
                    "doc_style_unsupported",
                    format!("the style {id} is not in this .doc's style sheet"),
                )
            })
    }
}

fn format_err(what: &str) -> SaveError {
    SaveError::new(
        "doc_format_unsupported",
        format!("{what} cannot be saved into a .doc yet; save a .docx copy"),
    )
}

fn flag(v: bool) -> [u8; 1] {
    [v as u8]
}

fn underline(v: &str) -> u8 {
    match v {
        "none" => 0,
        "words" => 2,
        "double" => 3,
        "dotted" => 4,
        "thick" => 6,
        "dash" => 7,
        "dotDash" => 9,
        "dotDotDash" => 10,
        "wave" => 11,
        _ => 1,
    }
}

const HIGHLIGHTS: [&str; 17] = [
    "none",
    "black",
    "blue",
    "cyan",
    "green",
    "magenta",
    "red",
    "yellow",
    "white",
    "darkBlue",
    "darkCyan",
    "darkGreen",
    "darkMagenta",
    "darkRed",
    "darkYellow",
    "darkGray",
    "lightGray",
];

fn colorref(hex: &str) -> Result<[u8; 4], SaveError> {
    if hex.eq_ignore_ascii_case("auto") {
        return Ok([0, 0, 0, 0xFF]);
    }
    let v = u32::from_str_radix(hex, 16).map_err(|_| format_err("this colour"))?;
    Ok([(v >> 16) as u8, (v >> 8) as u8, v as u8, 0])
}

/// `g` for a special character (a note or comment reference or mark): sprmCFSpec on.
pub(super) fn special(g: &[u8]) -> Vec<u8> {
    if spans(g)
        .iter()
        .any(|(op, r)| *op == 0x0855 && g.get(r.end - 1) == Some(&1))
    {
        return g.to_vec();
    }
    let mut out = without(g, &[0x0855]);
    put(&mut out, 0x0855, &[1]);
    out
}

/// `g` for an ordinary character: without sprmCFSpec, and without the picture link
/// (sprmCPicLocation, sprmCFData) a picture character carries.
pub(super) fn ordinary(g: &[u8]) -> Vec<u8> {
    without(g, &[0x0855, 0x6A03, 0x0806])
}

/// The revision sprms: sprmCFRMarkDel, sprmCFRMarkIns, their authors (sprmCIbstRMark,
/// sprmCIbstRMarkDel) and dates (sprmCDttmRMark, sprmCDttmRMarkDel).
const REV_SPRMS: [u16; 6] = [0x0800, 0x0801, 0x4804, 0x4863, 0x6805, 0x6864];

/// An ISO date (`YYYY-MM-DDTHH:MM`) as a `DTTM` ([MS-DOC] 2.9.66); 0 when it cannot be read.
pub(super) fn dttm(iso: &str) -> u32 {
    let n = |r: std::ops::Range<usize>| iso.get(r).and_then(|v| v.parse::<u32>().ok());
    let (Some(yr), Some(mon), Some(dom), Some(hr), Some(min)) =
        (n(0..4), n(5..7), n(8..10), n(11..13), n(14..16))
    else {
        return 0;
    };
    if !(1900..1900 + 512).contains(&yr) || !(1..=12).contains(&mon) || !(1..=31).contains(&dom) {
        return 0;
    }
    // Day of the week (0 = Sunday), Sakamoto's method.
    const T: [u32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if mon < 3 { yr - 1 } else { yr };
    let wdy = (y + y / 4 - y / 100 + y / 400 + T[mon as usize - 1] + dom) % 7;
    min.min(59) | hr.min(23) << 6 | dom << 11 | mon << 16 | (yr - 1900) << 20 | wdy << 29
}

/// The CHPX `grpprl` for `to`, starting from `base` whose properties are `from`.
pub(super) fn chpx(
    base: &[u8],
    from: &RunProps,
    to: &RunProps,
    names: &Names<'_>,
) -> Result<Vec<u8>, SaveError> {
    if from.other != to.other || from.shading != to.shading {
        return Err(format_err("this character formatting"));
    }
    let mut g = base.to_vec();
    let mut add = Vec::new();
    if from.rev != to.rev {
        g = without(&g, &REV_SPRMS);
        if let Some(r) = &to.rev {
            let by = names.author(&r.author)?.to_le_bytes();
            let date = r.date.as_deref().map(dttm).unwrap_or(0).to_le_bytes();
            let ops = if r.del {
                [0x0800, 0x4863, 0x6864]
            } else {
                [0x0801, 0x4804, 0x6805]
            };
            put(&mut add, ops[0], &[1]);
            put(&mut add, ops[1], &by);
            put(&mut add, ops[2], &date);
        }
    }
    macro_rules! toggle {
        ($field:ident, $op:expr) => {
            if from.$field != to.$field {
                g = without(&g, &[$op]);
                if let Some(v) = to.$field {
                    put(&mut add, $op, &flag(v));
                }
            }
        };
    }
    toggle!(bold, 0x0835);
    toggle!(italic, 0x0836);
    toggle!(strike, 0x0837);
    toggle!(outline, 0x0838);
    toggle!(shadow, 0x0839);
    toggle!(small_caps, 0x083A);
    toggle!(caps, 0x083B);
    toggle!(vanish, 0x083C);
    toggle!(dstrike, 0x2A53);
    if from.style != to.style {
        g = without(&g, &[0x4A30]);
        if let Some(id) = &to.style {
            put(&mut add, 0x4A30, &names.style(id)?.to_le_bytes());
        }
    }
    for (f, t, op) in [
        (&from.ascii, &to.ascii, 0x4A4F),
        (&from.east_asia, &to.east_asia, 0x4A50),
        (&from.cs, &to.cs, 0x4A51),
    ] {
        if f != t {
            g = without(&g, &[op]);
            if let Some(name) = t {
                put(&mut add, op, &names.font(name)?.to_le_bytes());
            }
        }
    }
    if from.size != to.size {
        g = without(&g, &[0x4A43, 0x4A61]);
        if let Some(sz) = to.size {
            let sz = u16::try_from(sz).map_err(|_| format_err("this font size"))?;
            put(&mut add, 0x4A43, &sz.to_le_bytes());
            put(&mut add, 0x4A61, &sz.to_le_bytes());
        }
    }
    if from.color != to.color {
        g = without(&g, &[0x2A42, 0x6870]);
        if let Some(c) = &to.color {
            put(&mut add, 0x6870, &colorref(c)?);
        }
    }
    if from.underline != to.underline {
        g = without(&g, &[0x2A3E]);
        if let Some(u) = &to.underline {
            put(&mut add, 0x2A3E, &[underline(u)]);
        }
    }
    if from.highlight != to.highlight {
        g = without(&g, &[0x2A0C]);
        if let Some(h) = &to.highlight {
            let i = HIGHLIGHTS
                .iter()
                .position(|n| n == h)
                .ok_or_else(|| format_err("this highlight colour"))?;
            put(&mut add, 0x2A0C, &[i as u8]);
        }
    }
    if from.vert != to.vert {
        g = without(&g, &[0x2A48]);
        if let Some(v) = &to.vert {
            let iss = match v.as_str() {
                "superscript" => 1,
                "subscript" => 2,
                _ => 0,
            };
            put(&mut add, 0x2A48, &[iss]);
        }
    }
    if from.spacing != to.spacing {
        g = without(&g, &[0x8840]);
        if let Some(s) = to.spacing {
            let s = i16::try_from(s).map_err(|_| format_err("this character spacing"))?;
            put(&mut add, 0x8840, &s.to_le_bytes());
        }
    }
    g.extend_from_slice(&add);
    Ok(g)
}

/// The PAPX (`istd`, `grpprl`) for `to`, starting from `base` whose properties are `from`.
pub(super) fn papx(
    base: (u16, &[u8]),
    from: &ParaProps,
    to: &ParaProps,
    names: &Names<'_>,
) -> Result<(u16, Vec<u8>), SaveError> {
    if from.other != to.other {
        return Err(format_err("this paragraph formatting"));
    }
    let (mut istd, mut g) = (base.0, base.1.to_vec());
    let mut add = Vec::new();
    if from.style != to.style {
        istd = match &to.style {
            Some(id) => names.style(id)?,
            None => 0,
        };
    }
    if from.jc != to.jc {
        g = without(&g, &[0x2403, 0x2461]);
        if let Some(jc) = &to.jc {
            let v = match jc.as_str() {
                "center" => 1,
                "right" | "end" => 2,
                "both" | "justify" => 3,
                "distribute" => 4,
                _ => 0,
            };
            put(&mut add, 0x2403, &[v]);
            put(&mut add, 0x2461, &[v]);
        }
    }
    for (f, t, op) in [
        (from.keep_lines, to.keep_lines, 0x2405),
        (from.keep_next, to.keep_next, 0x2406),
        (from.page_break_before, to.page_break_before, 0x2407),
        (from.widow, to.widow, 0x2431),
    ] {
        if f != t {
            g = without(&g, &[op]);
            if let Some(v) = t {
                put(&mut add, op, &flag(v));
            }
        }
    }
    let u16_of = |v: i32, what: &str| u16::try_from(v).map_err(|_| format_err(what));
    let i16_of = |v: i32, what: &str| i16::try_from(v).map_err(|_| format_err(what));
    if from.before != to.before {
        g = without(&g, &[0xA413]);
        if let Some(v) = to.before {
            put(&mut add, 0xA413, &u16_of(v, "this spacing")?.to_le_bytes());
        }
    }
    if from.after != to.after {
        g = without(&g, &[0xA414]);
        if let Some(v) = to.after {
            put(&mut add, 0xA414, &u16_of(v, "this spacing")?.to_le_bytes());
        }
    }
    if from.line != to.line {
        g = without(&g, &[0x6412]);
        if let Some((line, rule)) = &to.line {
            let (v, mult) = match rule.as_str() {
                "exact" => (-line.abs(), 0i16),
                "atLeast" => (*line, 0),
                _ => (*line, 1),
            };
            let mut arg = i16_of(v, "this line spacing")?.to_le_bytes().to_vec();
            arg.extend_from_slice(&mult.to_le_bytes());
            put(&mut add, 0x6412, &arg);
        }
    }
    for (f, t, ops) in [
        (from.left, to.left, [0x840F, 0x845E]),
        (from.right, to.right, [0x840E, 0x845D]),
        (from.first, to.first, [0x8411, 0x8460]),
    ] {
        if f != t {
            g = without(&g, &ops);
            if let Some(v) = t {
                let v = i16_of(v, "this indent")?.to_le_bytes();
                put(&mut add, ops[0], &v);
                put(&mut add, ops[1], &v);
            }
        }
    }
    if from.num != to.num {
        g = without(&g, &[0x460B, 0x260A]);
        if let Some((ilvl, ilfo)) = to.num {
            put(&mut add, 0x460B, &ilfo.to_le_bytes());
            if ilfo != 0 {
                put(&mut add, 0x260A, &[ilvl]);
            }
        }
    }
    g.extend_from_slice(&add);
    Ok((istd, g))
}

/// Character runs `(fc, fc_end, grpprl)` packed into CHPX pages. Refuses a `grpprl` longer
/// than a page entry can hold.
pub(super) fn chpx_pages(runs: &[(u32, u32, &[u8])]) -> Result<Vec<[u8; PAGE]>, SaveError> {
    pack(runs, 1, |g| {
        if g.len() > 255 {
            return None;
        }
        let mut v = vec![g.len() as u8];
        v.extend_from_slice(g);
        Some(v)
    })
}

/// Paragraph runs `(fc, fc_end, istd + grpprl)` packed into PAPX pages.
pub(super) fn papx_pages(runs: &[(u32, u32, &[u8])]) -> Result<Vec<[u8; PAGE]>, SaveError> {
    pack(runs, 13, |g| {
        let mut v = if g.len() % 2 == 1 {
            vec![g.len().div_ceil(2) as u8]
        } else {
            if g.len() / 2 > 255 {
                return None;
            }
            vec![0, (g.len() / 2) as u8]
        };
        v.extend_from_slice(g);
        Some(v)
    })
}

/// Packs runs into pages: `rgfc` from the start, one `entry`-byte slot per run whose first
/// byte is the word offset of its property block, the blocks from the end, the count last.
fn pack(
    runs: &[(u32, u32, &[u8])],
    entry: usize,
    block: impl Fn(&[u8]) -> Option<Vec<u8>>,
) -> Result<Vec<[u8; PAGE]>, SaveError> {
    let mut pages = Vec::new();
    let mut i = 0;
    while i < runs.len() {
        // The runs of this page, and their blocks (deduplicated, placed from the end).
        let mut n = 0usize;
        let mut placed: Vec<(&[u8], usize)> = Vec::new();
        let mut top = PAGE - 1;
        let mut offsets = Vec::new();
        while i + n < runs.len() {
            let g = runs[i + n].2;
            let (at, new_top) = if g.is_empty() {
                (0, top)
            } else if let Some((_, at)) = placed.iter().find(|(p, _)| *p == g) {
                (*at, top)
            } else {
                let b = block(g).ok_or_else(|| {
                    SaveError::new("doc_limit", "a run has more formatting than a page holds")
                })?;
                if b.len() > top {
                    break;
                }
                let at = (top - b.len()) & !1;
                (at, at)
            };
            let head = 4 * (n + 2) + entry * (n + 1);
            if head > new_top {
                break;
            }
            if new_top != top {
                placed.push((g, at));
                top = new_top;
            }
            offsets.push(at);
            n += 1;
        }
        if n == 0 {
            return Err(SaveError::new(
                "doc_limit",
                "a run has more formatting than a page holds",
            ));
        }
        let mut page = [0u8; PAGE];
        for k in 0..n {
            page[k * 4..k * 4 + 4].copy_from_slice(&runs[i + k].0.to_le_bytes());
        }
        page[n * 4..n * 4 + 4].copy_from_slice(&runs[i + n - 1].1.to_le_bytes());
        for (k, at) in offsets.iter().enumerate() {
            page[4 * (n + 1) + entry * k] = (*at / 2) as u8;
        }
        for (g, at) in &placed {
            if let Some(b) = block(g) {
                page[*at..*at + b.len()].copy_from_slice(&b);
            }
        }
        page[PAGE - 1] = n as u8;
        pages.push(page);
        i += n;
    }
    Ok(pages)
}

/// A `PlcBte`: the first FC of each page, the last page's end, then each page number.
pub(super) fn bte(pages: &[[u8; PAGE]], first_pn: u32) -> Vec<u8> {
    let mut out = Vec::new();
    for p in pages {
        out.extend_from_slice(&p[0..4]);
    }
    if let Some(last) = pages.last() {
        let n = last[PAGE - 1] as usize;
        out.extend_from_slice(&last[n * 4..n * 4 + 4]);
    }
    for k in 0..pages.len() {
        out.extend_from_slice(&(first_pn + k as u32).to_le_bytes());
    }
    out
}

/// A `Clx` with one uncompressed piece of `len` characters at stream offset `fc`.
pub(super) fn clx(len: u32, fc: u32) -> Vec<u8> {
    let mut plc = Vec::new();
    plc.extend_from_slice(&0u32.to_le_bytes());
    plc.extend_from_slice(&len.to_le_bytes());
    plc.extend_from_slice(&0u16.to_le_bytes());
    plc.extend_from_slice(&fc.to_le_bytes());
    plc.extend_from_slice(&0u16.to_le_bytes());
    let mut out = vec![0x02];
    out.extend_from_slice(&(plc.len() as u32).to_le_bytes());
    out.extend_from_slice(&plc);
    out
}
