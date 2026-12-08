//! What an open view keeps: a few parsed sheets, and no package when opened from a file.

use super::tests::raw_book;
use super::*;

fn five_sheets() -> Vec<u8> {
    let names = ["S1", "S2", "S3", "S4", "S5"];
    let bodies: Vec<String> = (1..=5)
        .map(|i| format!(r#"<sheetData><row r="1"><c r="A1"><v>{i}</v></c></row></sheetData>"#))
        .collect();
    let bodies: Vec<&str> = bodies.iter().map(String::as_str).collect();
    raw_book(&names, &bodies, |x| x)
}

fn a1(wb: &ViewWorkbook, i: usize) -> f64 {
    match wb.sheet_at(i).unwrap().cell(0, 0).map(|c| c.value) {
        Some(CellValue::Number(n)) => n,
        other => panic!("sheet {i}: {other:?}"),
    }
}

#[test]
fn keeps_the_most_recently_used_sheets_and_parses_others_again() {
    let wb = ViewWorkbook::from_bytes(five_sheets()).unwrap();
    for i in 0..5 {
        assert_eq!(a1(&wb, i), (i + 1) as f64);
        assert!(wb.parsed_sheet_count() <= MAX_PARSED_SHEETS);
    }
    assert_eq!(wb.parsed_sheet_count(), MAX_PARSED_SHEETS);
    // Sheet 0 was dropped first; it comes back from the package.
    let held = wb.sheet_at(4).unwrap();
    assert_eq!(a1(&wb, 0), 1.0);
    assert!(
        Arc::ptr_eq(&held, &wb.sheet_at(4).unwrap()),
        "recently used stays"
    );
    assert_eq!(wb.parsed_sheet_count(), MAX_PARSED_SHEETS);
}

#[test]
fn a_view_opened_from_a_file_reads_it_on_demand_and_refuses_a_changed_file() {
    let path = std::env::temp_dir().join(format!(
        "amba-office-view-memory-{}.xlsx",
        std::process::id()
    ));
    std::fs::write(&path, five_sheets()).unwrap();
    let wb = ViewWorkbook::open(&path).unwrap();
    assert_eq!(a1(&wb, 2), 3.0);
    // Another program rewrites the file: unparsed sheets can no longer be read from it.
    let mut other = five_sheets();
    other.extend_from_slice(b"trailing bytes");
    std::fs::write(&path, other).unwrap();
    let err = wb.sheet_at(3).err().expect("changed file is refused");
    assert!(err.contains("changed on disk"), "{err}");
    // A sheet still kept is served.
    assert_eq!(a1(&wb, 2), 3.0);
    std::fs::remove_file(&path).ok();
}
