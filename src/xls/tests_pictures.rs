//! Pictures on worksheets (BIN8): `MSODRAWING` shapes with their BLIP store become xlsx
//! drawing parts and show on the grid.

use super::test_writer::*;
use super::*;
use crate::display::Item;
use crate::numfmt::Locale;
use crate::text::FontLibrary;
use crate::xlsx::view::{sheet_layout, ViewWorkbook};

fn png() -> Vec<u8> {
    crate::ppt::test_writer::png()
}

fn part(xlsx: &[u8], name: &str) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(xlsx)).unwrap();
    let mut v = Vec::new();
    std::io::Read::read_to_end(&mut z.by_name(name).unwrap(), &mut v).unwrap();
    v
}

#[test]
fn pictures_become_drawing_parts_with_their_anchors_and_media() {
    let c = convert(&picture_book(&png())).unwrap();
    // The third shape, a text box without text, is kept as a shape (X2P-F4).
    assert_eq!((c.report.pictures, c.report.shapes_left), (3, 0));
    let drawing = String::from_utf8(part(&c.xlsx, "xl/drawings/drawing1.xml")).unwrap();
    assert_eq!(drawing.matches("<xdr:twoCellAnchor").count(), 3);
    // B2 to D5, with the end half a column in.
    assert!(drawing
        .contains("<xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>1</xdr:row>"));
    assert!(drawing.contains(
        "<xdr:to><xdr:col>3</xdr:col><xdr:colOff>304800</xdr:colOff><xdr:row>4</xdr:row>"
    ));
    assert!(drawing.contains("descr=\"Logo công ty\""));
    // The metafile is a labelled shape, not an image.
    assert!(drawing.contains("WMF picture") && drawing.matches("<xdr:pic>").count() == 1);
    assert_eq!(part(&c.xlsx, "xl/media/image1.png"), png());
    let sheet = String::from_utf8(part(&c.xlsx, "xl/worksheets/sheet1.xml")).unwrap();
    assert!(sheet.contains("<drawing r:id=\"rId1\"/>"));
    let types = String::from_utf8(part(&c.xlsx, "[Content_Types].xml")).unwrap();
    assert!(types.contains("Extension=\"png\"") && types.contains("drawing+xml"));
}

#[test]
fn the_grid_draws_the_picture_and_a_box_for_the_metafile() {
    let c = convert(&picture_book(&png())).unwrap();
    let wb = ViewWorkbook::from_bytes(c.xlsx).unwrap();
    let sheet = wb.sheet_at(0).unwrap();
    let fonts = FontLibrary::bundled();
    let drawn = wb
        .sheet_charts(0, &sheet_layout(&sheet), &fonts, Locale::EnUs)
        .unwrap();
    assert_eq!(drawn.len(), 3);
    let pic = &drawn[0];
    assert!(pic.native);
    assert_eq!((pic.from.col, pic.from.row), (1, 1));
    // B to D plus half a default column (64 px): 128 + 32.
    assert_eq!(pic.width, 160.0);
    assert!(pic
        .list
        .items
        .iter()
        .any(|i| matches!(i, Item::Image { .. })));
    assert!(!drawn[1].native, "the metafile stays a labelled stand-in");
}

#[test]
fn hostile_drawings_never_panic() {
    let book = picture_book(&png());
    let file = crate::cfb::Compound::open(&book, &crate::cfb::Limits::default()).unwrap();
    let stream = file.stream("Workbook").unwrap();
    let mut seed = 0x1234_5678u32;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    for _ in 0..2000 {
        let mut s = stream.clone();
        for _ in 0..6 {
            let r = next() as usize;
            let i = r % s.len();
            s[i] = (r >> 8) as u8;
        }
        let _ = convert(&ole(&s, "Workbook", &[]));
    }
}

#[test]
fn a_wmf_on_a_sheet_is_kept_and_drawn_on_the_grid() {
    let wmf = crate::metafile::writer::logo_wmf();
    let c = convert(&picture_book_with(&png(), &wmf)).unwrap();
    let drawing = String::from_utf8(part(&c.xlsx, "xl/drawings/drawing1.xml")).unwrap();
    assert_eq!(drawing.matches("<xdr:pic>").count(), 2, "{drawing}");
    assert_eq!(part(&c.xlsx, "xl/media/image2.wmf"), wmf);
    let wb = ViewWorkbook::from_bytes(c.xlsx).unwrap();
    let sheet = wb.sheet_at(0).unwrap();
    let drawn = wb
        .sheet_charts(
            0,
            &sheet_layout(&sheet),
            &FontLibrary::bundled(),
            Locale::EnUs,
        )
        .unwrap();
    assert_eq!(drawn.len(), 3);
    let logo = &drawn[1];
    assert!(logo.native, "the logo is drawn, not a stand-in");
    let orange = crate::color::Rgba::rgb(0xFF, 0x80, 0);
    assert!(logo
        .list
        .items
        .iter()
        .any(|i| matches!(i, Item::FillPath { color, .. } if *color == orange)));
}

#[test]
fn a_wmf_that_cannot_be_drawn_says_why_in_its_label() {
    let c = convert(&picture_book(&png())).unwrap();
    let drawing = String::from_utf8(part(&c.xlsx, "xl/drawings/drawing1.xml")).unwrap();
    assert!(
        drawing.contains("WMF picture (not a metafile)"),
        "{drawing}"
    );
}

/// A picture over the bound is a box that says so, never left out without a word.
#[test]
fn a_picture_over_the_bound_is_a_labelled_box() {
    let mut emf = crate::metafile::writer::chart_emf();
    emf.resize(5_000_000, 0);
    let package = convert(&picture_book_with(&png(), &emf)).unwrap().xlsx;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    let mut boxes = 0;
    for i in 0..zip.len() {
        let mut part = zip.by_index(i).unwrap();
        let name = part.name().unwrap().to_string();
        assert!(!name.ends_with(".wmf"), "{name}");
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut part, &mut bytes).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        boxes += text
            .matches("the pictures of this file are too large")
            .count();
    }
    assert!(boxes >= 1);
}
