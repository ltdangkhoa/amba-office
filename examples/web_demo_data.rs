//! Writes the data files of the web demo (`examples/web-demo`): a synthetic workbook's sheet
//! layouts, AMBT tiles, drawings and fonts, as a host would send them to `GridViewer`.
//!
//! ```text
//! cargo run -p amba-office --example web_demo_data -- [OUT_DIR]
//! ```
//!
//! `OUT_DIR` defaults to `examples/web-demo/public/data`. The workbook is generated in memory
//! (a sales table with number formats, a merged title, an Excel table with filter buttons,
//! a colour scale and a column chart; a second sheet of notes) and also written there as
//! `demo.xlsx`. The tiles cover the same blocks the grid asks for: 64 rows by 32 columns,
//! over the used range plus the blank rows and columns the grid shows past it.

use std::path::PathBuf;

use amba_office::preview::{Document, Limits};
use rust_xlsxwriter::{
    Chart, ChartFont, ChartType, Color, ConditionalFormat3ColorScale, Format, FormatAlign,
    FormatBorder, Formula, Table, TableColumn, TableStyle, Workbook, XlsxError,
};
use serde_json::{json, Value};

/// Tile block size of `GridViewer` (`TILE_ROWS`, `TILE_COLS` in amba-office-render).
const TILE_ROWS: u32 = 64;
const TILE_COLS: u32 = 32;
/// Blank rows and columns the grid shows past the used range, and its minimum extent
/// (`PAD_ROWS`, `PAD_COLS`, `MIN_ROWS`, `MIN_COLS` of the grid's geometry).
const PAD_ROWS: u32 = 30;
const PAD_COLS: u32 = 8;
const MIN_ROWS: u32 = 100;
const MIN_COLS: u32 = 26;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/web-demo/public/data")
        });
    std::fs::create_dir_all(&out)?;
    let xlsx = workbook()?;
    std::fs::write(out.join("demo.xlsx"), &xlsx)?;

    let mut doc = Document::open(&xlsx, Some("demo.xlsx"), &Limits::default())?;
    let names = doc.sheet_names()?;
    let mut fonts: Vec<Value> = Vec::new();
    let mut sheets = Vec::new();
    let mut total = xlsx.len();
    for (sheet, name) in names.iter().enumerate() {
        doc.sheet_complete(sheet)?;
        let layout_json = doc.sheet_layout_json(sheet)?;
        let layout: Value = serde_json::from_str(&layout_json)?;
        let file = format!("sheet{sheet}.layout.json");
        std::fs::write(out.join(&file), &layout_json)?;
        total += layout_json.len();

        let extent = |key: &str, pad: u32, min: u32| {
            let last = layout[key].as_i64().unwrap_or(-1);
            u32::try_from(last + 1)
                .unwrap_or(0)
                .saturating_add(pad)
                .max(min)
        };
        let (rows, cols) = (
            extent("lastRow", PAD_ROWS, MIN_ROWS),
            extent("lastCol", PAD_COLS, MIN_COLS),
        );
        let mut tiles = Vec::new();
        for r0 in (0..rows).step_by(TILE_ROWS as usize) {
            for c0 in (0..cols).step_by(TILE_COLS as usize) {
                let (r1, c1) = ((r0 + TILE_ROWS).min(rows), (c0 + TILE_COLS).min(cols));
                let bytes = doc.sheet_tile(sheet, r0..r1, c0..c1)?;
                let tile = format!("sheet{sheet}.r{r0}-{r1}.c{c0}-{c1}.ambt");
                std::fs::write(out.join(&tile), &bytes)?;
                total += bytes.len();
                tiles.push(json!({ "rows": [r0, r1], "cols": [c0, c1], "file": tile }));
            }
        }

        let drawings = doc.sheet_drawings(sheet)?;
        let drawings_file = if drawings.drawings.is_empty() {
            Value::Null
        } else {
            let text = doc.sheet_drawings_json(sheet)?;
            let file = format!("sheet{sheet}.drawings.json");
            std::fs::write(out.join(&file), &text)?;
            total += text.len();
            Value::String(file)
        };

        // The fonts of the cell styles and of the drawings, each name registered once.
        let mut uses = doc.sheet_fonts(sheet)?;
        uses.extend(drawings.fonts.iter().cloned());
        for f in uses {
            let entry = serde_json::to_value(&f)?;
            let key = |v: &Value| {
                (
                    v["family"].clone(),
                    v["weight"].clone(),
                    v["italic"].clone(),
                )
            };
            if fonts.iter().any(|x| key(x) == key(&entry)) {
                continue;
            }
            let Some(data) = doc.font_data(&f) else {
                continue;
            };
            // A face named twice (Cambria in the cells, Caladea in a chart) is written once.
            let same = fonts.iter().find(|x| x["face"] == entry["face"]);
            let file = match same.and_then(|x| x["file"].as_str()) {
                Some(file) => file.to_string(),
                None => {
                    let file = format!("font{}.ttf", fonts.len());
                    std::fs::write(out.join(&file), &data)?;
                    total += data.len();
                    file
                }
            };
            let mut entry = entry;
            entry["file"] = Value::String(file);
            fonts.push(entry);
        }
        sheets.push(json!({
            "name": name,
            "layout": file,
            "tiles": tiles,
            "drawings": drawings_file,
        }));
    }
    let manifest = json!({ "sheets": sheets, "fonts": fonts });
    let text = serde_json::to_string_pretty(&manifest)?;
    std::fs::write(out.join("manifest.json"), &text)?;
    total += text.len();
    println!(
        "wrote {} sheet(s), {} font(s) to {} ({total} bytes)",
        names.len(),
        fonts.len(),
        out.display()
    );
    Ok(())
}

