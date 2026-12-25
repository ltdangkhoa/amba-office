use std::time::Instant;

use rust_xlsxwriter::{
    Color, ConditionalFormatCell, ConditionalFormatCellRule, Format, FormatAlign, FormatBorder,
    Formula, Workbook as Writer,
};

use super::*;
use crate::numfmt::Locale;
use crate::xlsx::view::ViewWorkbook;

/// The workbook behind the golden tile (also decoded by the viewer's TypeScript test,
/// `render-ts/src/grid/tileCodec.spec.ts`).
pub(crate) fn golden_book() -> Vec<u8> {
    let mut wb = Writer::new();
    let head = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0xFFFF00))
        .set_border_bottom(FormatBorder::Thin)
        .set_border_bottom_color(Color::RGB(0x1F4E79));
    let centered = Format::new().set_bold().set_align(FormatAlign::Center);
    let money = Format::new().set_num_format("#,##0.00");
    let signed = Format::new().set_num_format("#,##0;[Red]-#,##0");
    let date = Format::new().set_num_format("dd/mm/yyyy");
    let wrap = Format::new()
        .set_text_wrap()
        .set_italic()
        .set_font_name("Arial")
        .set_font_size(9);
    let ws = wb.add_worksheet().set_name("Bảng").unwrap();
    ws.write_string_with_format(0, 0, "Tên", &head).unwrap();
    ws.write_string_with_format(0, 1, "Số tiền", &centered)
        .unwrap();
    ws.write_string(1, 0, "Ánh").unwrap();
    ws.write_number_with_format(1, 1, 1234.5, &money).unwrap();
    ws.write_number_with_format(1, 2, 45000.0, &date).unwrap();
    ws.write_boolean(1, 3, true).unwrap();
    ws.write_string(2, 0, "Bình").unwrap();
    ws.write_number_with_format(2, 1, -42.0, &signed).unwrap();
    ws.write_formula(2, 2, Formula::new("=B2*2").set_result("2469"))
        .unwrap();
    ws.write_string_with_format(2, 3, "dòng dài xuống hàng", &wrap)
        .unwrap();
    ws.merge_range(
        4,
        0,
        4,
        2,
        "Ghi chú",
        &Format::new().set_align(FormatAlign::Center),
    )
    .unwrap();
    ws.set_column_width(1, 20).unwrap();
    ws.set_row_height(1, 30).unwrap();
    ws.set_row_hidden(3).unwrap();
    ws.set_column_hidden(4).unwrap();
    ws.set_freeze_panes(1, 0).unwrap();
    ws.add_conditional_format(
        1,
        1,
        2,
        1,
        &ConditionalFormatCell::new()
            .set_rule(ConditionalFormatCellRule::GreaterThan(1000))
            .set_format(
                Format::new()
                    .set_font_color(Color::RGB(0xC00000))
                    .set_background_color(Color::RGB(0xFFC7CE)),
            ),
    )
    .unwrap();
    wb.save_to_buffer().unwrap()
}

fn golden_tile() -> Vec<u8> {
    let wb = ViewWorkbook::from_bytes(golden_book()).unwrap();
    let table = wb.style_table(Locale::ViVn).unwrap();
    let sheet = wb.sheet_at(0).unwrap();
    encode_tile(&sheet, &table, 0, 0..6, 0..5)
}

#[cfg(feature = "bundled-fonts")]
const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tile_v1.bin");

/// The encoder's output is pinned: a change to the format must bump [`VERSION`] (and the
/// TypeScript decoder). `AMBA_UPDATE_TILE_GOLDEN=1` rewrites the file after a deliberate change.
/// The fixture is written with the default features: the wrapped Arial cell's row height
/// comes from the bundled Liberation Sans (three lines; the estimate without it says two).
#[cfg(feature = "bundled-fonts")]
#[test]
fn golden_tile_matches_the_fixture() {
    let bytes = golden_tile();
    let path = std::path::Path::new(GOLDEN);
    if std::env::var_os("AMBA_UPDATE_TILE_GOLDEN").is_some() || !path.exists() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, &bytes).unwrap();
    }
    assert!(bytes.len() < 100 * 1024);
    assert_eq!(
        std::fs::read(path).unwrap(),
        bytes,
        "tile bytes changed; see the test docs"
    );
}

#[test]
fn a_marked_tile_differs_in_its_flag_only() {
    let plain = decode_tile(&golden_tile()).unwrap();
    let mut bytes = golden_tile();
    mark_other_version(&mut bytes);
    let mut marked = decode_tile(&bytes).unwrap();
    assert_eq!(marked.flags, plain.flags | FLAG_OTHER_VERSION);
    marked.flags = plain.flags;
    assert_eq!(marked, plain);
}

