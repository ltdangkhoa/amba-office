//! What an open view holds: peak and retained heap after opening a multi-sheet workbook,
//! after visiting every sheet, and after the view is released.

use amba_office::xlsx::view::ViewWorkbook;

use super::xlsx_gen::long_xlsx_sheets;
use super::{
    ceiling, check, check_ceilings_of, current, level, mb, Ceiling, Probe, Sample, SERIAL,
};

/// Heap still held by the regular case's view after visiting its five sheets, measured
/// + 25 %. A view keeps a few parsed sheets, not all of them.
const RETAINED_AFTER_VISITS: usize = 2_700_000; // 2_157_664 B (4.3 MB before the P2 store)

/// Ceilings of the regular case (measured + 25 %, see `CEILINGS`).
const VIEW_CEILINGS: &[Ceiling] = &[
    ceiling("view 5x5k open", 180_000, 310), // 143_937 B, 246
    ceiling("view 5x5k visit 5 sheets", 3_760_000, 283_000), // 3_007_526 B, 225_932
];

/// Runs the cases; returns the heap held after the visits (above the level before opening).
fn view_mem_cases(rows: u32, sheets: u32, out: &mut Vec<Sample>) -> usize {
    let tag = format!("view {sheets}x{}k", rows / 1000);
    let bytes = long_xlsx_sheets(rows, sheets);
    let file_len = bytes.len();
    let path = std::env::temp_dir().join(format!(
        "amba-office-view-mem-{}-{sheets}x{rows}.xlsx",
        std::process::id()
    ));
    std::fs::write(&path, &bytes).unwrap();
    drop(bytes);

    let baseline = current();
    let p = Probe::start();
    let wb = ViewWorkbook::open(&path).unwrap();
    let mut s = p.finish(&format!("{tag} open"));
    s.note = format!("file {} MB", mb(file_len as f64));
    out.push(s);
    out.push(level(
        &format!("{tag} held after open"),
        baseline,
        String::new(),
    ));

    let p = Probe::start();
    let mut cells = 0;
    for i in 0..sheets as usize {
        cells += wb.sheet_at(i).unwrap().cell_count();
    }
    let mut s = p.finish(&format!("{tag} visit {sheets} sheets"));
    s.note = format!("{cells} cells");
    out.push(s);
    let retained = current().saturating_sub(baseline);
    out.push(level(
        &format!("{tag} held after {sheets} sheets"),
        baseline,
        String::new(),
    ));

    drop(wb);
    out.push(level(
        &format!("{tag} held after release"),
        baseline,
        String::new(),
    ));
    std::fs::remove_file(&path).ok();
    retained
}

#[test]
fn view_mem() {
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let mut out = Vec::new();
    let retained = view_mem_cases(5_000, 5, &mut out);
    check(&out);
    check_ceilings_of(&out, VIEW_CEILINGS.iter());
    assert!(
        retained <= RETAINED_AFTER_VISITS,
        "view holds {retained} B after visiting its sheets > {RETAINED_AFTER_VISITS} B"
    );
}

/// Five sheets of 200 000 rows (one million rows in all).
#[test]
#[ignore]
fn view_mem_large() {
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let mut out = Vec::new();
    view_mem_cases(200_000, 5, &mut out);
    check(&out);
}
