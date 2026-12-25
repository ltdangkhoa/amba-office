//! Moving, resizing and deleting drawings in a `.xls` (X2P-F4d): only the shape's own records
//! change, the result reads back, and a tampered save is refused.

use super::drawing_edit::{edit_drawing, edit_drawing_with, DrawingEdit, REFUSED};
use super::test_writer::*;
use super::test_writer_art::*;
use super::*;
use crate::xlsx::drawing_edit::{anchors_of, Corner, Placement};

fn png() -> Vec<u8> {
    crate::ppt::test_writer::png()
}

fn place(col: u32, row: u32) -> Placement {
    Placement {
        from: Corner {
            row,
            col,
            dx: 0.0,
            dy: 0.0,
        },
        to: Corner {
            row: row + 3,
            col: col + 2,
            dx: 0.0,
            dy: 0.0,
        },
        x: 0.0,
        y: 0.0,
        width: 128.0,
        height: 60.0,
    }
}

fn twin_anchors(xls: &[u8], sheet: &str) -> Vec<String> {
    anchors_of(&convert(xls).unwrap().xlsx, sheet).unwrap()
}

/// Ids of the records of the substream at `at` (the first sheet after the globals).
fn sheet_ids(xls: &[u8]) -> Vec<u16> {
    let s = workbook(xls).unwrap();
    let book = globals::read(&s).unwrap();
    substream(&s, book.sheets[0].offset)
        .unwrap()
        .iter()
        .map(|r| r.id)
        .collect()
}

/// `xls` with its Workbook stream changed by `f`.
fn restream(xls: &[u8], f: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut s = workbook(xls).unwrap();
    f(&mut s);
    ole(&s, "Workbook", &[])
}

#[test]
fn a_move_rewrites_only_the_client_anchor() {
    let book = picture_book(&png());
    let before = twin_anchors(&book, "Hình");
    let out = edit_drawing(&book, "Hình", 0, DrawingEdit::Move(&place(4, 9))).unwrap();
    let after = twin_anchors(&out.bytes, "Hình");
    assert!(
        after[0].contains("<xdr:col>4</xdr:col>") && after[0].contains("<xdr:row>9</xdr:row>"),
        "{}",
        after[0]
    );
    assert!(
        after[0].contains("<xdr:to><xdr:col>6</xdr:col>"),
        "{}",
        after[0]
    );
    assert_eq!(after[1..], before[1..]);
    // Same stream length; at most the 16 anchor bytes differ.
    let (a, b) = (workbook(&book).unwrap(), workbook(&out.bytes).unwrap());
    assert_eq!(a.len(), b.len());
    let diff = a.iter().zip(&b).filter(|(x, y)| x != y).count();
    assert!((1..=16).contains(&diff), "{diff} bytes changed");
    assert!(out.gate.ok);
}

#[test]
fn deleting_a_picture_drops_its_shape_and_obj_and_frees_its_bse() {
    let book = picture_book(&png());
    let before = twin_anchors(&book, "Hình");
    let out = edit_drawing(&book, "Hình", 0, DrawingEdit::Delete).unwrap();
    let after = twin_anchors(&out.bytes, "Hình");
    assert_eq!(after, before[1..]);
    let count = |ids: &[u16], id: u16| ids.iter().filter(|&&i| i == id).count();
    let (was, now) = (sheet_ids(&book), sheet_ids(&out.bytes));
    assert_eq!(count(&now, 0x005D), count(&was, 0x005D) - 1);
    // The BSE of picture 1 is no longer referenced; cells stay.
    let book_after = globals::read(&workbook(&out.bytes).unwrap()).unwrap();
    let group = &book_after.drawing_group;
    let first_bse = group.windows(2).position(|w| w == [0x07, 0xF0]).unwrap() - 2;
    assert_eq!(
        &group[first_bse + 8 + 24..first_bse + 8 + 28],
        &[0, 0, 0, 0]
    );
    let wb = crate::xlsx::read::Workbook::from_bytes(convert(&out.bytes).unwrap().xlsx).unwrap();
    let s = wb
        .sheet("Hình", crate::xlsx::read::Formulas::Cached)
        .unwrap();
    assert_eq!(s.cells().count(), 1);
}

#[test]
fn deleting_a_text_box_drops_its_txo_and_continue_records() {
    let book = text_box_book();
    let before = twin_anchors(&book, "Ghi chú");
    assert_eq!(before.len(), 2);
    let out = edit_drawing(&book, "Ghi chú", 0, DrawingEdit::Delete).unwrap();
    assert_eq!(twin_anchors(&out.bytes, "Ghi chú"), before[1..]);
    let ids = sheet_ids(&out.bytes);
    assert!(!ids.contains(&0x01B6) && !ids.contains(&0x003C), "{ids:x?}");
}

