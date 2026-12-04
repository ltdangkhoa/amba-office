//! Reads a workbook with the streaming view reader: sheet list, a window of cells, and the
//! text Excel shows for each cell (number format and locale applied).
//!
//! ```text
//! cargo run -p amba-office --example read_workbook
//! ```
//!
//! The workbook is generated in memory, so the example needs no input file. To read a file
//! of your own, use `ViewWorkbook::open(path)` instead of `ViewWorkbook::from_bytes`.

use amba_office::numfmt::Locale;
use amba_office::xlsx::paint::paint_cell;
use amba_office::xlsx::view::ViewWorkbook;
use rust_xlsxwriter::{Format, Formula, Workbook};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let book = ViewWorkbook::from_bytes(sample_workbook()?)?;

    for entry in book.sheets() {
        println!("sheet {:?} ({:?})", entry.name, entry.state);
    }

    let sheet = book.sheet_at(0)?; // parsed on first use, then cached
    let styles = book.style_table(Locale::ViVn)?;
    if let Some(used) = sheet.used_range() {
        println!("used range: {used:?}");
    }

    // Rows and columns of a tile are 0-based and half-open.
    let tile = sheet.tile(0..10, 0..4);
    for cell in &tile.cells {
        let painted = paint_cell(&styles, &sheet, cell);
        let text = painted.formatted.as_ref().map_or("", |f| f.text.as_str());
        let formula = cell
            .formula
            .as_deref()
            .map(|f| format!("  (={f})"))
            .unwrap_or_default();
        println!(
            "({}, {}) {text:>14}  bold={}{formula}",
            cell.row, cell.col, painted.style.font.bold
        );
    }
    Ok(())
}

/// A small invoice sheet: a bold header, text, numbers with a thousands format, a date and
/// formulas with cached results (as Excel would have saved them).
fn sample_workbook() -> Result<Vec<u8>, rust_xlsxwriter::XlsxError> {
    let mut wb = Workbook::new();
    let bold = Format::new().set_bold();
    let money = Format::new().set_num_format("#,##0");
    let date = Format::new().set_num_format("dd/mm/yyyy");

    let ws = wb.add_worksheet().set_name("Hóa đơn")?;
    for (c, h) in ["Mặt hàng", "Số lượng", "Đơn giá", "Thành tiền"]
        .iter()
        .enumerate()
    {
        ws.write_string_with_format(0, c as u16, *h, &bold)?;
    }
    let lines = [
        ("Bút bi", 12.0, 4_500.0),
        ("Giấy A4", 5.0, 72_000.0),
        ("Kẹp giấy", 30.0, 1_200.0),
    ];
    for (i, (item, qty, price)) in lines.iter().enumerate() {
        let r = i as u32 + 1;
        ws.write_string(r, 0, *item)?;
        ws.write_number(r, 1, *qty)?;
        ws.write_number_with_format(r, 2, *price, &money)?;
        let total =
            Formula::new(format!("=B{0}*C{0}", r + 1)).set_result((qty * price).to_string());
        ws.write_formula_with_format(r, 3, total, &money)?;
    }
    ws.write_string_with_format(5, 0, "Ngày", &bold)?;
    ws.write_number_with_format(5, 1, 46_000.0, &date)?;
    wb.save_to_buffer()
}
