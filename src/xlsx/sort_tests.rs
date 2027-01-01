//! Sort order, Vietnamese collation, the header guess and the current region; the engine's
//! sort of rows (formulas, refusals, shared formulas, filtered rows).

use std::io::{Cursor, Read, Write};

use rust_xlsxwriter::{Format, Workbook as Writer};
use serde_json::json;

use super::*;
use crate::xlsx::sort_apply::SortRefusal;
use crate::xlsx::test_support::{formula, model, part_text, run, try_run, value};

fn texts(v: &[&str]) -> Vec<SortValue> {
    v.iter().map(|s| SortValue::text(*s)).collect()
}

fn sorted(v: &[&str], desc: bool) -> Vec<String> {
    let vals = texts(v);
    sort_order(&vals, desc)
        .into_iter()
        .map(|i| v[i].to_string())
        .collect()
}

#[test]
fn vietnamese_letters_follow_their_base_and_tones_are_secondary() {
    let got = sorted(
        &[
            "b", "đa", "da", "Dz", "ă", "a", "â", "cá", "ca", "cà", "cạ", "cả", "cã", "Ơ", "o",
            "ô", "ư", "u", "v",
        ],
        false,
    );
    assert_eq!(
        got,
        [
            "a", "ă", "â", "b", "ca", "cà", "cả", "cã", "cá", "cạ", "da", "Dz", "đa", "o", "ô",
            "Ơ", "u", "ư", "v"
        ]
    );
    // Case is ignored; a tone only breaks ties on the letters.
    assert_eq!(compare_text("Hà Nội", "hà nội"), Ordering::Equal);
    assert_eq!(compare_text("cà phê", "ca phe"), Ordering::Greater);
    assert_eq!(compare_text("cà phê", "cb"), Ordering::Less);
    // Decomposed input sorts like precomposed.
    assert_eq!(compare_text("a\u{0306}", "ă"), Ordering::Equal);
    assert_eq!(compare_text("Đông", "Dương"), Ordering::Greater);
}

#[test]
fn numbers_then_text_then_booleans_and_errors_blanks_always_last() {
    let vals = vec![
        SortValue::text("b"),
        SortValue::Number(3.0),
        SortValue::Blank,
        SortValue::Bool(true),
        SortValue::Number(-1.5),
        SortValue::text("A"),
        SortValue::Error("#N/A".into()),
        SortValue::text(""),
    ];
    let asc = sort_order(&vals, false);
    assert_eq!(asc, [4, 1, 5, 0, 3, 6, 2, 7]);
    let desc = sort_order(&vals, true);
    assert_eq!(desc, [6, 3, 0, 5, 1, 4, 2, 7]);
    // Stable: equal keys keep their order.
    assert_eq!(sorted(&["x", "X", "a", "x"], false), ["a", "x", "X", "x"]);
    assert_eq!(
        compare_values(&SortValue::Blank, &SortValue::Number(1.0), true),
        Ordering::Greater
    );
}

#[test]
fn rows_equal_in_one_level_go_by_the_next() {
    let group = texts(&["b", "a", "B", "", "a"]);
    let n: Vec<SortValue> = [1.0, 2.0, 3.0, 9.0, 2.0].map(SortValue::Number).into();
    assert_eq!(
        sort_order_by(&[(&group, false), (&n, true)]),
        [1, 4, 2, 0, 3]
    );
    assert_eq!(
        sort_order_by(&[(&group, true), (&n, false)]),
        [0, 2, 1, 4, 3]
    );
    // Equal in both, and a level that is too short: the order they had.
    assert_eq!(
        sort_order_by(&[(&n, false), (&n[..0], true)]),
        [0, 1, 4, 2, 3]
    );
    assert!(sort_order_by(&[]).is_empty());
}

#[test]
fn every_column_of_a_sort_lies_in_its_range() {
    let sort = |then| {
        let op = json!([{ "op": "sort_range", "sheet": "BCTC", "range": "A1:C4", "key": "A", "then": then }]);
        try_run(&book(), op).err().unwrap_or_default()
    };
    let outside = sort(json!([{ "key": "B" }, { "key": "D" }]));
    assert!(outside.contains("outside A1:C4"), "{outside}");
    let many = sort(json!(vec![json!({ "key": "B" }); MAX_SORT_KEYS]));
    assert!(many.contains("1 to 64 columns"), "{many}");
}

