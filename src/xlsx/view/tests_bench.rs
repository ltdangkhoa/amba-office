//! First-tile bench of the view reader (TASK-750 target: < 1 s for a ~5 MB workbook, release).
//!
//! `cargo test --release -p amba-office first_tile_bench -- --ignored --nocapture`
//!
//! The workbook is generated in the test (100k rows × 10 columns: unique and repeated shared
//! strings, numbers, a formula column with cached results, dates) and deleted afterwards.

use std::time::Instant;

use super::corpus::big_book;
use super::*;

#[test]
#[ignore]
fn first_tile_bench() {
    let rows = std::env::var("AMBA_BENCH_ROWS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(100_000);
    let t = Instant::now();
    let bytes = big_book(rows);
    let gen = t.elapsed();
    let path = std::env::temp_dir().join(format!("amba-view-bench-{}.xlsx", std::process::id()));
    std::fs::write(&path, &bytes).unwrap();
    let size = bytes.len();
    drop(bytes);

    let t = Instant::now();
    let wb = ViewWorkbook::open(&path).unwrap();
    let opened = t.elapsed();
    let s = wb.sheet_at(0).unwrap();
    let parsed = t.elapsed();
    let tile = s.tile(0..100, 0..10);
    let first_tile = t.elapsed();
    let n = tile.cells.len();
    let t2 = Instant::now();
    let deep = s.tile(rows / 2..rows / 2 + 100, 0..10).cells.len();
    let deep_tile = t2.elapsed();
    std::fs::remove_file(&path).ok();

    eprintln!(
        "view bench: {rows} rows, {:.2} MB file (generated in {gen:.2?}); open {opened:.2?}, sheet parsed {parsed:.2?}, first tile {first_tile:.2?} ({n} cells), later tile {deep_tile:.2?} ({deep} cells), {} cells stored",
        size as f64 / 1_048_576.0,
        s.cell_count(),
    );
    assert_eq!(n, 100 * 10 - 66);
    if !cfg!(debug_assertions) {
        assert!(
            first_tile.as_secs_f64() < 1.0,
            "first tile took {first_tile:.2?}"
        );
    }
}

/// A small run of the same generator, so the bench code stays compiled and correct.
#[test]
fn bench_generator_reads_back() {
    let wb = ViewWorkbook::from_bytes(big_book(300)).unwrap();
    let s = wb.sheet("Sổ cái").unwrap();
    assert_eq!(s.value_range().unwrap().to_a1(), "A1:J301");
    assert_eq!(s.frozen().map(|f| f.rows), Some(1));
    let c = s.cell(5, 5).unwrap();
    assert_eq!(c.formula.as_deref(), Some("D6*E6"));
    assert_eq!(c.value, CellValue::Number(5.0 * (1000.0 + 5.0 * 250.5)));
    assert_eq!(s.cell(3, 8).unwrap().value, CellValue::Text("đã đối chiếu"));
}
