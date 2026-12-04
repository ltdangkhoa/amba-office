//! Synthetic `.doc` files for BIN41: table cell padding and a footer story that ends, as Word
//! writes it, with the extra paragraph mark Word never shows.

use super::test_writer::{cat, def_table, para, run, run_of, sample_doc, sprm, table_borders, var};
use super::test_writer::{Doc, Pieces};

/// Text of the footer line.
pub const FOOTER: &str = "Footer at the bottom.";
/// Default top and bottom cell padding of the table, in twips (10 pt).
pub const PADDING: u16 = 200;
/// Left padding of the first cell of each row, in twips (15 pt).
pub const FIRST_LEFT: u16 = 300;

/// A `CSSA` operand: cells `first..lim`, the sides (bits: top, left, bottom, right) and a
/// width in twips.
fn cssa(op: u16, first: u8, lim: u8, sides: u8, w: u16) -> Vec<u8> {
    let w = w.to_le_bytes();
    var(op, &[first, lim, sides, 3, w[0], w[1]])
}

/// A paragraph, a two-row table whose cells have 10 pt top and bottom padding (the table
/// default, `sprmTCellPaddingDefault`) and a 15 pt left padding on the first cell
/// (`sprmTCellPadding`), a closing paragraph, and an odd-page footer of one line followed by
/// Word's hidden closing paragraph.
pub fn padded_doc() -> Doc {
    let mut doc = sample_doc(Pieces::Unicode);
    let body = |t: &str| para(0, vec![], vec![run_of(t)], 0x0D);
    let cell = || cat(&[sprm(0x2416, &[1]), sprm(0x6649, &1i32.to_le_bytes())]);
    let row = || {
        cat(&[
            sprm(0x2416, &[1]),
            sprm(0x2417, &[1]),
            sprm(0x6649, &1i32.to_le_bytes()),
            def_table(&[0, 3000, 6000], &[0, 0]),
            table_borders(),
            cssa(0xD634, 0, 2, 0b0101, PADDING),
            cssa(0xD632, 0, 1, 0b0010, FIRST_LEFT),
        ])
    };
    doc.paras = vec![
        body("Before the table."),
        para(0, cell(), vec![run_of("Row one")], 0x07),
        para(0, cell(), vec![run_of("B1")], 0x07),
        para(0, row(), vec![], 0x07),
        para(0, cell(), vec![run_of("Row two")], 0x07),
        para(0, cell(), vec![run_of("B2")], 0x07),
        para(0, row(), vec![], 0x07),
        body("After the table."),
    ];
    doc.sections.truncate(1);
    let mut headers = vec![vec![]; 6];
    // Even header, odd header, even footer, odd footer, first header, first footer.
    headers.extend([vec![], vec![], vec![], footer_story(), vec![], vec![]]);
    doc.extra.headers = headers;
    doc
}

/// The footer line, then the empty paragraph mark that closes every Word header story (with
/// a character format of its own, as Word often writes it).
pub fn footer_story() -> Vec<super::test_writer::Para> {
    vec![
        para(0, vec![], vec![run_of(FOOTER)], 0x0D),
        para(0, vec![], vec![run("", sprm(0x4A43, &[20, 0]))], 0x0D),
    ]
}

/// The sample whose numbered list's override (`ilfo` 1) redefines level 0 as a Symbol bullet
/// indented 0.5 inch with a 0.25 inch hang, as Word 6 documents saved by Word 97 carry their
/// bullets.
pub fn legacy_bullet_doc() -> Doc {
    let mut doc = sample_doc(Pieces::Unicode);
    let papx = cat(&[
        sprm(0x840F, &720i16.to_le_bytes()),
        sprm(0x8411, &(-360i16).to_le_bytes()),
    ]);
    let chpx = sprm(0x4A4F, &2u16.to_le_bytes());
    doc.lfo_levels = vec![(0, 0, (23, vec![0xF0B7], papx, chpx))];
    doc
}