/// The demo workbook. Cambria throughout (Caladea, a small metric twin, in the bundled fonts),
/// so the data files stay small.
fn workbook() -> Result<Vec<u8>, XlsxError> {
    const FONT: &str = "Cambria";
    let mut wb = Workbook::new();
    wb.set_default_format(&Format::new().set_font_name(FONT).set_font_size(11), 20, 72)?;
    let base = || Format::new().set_font_name(FONT);
    let title = base()
        .set_bold()
        .set_font_size(16)
        .set_font_color(Color::RGB(0x1F4E79))
        .set_align(FormatAlign::VerticalCenter);
    let subtitle = base().set_italic().set_font_color(Color::RGB(0x595959));
    let units = base().set_num_format("#,##0");
    let price = base().set_num_format("$#,##0.00");
    let revenue = base().set_num_format("$#,##0;[Red]-$#,##0");
    let pct = base().set_num_format("0.0%");
    let date = base().set_num_format("dd mmm yyyy");
    let total_label = base().set_bold().set_border_top(FormatBorder::Double);
    let total_num = base()
        .set_bold()
        .set_num_format("$#,##0")
        .set_border_top(FormatBorder::Double);

    let ws = wb.add_worksheet().set_name("Sales")?;
    ws.set_row_height(0, 30)?;
    ws.merge_range(0, 0, 0, 6, "Regional sales, 2026", &title)?;
    ws.merge_range(
        1,
        0,
        1,
        6,
        "Synthetic figures for the amba-office web demo",
        &subtitle,
    )?;
    for (c, w) in [12.0, 14.0, 9.0, 11.0, 12.0, 9.0, 13.0].iter().enumerate() {
        ws.set_column_width(c as u16, *w)?;
    }

    const HEAD: u32 = 3;
    let regions = ["North", "South", "East", "West", "Central"];
    let products = ["Desk lamp", "Notebook", "Backpack", "Monitor arm"];
    let mut rows = Vec::new();
    for i in 0..20u32 {
        let region = regions[(i as usize * 3) % regions.len()];
        let product = products[(i as usize * 7 + 1) % products.len()];
        let n = f64::from(40 + (i * 37) % 260);
        let p = [24.5, 3.2, 39.0, 58.75][(i as usize * 7 + 1) % products.len()];
        let margin = 0.08 + f64::from((i * 13) % 27) / 100.0 - if i == 11 { 0.3 } else { 0.0 };
        let revenue = n * p * if i == 11 { -0.2 } else { 1.0 };
        let day = 46023.0 + f64::from(i * 17); // 1 Jan 2026 onwards
        rows.push((region, product, n, p, revenue, margin, day));
    }
    for (i, (region, product, n, p, rev, margin, day)) in rows.iter().enumerate() {
        let r = HEAD + 1 + i as u32;
        ws.write_string(r, 0, *region)?;
        ws.write_string(r, 1, *product)?;
        ws.write_number_with_format(r, 2, *n, &units)?;
        ws.write_number_with_format(r, 3, *p, &price)?;
        ws.write_number_with_format(r, 4, *rev, &revenue)?;
        ws.write_number_with_format(r, 5, *margin, &pct)?;
        ws.write_number_with_format(r, 6, *day, &date)?;
    }
    let last = HEAD + rows.len() as u32;
    let columns: Vec<TableColumn> = [
        "Region", "Product", "Units", "Price", "Revenue", "Margin", "Ordered",
    ]
    .iter()
    .map(|h| TableColumn::new().set_header(*h))
    .collect();
    let table = Table::new()
        .set_name("Sales")
        .set_style(TableStyle::Medium2)
        .set_columns(&columns);
    ws.add_table(HEAD, 0, last, 6, &table)?;
    ws.add_conditional_format(HEAD + 1, 5, last, 5, &ConditionalFormat3ColorScale::new())?;
    let sum: f64 = rows.iter().map(|r| r.4).sum();
    ws.write_string_with_format(last + 1, 3, "Total", &total_label)?;
    let subtotal = Formula::new(format!("=SUBTOTAL(109,E{}:E{})", HEAD + 2, last + 1))
        .set_result(format!("{sum}"));
    ws.write_formula_with_format(last + 1, 4, subtotal, &total_num)?;
    ws.set_freeze_panes(HEAD + 1, 0)?;

    // Revenue by region, from a small summary block beside the table.
    let sum_col = 8u16;
    ws.write_string_with_format(HEAD, sum_col, "Region", &base().set_bold())?;
    ws.write_string_with_format(HEAD, sum_col + 1, "Revenue", &base().set_bold())?;
    ws.set_column_width(sum_col, 10)?;
    ws.set_column_width(sum_col + 1, 11)?;
    for (i, region) in regions.iter().enumerate() {
        let r = HEAD + 1 + i as u32;
        let v: f64 = rows.iter().filter(|x| x.0 == *region).map(|x| x.4).sum();
        ws.write_string(r, sum_col, *region)?;
        ws.write_number_with_format(r, sum_col + 1, v, &revenue)?;
    }
    let font = ChartFont::new().set_name(FONT).clone();
    let mut chart = Chart::new(ChartType::Column);
    chart
        .add_series()
        .set_name("Revenue")
        .set_categories(("Sales", HEAD + 1, sum_col, HEAD + 5, sum_col))
        .set_values(("Sales", HEAD + 1, sum_col + 1, HEAD + 5, sum_col + 1));
    chart
        .title()
        .set_name("Revenue by region")
        .set_font(ChartFont::new().set_name(FONT).set_bold().set_size(13));
    chart.x_axis().set_font(&font);
    chart.y_axis().set_font(&font).set_num_format("$#,##0");
    chart.legend().set_hidden();
    chart.set_width(420).set_height(260);
    ws.insert_chart(HEAD + 7, sum_col, &chart)?;

    let notes = wb.add_worksheet().set_name("Notes")?;
    notes.set_column_width(0, 60)?;
    let wrap = base().set_text_wrap().set_align(FormatAlign::Top);
    notes.write_string_with_format(
        0,
        0,
        "About this workbook",
        &base().set_bold().set_font_size(13),
    )?;
    notes.write_string_with_format(
        1,
        0,
        "Every figure here is generated by examples/web_demo_data.rs. Nothing comes from a real file.",
        &wrap,
    )?;
    notes.set_row_height(1, 32)?;
    wb.save_to_buffer()
}
