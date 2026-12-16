//! Tests of the grid's progressive read (`grid_read.rs`): the head first, the whole sheet on
//! `sheet_complete` or a `SheetLoader`, and what a stopped full read leaves.

use super::grid_read::HEAD_ROWS;
use super::synth;
use super::*;
use crate::numfmt::Locale;
use crate::xlsx::tile_codec::{decode_tile, encode_tile};
use crate::xlsx::view::{sheet_layout, ViewWorkbook};
use std::ops::Range;

/// Data rows of the long sheet: far more than a head, little enough for a debug test.
const ROWS: u32 = 30_000;

fn long_book() -> Vec<u8> {
    synth::xlsx_streamed_rows(ROWS)
}

fn open(bytes: &[u8]) -> Document {
    Document::open(bytes, Some("long.xlsx"), &Limits::page()).expect("opens")
}

/// The tile the whole sheet gives for the window (the reference).
fn full_tile(bytes: &[u8], rows: Range<u32>, cols: Range<u32>) -> Vec<u8> {
    let wb = ViewWorkbook::from_shared_with_limits(Arc::from(bytes), &Default::default()).unwrap();
    let table = wb.style_table(Locale::EnUs).unwrap();
    encode_tile(&wb.sheet_at(0).unwrap(), &table, 0, rows, cols)
}

#[test]
fn the_first_tile_and_layout_come_from_the_head() {
    let bytes = long_book();
    let mut doc = open(&bytes);
    let layout = doc.sheet_layout(0).unwrap();
    assert!(!layout.complete);
    let read = layout.rows_read.unwrap();
    assert!((HEAD_ROWS..ROWS / 4).contains(&read), "{read}");
    // The extent is that of the rows read: a lower bound.
    assert_eq!(layout.layout.last_row, Some(read - 1));
    let json: serde_json::Value = serde_json::from_str(&doc.sheet_layout_json(0).unwrap()).unwrap();
    assert_eq!(json["complete"], false);
    assert_eq!(json["rowsRead"], read);

    // Within the head, a tile is the whole sheet's tile, byte for byte.
    let tile = doc.sheet_tile(0, 0..64, 0..8).unwrap();
    assert_eq!(tile, full_tile(&bytes, 0..64, 0..8));
    assert_eq!(doc.sheet_layout(0).unwrap().rows_read, Some(read));
}

#[test]
fn a_tile_past_the_head_grows_it_then_the_whole_sheet_is_read() {
    let bytes = long_book();
    let mut doc = open(&bytes);
    let first = doc.sheet_layout(0).unwrap().rows_read.unwrap();
    // Past the head but under half the sheet: a longer head.
    let rows = 8_000..8_064;
    assert_eq!(
        doc.sheet_tile(0, rows.clone(), 0..8).unwrap(),
        full_tile(&bytes, rows, 0..8)
    );
    let grown = doc.sheet_layout(0).unwrap();
    assert!(!grown.complete);
    assert!(grown.rows_read.unwrap() >= (8_064).max(first * 2));
    // Past half of the declared rows: the whole sheet, kept.
    let rows = 20_000..20_064;
    assert_eq!(
        doc.sheet_tile(0, rows.clone(), 0..8).unwrap(),
        full_tile(&bytes, rows, 0..8)
    );
    let whole = doc.sheet_layout(0).unwrap();
    assert!(whole.complete && whole.rows_read.is_none());
    assert_eq!(whole.layout.last_row, Some(ROWS));
}