#[test]
fn deleting_a_chart_drops_its_substream() {
    let book = column_chart_book();
    let out = edit_drawing(&book, "Biểu đồ", 0, DrawingEdit::Delete).unwrap();
    assert!(twin_anchors(&out.bytes, "Biểu đồ").is_empty());
    let ids = sheet_ids(&out.bytes);
    assert_eq!(ids.iter().filter(|&&i| i == 0x0809).count(), 1, "{ids:x?}");
}

#[test]
fn a_shared_picture_is_refused_and_the_file_is_untouched() {
    let book = restream(&picture_book(&png()), |s| {
        let at = s.windows(2).position(|w| w == [0x07, 0xF0]).unwrap() - 2;
        s[at + 8 + 24] = 2;
    });
    let e = edit_drawing(&book, "Hình", 0, DrawingEdit::Delete)
        .err()
        .expect("refused");
    assert_eq!(e.code, REFUSED);
    assert!(e.reason.contains("dùng chung"), "{}", e.reason);
}

#[test]
fn a_drawing_continued_in_other_records_is_refused() {
    let book = continued_drawing_book();
    let name = globals::read(&workbook(&book).unwrap()).unwrap().sheets[0]
        .name
        .clone();
    let e = edit_drawing(&book, &name, 0, DrawingEdit::Delete)
        .err()
        .expect("refused");
    assert_eq!(e.code, REFUSED, "{}", e.reason);
}

#[test]
fn a_tampered_save_is_refused() {
    let book = picture_book(&png());
    // A cell changed behind the edit: the OOXML gate on the twin refuses it.
    let e = edit_drawing_with(&book, "Hình", 0, DrawingEdit::Delete, |out| {
        *out = restream(out, |s| {
            let at = s
                .windows(4)
                .position(|w| w == [0x03, 0x02, 0x0E, 0x00])
                .unwrap();
            s[at + 4 + 6..at + 4 + 14].copy_from_slice(&9.0f64.to_le_bytes());
        });
    })
    .err()
    .expect("refused");
    assert_eq!(e.code, "gate_bin_rejected", "{}", e.reason);
    // Another shape moved too: the anchors check refuses it.
    let e = edit_drawing_with(&book, "Hình", 0, DrawingEdit::Move(&place(4, 9)), |out| {
        *out = edit_drawing(out, "Hình", 1, DrawingEdit::Move(&place(8, 20)))
            .unwrap()
            .bytes;
    })
    .err()
    .expect("refused");
    assert_eq!(e.code, "gate_bin_rejected", "{}", e.reason);
    // A file that no longer reads back.
    let e = edit_drawing_with(&book, "Hình", 0, DrawingEdit::Delete, |out| {
        out.truncate(600)
    })
    .err()
    .expect("refused");
    assert_eq!(e.code, "gate_bin_rejected", "{}", e.reason);
}

#[test]
fn chart_edit_ops_on_a_biff_chart_are_refused_not_dropped() {
    let book = column_chart_book();
    for op in [
        r#"{"op":"set_chart_title","sheet":"Biểu đồ","anchor":0,"text":"Doanh thu"}"#,
        r#"{"op":"set_chart_type","sheet":"Biểu đồ","anchor":0,"type":"line"}"#,
        r#"{"op":"set_chart_legend","sheet":"Biểu đồ","anchor":0,"position":"top"}"#,
        r#"{"op":"set_axis_title","sheet":"Biểu đồ","anchor":0,"axis":"value","text":"Số"}"#,
    ] {
        let ops = crate::xlsx::ops::parse_ops(&serde_json::from_str(&format!("[{op}]")).unwrap())
            .unwrap();
        let e = crate::edit::edit_xls_bytes(&book, &ops)
            .err()
            .unwrap_or_else(|| panic!("{op} was saved"));
        assert!(e.code.starts_with("xls_"), "{op}: {} {}", e.code, e.reason);
    }
}

/// A picture over the bound of what is decoded is a box in the view. Its bytes stay in the file.
#[test]
fn a_picture_that_is_only_a_box_keeps_its_bytes() {
    let mut emf = crate::metafile::writer::chart_emf();
    emf.resize(5_000_000, 0);
    let book = crate::xls::test_writer::picture_book_with(&png(), &emf);
    let out = edit_drawing(&book, "Hình", 1, DrawingEdit::Move(&place(4, 9))).unwrap();
    let group = |b: &[u8]| globals::read(&workbook(b).unwrap()).unwrap().drawing_group;
    assert!(twin_anchors(&out.bytes, "Hình")[1].ends_with("sp"));
    assert_eq!(group(&out.bytes), group(&book));
}