#[test]
fn golden_tile_round_trips() {
    let t = decode_tile(&golden_tile()).unwrap();
    assert_eq!(
        (t.version, t.sheet, t.row0, t.col0, t.row_count, t.col_count),
        (1, 0, 0, 0, 6, 5)
    );
    assert_eq!(t.flags, FLAG_GRIDLINES | FLAG_FROZEN);
    assert_eq!((t.frozen_rows, t.frozen_cols), (1, 0));
    let cell = |r: u32, c: u32| t.cells.iter().find(|x| x.row == r && x.col == c).unwrap();
    let style = |r: u32, c: u32| &t.styles[cell(r, c).style as usize];

    let a1 = cell(0, 0);
    assert_eq!(a1.value, DecodedValue::Text("Tên".into()));
    assert_eq!(a1.text.as_deref(), Some("Tên"));
    assert_eq!(a1.flags & CELL_ALIGN_MASK, 0);
    let s = style(0, 0);
    assert_eq!(s.font_flags & 1, 1, "bold");
    assert_eq!(s.fill, Some(Rgba(0xFFFF00FF)));
    assert_eq!(s.borders[2].style, BorderStyle::Thin);
    assert_eq!(s.borders[2].color, Some(Rgba(0x1F4E79FF)));
    assert_eq!(style(0, 1).h_align, 2);

    // vi-VN separators; numbers right-aligned under `general`.
    let b2 = cell(1, 1);
    assert_eq!(b2.value, DecodedValue::Number(1234.5));
    assert_eq!(b2.text.as_deref(), Some("1.234,50"));
    assert_eq!(b2.flags & CELL_ALIGN_MASK, 1);
    assert_eq!(b2.edit.as_deref(), Some("1234,5"));
    // The date's editor text is the vi-VN short date, not the serial.
    let c2 = cell(1, 2);
    assert_eq!(c2.value, DecodedValue::Number(45000.0));
    assert!(c2.flags & CELL_EDIT != 0);
    assert_eq!(c2.edit.as_deref(), Some("15/03/2023"));
    // > 1000: the conditional format resolves into its own style.
    assert!(b2.flags & CELL_CF != 0);
    assert_eq!(style(1, 1).font_color, Some(Rgba(0xC00000FF)));
    assert_eq!(style(1, 1).fill, Some(Rgba(0xFFC7CEFF)));
    let b3 = cell(2, 1);
    assert_eq!(b3.text.as_deref(), Some("-42"));
    assert_eq!(b3.color, Some(Rgba(0xFF0000FF)), "[Red]");
    assert_eq!(b3.flags & CELL_CF, 0);
    assert_eq!(cell(1, 2).text.as_deref(), Some("15/03/2023"));
    assert_eq!(cell(1, 3).value, DecodedValue::Bool(true));
    assert_eq!(cell(1, 3).text.as_deref(), Some("TRUE"));
    assert_eq!(cell(1, 3).flags & CELL_ALIGN_MASK, 2);
    let c3 = cell(2, 2);
    assert_eq!(c3.formula.as_deref(), Some("B2*2"));
    assert_eq!(c3.value, DecodedValue::Number(2469.0));
    let d3 = style(2, 3);
    assert_eq!(
        (
            d3.font_name.as_str(),
            d3.font_size,
            d3.align_flags & 1,
            d3.font_flags & 2
        ),
        ("Arial", 9.0, 1, 2)
    );

    assert_eq!(
        t.merges,
        [CellRange {
            first_row: 4,
            first_col: 0,
            last_row: 4,
            last_col: 2
        }]
    );
    assert_eq!(t.row_heights[1], 30.0);
    assert_eq!(t.hidden_rows, [false, false, false, true, false, false]);
    assert_eq!(t.hidden_cols, [false, false, false, false, true]);
    assert!(
        (t.col_widths[1] - 20.71).abs() < 0.01,
        "{}",
        t.col_widths[1]
    );
}

#[test]
fn rejects_foreign_or_newer_bytes_and_truncation() {
    let mut bytes = golden_tile();
    assert!(decode_tile(b"nope").is_err());
    bytes[4] = 2;
    assert!(decode_tile(&bytes).unwrap_err().contains("version"));
    bytes[4] = 1;
    bytes.pop();
    assert!(decode_tile(&bytes).is_err());
}

