//! Synthetic `.doc` files for BIN40: a positioned table and a framed paragraph, first-page and
//! even-page headers in two sections, CJK and ordinal list numbers, and Vietnamese text in the
//! legacy TCVN3 and VNI encodings.

use super::test_writer::table_borders;
use super::test_writer::{cat, def_table, para, run, run_of, s16, s8, sample_doc, sprm};
use super::test_writer::{Doc, Pieces};

/// Text of the paragraph right after the positioned table.
pub const AFTER_TABLE: &str = "Text after the positioned table.";
/// Text of the framed paragraph.
pub const FRAMED: &str = "Framed note at the right margin.";

/// Four paragraphs, a one-row table anchored to the next paragraph 2835 twips (5 cm) below
/// it, then a paragraph framed 2 inches wide at the page's right edge, 4 inches from the
/// top of the page.
pub fn positioned_doc() -> Doc {
    let mut doc = sample_doc(Pieces::Unicode);
    let body = |t: &str| para(0, vec![], vec![run_of(t)], 0x0D);
    let cell = || cat(&[s8(0x2416, 1), sprm(0x6649, &1i32.to_le_bytes())]);
    let row = cat(&[
        s8(0x2416, 1),
        s8(0x2417, 1),
        sprm(0x6649, &1i32.to_le_bytes()),
        def_table(&[0, 2000, 4000], &[0, 0]),
        table_borders(),
        s8(0x360D, 0x20), // vertical: paragraph, horizontal: column
        s16(0x940E, 0),
        s16(0x940F, 2835),
    ]);
    let frame = cat(&[
        s8(0x261B, 0x10 | 0x80), // vertical: page, horizontal: page
        s16(0x8418, -8),         // right
        s16(0x8419, 5760),
        s16(0x841A, 2880),
        s8(0x2423, 2),
    ]);
    doc.paras = vec![
        body("First paragraph."),
        body("Second paragraph."),
        body("Third paragraph."),
        body("Fourth paragraph."),
        para(0, cell(), vec![run_of("Cell A")], 0x07),
        para(0, cell(), vec![run_of("Cell B")], 0x07),
        para(0, row, vec![], 0x07),
        body(AFTER_TABLE),
        para(0, frame, vec![run_of(FRAMED)], 0x0D),
        body("The end."),
    ];
    doc.sections.truncate(1);
    doc
}

/// Two sections on facing pages. The first has a title page and its own first, even and odd
/// headers on three pages (A, B, C); the second sets only an odd header ("Odd two") on two
/// pages (D, E), so its first page (number 4, even) inherits "Even one".
pub fn headers_doc() -> Doc {
    let mut doc = sample_doc(Pieces::Unicode);
    let body = |t: &str, papx: Vec<u8>, end: u16| para(0, papx, vec![run_of(t)], end);
    let brk = || s8(0x2407, 1);
    doc.paras = vec![
        body("Page A", vec![], 0x0D),
        body("Page B", brk(), 0x0D),
        body("Page C", brk(), 0x0C),
        body("Page D", vec![], 0x0D),
        body("Page E", brk(), 0x0D),
    ];
    let a4 = doc.sections[0].clone();
    doc.sections = vec![cat(&[a4.clone(), s8(0x300A, 1)]), a4];
    let h = |t: &str| vec![body(t, vec![], 0x0D)];
    let mut headers = vec![vec![]; 6];
    // PlcfHdd order per section: even header, odd header, even footer, odd footer, first
    // header, first footer.
    headers.extend([
        h("Even one"),
        h("Odd one"),
        vec![],
        vec![],
        h("First one"),
        vec![],
    ]);
    headers.extend([vec![], h("Odd two"), vec![], vec![], vec![], vec![]]);
    doc.extra.headers = headers;
    doc.extra.facing_pages = true;
    doc
}

/// The sample with its numbered list in Chinese counting ("一、") and its bulleted list as
/// ordinals ("1st").
pub fn numbering_doc() -> Doc {
    let mut doc = sample_doc(Pieces::Unicode);
    let first = &mut doc.lists[0].1[0];
    first.0 = 37;
    first.1 = vec![0, 0x3001];
    let bullet = &mut doc.lists[1].1[0];
    bullet.0 = 5;
    bullet.1 = vec![0];
    bullet.3 = vec![];
    doc
}

/// A Vietnamese legacy encoding: its font and how "Tiếng Việt có dấu" is stored in it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Legacy {
    /// TCVN3 (ABC): one byte per letter, in the `.Vn…` fonts.
    Tcvn3,
    /// VNI: the base letter, then a byte for the tone mark, in the `VNI-…` fonts.
    Vni,
}

impl Legacy {
    pub fn font(self) -> &'static str {
        match self {
            Legacy::Tcvn3 => ".VnTime",
            Legacy::Vni => "VNI-Times",
        }
    }

    /// "Tiếng Việt có dấu" as stored (each byte as its Windows-1252 character).
    pub fn text(self) -> &'static str {
        match self {
            Legacy::Tcvn3 => "Ti\u{D5}ng Vi\u{D6}t c\u{E3} d\u{CA}u",
            Legacy::Vni => "Tie\u{E1}ng Vie\u{E4}t co\u{F9} da\u{E1}u",
        }
    }
}

/// Eight-bit pieces with two paragraphs of Vietnamese stored in `enc`, in its legacy font.
pub fn legacy_doc(enc: Legacy) -> Doc {
    let mut doc = sample_doc(Pieces::EightBit);
    doc.fonts.push(enc.font());
    let ftc = (doc.fonts.len() - 1) as i16;
    let chpx = cat(&[s16(0x4A4F, ftc), s16(0x4A50, ftc), s16(0x4A51, ftc)]);
    let line = |t: &str| para(0, vec![], vec![run(t, chpx.clone())], 0x0D);
    doc.paras = vec![line(enc.text()), line(enc.text())];
    doc.sections.truncate(1);
    doc
}
