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
    let partial = doc.sheet_layout(sheet)?;
    println!(
        "grid {sheet}:     layout in {} ({})",
        ms(t.elapsed()),
        partial
            .rows_read
            .map_or("complete".to_string(), |r| format!(
                "partial, {r} rows read"
            ))
    );
    let t = Instant::now();
    let layout = doc.sheet_complete(sheet)?;
    if !partial.complete {
        println!("  complete     in {}", ms(t.elapsed()));
    }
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
    super::drawings::show(doc, sheet)
}

fn median(mut v: Vec<Duration>) -> String {
    v.sort();
    v.get(v.len() / 2).map_or("-".into(), |d| ms(*d))
}

/// The bench's grid columns for one file: `sheet_tile` first (open included) / next tile,
/// and `sheet_find` on the same Document after `sheet_complete` (the sheet kept). "-" for
/// other formats.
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
        // The tiles came from the sheet's head: read it whole first, so find is timed alone.
        if let Err(e) = d.sheet_complete(0) {
            return ("-".into(), format!("error: {e}"));
        }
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

/// One measured grid step: median time and the largest heap peak above the bytes live before.
fn step<T>(
    times: &mut Vec<Duration>,
    peaks: &mut usize,
    f: impl FnOnce() -> Result<T, Error>,
) -> Result<T, Error> {
    let base = super::alloc::reset_peak();
    let t = Instant::now();
    let out = f()?;
    times.push(t.elapsed());
    *peaks = (*peaks).max(super::alloc::peak().saturating_sub(base));
    Ok(out)
}

/// The progressive grid read of one workbook: a row of the second bench table, or `None`
/// for other formats. Columns: open + first tile (head read), a cold `sheet_layout`
/// (partial), a tile far down served by growing the head, `sheet_complete` after the first
/// tile, the next tile after it; the heap peaks of the head path (open + first tile) and of
/// the full read (`sheet_complete`).
pub fn bench_progressive(
    runs: usize,
    open_doc: &impl Fn() -> Result<Document, Error>,
) -> Option<String> {
    let probe = open_doc().ok()?;
    if !matches!(probe.format(), Format::Xlsx | Format::Xls | Format::Xlsb) {
        return None;
    }
    drop(probe);
    let mut t: [Vec<Duration>; 5] = Default::default();
    let (mut head_peak, mut full_peak, mut unused) = (0, 0, 0);
    let mut rows = String::from("-");
    let mut run = || -> Result<(), Error> {
        let mut d = step(&mut t[0], &mut head_peak, || {
            let mut d = open_doc()?;
            d.sheet_tile(0, 0..TILE_ROWS, 0..TILE_COLS)?;
            Ok(d)
        })?;
        let mut cold = open_doc()?;
        let partial = step(&mut t[1], &mut unused, || cold.sheet_layout(0))?;
        rows = partial
            .rows_read
            .map_or("complete".into(), |r| format!("{r} rows"));
        let far = 20_000..20_000 + TILE_ROWS;
        step(&mut t[2], &mut unused, || {
            cold.sheet_tile(0, far, 0..TILE_COLS)
        })?;
        step(&mut t[3], &mut full_peak, || d.sheet_complete(0))?;
        step(&mut t[4], &mut unused, || {
            d.sheet_tile(0, TILE_ROWS..2 * TILE_ROWS, 0..TILE_COLS)
        })?;
        Ok(())
    };
    for _ in 0..runs.max(1) {
        if let Err(e) = run() {
            return Some(format!("error: {e} |"));
        }
    }
    let [first, layout, far, complete, after] = t;
    Some(format!(
        "{} / {} | {} ({rows}) | {} | {} / {} | {} |",
        median(first),
        super::mb(head_peak),
        median(layout),
        median(far),
        median(complete),
        super::mb(full_peak),
        median(after)
    ))
}