#[test]
fn empty_window_and_window_past_the_data() {
    let wb = ViewWorkbook::from_bytes(golden_book()).unwrap();
    let table = wb.style_table(Locale::EnUs).unwrap();
    let sheet = wb.sheet_at(0).unwrap();
    let t = decode_tile(&encode_tile(&sheet, &table, 0, 500..510, 40..43)).unwrap();
    assert!(t.cells.is_empty() && t.styles.is_empty());
    assert_eq!((t.row_heights.len(), t.col_widths.len()), (10, 3));
    let t = decode_tile(&encode_tile(&sheet, &table, 0, 1..2, 1..2)).unwrap();
    assert_eq!(t.cells[0].text.as_deref(), Some("1,234.50"));
    assert!(t.cells.iter().all(|c| c.fill.is_none()));
}

/// A `*x` fill travels as a UTF-16 position plus the character.
#[test]
fn star_fill_carries_position_and_character() {
    let mut wb = Writer::new();
    let ws = wb.add_worksheet();
    ws.write_number_with_format(0, 0, 1234.0, &Format::new().set_num_format("\"₫\"* #,##0"))
        .unwrap();
    ws.write_number_with_format(1, 0, 7.0, &Format::new().set_num_format("0*-"))
        .unwrap();
    let wb = ViewWorkbook::from_bytes(wb.save_to_buffer().unwrap()).unwrap();
    let table = wb.style_table(Locale::EnUs).unwrap();
    let t = decode_tile(&encode_tile(
        &wb.sheet_at(0).unwrap(),
        &table,
        0,
        0..2,
        0..1,
    ))
    .unwrap();
    assert_eq!(t.cells[0].text.as_deref(), Some("₫1,234"));
    assert_eq!(t.cells[0].fill, Some((1, ' ')));
    assert!(t.cells[0].flags & CELL_FILL != 0);
    assert_eq!(t.cells[1].text.as_deref(), Some("7"));
    assert_eq!(t.cells[1].fill, Some((1, '-')));
}

/// Bench: encode a 200 × 30 tile of the view reader's bench workbook.
///
/// `cargo test --release -p amba-office tile_bench -- --ignored --nocapture`
/// Writes the tile to `$TMPDIR/amba-tile-bench.bin` for the TypeScript decode bench.
#[test]
#[ignore]
fn tile_bench() {
    let wb = ViewWorkbook::from_bytes(crate::xlsx::view::corpus::big_book(100_000)).unwrap();
    let sheet = wb.sheet_at(0).unwrap();
    let t = Instant::now();
    let table = wb.style_table(Locale::ViVn).unwrap();
    let styles = t.elapsed();
    let t = Instant::now();
    let first = encode_tile(&sheet, &table, 0, 0..200, 0..30);
    let first_t = t.elapsed();
    let t = Instant::now();
    let n = 50;
    let mut size = 0;
    for i in 0..n {
        size = encode_tile(&sheet, &table, 0, 1000 + i * 200..1200 + i * 200, 0..30).len();
    }
    let each = t.elapsed() / n;
    let cells = decode_tile(&first).unwrap().cells.len();
    std::fs::write(std::env::temp_dir().join("amba-tile-bench.bin"), &first).unwrap();
    eprintln!(
        "tile bench: style table {styles:.2?}; first 200x30 tile {first_t:.2?}, {} bytes, {cells} cells; later tiles {each:.2?} each, {size} bytes",
        first.len()
    );
}

/// The editor text of a decimal number, by the format of its cell.
#[test]
fn a_decimal_number_has_an_editor_text_that_reads_as_itself() {
    let mut wb = Writer::new();
    let s = wb.add_worksheet();
    s.write_number(0, 0, 12.345).unwrap();
    s.write_number(1, 0, 12.34).unwrap();
    let text = Format::new().set_num_format("@");
    s.write_number_with_format(2, 0, 12.345, &text).unwrap();
    let wb = ViewWorkbook::from_bytes(wb.save_to_buffer().unwrap()).unwrap();
    let edits = |locale| {
        let table = wb.style_table(locale).unwrap();
        let sheet = wb.sheet("Sheet1").unwrap();
        let tile = decode_tile(&encode_tile(&sheet, &table, 0, 0..3, 0..1)).unwrap();
        tile.cells
            .iter()
            .map(|c| c.edit.clone())
            .collect::<Vec<_>>()
    };
    let some = |t: &str| Some(t.to_string());
    // In a text cell the plain digits: what is typed there stays text.
    assert_eq!(
        edits(Locale::ViVn),
        [some("12,345"), some("12,34"), some("12.345")]
    );
    assert_eq!(edits(Locale::EnUs), [None, None, some("12.345")]);
}
