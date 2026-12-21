//! Anchor offsets clamped to their cells (`charts::clamp_to_cell`): a `colOff` wider than
//! its column (or a `rowOff` taller than its row) ends at the next column's left edge (the
//! next row's top), so a stacked copy anchored at offset 0 of the next cell gets the same
//! box. Synthetic workbook, shapes only.

use std::collections::BTreeMap;

use rust_xlsxwriter::{Image, Workbook as Writer};

use super::tests_shape_links::package;
use super::{sheet_layout, SheetChart, ViewWorkbook};
use crate::numfmt::Locale;
use crate::text::FontLibrary;

const NS: &str =
    "xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" \
     xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
     xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";

/// `(col, colOff, row, rowOff)` in EMU.
type Mark = (u32, u64, u32, u64);

fn marker(tag: &str, (c, dx, r, dy): Mark) -> String {
    format!("<xdr:{tag}><xdr:col>{c}</xdr:col><xdr:colOff>{dx}</xdr:colOff><xdr:row>{r}</xdr:row><xdr:rowOff>{dy}</xdr:rowOff></xdr:{tag}>")
}

fn shape(id: u32) -> String {
    format!(
        "<xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"{id}\" name=\"Shape {id}\"/><xdr:cNvSpPr/></xdr:nvSpPr>\
         <xdr:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"5000000\" cy=\"5000000\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>\
         <a:solidFill><a:srgbClr val=\"4472C4\"/></a:solidFill></xdr:spPr></xdr:sp><xdr:clientData/>"
    )
}

fn two(id: u32, from: Mark, to: Mark) -> String {
    format!(
        "<xdr:twoCellAnchor>{}{}{}</xdr:twoCellAnchor>",
        marker("from", from),
        marker("to", to),
        shape(id)
    )
}

fn one(id: u32, from: Mark, cx: u64, cy: u64) -> String {
    format!(
        "<xdr:oneCellAnchor>{}<xdr:ext cx=\"{cx}\" cy=\"{cy}\"/>{}</xdr:oneCellAnchor>",
        marker("from", from),
        shape(id)
    )
}

/// Column I (8) is 8.855 characters wide (about 0.64M EMU), column E (4) is hidden and
/// row 12 (11) is hidden.
fn book(anchors: &[String]) -> Vec<u8> {
    let mut wb = Writer::new();
    let ws = wb.add_worksheet();
    ws.set_column_width(8, 8.855).unwrap();
    ws.set_column_hidden(4).unwrap();
    ws.set_row_hidden(11).unwrap();
    let png = {
        let mut img = tiny_skia::Pixmap::new(4, 4).expect("pixmap");
        img.fill(tiny_skia::Color::from_rgba8(0x20, 0x80, 0xE0, 0xFF));
        img.encode_png().expect("png")
    };
    ws.insert_image(30, 0, &Image::new_from_buffer(&png).unwrap())
        .unwrap();
    let bytes = wb.save_to_buffer().unwrap();
    let mut parts: BTreeMap<String, Vec<u8>> = crate::xlsx::test_support::parts(&bytes);
    parts.insert(
        "xl/drawings/drawing1.xml".into(),
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<xdr:wsDr {NS}>{}</xdr:wsDr>",
            anchors.concat()
        )
        .into_bytes(),
    );
    parts.insert(
        "xl/drawings/_rels/drawing1.xml.rels".into(),
        b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"/>".to_vec(),
    );
    package(&parts)
}

/// Each drawn object's box `(x, y, w, h)` in grid pixels.
fn boxes(anchors: &[String]) -> Vec<(f64, f64, f64, f64)> {
    let wb = ViewWorkbook::from_bytes(book(anchors)).unwrap();
    let sheet = wb.sheet_at(0).unwrap();
    let layout = sheet_layout(&sheet);
    let grid = layout.grid();
    let drawn: Vec<SheetChart> = wb
        .sheet_charts(0, &layout, &FontLibrary::bundled(), Locale::EnUs)
        .unwrap();
    assert_eq!(drawn.len(), anchors.len(), "every shape drawn");
    drawn
        .iter()
        .map(|c| {
            for p in std::iter::once(&c.from).chain(c.to.as_ref()) {
                assert!(p.dx <= grid.col_x(p.col + 1) - grid.col_x(p.col));
                assert!(p.dy <= grid.row_y(p.row + 1) - grid.row_y(p.row));
            }
            (
                grid.col_x(c.from.col) + c.from.dx,
                grid.row_y(c.from.row) + c.from.dy,
                c.width,
                c.height,
            )
        })
        .collect()
}

#[test]
fn an_overlong_col_off_ends_where_the_next_column_starts() {
    let got = boxes(&[
        // Column I is ~0.64M EMU wide: 1306286 ends at J's left edge.
        two(2, (7, 0, 1, 0), (8, 1_306_286, 3, 0)),
        two(3, (7, 0, 1, 0), (9, 0, 3, 0)),
        // The same with the overlong offset on the start corner.
        two(4, (8, 2_000_000, 1, 0), (10, 0, 3, 0)),
        two(5, (9, 0, 1, 0), (10, 0, 3, 0)),
    ]);
    assert_eq!(got[0], got[1]);
    assert_eq!(got[2], got[3]);
}

#[test]
fn a_tiny_col_off_in_the_next_column_differs_by_that_offset_only() {
    let got = boxes(&[
        two(2, (7, 0, 1, 0), (8, 1_306_286, 3, 0)),
        two(3, (7, 0, 1, 0), (9, 726, 3, 0)),
    ]);
    assert_eq!(
        (got[0].0, got[0].1, got[0].3),
        (got[1].0, got[1].1, got[1].3)
    );
    assert!((got[1].2 - got[0].2 - 726.0 / 9525.0).abs() < 1e-9);
}

#[test]
fn an_overlong_row_off_ends_where_the_next_row_starts() {
    let got = boxes(&[
        two(2, (1, 0, 2, 0), (3, 0, 3, 9_999_999)),
        two(3, (1, 0, 2, 0), (3, 0, 4, 0)),
        two(4, (1, 0, 3, 9_999_999), (3, 0, 6, 0)),
        two(5, (1, 0, 4, 0), (3, 0, 6, 0)),
    ]);
    assert_eq!(got[0], got[1]);
    assert_eq!(got[2], got[3]);
}

#[test]
fn offsets_into_a_hidden_column_or_row_are_zero() {
    let got = boxes(&[
        two(2, (4, 500_000, 1, 0), (6, 0, 3, 0)),
        two(3, (5, 0, 1, 0), (6, 0, 3, 0)),
        two(4, (1, 0, 11, 300_000), (3, 0, 14, 0)),
        two(5, (1, 0, 12, 0), (3, 0, 14, 0)),
    ]);
    assert_eq!(got[0], got[1]);
    assert_eq!(got[2], got[3]);
}

#[test]
fn a_one_cell_anchor_keeps_its_ext_from_the_clamped_corner() {
    let got = boxes(&[
        one(2, (8, 9_000_000, 1, 0), 952_500, 381_000),
        one(3, (9, 0, 1, 0), 952_500, 381_000),
    ]);
    assert_eq!(got[0], got[1]);
    assert_eq!((got[0].2, got[0].3), (100.0, 40.0));
}
