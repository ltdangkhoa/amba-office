//! The read-only grid of `examples/preview`: `--grid S` and the grid columns of `--bench`.

use std::time::{Duration, Instant};

use amba_office::preview::{Document, Error, FindOptions, Format};

use super::{ms, Res};

/// Rows and columns of the tiles the bench asks for (about one screen).
const TILE_ROWS: u32 = 100;
const TILE_COLS: u32 = 20;

/// `--grid S`: the layout summary of visible sheet `sheet`, its fonts, and its first tile
/// written to `<file>.s<S>.ambt`.
pub fn show(doc: &mut Document, sheet: usize, path: &str) -> Res<()> {
    let t = Instant::now();
    let layout = doc.sheet_layout(sheet)?;
    println!("grid {sheet}:     layout in {}", ms(t.elapsed()));
    let extent = |v: Option<u32>| v.map_or("empty".to_string(), |v| (v + 1).to_string());
    println!(
        "  extent       {} rows x {} cols",
        extent(layout.last_row),
        extent(layout.last_col)
    );
    println!(
        "  defaults     row {:.2} pt, col {:.2} ch ({} px)",
        layout.default_row_height, layout.default_col_width, layout.default_col_width_px
    );
    println!(
        "  runs         {} row, {} col; merges {}; gridlines {}",
        layout.rows.len(),
        layout.cols.len(),
        layout.merges.len(),
        layout.show_grid_lines
    );
    if let Some(f) = &layout.frozen {
        println!("  frozen       {} rows, {} cols", f.rows, f.cols);
    }
    let rows = 0..layout.last_row.map_or(1, |r| (r + 1).min(TILE_ROWS));
    let cols = 0..layout.last_col.map_or(1, |c| (c + 1).min(TILE_COLS));
    let t = Instant::now();
    let tile = doc.sheet_tile(sheet, rows.clone(), cols.clone())?;
    let out = format!("{path}.s{sheet}.ambt");
    std::fs::write(&out, &tile)?;
    println!(
        "  tile         rows {rows:?} x cols {cols:?}: {} bytes in {} -> {out}",
        tile.len(),
        ms(t.elapsed())
    );
    for f in doc.sheet_fonts(sheet)? {
        let bytes = doc.font_data(&f).map_or(0, |d| d.len());
        let style = if f.italic { "italic" } else { "normal" };
        println!(
            "  font         \"{}\" {} {style} ({bytes} bytes)",
            f.family, f.weight
        );
    }
    Ok(())
}

fn median(mut v: Vec<Duration>) -> String {
    v.sort();
    v.get(v.len() / 2).map_or("-".into(), |d| ms(*d))
}

/// The bench's grid columns for one file: `sheet_tile` first (open included) / next tile,
/// and `sheet_find` on the same Document (the sheet kept). "-" for other formats.
pub fn bench_tiles(
    runs: usize,
    open_doc: &impl Fn() -> Result<Document, Error>,
) -> (String, String) {
    let (mut first, mut next, mut find) = (Vec::new(), Vec::new(), Vec::new());
    let mut found = String::new();
    for _ in 0..runs.max(1) {
        let t = Instant::now();
        let Ok(mut d) = open_doc() else {
            return ("-".into(), "-".into());
        };
        if !matches!(d.format(), Format::Xlsx | Format::Xls | Format::Xlsb) {
            return ("-".into(), "-".into());
        }
        if let Err(e) = d.sheet_tile(0, 0..TILE_ROWS, 0..TILE_COLS) {
            return (format!("error: {e}"), "-".into());
        }
        first.push(t.elapsed());
        let t = Instant::now();
        if let Err(e) = d.sheet_tile(0, TILE_ROWS..2 * TILE_ROWS, 0..TILE_COLS) {
            return (format!("error: {e}"), "-".into());
        }
        next.push(t.elapsed());
        let t = Instant::now();
        match d.sheet_find(0, "item 99", FindOptions::default()) {
            Ok(m) => {
                let more = if m.truncated { "+" } else { "" };
                found = format!("{}{more}", m.cells.len());
            }
            Err(e) => return ("-".into(), format!("error: {e}")),
        }
        find.push(t.elapsed());
    }
    (
        format!("{} / {}", median(first), median(next)),
        format!("{} ({found} cells)", median(find)),
    )
}

/// `page_text(mid)` against `page_display(mid)` on one Document whose layout is already made
/// (one `page_display` first): "text / display" medians of the warm calls.
pub fn bench_text_warm(
    runs: usize,
    open_doc: &impl Fn() -> Result<Document, Error>,
    mid: usize,
) -> String {
    let Ok(mut d) = open_doc() else {
        return "-".into();
    };
    if d.page_display(mid).is_err() {
        return "-".into();
    }
    let (mut text, mut display) = (Vec::new(), Vec::new());
    for _ in 0..runs.max(3) {
        let t = Instant::now();
        if d.page_text(mid).is_err() {
            return "-".into();
        }
        text.push(t.elapsed());
        let t = Instant::now();
        if d.page_display(mid).is_err() {
            return "-".into();
        }
        display.push(t.elapsed());
    }
    let us = |mut v: Vec<Duration>| {
        v.sort();
        v.get(v.len() / 2)
            .map_or("-".into(), |d| format!("{:.0} us", d.as_secs_f64() * 1e6))
    };
    format!("{} / {}", us(text), us(display))
}
