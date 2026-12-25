use super::super::super::{general, SheetGrid, Val};
use crate::evaluator::CellEntry;

fn grid(cells: &[(&str, &str)]) -> SheetGrid {
    let mut g = SheetGrid::named("S");
    for (at, v) in cells {
        let (c, r) = crate::a1::parse_cell_ref(at).unwrap();
        if v.starts_with('=') {
            g.set_formula(r, c, v.to_string(), None);
        } else if let Ok(n) = v.parse::<f64>() {
            g.set_number(r, c, n);
        } else {
            g.set_text(r, c, v.to_string());
        }
    }
    g.evaluate_all();
    g
}

/// What a cell shows: its value, its error, or "" when empty.
fn show(g: &SheetGrid, at: &str) -> String {
    let (c, r) = crate::a1::parse_cell_ref(at).unwrap();
    if let Some(e) = g.formula_error(r, c) {
        return e.to_string();
    }
    match g.cells.get(&(r, c)) {
        Some(CellEntry::Number(n)) => general(*n),
        Some(CellEntry::Text(t)) => t.clone(),
        Some(CellEntry::Bool(b)) => if *b { "TRUE" } else { "FALSE" }.into(),
        _ => match g.formula_value(r, c) {
            Some(Val::Num(n)) => general(n),
            Some(Val::Text(t)) => t,
            Some(Val::Bool(b)) => if b { "TRUE" } else { "FALSE" }.into(),
            Some(Val::Empty) | None => String::new(),
        },
    }
}

fn shows(g: &SheetGrid, cells: &[&str]) -> Vec<String> {
    cells.iter().map(|a| show(g, a)).collect()
}

/// A1:A5 = 5, 1, 7, 3, 9.
const DATA: [(&str, &str); 5] = [
    ("A1", "5"),
    ("A2", "1"),
    ("A3", "7"),
    ("A4", "3"),
    ("A5", "9"),
];

fn with_data(more: &[(&'static str, &'static str)]) -> SheetGrid {
    let mut cells = DATA.to_vec();
    cells.extend_from_slice(more);
    grid(&cells)
}

#[test]
fn iferror_around_filter_spills_like_filter() {
    let g = with_data(&[("C1", "=IFERROR(FILTER(A1:A5,A1:A5>4),\"none\")")]);
    assert_eq!(shows(&g, &["C1", "C2", "C3", "C4"]), ["5", "7", "9", ""]);
    assert_eq!(g.spills.get(&(1, 3)), Some(&(3, 1)));
}

#[test]
fn iferror_gives_its_fallback_when_filter_finds_nothing() {
    let g = with_data(&[
        ("C1", "=IFERROR(FILTER(A1:A5,A1:A5>100),\"none\")"),
        ("D1", "=IFERROR(FILTER(A1:A5,A1:A5>100),SEQUENCE(2))"),
    ]);
    assert_eq!(show(&g, "C1"), "none");
    assert_eq!(show(&g, "C2"), "");
    // The fallback can be an array too.
    assert_eq!(shows(&g, &["D1", "D2", "D3"]), ["1", "2", ""]);
}

#[test]
fn ifna_catches_only_na() {
    let g = with_data(&[
        ("C1", "=IFNA(FILTER(A1:A5,A1:A5>100),\"x\")"),
        ("D1", "=IFNA(A1:A3+A4:A5,0)"),
        ("E1", "=IFNA(10/(A1:A3-1),\"x\")"),
    ]);
    assert_eq!(show(&g, "C1"), "#CALC!");
    // A3 has no partner in A4:A5: #N/A, caught.
    assert_eq!(shows(&g, &["D1", "D2", "D3"]), ["8", "10", "0"]);
    // #DIV/0! is no #N/A: it stays.
    assert_eq!(
        shows(&g, &["E1", "E2", "E3"]),
        ["2.5", "#DIV/0!", "1.66666666666667"]
    );
}

#[test]
fn iferror_replaces_each_error_element() {
    let g = grid(&[
        ("A1", "1"),
        ("A2", "0"),
        ("A3", "2"),
        ("C1", "=IFERROR(10/A1:A3,\"x\")"),
    ]);
    assert_eq!(shows(&g, &["C1", "C2", "C3"]), ["10", "x", "5"]);
}

#[test]
fn if_over_an_array_picks_per_element() {
    let g = with_data(&[
        ("C1", "=IF(A1:A3>4,\"big\",\"small\")"),
        ("D1", "=IF(A1:A3>4,A1:A3)"),
        ("E1", "=IF(TRUE,A1:A2,\"no\")"),
    ]);
    assert_eq!(shows(&g, &["C1", "C2", "C3"]), ["big", "small", "big"]);
    assert_eq!(shows(&g, &["D1", "D2", "D3"]), ["5", "FALSE", "7"]);
    assert_eq!(shows(&g, &["E1", "E2", "E3"]), ["5", "1", ""]);
}

