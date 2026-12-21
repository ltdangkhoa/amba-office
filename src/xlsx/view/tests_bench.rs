//! First-tile bench of the view reader (target: < 1 s for a ~5 MB workbook, release).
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

/// The large-sheet generator (`tests/large_bench.rs`) at a small size, every mode, so it
/// stays compiled and reads back as described.
#[test]
fn large_book_generator_reads_back() {
    use super::corpus::{large_book, LargeMode};
    for mode in [
        LargeMode::Numeric,
        LargeMode::SstHeavy,
        LargeMode::Mixed,
        LargeMode::Filtered,
    ] {
        let wb = ViewWorkbook::from_bytes(large_book(300, 8, mode)).unwrap();
        let s = wb.sheet_at(0).unwrap();
        assert_eq!(s.dimension().unwrap().to_a1(), "A1:H301", "{mode:?}");
        assert_eq!(s.frozen().map(|f| f.rows), Some(1));
        assert_eq!(s.cell(0, 2).unwrap().value, CellValue::Text("Cột 3"));
        match mode {
            LargeMode::Numeric => {
                assert_eq!(s.cell_count(), 301 * 8);
                assert!(matches!(
                    s.cell(150, 7).unwrap().value,
                    CellValue::Number(_)
                ));
            }
            LargeMode::SstHeavy => {
                assert_eq!(s.cell_count(), 301 * 8);
                assert_eq!(wb.shared_strings().len(), 8 + 300 * 8 * 3 / 10);
                let CellValue::Text(t) = s.cell(10, 3).unwrap().value else {
                    panic!("shared string expected")
                };
                assert!(t.starts_with("Mục "), "{t}");
            }
            LargeMode::Mixed => {
                // Every 50th row (1-based) is a merged section title.
                assert_eq!(s.merges().len(), 6);
                assert_eq!(s.merges()[0].to_a1(), "A50:D50");
                assert!(
                    s.row_height(49) > 15.0,
                    "the larger title font fits its row"
                );
                let c = s.cell(1, 2).unwrap();
                assert_eq!(c.formula.as_deref(), Some("B2*2"));
                assert!(matches!(s.cell(1, 5).unwrap().value, CellValue::Bool(_)));
            }
            LargeMode::Filtered => {
                assert!(s.row_hidden(1) && !s.row_hidden(2) && s.row_hidden(3));
                assert_eq!(s.cell_count(), 301 * 8);
            }
        }
    }
}

/// `sheet_head`: a partial layout marked in JSON, tiles of the head equal to the whole
/// sheet's, the whole sheet once it is kept, and no wait on a read running elsewhere.
#[test]
fn sheet_head_is_a_partial_layout_until_the_sheet_is_read() {
    use super::corpus::{large_book, LargeMode};
    let wb = ViewWorkbook::from_bytes(large_book(5_000, 4, LargeMode::Mixed)).unwrap();
    let head = wb.sheet_head(0, 100).unwrap();
    // 100 rows asked, read on to HEAD_MIN_CELLS cells (4 a row, a title row in 50).
    let read = head.rows_read.expect("a partial head");
    assert!(!head.complete());
    assert!(
        read > 100 && head.sheet.cell_count() >= HEAD_MIN_CELLS,
        "{read}"
    );
    assert!(read < 5_001);
    let json = serde_json::to_value(head.layout()).unwrap();
    assert_eq!(json["complete"], false);
    assert_eq!(json["rowsRead"], read);
    assert_eq!(json["lastRow"], read - 1);
    assert!(json["rows"].is_array() && json["defaultRowHeight"] == 15.0);
    // Merges are written after the cells: missing from the head.
    assert_eq!(head.layout().layout.merges.len(), 0);
    assert_eq!(wb.parsed_sheet_count(), 0, "a partial head is not kept");

    // A whole read running elsewhere (its slot locked) does not block a head.
    {
        let _reading = wb.loaded.slot(0).unwrap();
        assert_eq!(wb.sheet_head(0, 100).unwrap().rows_read, Some(read));
    }

    let whole = wb.sheet_at(0).unwrap();
    let a = head.sheet.tile(0..60, 0..4);
    let b = whole.tile(0..60, 0..4);
    assert_eq!(a.cells, b.cells);
    assert_eq!(a.row_heights, b.row_heights);
    let again = wb.sheet_head(0, 100).unwrap();
    assert!(again.complete() && Arc::ptr_eq(&again.sheet, &whole));
    let full = again.layout();
    assert!(full.complete && full.rows_read.is_none());
    assert_eq!(full.layout, sheet_layout(&whole));
    assert_eq!(full.layout.merges.len(), 100);
}

/// The shown range gathered by the parse equals the scan over the cells, and the cell store
/// reserved from `<dimension>` stays within its bounds.
#[test]
fn shown_range_from_the_parse_matches_the_scan() {
    use super::corpus::{large_book, LargeMode};
    use super::sheet::reserve_cells;
    use std::io::Read as _;
    let sheet = |body: &str| {
        format!(
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{body}</worksheet>"#
        )
    };
    let mut mixed = String::new();
    zip::ZipArchive::new(std::io::Cursor::new(large_book(400, 6, LargeMode::Mixed)))
        .unwrap()
        .by_name("xl/worksheets/sheet1.xml")
        .unwrap()
        .read_to_string(&mut mixed)
        .unwrap();
    let draws = |xf: u32| xf == 1 || xf == 4;
    for (xml, want) in [
        // Styled empty cells past the values (style 1 draws) and before them (style 2
        // does not), under a dimension far larger than the part.
        (
            sheet(
                r#"<dimension ref="A1:XFD1048576"/><sheetData><row r="2"><c r="B2" s="2"/><c r="C2"><v>1</v></c></row><row r="5"><c r="A5" s="1"/><c r="F5" s="2"/></row><row r="9"><c r="H9" s="1"/></row></sheetData>"#,
            ),
            "A2:H9",
        ),
        // Out of order: the cells are sorted after the parse, the range comes from a scan.
        (
            sheet(
                r#"<sheetData><row r="3"><c r="B3"><v>1</v></c></row><row r="1"><c r="D1" s="1"/><c r="E1" s="2"/></row></sheetData>"#,
            ),
            "B1:D3",
        ),
        (mixed, "A1:F401"),
    ] {
        let mut s = ViewSheet::parse(xml.as_bytes(), Arc::new(SharedStrings::default())).unwrap();
        s.measure_shown(draws);
        let parsed = s.shown_range();
        assert_eq!(parsed.map(|r| r.to_a1()).as_deref(), Some(want));
        s.measure_shown(draws); // the gathered boxes are taken: this one scans
        assert_eq!(parsed, s.shown_range());
    }
    // Reservation bounds: the part's size, a head's rows, a capped read, the cap.
    let dim = CellRange::parse("A1:T1000000");
    assert_eq!(reserve_cells(dim, 700 << 20, None, None), 20_000_000);
    assert_eq!(reserve_cells(dim, 2_000, None, None), 100);
    assert_eq!(reserve_cells(dim, 0, None, None), 0);
    assert_eq!(
        reserve_cells(dim, 700 << 20, None, Some((2_048, 10_000))),
        2_049 * 20
    );
    assert_eq!(reserve_cells(dim, 700 << 20, Some(500), None), 500);
    assert_eq!(reserve_cells(None, 700 << 20, None, None), 0);
    let huge = CellRange::parse("A1:XFD1048576");
    assert_eq!(reserve_cells(huge, 1 << 40, None, None), 32 << 20);
}