#[test]
fn header_guess_needs_text_above_numbers() {
    let head = texts(&["Mã số", "Năm nay"]);
    assert!(looks_like_header(
        &head,
        &[SortValue::text("100"), SortValue::Number(5.0)]
    ));
    assert!(!looks_like_header(&head, &texts(&["a", "b"])));
    assert!(!looks_like_header(
        &[SortValue::text("x"), SortValue::Number(1.0)],
        &[SortValue::Number(1.0), SortValue::Number(2.0)]
    ));
    assert!(!looks_like_header(
        &[SortValue::Blank],
        &[SortValue::Number(1.0)]
    ));
}

#[test]
fn current_region_grows_over_touching_cells() {
    // A1:C4 filled except B3; E6 alone; a diagonal neighbour joins.
    let filled = |r: u32, c: u32| {
        (r <= 3 && c <= 2 && !(r == 2 && c == 1)) || (r, c) == (5, 4) || (r, c) == (4, 3)
    };
    assert_eq!(
        current_region(filled, 1, 1, 100, 100),
        Rect {
            first_row: 0,
            last_row: 5,
            first_col: 0,
            last_col: 4
        }
    );
    let lone = |r: u32, c: u32| (r, c) == (9, 9);
    assert_eq!(current_region(lone, 0, 0, 20, 20), Rect::cell(0, 0));
    assert_eq!(current_region(lone, 9, 9, 20, 20), Rect::cell(9, 9));
    assert_eq!(
        Rect::parse("$B$2:A1"),
        Some(Rect {
            first_row: 0,
            last_row: 1,
            first_col: 0,
            last_col: 1
        })
    );
    assert_eq!(
        Rect {
            first_row: 0,
            last_row: 1,
            first_col: 0,
            last_col: 1
        }
        .to_a1(),
        "A1:B2"
    );
}

/// Sheet "BCTC": header A1:E1, rows 2–6 (Mã, Tên, Số tiền, Thuế = C*10%, Lũy kế = C*$H$1),
/// a blank amount in row 5; G1 = C2 points into the range; H1 the rate.
fn book() -> Vec<u8> {
    let mut wb = Writer::new();
    let bold = Format::new().set_bold();
    let money = Format::new().set_num_format("#,##0");
    let s = wb.add_worksheet().set_name("BCTC").unwrap();
    for (c, h) in ["Mã", "Tên", "Số tiền", "Thuế", "Tỷ lệ"].iter().enumerate() {
        s.write_string_with_format(0, c as u16, *h, &bold).unwrap();
    }
    let rows: [(&str, &str, Option<f64>); 5] = [
        ("111", "Tiền mặt", Some(300.0)),
        ("112", "đầu tư", Some(100.0)),
        ("131", "Phải thu", Some(500.0)),
        ("133", "Thuế GTGT", None),
        ("156", "Hàng hoá", Some(200.0)),
    ];
    for (i, (code, name, amount)) in rows.iter().enumerate() {
        let r = i as u32 + 1;
        s.write_string(r, 0, *code).unwrap();
        s.write_string(r, 1, *name).unwrap();
        if let Some(a) = amount {
            s.write_number_with_format(r, 2, *a, &money).unwrap();
        }
        s.write_formula(r, 3, format!("=C{}*10%", r + 1).as_str())
            .unwrap();
        s.write_formula(r, 4, format!("=C{}*$H$1", r + 1).as_str())
            .unwrap();
    }
    s.write_formula(0, 6, "=C2").unwrap();
    s.write_number(0, 7, 2.0).unwrap();
    wb.save_to_buffer().unwrap()
}

fn col(
    m: &crate::verifier::model_xlsx::Workbook,
    c: &str,
    rows: std::ops::RangeInclusive<u32>,
) -> Vec<String> {
    rows.map(|r| value(m, "BCTC", &format!("{c}{r}"))).collect()
}

