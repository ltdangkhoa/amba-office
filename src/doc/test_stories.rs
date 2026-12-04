//! The stories part of the test writer: footnotes, endnotes, comments, headers and footers
//! after the main text, and the table-stream structures that place them (`PlcfHdd`, note and
//! comment PLCs, the comment authors and ranges, bookmarks, field PLCs, `SttbfRMark`).
//!
//! Marks inside run text, removed from the written text:
//! `U+E000 + i` / `U+E100 + i` start / end bookmark `i`, `U+E200 + i` / `U+E300 + i` start /
//! end the range of comment `i`, `U+E400` is an endnote reference (written as 0x02), and
//! `U+E4FF` at the end of a run gives that run's CHPX to the paragraph mark. A 0x02 in the
//! main text is a footnote reference, a 0x05 a comment reference.

use super::test_draw::TestArt;
use super::test_writer::{cat, para, run, s16, s8, sample_doc, sprm, Doc, Para, Pieces};

/// A paragraph mark: its CP, style, PAPX and mark character.
pub struct Mark {
    pub cp: usize,
    pub istd: u16,
    pub papx: Vec<u8>,
    pub end: u16,
}

/// The text of every story as written, with what the table stream needs.
pub struct TextBuf {
    pub units: Vec<u16>,
    pub chpx_of: Vec<usize>,
    pub chpxs: Vec<Vec<u8>>,
    pub marks: Vec<Mark>,
    /// (mark character, CP) of the bookmark and comment-range marks.
    anchors: Vec<(u32, u32)>,
    endnote_refs: Vec<u32>,
    /// Absolute starts of each item (note, comment, header story) per story kind.
    starts: Vec<(&'static str, Vec<u32>)>,
}

impl Default for TextBuf {
    fn default() -> Self {
        TextBuf {
            units: Vec::new(),
            chpx_of: Vec::new(),
            chpxs: vec![vec![]],
            marks: Vec::new(),
            anchors: Vec::new(),
            endnote_refs: Vec::new(),
            starts: Vec::new(),
        }
    }
}

impl TextBuf {
    fn chpx_id(&mut self, chpx: &[u8]) -> usize {
        self.chpxs
            .iter()
            .position(|c| c == chpx)
            .unwrap_or_else(|| {
                self.chpxs.push(chpx.to_vec());
                self.chpxs.len() - 1
            })
    }

    pub fn emit(&mut self, paras: &[Para]) {
        for p in paras {
            let mut mark_chpx = 0;
            for r in &p.runs {
                let id = self.chpx_id(&r.chpx);
                for c in r.text.chars() {
                    let cp = self.units.len() as u32;
                    match c as u32 {
                        0xE4FF => mark_chpx = id,
                        0xE400 => {
                            self.endnote_refs.push(cp);
                            self.units.push(0x02);
                            self.chpx_of.push(id);
                        }
                        m @ 0xE000..=0xE3FF => self.anchors.push((m, cp)),
                        _ => {
                            let mut b = [0u16; 2];
                            for u in c.encode_utf16(&mut b) {
                                self.units.push(*u);
                                self.chpx_of.push(id);
                            }
                        }
                    }
                }
            }
            self.marks.push(Mark {
                cp: self.units.len(),
                istd: p.istd,
                papx: p.papx.clone(),
                end: p.end,
            });
            self.units.push(p.end);
            self.chpx_of.push(mark_chpx);
        }
    }

    fn guard(&mut self) {
        self.emit(&[para(0, vec![], vec![], 0x0D)]);
    }

