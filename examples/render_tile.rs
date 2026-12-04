//! Encodes a window of a sheet as a binary tile (format v1, specified in
//! `amba_office::xlsx::tile_codec`) and decodes it again, as a canvas viewer would.
//!
//! ```text
//! cargo run -p amba-office --example render_tile
//! ```
//!
//! The workbook is generated in memory.

use amba_office::numfmt::Locale;
use amba_office::xlsx::tile_codec::{decode_tile, encode_tile, DecodedValue};
use amba_office::xlsx::view::ViewWorkbook;
use rust_xlsxwriter::{Color, Format, Workbook};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let book = ViewWorkbook::from_bytes(sample_workbook()?)?;
    let sheet = book.sheet_at(0)?;
    let styles = book.style_table(Locale::EnUs)?;

    // Sheet 0, rows 0..40 and columns 0..6 (0-based, half-open).
    let bytes = encode_tile(&sheet, &styles, 0, 0..40, 0..6);
    let tile = decode_tile(&bytes)?;
    println!(
        "tile v{}: {} cells, {} styles, {} merges, frozen {}x{}, {} bytes",
        tile.version,
        tile.cells.len(),
        tile.styles.len(),
        tile.merges.len(),
        tile.frozen_rows,
        tile.frozen_cols,
        bytes.len()
    );
    println!("first row heights (pt): {:?}", &tile.row_heights[..4]);
    println!("column widths (chars): {:?}", tile.col_widths);

    for cell in tile.cells.iter().take(8) {
        let shown = cell.text.clone().unwrap_or_else(|| match &cell.value {
            DecodedValue::Text(t) => t.clone(),
            other => format!("{other:?}"),
        });
        println!(
            "({}, {}) {shown:<20} style #{}",
            cell.row, cell.col, cell.style
        );
    }
    Ok(())
}

fn sample_workbook() -> Result<Vec<u8>, rust_xlsxwriter::XlsxError> {
    let mut wb = Workbook::new();
    let header = Format::new()
        .set_bold()
        .set_background_color(Color::RGB(0x1F4E79))
        .set_font_color(Color::White);
    let pct = Format::new().set_num_format("0.0%");
    let ws = wb.add_worksheet().set_name("Sales")?;
    ws.set_freeze_panes(1, 0)?;
    ws.set_column_width(0, 18)?;
    for (c, h) in ["Region", "Q1", "Q2", "Growth"].iter().enumerate() {
        ws.write_string_with_format(0, c as u16, *h, &header)?;
    }
    for (i, region) in ["North", "South", "East", "West"].iter().enumerate() {
        let r = i as u32 + 1;
        let (q1, q2) = (1000.0 + 150.0 * i as f64, 1100.0 + 120.0 * i as f64);
        ws.write_string(r, 0, *region)?;
        ws.write_number(r, 1, q1)?;
        ws.write_number(r, 2, q2)?;
        ws.write_number_with_format(r, 3, q2 / q1 - 1.0, &pct)?;
    }
    ws.merge_range(
        6,
        0,
        6,
        3,
        "Preliminary figures",
        &Format::new().set_italic(),
    )?;
    wb.save_to_buffer()
}