#[test]
fn sorting_moves_whole_rows_and_formulas_follow_their_new_row() {
    let input = book();
    let (out, _) = run(
        &input,
        json!([{ "op": "sort_range", "sheet": "BCTC", "range": "A1:E6", "key": "C", "descending": true, "header": true }]),
    );
    let m = model(&out.bytes);
    assert_eq!(
        col(&m, "A", 1..=6),
        ["Mã", "131", "111", "156", "112", "133"]
    );
    assert_eq!(
        col(&m, "B", 2..=6),
        ["Phải thu", "Tiền mặt", "Hàng hoá", "đầu tư", "Thuế GTGT"]
    );
    // Row 4 of the original (500) is now row 2: its relative references point at row 2.
    assert_eq!(formula(&m, "BCTC", "D2"), "C2*10%");
    assert_eq!(formula(&m, "BCTC", "E2"), "C2*$H$1");
    assert_eq!(formula(&m, "BCTC", "D6"), "C6*10%");
    // The reference into the range elsewhere is not rewritten.
    assert_eq!(formula(&m, "BCTC", "G1"), "C2");
    // The blank amount is last; formats move with the cell.
    assert_eq!(value(&m, "BCTC", "C6"), "");
    let xml = part_text(&out.bytes, "xl/worksheets/sheet1.xml");
    assert!(xml.contains(r#"<c r="C2" s="2""#), "{xml}");

    let (asc, _) = run(
        &input,
        json!([{ "op": "sort_range", "sheet": "BCTC", "range": "A1:E6", "key": "B", "header": true }]),
    );
    let m = model(&asc.bytes);
    assert_eq!(
        col(&m, "B", 2..=6),
        ["đầu tư", "Hàng hoá", "Phải thu", "Thuế GTGT", "Tiền mặt"]
    );
}

#[test]
fn a_sorted_range_is_written_unchanged() {
    let input = book();
    let (out, _) = run(
        &input,
        json!([{ "op": "sort_range", "sheet": "BCTC", "range": "A2:E6", "key": "A" }]),
    );
    assert!(
        out.applied.iter().any(|l| l.contains("already in order")),
        "{:?}",
        out.applied
    );
    assert_eq!(
        col(&model(&out.bytes), "A", 1..=6),
        col(&model(&input), "A", 1..=6)
    );
}

fn refusal(bytes: &[u8], range: &str, key: &str) -> Option<SortRefusal> {
    let e = try_run(bytes, json!([{ "op": "sort_range", "sheet": "BCTC", "range": range, "key": key, "header": true }])).err()?;
    SortRefusal::of_message(&e)
}

/// The package with `sheet1.xml` passed through `f`.
fn patch_sheet(bytes: &[u8], f: impl Fn(String) -> String) -> Vec<u8> {
    let mut zin = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..zin.len() {
        let mut e = zin.by_index(i).unwrap();
        let name = e.name().unwrap().to_string();
        let mut data = Vec::new();
        e.read_to_end(&mut data).unwrap();
        if name == "xl/worksheets/sheet1.xml" {
            data = f(String::from_utf8(data).unwrap()).into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(&data).unwrap();
    }
    out.finish().unwrap().into_inner()
}

#[test]
fn merged_cells_of_other_sizes_tables_and_arrays_are_refused() {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("BCTC").unwrap();
    for r in 0..6u32 {
        for c in 0..4u16 {
            s.write_number(r, c, f64::from(r * 10 + u32::from(c)))
                .unwrap();
        }
    }
    s.merge_range(1, 0, 1, 1, "m", &Format::new()).unwrap();
    s.merge_range(3, 0, 3, 2, "n", &Format::new()).unwrap();
    let merged = wb.save_to_buffer().unwrap();
    assert_eq!(refusal(&merged, "A1:D6", "C"), Some(SortRefusal::Merged));
    // A merge cut by the edge of the range.
    assert_eq!(refusal(&merged, "B1:D6", "C"), Some(SortRefusal::Merged));

    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("BCTC").unwrap();
    for r in 0..6u32 {
        for c in 0..4u16 {
            s.write_number(r, c, f64::from(5 - r)).unwrap();
        }
    }
    s.merge_range(1, 0, 1, 1, "m", &Format::new()).unwrap();
    s.merge_range(4, 0, 4, 1, "n", &Format::new()).unwrap();
    let same = wb.save_to_buffer().unwrap();
    let (out, _) = run(
        &same,
        json!([{ "op": "sort_range", "sheet": "BCTC", "range": "A1:D6", "key": "C", "header": true }]),
    );
    let m = model(&out.bytes);
    // Same-size one-row merges move with their row (row 2 → 6, row 5 → 3).
    let merges = &m.sheet("BCTC").unwrap().merges;
    assert!(
        merges.contains("A6:B6") && merges.contains("A3:B3"),
        "{merges:?}"
    );

    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("BCTC").unwrap();
    s.write_string(0, 0, "K").unwrap();
    s.write_string(0, 1, "V").unwrap();
    for r in 1..5u32 {
        s.write_number(r, 0, f64::from(r)).unwrap();
        s.write_number(r, 1, f64::from(r)).unwrap();
    }
    s.add_table(0, 0, 4, 1, &rust_xlsxwriter::Table::new())
        .unwrap();
    s.write_number(1, 2, 1.0).unwrap();
    let table = wb.save_to_buffer().unwrap();
    assert_eq!(refusal(&table, "B1:C5", "C"), Some(SortRefusal::Table));
    assert_eq!(refusal(&table, "A1:A5", "A"), Some(SortRefusal::Table));
    assert_eq!(refusal(&table, "A1:B5", "B"), None);

    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("BCTC").unwrap();
    for r in 0..5u32 {
        s.write_number(r, 0, f64::from(5 - r)).unwrap();
    }
    s.write_array_formula(1, 2, 2, 2, "=A2:A3*2").unwrap();
    let array = wb.save_to_buffer().unwrap();
    assert_eq!(refusal(&array, "A1:C5", "C"), Some(SortRefusal::Array));
    assert_eq!(refusal(&array, "A1:A1", "A"), Some(SortRefusal::Empty));
}

#[test]
fn shared_formulas_are_expanded_before_rows_move() {
    // D2:D6 as one shared group (master D2), the way Excel saves a filled-down column.
    let input = patch_sheet(&book(), |x| {
        let mut x = x;
        for r in 2..=6 {
            let f = format!("<f>C{r}*10%</f>");
            let shared = if r == 2 {
                r#"<f t="shared" ref="D2:D6" si="0">C2*10%</f>"#.to_string()
            } else {
                r#"<f t="shared" si="0"/>"#.to_string()
            };
            x = x.replace(&f, &shared);
        }
        x
    });
    assert!(part_text(&input, "xl/worksheets/sheet1.xml").contains(r#"t="shared""#));
    let (out, _) = run(
        &input,
        json!([{ "op": "sort_range", "sheet": "BCTC", "range": "A1:E6", "key": "C", "header": true }]),
    );
    let m = model(&out.bytes);
    for r in 2..=6 {
        assert_eq!(formula(&m, "BCTC", &format!("D{r}")), format!("C{r}*10%"));
    }
    assert!(!part_text(&out.bytes, "xl/worksheets/sheet1.xml").contains(r#"t="shared""#));
}

#[test]
fn rows_hidden_by_a_filter_stay_in_place() {
    // A filter on A1:E6 hides row 3 (111): only the shown rows are sorted.
    let input = patch_sheet(&book(), |x| {
        x.replace(r#"<row r="3""#, r#"<row r="3" hidden="1""#)
            .replace("<pageMargins", r#"<autoFilter ref="A1:E6"/><pageMargins"#)
    });
    let (out, _) = run(
        &input,
        json!([{ "op": "sort_range", "sheet": "BCTC", "range": "A1:E6", "key": "C", "descending": true, "header": true }]),
    );
    let m = model(&out.bytes);
    assert_eq!(col(&m, "A", 2..=6), ["131", "112", "111", "156", "133"]);
    let xml = part_text(&out.bytes, "xl/worksheets/sheet1.xml");
    assert!(xml.contains(r#"<row r="3" hidden="1""#), "{xml}");
}