#[test]
fn sheet_complete_reads_the_whole_sheet_and_a_stopped_one_keeps_the_head() {
    let bytes = long_book();
    let mut doc = open(&bytes);
    let read = doc.sheet_layout(0).unwrap().rows_read.unwrap();

    let token = Cancel::new();
    token.cancel();
    doc.set_cancel(Some(&token));
    assert_eq!(doc.sheet_complete(0), Err(Error::Cancelled));
    doc.set_cancel(None);
    doc.set_deadline(Some(std::time::Instant::now()));
    assert_eq!(doc.sheet_complete(0), Err(Error::Timeout));
    doc.set_deadline(None);
    // The head is still there: same rows, tiles from it.
    assert_eq!(doc.sheet_layout(0).unwrap().rows_read, Some(read));
    assert!(decode_tile(&doc.sheet_tile(0, 0..64, 0..8).unwrap()).is_ok());

    let wb =
        ViewWorkbook::from_shared_with_limits(Arc::from(bytes.as_slice()), &Default::default())
            .unwrap();
    let exact = sheet_layout(&wb.sheet_at(0).unwrap());
    assert_eq!(doc.sheet_complete(0).unwrap(), exact);
    let after = doc.sheet_layout(0).unwrap();
    assert!(after.complete);
    assert_eq!(after.layout, exact);
    let rows = ROWS - 10..ROWS + 1;
    assert_eq!(
        doc.sheet_tile(0, rows.clone(), 0..8).unwrap(),
        full_tile(&bytes, rows, 0..8)
    );
}

#[test]
fn a_loader_reads_the_sheet_on_another_thread() {
    let bytes = long_book();
    let mut doc = open(&bytes);
    assert!(!doc.sheet_layout(0).unwrap().complete);
    let loader = doc.sheet_loader(0).unwrap();
    assert_eq!(loader.sheet(), 0);
    let loaded = std::thread::spawn(move || loader.load())
        .join()
        .unwrap()
        .unwrap();
    // The document keeps serving the head meanwhile.
    assert!(doc.sheet_tile(0, 0..64, 0..8).is_ok());
    let layout = doc.finish_sheet(loaded).unwrap();
    assert_eq!(layout.last_row, Some(ROWS));
    assert!(doc.sheet_layout(0).unwrap().complete);

    // A load belongs to its document; a stopped load returns the error.
    let mut other = open(&bytes);
    let loaded = doc.sheet_loader(0).unwrap().load().unwrap();
    assert_eq!(other.finish_sheet(loaded).unwrap_err(), Error::OutOfRange);
    assert_eq!(other.sheet_loader(5).unwrap_err(), Error::OutOfRange);
    let token = Cancel::new();
    other.set_cancel(Some(&token));
    let loader = other.sheet_loader(0).unwrap();
    token.cancel();
    assert_eq!(loader.load().unwrap_err(), Error::Cancelled);
    assert_eq!(other.sheet_loader(0).unwrap_err(), Error::Cancelled);
}

#[test]
fn merges_after_the_cells_arrive_with_the_whole_sheet() {
    use rust_xlsxwriter::{Format, Workbook};
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.merge_range(0, 0, 0, 3, "Title", &Format::new()).unwrap();
    for r in 1..12_000u32 {
        ws.write_number(r, 0, f64::from(r)).unwrap();
    }
    let bytes = wb.save_to_buffer().unwrap();
    let mut doc = open(&bytes);
    let head = doc.sheet_layout(0).unwrap();
    assert!(!head.complete);
    // `mergeCells` follows `sheetData`: the head has not read it.
    assert!(head.layout.merges.is_empty());
    let whole = doc.sheet_complete(0).unwrap();
    assert_eq!(whole.merges.len(), 1);
    let t = decode_tile(&doc.sheet_tile(0, 0..4, 0..4).unwrap()).unwrap();
    assert_eq!(t.merges.len(), 1);
}

#[cfg(feature = "fallback-fonts")]
#[test]
fn fonts_of_a_head_cover_every_cell_style() {
    let bytes = long_book();
    let mut doc = open(&bytes);
    let head = doc.sheet_fonts(0).unwrap();
    assert!(!doc.sheet_layout(0).unwrap().complete);
    let whole = {
        doc.sheet_complete(0).unwrap();
        doc.sheet_fonts(0).unwrap()
    };
    for f in &whole {
        assert!(
            head.iter().any(|h| (h.family.as_str(), h.weight, h.italic)
                == (f.family.as_str(), f.weight, f.italic)),
            "{f:?} missing from {head:?}"
        );
    }
}