#[test]
fn aggregates_read_array_arithmetic() {
    let g = with_data(&[
        ("B1", "1"),
        ("B2", "2"),
        ("B3", "3"),
        ("D1", "10"),
        ("E1", "100"),
        ("C1", "=SUM(A1:A3*2)"),
        ("C2", "=AVERAGE(A1:A3*2)"),
        ("C3", "=MIN(A1:A3*B1:B3)"),
        ("C4", "=MAX(A1:A3*B1:B3)"),
        ("C5", "=COUNT(A1:A5*2)"),
        // A 3x1 by a 1x2: a 3x2 array.
        ("C6", "=SUM(A1:A3*D1:E1)"),
        ("C7", "=SUM(IF(A1:A5>4,A1:A5))"),
    ]);
    assert_eq!(
        shows(&g, &["C1", "C2", "C3", "C4", "C5", "C6", "C7"]),
        ["26", "8.66666666666667", "2", "21", "5", "1430", "21"]
    );
}

/// By what users report of `MIN(IF(…))` over empty cells, not by a measurement.
#[test]
fn an_empty_cell_that_if_picks_for_an_array_is_zero() {
    let g = grid(&[
        ("A1", "x"),
        ("A2", "x"),
        ("A3", "y"),
        ("B1", "4"),
        ("B3", "6"),
        ("C1", "=MIN(IF(A1:A3=\"x\",B1:B3))"),
        ("C2", "=AVERAGE(IF(A1:A3=\"x\",B1:B3))"),
        ("C3", "=COUNT(IF(A1:A3=\"x\",B1:B3))"),
        ("C4", "=MIN(IF((A1:A3=\"x\")*(B1:B3<>\"\"),B1:B3))"),
        // One test for the whole range, which stays a range.
        ("C5", "=MIN(IF(A1=\"x\",B1:B3))"),
        ("C6", "=MIN(B1:B3)"),
    ]);
    assert_eq!(
        shows(&g, &["C1", "C2", "C3", "C4", "C5", "C6"]),
        ["0", "2", "2", "4", "4", "4"]
    );
}

#[test]
fn errors_inside_aggregated_arrays() {
    let g = grid(&[
        ("A1", "1"),
        ("A2", "0"),
        ("A3", "2"),
        ("B1", "abc"),
        ("C1", "=SUM(10/A1:A3)"),
        ("C2", "=COUNT(10/A1:A3)"),
        ("C3", "=SUM(A1:A3+A1:A2)"),
        ("C4", "=SUM(A1:A3*B1)"),
        ("C5", "=SUM(IFERROR(10/A1:A3,0))"),
    ]);
    assert_eq!(
        shows(&g, &["C1", "C2", "C3", "C4", "C5"]),
        ["#DIV/0!", "2", "#N/A", "#VALUE!", "15"]
    );
}

#[test]
fn array_arithmetic_spills_with_its_errors() {
    let g = grid(&[
        ("A1", "0"),
        ("A2", "2"),
        ("A3", "4"),
        ("B1", "1"),
        ("B2", "2"),
        ("C1", "=10/A1:A3"),
        ("D1", "=A1:A3+B1:B2"),
        ("E1", "=SUM(C1#)"),
        ("F1", "=ROWS(C1#)"),
    ]);
    // The anchor shows its own error and the rest still spills.
    assert_eq!(shows(&g, &["C1", "C2", "C3"]), ["#DIV/0!", "5", "2.5"]);
    assert_eq!(g.spills.get(&(1, 3)), Some(&(3, 1)));
    // Shapes that do not match: #N/A past the shorter one.
    assert_eq!(shows(&g, &["D1", "D2", "D3"]), ["1", "4", "#N/A"]);
    assert_eq!(show(&g, "E1"), "#DIV/0!");
    assert_eq!(show(&g, "F1"), "3");
}

#[test]
fn an_error_cell_in_a_range_stays_in_its_place() {
    let mut g = SheetGrid::named("S");
    g.set_number(1, 1, 1.0);
    g.set_error(2, 1, "#N/A");
    g.set_number(3, 1, 3.0);
    g.set_formula(1, 3, "=A1:A3*2".into(), None);
    g.set_formula(1, 4, "=IFNA(A1:A3*2,-1)".into(), None);
    g.evaluate_all();
    assert_eq!(shows(&g, &["C1", "C2", "C3"]), ["2", "#N/A", "6"]);
    assert_eq!(shows(&g, &["D1", "D2", "D3"]), ["2", "-1", "6"]);
}

#[test]
fn lookups_take_array_conditions() {
    let g = grid(&[
        ("A1", "a"),
        ("A2", "b"),
        ("A3", "b"),
        ("B1", "1"),
        ("B2", "1"),
        ("B3", "2"),
        ("C1", "=MATCH(1,(A1:A3=\"b\")*(B1:B3=2),0)"),
        ("C2", "=INDEX(B1:B3*10,2)"),
    ]);
    assert_eq!(shows(&g, &["C1", "C2"]), ["3", "10"]);
}

#[test]
fn scalar_formulas_keep_their_old_path() {
    let g = grid(&[
        ("A1", "0"),
        ("C1", "=IFERROR(1/A1,\"x\")"),
        ("C2", "=IF(A1=0,\"zero\",\"no\")"),
        ("C3", "=SUM(A1:A1)"),
    ]);
    assert_eq!(shows(&g, &["C1", "C2", "C3"]), ["x", "zero", "0"]);
    assert!(g.spills.is_empty(), "{:?}", g.spills);
}
