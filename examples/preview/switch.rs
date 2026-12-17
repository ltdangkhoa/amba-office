//! The "switch sheets" table of `examples/preview --bench`: what a tab switch costs on a
//! monthly-report shaped workbook ([`synth::xlsx_report`]), cold and warm, and the profile of
//! `xlsx::view::sheet_layout` on its big sheet.

use std::time::{Duration, Instant};

use amba_office::preview::{Document, Error, FontLibrary, Limits};
use amba_office::xlsx::view::{sheet_layout, ViewWorkbook};

use super::{ms, synth, Res};

/// The tile a switch paints first (one block of the viewer).
const ROWS: std::ops::Range<u32> = 0..64;
const COLS: std::ops::Range<u32> = 0..32;

/// Layout JSON + fonts + first tile of `sheet`: what a host asks on a tab switch.
fn switch(doc: &mut Document, sheet: usize) -> Result<Duration, Error> {
    let t = Instant::now();
    doc.sheet_layout_json(sheet)?;
    doc.sheet_fonts(sheet)?;
    doc.sheet_tile(sheet, ROWS, COLS)?;
    Ok(t.elapsed())
}

fn us(d: Duration) -> String {
    if d < Duration::from_millis(1) {
        format!("{:.0} us", d.as_secs_f64() * 1e6)
    } else {
        ms(d)
    }
}

/// Prints the switch table and the `sheet_layout` profile. With `save`, first writes the
/// synthetic workbook there, to open it in a host.
pub fn bench(fonts: &std::sync::Arc<FontLibrary>, save: Option<&str>) -> Res<()> {
    let sheets = synth::REPORT_SHEETS;
    let bytes = synth::xlsx_report(sheets);
    if let Some(path) = save {
        std::fs::write(path, &bytes)?;
        println!(
            "wrote {path} ({} sheets, {} bytes)",
            sheets.len(),
            bytes.len()
        );
    }
    let open =
        || Document::open_with_fonts(&bytes, Some("report.xlsx"), &Limits::page(), fonts.clone());

    // Cold: the first visit (head read), then the whole read the host asks next.
    let mut doc = open()?;
    let mut cold = Vec::new();
    for s in 0..sheets.len() {
        let first = switch(&mut doc, s)?;
        let t = Instant::now();
        doc.sheet_complete(s)?;
        cold.push((first, t.elapsed()));
    }
    // Warm: every later switch, round robin over all sheets (median of 5 rounds).
    let mut warm = vec![Vec::new(); sheets.len()];
    for _ in 0..5 {
        for (s, w) in warm.iter_mut().enumerate() {
            w.push(switch(&mut doc, s)?);
        }
    }
    // Prefetch: sheet 0 shown, the rest read off the document, then each first switch.
    let mut pre = open()?;
    switch(&mut pre, 0)?;
    pre.sheet_complete(0)?;
    let t = Instant::now();
    let done = pre.prefetch_layouts()?.run()?;
    let prefetch_run = t.elapsed();
    pre.finish_prefetch(done)?;
    let mut after = Vec::new();
    for s in 0..sheets.len() {
        after.push(switch(&mut pre, s)?);
    }
    let mut count = |s: usize| match pre.sheet_page_count(s) {
        Ok(n) => n.to_string(),
        Err(_) => "error (kept per sheet)".into(),
    };

    println!(
        "\n| sheet | rows x cols | cold: layout+fonts+tile (head) | sheet_complete | warm switch | first switch after prefetch | printed pages |"
    );
    println!("|---|---:|---:|---:|---:|---:|---|");
    for (s, sh) in sheets.iter().enumerate() {
        let mut w = warm[s].clone();
        w.sort();
        println!(
            "| {} | {} x {} | {} | {} | {} | {} | {} |",
            sh.name,
            sh.rows + 1,
            sh.cols,
            us(cold[s].0),
            us(cold[s].1),
            us(w[w.len() / 2]),
            us(after[s]),
            count(s)
        );
    }
    println!(
        "\nSwitch sheets ({:.1} MB synthetic report, {} visible sheets): a switch = \
         sheet_layout_json + sheet_fonts + a 64 x 32 tile. cold = first visit on one Document \
         (the head of a long sheet), then sheet_complete; warm = median of 5 round-robin \
         switches after that (per-sheet caches); after prefetch = a new Document showing sheet \
         0, prefetch_layouts().run() off the document ({}), finish_prefetch, then each first \
         switch. Before the caches, a round robin over more than 3 sheets parsed each sheet \
         again on every switch (the workbook keeps 3 parsed sheets): the sheet_complete column.",
        bytes.len() as f64 / 1_048_576.0,
        sheets.len(),
        ms(prefetch_run)
    );

    // The profile of `sheet_layout` itself on the big sheet.
    let wb = ViewWorkbook::from_bytes(bytes.clone())?;
    let t = Instant::now();
    let big = wb.sheet_at(1)?;
    let parse = t.elapsed();
    let mut times = Vec::new();
    let mut runs = 0;
    for _ in 0..50 {
        let t = Instant::now();
        let l = sheet_layout(&big);
        times.push(t.elapsed());
        runs = l.rows.len();
    }
    times.sort();
    println!(
        "\nsheet_layout on \"{}\" ({} cells stored): {} median of 50 ({runs} row runs); the \
         sheet's parse with its shown range: {}.",
        sheets[1].name,
        big.cell_count(),
        us(times[times.len() / 2]),
        ms(parse)
    );
    Ok(())
}