    fn starts(&self, kind: &str) -> &[u32] {
        self.starts
            .iter()
            .find(|s| s.0 == kind)
            .map(|s| s.1.as_slice())
            .unwrap_or(&[])
    }
}

/// Stories after the main text and their table-stream structures.
#[derive(Default)]
pub struct Extra {
    pub footnotes: Vec<Vec<Para>>,
    pub endnotes: Vec<Vec<Para>>,
    /// (author index, initials, text) per comment.
    pub comments: Vec<(u16, &'static str, Vec<Para>)>,
    pub comment_authors: Vec<&'static str>,
    /// Header stories in `PlcfHdd` order: six note separators, then six per section.
    pub headers: Vec<Vec<Para>>,
    /// The last CP of `PlcfHdd` as an offset from the story's closing mark: Word writes 3 and
    /// LibreOffice 2, past the story's end; `None` ends it at the story's end (offset 1).
    pub hdd_tail: Option<u32>,
    pub bookmarks: Vec<&'static str>,
    pub rmark_authors: Vec<&'static str>,
    pub facing_pages: bool,
    /// The `Prm` of the second piece of a `Pieces::Complex` file (default `Prm1` italic).
    pub prm0: Option<u16>,
    /// Pictures, floating shapes and text boxes.
    pub art: TestArt,
    /// Other table-stream structures by FIB pair index, written as given.
    pub raw: Vec<(usize, Vec<u8>)>,
}

fn u32s(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

/// An extended `STTB` of UTF-16 strings with `extra` bytes after each.
fn sttb(items: &[(&str, Vec<u8>)], extra: u16) -> Vec<u8> {
    let mut v = cat(&[
        0xFFFFu16.to_le_bytes().to_vec(),
        (items.len() as u16).to_le_bytes().to_vec(),
        extra.to_le_bytes().to_vec(),
    ]);
    for (s, data) in items {
        let u: Vec<u16> = s.encode_utf16().collect();
        v.extend_from_slice(&(u.len() as u16).to_le_bytes());
        u.iter().for_each(|c| v.extend_from_slice(&c.to_le_bytes()));
        v.extend_from_slice(data);
    }
    v
}

/// The field type of the instruction after a 0x13 at `at`.
fn flt(units: &[u16], at: usize) -> u8 {
    let instr: String = units[at + 1..]
        .iter()
        .take_while(|u| !matches!(u, 0x13..=0x15))
        .map(|u| char::from_u32(*u as u32).unwrap_or(' '))
        .collect();
    match instr.split_whitespace().next().unwrap_or("") {
        "TOC" => 13,
        "PAGE" => 33,
        "HYPERLINK" => 88,
        _ => 0,
    }
}

/// `(start, end)` mark pairs of kind `base` (bookmarks 0xE000, comment ranges 0xE200) as a
/// `PlcfBkf` and `PlcfBkl`, with the index of each pair.
fn ranges(tb: &TextBuf, base: u32, last: u32) -> (Vec<u8>, Vec<u8>, usize) {
    let cp = |m: u32| tb.anchors.iter().find(|a| a.0 == m).map(|a| a.1);
    let pairs: Vec<(u32, u32)> = (0..0x100)
        .map_while(|i| Some((cp(base + i)?, cp(base + 0x100 + i)?)))
        .collect();
    let mut ends: Vec<u32> = pairs.iter().map(|p| p.1).collect();
    ends.sort_unstable();
    let mut bkf = u32s(&pairs.iter().map(|p| p.0).chain([last]).collect::<Vec<_>>());
    let mut taken = vec![false; ends.len()];
    for p in &pairs {
        let k = (0..ends.len())
            .find(|k| ends[*k] == p.1 && !taken[*k])
            .unwrap();
        taken[k] = true;
        bkf.extend_from_slice(&(k as u16).to_le_bytes());
        bkf.extend_from_slice(&0u16.to_le_bytes());
    }
    let bkl = u32s(&ends.iter().copied().chain([last]).collect::<Vec<_>>());
    (bkf, bkl, pairs.len())
}

impl Extra {
    /// Writes footnotes, headers, comments, endnotes and text boxes after the main text;
    /// returns their lengths `[footnotes, headers, comments, endnotes, textboxes]`.
    pub fn emit_stories(&self, tb: &mut TextBuf) -> [u32; 5] {
        let mut lens = [0u32; 5];
        let comments: Vec<Vec<Para>> = self.comments.iter().map(|c| c.2.clone()).collect();
        for (k, (kind, items)) in [
            ("footnotes", &self.footnotes),
            ("headers", &self.headers),
            ("comments", &comments),
            ("endnotes", &self.endnotes),
            ("textboxes", &self.art.boxes),
        ]
        .into_iter()
        .enumerate()
        {
            if items.is_empty() {
                continue;
            }
            let start = tb.units.len() as u32;
            let mut starts = Vec::new();
            for paras in items {
                starts.push(tb.units.len() as u32);
                tb.emit(paras);
            }
            tb.guard();
            tb.starts.push((kind, starts));
            lens[k] = tb.units.len() as u32 - start;
        }
        if lens.iter().any(|l| *l > 0) {
            tb.guard();
        }
        lens
    }

    /// The table-stream structures as `(FIB pair index, bytes)`.
    pub fn structures(&self, tb: &TextBuf, ccp: u32, lens: &[u32; 5]) -> Vec<(usize, Vec<u8>)> {
        let mut out = Vec::new();
        let base = |k: usize| ccp + lens[..k].iter().sum::<u32>();
        let total = tb.units.len() as u32;
        let main_refs = |u: u16| -> Vec<u32> {
            (0..ccp)
                .filter(|cp| tb.units[*cp as usize] == u && !tb.endnote_refs.contains(cp))
                .collect()
        };
        // Text PLCs: item starts relative to the story, then its last mark and its end.
        let txt = |kind: &str, k: usize| {
            let b = base(k);
            let mut cps: Vec<u32> = tb.starts(kind).iter().map(|s| s - b).collect();
            cps.extend([lens[k] - 1, lens[k]]);
            u32s(&cps)
        };
        for (refs, kind, k, ref_idx) in [
            (main_refs(0x02), "footnotes", 0, 2),
            (tb.endnote_refs.clone(), "endnotes", 3, 46),
        ] {
            if refs.is_empty() {
                continue;
            }
            let mut plc = u32s(&refs.iter().copied().chain([ccp]).collect::<Vec<_>>());
            for i in 0..refs.len() {
                plc.extend_from_slice(&(i as u16 + 1).to_le_bytes());
            }
            out.push((ref_idx, plc));
            out.push((ref_idx + 1, txt(kind, k)));
        }
        let (atn_bkf, atn_bkl, ranged) = ranges(tb, 0xE200, total);
        let refs = main_refs(0x05);
        if !refs.is_empty() {
            let mut plc = u32s(&refs.iter().copied().chain([ccp]).collect::<Vec<_>>());
            for (i, (author, initials, _)) in self.comments.iter().enumerate() {
                let mut atrd = vec![0u8; 30];
                let ini: Vec<u16> = initials.encode_utf16().take(9).collect();
                atrd[0..2].copy_from_slice(&(ini.len() as u16).to_le_bytes());
                for (j, c) in ini.iter().enumerate() {
                    atrd[2 + j * 2..4 + j * 2].copy_from_slice(&c.to_le_bytes());
                }
                atrd[20..22].copy_from_slice(&author.to_le_bytes());
                let tag: i32 = if i < ranged { i as i32 + 1 } else { -1 };
                atrd[26..30].copy_from_slice(&tag.to_le_bytes());
                plc.extend_from_slice(&atrd);
            }
            out.push((4, plc));
            out.push((5, txt("comments", 2)));
            let owners: Vec<u8> = self
                .comment_authors
                .iter()
                .flat_map(|a| {
                    let u: Vec<u16> = a.encode_utf16().collect();
                    cat(&[
                        (u.len() as u16).to_le_bytes().to_vec(),
                        u.iter().flat_map(|c| c.to_le_bytes()).collect(),
                    ])
                })
                .collect();
            out.push((36, owners));
            if ranged > 0 {
                let tags: Vec<(&str, Vec<u8>)> = (0..ranged)
                    .map(|i| {
                        (
                            "",
                            cat(&[
                                0x0100u16.to_le_bytes().to_vec(),
                                (i as u32 + 1).to_le_bytes().to_vec(),
                                vec![0; 4],
                            ]),
                        )
                    })
                    .collect();
                out.push((37, sttb(&tags, 10)));
                out.push((42, atn_bkf));
                out.push((43, atn_bkl));
            }
        }
        if !self.bookmarks.is_empty() {
            let names: Vec<(&str, Vec<u8>)> = self.bookmarks.iter().map(|b| (*b, vec![])).collect();
            let (bkf, bkl, _) = ranges(tb, 0xE000, total);
            out.push((21, sttb(&names, 0)));
            out.push((22, bkf));
            out.push((23, bkl));
        }
        if !self.headers.is_empty() {
            let mut hdd = txt("headers", 1);
            if let Some(tail) = self.hdd_tail {
                let n = hdd.len();
                hdd[n - 4..].copy_from_slice(&(lens[1] - 1 + tail).to_le_bytes());
            }
            out.push((11, hdd));
        }
        if !self.art.boxes.is_empty() {
            // PlcftxbxTxt: each box start, the end of the last box (the closing mark stays
            // outside), and an `FTXBXS` of zeros per box.
            let b = base(4);
            let mut cps: Vec<u32> = tb.starts("textboxes").iter().map(|s| s - b).collect();
            cps.push(lens[4] - 1);
            let mut plc = u32s(&cps);
            plc.extend(vec![0u8; 22 * self.art.boxes.len()]);
            out.push((56, plc));
        }
        // Field PLCs of the main text, headers, footnotes, comments and endnotes.
        for (start, len, idx) in [
            (0, ccp, 16),
            (base(1), lens[1], 17),
            (base(0), lens[0], 18),
            (base(2), lens[2], 19),
            (base(3), lens[3], 48),
        ] {
            let at: Vec<u32> = (start..start + len)
                .filter(|cp| matches!(tb.units[*cp as usize], 0x13..=0x15))
                .collect();
            if at.is_empty() {
                continue;
            }
            let mut plc = u32s(
                &at.iter()
                    .map(|c| c - start)
                    .chain([len])
                    .collect::<Vec<_>>(),
            );
            for cp in &at {
                let ch = tb.units[*cp as usize];
                let second = if ch == 0x13 {
                    flt(&tb.units, *cp as usize)
                } else {
                    0
                };
                plc.extend_from_slice(&[ch as u8, second]);
            }
            out.push((idx, plc));
        }
        if !self.rmark_authors.is_empty() {
            let names: Vec<(&str, Vec<u8>)> =
                self.rmark_authors.iter().map(|a| (*a, vec![])).collect();
            out.push((51, sttb(&names, 0)));
        }
        out
    }
}

/// A `DTTM` for 2026-11-28 09:30.
pub const DTTM: u32 = 30 | (9 << 6) | (28 << 11) | (11 << 16) | (126 << 20);

fn p(text: &str) -> Para {
    para(0, vec![], vec![run(text, vec![])], 0x0D)
}

/// The stories fixture: a title page with its own header and footer, a TOC field, a heading
/// with a bookmark, a footnote, an endnote, a comment on a range, a hyperlink, a tracked
/// insertion and deletion, and a table nested in a table cell.
pub fn stories_doc() -> Doc {
    let mut doc = sample_doc(Pieces::Unicode);
    let note_ref = cat(&[s8(0x0855, 1), s8(0x2A48, 1)]);
    let rev = |op: u16, by: u16, date: u16| {
        cat(&[s8(op, 1), s16(by, 0), sprm(date, &DTTM.to_le_bytes())])
    };
    let cell = |depth: i32| cat(&[s8(0x2416, 1), sprm(0x6649, &depth.to_le_bytes())]);
    let inner_cell = || cat(&[cell(2), s8(0x244B, 1)]);
    let inner_row = || {
        cat(&[
            inner_cell(),
            s8(0x244C, 1),
            super::test_writer::def_table(&[200, 2000, 3800], &[0, 0]),
        ])
    };
    let outer_row = cat(&[
        cell(1),
        s8(0x2417, 1),
        super::test_writer::def_table(&[0, 4500, 9000], &[0, 0]),
        super::test_writer::table_borders(),
    ]);
    doc.paras = vec![
        para(1, vec![], vec![run("Mục lục", vec![])], 0x0D),
        p("\u{13}TOC \\o \"1-3\" \\h\u{14}\u{13}HYPERLINK \\l \"_Toc1\"\u{14}Giới thiệu\t2\u{15}\u{15}"),
        para(0, vec![], vec![run("\u{C}", vec![])], 0x0D),
        para(1, vec![], vec![run("\u{E000}Giới thiệu\u{E100}", vec![])], 0x0D),
        para(0, vec![], vec![run("Xem chú thích", vec![]), run("\u{2}", note_ref.clone())], 0x0D),
        para(0, vec![], vec![run("Đoạn có \u{E200}ghi chú\u{E300}", vec![]), run("\u{5}", vec![])], 0x0D),
        p("Liên kết: \u{13}HYPERLINK \"https://example.com/\"\u{14}trang web\u{15}"),
        para(
            0,
            vec![],
            vec![
                run("Bản cũ ", vec![]),
                run("thêm mới", rev(0x0801, 0x4804, 0x6805)),
                run(" đã xoá", rev(0x0800, 0x4863, 0x6864)),
            ],
            0x0D,
        ),
        para(0, inner_cell(), vec![run("Trong A", vec![])], 0x0D),
        para(0, inner_cell(), vec![run("Trong B", vec![])], 0x0D),
        para(0, inner_row(), vec![], 0x0D),
        para(0, cell(1), vec![], 0x07),
        para(0, cell(1), vec![run("Ngoài", vec![])], 0x07),
        para(0, outer_row, vec![], 0x07),
        para(0, vec![], vec![run("Kết thúc", vec![]), run("\u{E400}", note_ref)], 0x0D),
    ];
    let mut a4 = std::mem::take(&mut doc.sections[0]);
    a4.extend(s8(0x300A, 1));
    doc.sections = vec![a4];
    doc.extra = Extra {
        footnotes: vec![vec![p("\u{2} Nguồn: báo cáo nội bộ.")]],
        endnotes: vec![vec![p("\u{2} Ghi chú cuối.")]],
        comments: vec![(0, "L", vec![p("\u{5}Cần kiểm tra số liệu.")])],
        comment_authors: vec!["Lan"],
        headers: {
            let mut h = vec![vec![]; 6];
            h.extend([
                vec![],
                vec![p("Đầu trang chung")],
                vec![],
                vec![p("Trang \u{13}PAGE\u{14}2\u{15}")],
                vec![p("Bìa trước")],
                vec![p("Chân bìa")],
            ]);
            h
        },
        hdd_tail: None,
        bookmarks: vec!["_Toc1"],
        rmark_authors: vec!["Minh"],
        facing_pages: false,
        prm0: None,
        art: TestArt::default(),
        raw: vec![],
    };
    doc
}

/// The stories fixture as Word lays out its table stream (BIN21): `PlcfHdd` ends three CPs
/// past the header story's closing mark, after the empty header stories, and it holds smart
/// tag recognizer state (`Plcffactoid`).
pub fn word_layout_doc() -> Doc {
    let mut doc = stories_doc();
    doc.extra.hdd_tail = Some(3);
    let state = [0u32.to_le_bytes(), 1u32.to_le_bytes()].concat();
    doc.extra.raw = vec![(132, [state, vec![7, 0]].concat())];
    doc
}

/// The tables fixture (BIN14): the sample with a plain three-row table (no legacy merges), two
/// lists, a field, two sections, and a header and a footer on the first section.
pub fn tables_doc() -> Doc {
    let mut doc = sample_doc(Pieces::Unicode);
    let row = cat(&[
        s8(0x2416, 1),
        s8(0x2417, 1),
        sprm(0x6649, &1i32.to_le_bytes()),
        super::test_writer::def_table(&[0, 3000, 6000, 9000], &[0, 0, 0]),
        super::test_writer::table_borders(),
    ]);
    for p in doc.paras.iter_mut() {
        if p.papx.windows(2).any(|w| w == [0x17, 0x24]) {
            p.papx = row.clone();
        }
    }
    let mut headers = vec![vec![]; 6];
    headers.extend([
        vec![],
        vec![p("Đầu trang báo cáo")],
        vec![],
        vec![p("Chân trang")],
        vec![],
        vec![],
    ]);
    headers.extend(vec![vec![]; 6]);
    doc.extra.headers = headers;
    doc
}

/// The notes fixture (BIN16): four paragraphs, a footnote on the second and an endnote on
/// the third.
pub fn notes_doc() -> Doc {
    let mut doc = sample_doc(Pieces::Unicode);
    let note_ref = s8(0x2A48, 1);
    let with_ref = |text: &str, mark: &str| {
        para(
            0,
            vec![],
            vec![run(text, vec![]), run(mark, note_ref.clone())],
            0x0D,
        )
    };
    doc.paras = vec![
        p("Mở đầu"),
        with_ref("Xem chú thích", "\u{2}"),
        with_ref("Kết luận", "\u{E400}"),
        p("Hết"),
    ];
    let note = |text: &str| {
        para(
            0,
            vec![],
            vec![run("\u{2}", note_ref.clone()), run(text, vec![])],
            0x0D,
        )
    };
    doc.extra = Extra {
        footnotes: vec![vec![note(" Nguồn cũ.")]],
        endnotes: vec![vec![note(" Ghi chú cuối.")]],
        ..Extra::default()
    };
    doc
}

/// The revisions fixture: two paragraphs, each with a tracked insertion and a tracked
/// deletion by one author, between plain paragraphs.
pub fn revisions_doc() -> Doc {
    let mut doc = sample_doc(Pieces::Unicode);
    let rev = |op: u16, by: u16, date: u16| {
        cat(&[s8(op, 1), s16(by, 0), sprm(date, &DTTM.to_le_bytes())])
    };
    let tracked = |keep: &str, ins: &str, del: &str| {
        para(
            0,
            vec![],
            vec![
                run(keep, vec![]),
                run(ins, rev(0x0801, 0x4804, 0x6805)),
                run(del, rev(0x0800, 0x4863, 0x6864)),
            ],
            0x0D,
        )
    };
    doc.paras = vec![
        p("Mở đầu"),
        tracked("Một ", "thêm", " bớt"),
        tracked("Hai ", "mới", " cũ"),
        p("Hết"),
    ];
    doc.extra = Extra {
        rmark_authors: vec!["Minh"],
        ..Extra::default()
    };
    doc
}

/// The comments fixture (BIN16): four paragraphs, a comment by Lan on a range of the second,
/// a comment by Minh at the end of the third, a footnote on the first, and a page field.
pub fn comments_doc() -> Doc {
    let mut doc = sample_doc(Pieces::Unicode);
    let spec = s8(0x0855, 1);
    let with = |runs: Vec<(&str, Vec<u8>)>| {
        para(
            0,
            vec![],
            runs.into_iter().map(|(t, g)| run(t, g)).collect(),
            0x0D,
        )
    };
    doc.paras = vec![
        with(vec![
            ("Mở đầu", vec![]),
            ("\u{2}", cat(&[spec.clone(), s8(0x2A48, 1)])),
        ]),
        with(vec![
            ("Đoạn có \u{E200}ghi chú\u{E300}", vec![]),
            ("\u{5}", spec.clone()),
        ]),
        with(vec![("Câu hỏi", vec![]), ("\u{5}", spec.clone())]),
        p("Hết"),
        p("Trang \u{13}PAGE\u{14}2\u{15}"),
    ];
    let note = |text: &str| with(vec![("\u{5}", spec.clone()), (text, vec![])]);
    doc.extra = Extra {
        footnotes: vec![vec![p("\u{2} Nguồn cũ.")]],
        comments: vec![
            (0, "L", vec![note("Cần kiểm tra số liệu.")]),
            (1, "M", vec![note("Ai viết đoạn này?")]),
        ],
        comment_authors: vec!["Lan", "Minh"],
        ..Extra::default()
    };
    doc
}
