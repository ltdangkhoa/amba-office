//! Logicals in arrays, one-value functions lifted over arrays, errors kept in
//! their element by FILTER/SORT/SORTBY/UNIQUE, and one-cell wrappers of XLOOKUP.

use super::super::super::{general, tokenize, SheetGrid, Val};
use super::super::spill::is_array_formula;
use crate::evaluator::CellEntry;

fn grid(cells: &[(&str, &str)]) -> SheetGrid {
    let mut g = SheetGrid::named("S");
    for (at, v) in cells {
        let (c, r) = crate::a1::parse_cell_ref(at).unwrap();
        if let Some(e) = v.strip_prefix('!') {
            g.set_error(r, c, e);
        } else if v.starts_with('=') {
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
        Some(CellEntry::Formula { .. }) => match g.formula_value(r, c) {
            Some(Val::Num(n)) => general(n),
            Some(Val::Text(t)) => t,
            Some(Val::Bool(b)) => if b { "TRUE" } else { "FALSE" }.into(),
            Some(Val::Empty) => String::new(),
            None => "-".into(),
        },
        _ => String::new(),
    }
}

fn shows(g: &SheetGrid, cells: &[&str]) -> Vec<String> {
    cells.iter().map(|a| show(g, a)).collect()
}

/// A1:A3 = 1, 2, 3.
fn with_123(more: &[(&'static str, &'static str)]) -> SheetGrid {
    let mut cells = vec![("A1", "1"), ("A2", "2"), ("A3", "3")];
    cells.extend_from_slice(more);
    grid(&cells)
}

#[test]
fn aggregates_skip_logicals_of_an_array_unless_coerced() {
    let g = with_123(&[
        ("C1", "=SUM(A1:A3>1)"),
        ("C2", "=SUM(--(A1:A3>1))"),
        ("C3", "=SUM((A1:A3>1)*1)"),
        ("C4", "=COUNT(A1:A3>1)"),
        ("C5", "=MAX(A1:A3>1)"),
        ("C6", "=AVERAGE(A1:A3>1)"),
        ("C7", "=AND(A1:A3>0)"),
        ("C8", "=OR(A1:A3>2)"),
        ("C9", "=SUM(A1:A3=2,1)"),
    ]);
    assert_eq!(
        shows(&g, &["C1", "C2", "C3", "C4", "C5", "C6", "C7", "C8", "C9"]),
        ["0", "2", "2", "0", "0", "#DIV/0!", "TRUE", "TRUE", "1"]
    );
}

#[test]
fn if_without_else_gives_false_that_aggregates_skip() {
    // MAX over IF(...) with no else: FALSE elements are skipped, so negatives win.
    let g = grid(&[
        ("A1", "-5"),
        ("A2", "0"),
        ("A3", "-9"),
        ("C1", "=MAX(IF(A1:A3<-1,A1:A3))"),
        ("C2", "=SUM(IF(A1:A3<-3,A1:A3>0,1))"),
        ("C3", "=MIN(IFERROR(1/A1:A3,A1:A3>0))"),
        ("C4", "=MAX(IF(A1:A3<-1,A1:A3,))"),
    ]);
    assert_eq!(
        shows(&g, &["C1", "C2", "C3", "C4"]),
        ["-5", "1", "-0.2", "0"]
    );
}

#[test]
fn sumproduct_counts_logical_arrays_as_zero() {
    let g = with_123(&[
        ("B1", "10"),
        ("B2", "20"),
        ("B3", "30"),
        ("C1", "=SUMPRODUCT(A1:A3>1)"),
        ("C2", "=SUMPRODUCT(--(A1:A3>1))"),
        ("C3", "=SUMPRODUCT((A1:A3>1),B1:B3)"),
        ("C4", "=SUMPRODUCT((A1:A3>1)*B1:B3)"),
        ("C5", "=SUMPRODUCT((A1:A3>1)*(B1:B3<30))"),
    ]);
    assert_eq!(
        shows(&g, &["C1", "C2", "C3", "C4", "C5"]),
        ["0", "2", "0", "50", "1"]
    );
}

#[test]
fn one_value_functions_spill_over_a_range() {
    let g = grid(&[
        ("A1", "1.24"),
        ("A2", "-2.5"),
        ("A3", "3.76"),
        ("B1", " ab "),
        ("B2", "Xyz"),
        ("B3", "12"),
        ("C1", "=ROUND(A1:A3,1)"),
        ("D1", "=ABS(A1:A3)"),
        ("E1", "=INT(A1:A3)"),
        ("F1", "=LEN(B1:B3)"),
        ("G1", "=UPPER(TRIM(B1:B3))"),
        ("H1", "=LEFT(B1:B3,2)&\"|\"&RIGHT(B1:B3,1)"),
        ("I1", "=VALUE(B1:B3)"),
        ("J1", "=ROUNDUP(A1:A3,0)"),
        ("K1", "=TEXT(A1:A3,\"0.0\")"),
        ("L1", "=MID(B1:B3,2,2)"),
        ("M1", "=LOWER(B2:B3)"),
        ("N1", "=ROUNDDOWN(A1:A3,0)"),
    ]);
    assert_eq!(shows(&g, &["C1", "C2", "C3"]), ["1.2", "-2.5", "3.8"]);
    assert_eq!(shows(&g, &["D1", "D2", "D3"]), ["1.24", "2.5", "3.76"]);
    assert_eq!(shows(&g, &["E1", "E2", "E3"]), ["1", "-3", "3"]);
    assert_eq!(shows(&g, &["F1", "F2", "F3"]), ["4", "3", "2"]);
    assert_eq!(shows(&g, &["G1", "G2", "G3"]), ["AB", "XYZ", "12"]);
    assert_eq!(shows(&g, &["H1", "H2", "H3"]), [" a| ", "Xy|z", "12|2"]);
    // A text that reads as no number is #VALUE! in its own element.
    assert_eq!(shows(&g, &["I1", "I2", "I3"]), ["#VALUE!", "#VALUE!", "12"]);
    assert_eq!(shows(&g, &["J1", "J2", "J3"]), ["2", "-3", "4"]);
    assert_eq!(shows(&g, &["K1", "K2", "K3"]), ["1.2", "-2.5", "3.8"]);
    assert_eq!(shows(&g, &["L1", "L2", "L3"]), ["ab", "yz", "2"]);
    assert_eq!(shows(&g, &["M1", "M2"]), ["xyz", "12"]);
    assert_eq!(shows(&g, &["N1", "N2", "N3"]), ["1", "-2", "3"]);
    assert_eq!(g.spills.get(&(1, 3)), Some(&(3, 1)));
}

#[test]
fn date_parts_and_errors_lift_per_element() {
    // 45292 = 2024-01-01, 45338 = 2024-02-16.
    let g = grid(&[
        ("A1", "45292"),
        ("A2", "!#N/A"),
        ("A3", "45338"),
        ("C1", "=YEAR(A1:A3)"),
        ("D1", "=MONTH(A1:A3)"),
        ("E1", "=DAY(A1:A3)"),
        ("F1", "=IFERROR(MONTH(A1:A3),0)"),
        ("G1", "=SUM(IFERROR(DAY(A1:A3),0))"),
        ("G2", "=SUM(ROUND(A1:A1/7,0))"),
    ]);
    assert_eq!(shows(&g, &["C1", "C2", "C3"]), ["2024", "#N/A", "2024"]);
    assert_eq!(shows(&g, &["D1", "D2", "D3"]), ["1", "#N/A", "2"]);
    assert_eq!(shows(&g, &["E1", "E2", "E3"]), ["1", "#N/A", "16"]);
    assert_eq!(shows(&g, &["F1", "F2", "F3"]), ["1", "0", "2"]);
    assert_eq!(shows(&g, &["G1", "G2"]), ["17", "6470"]);
}

#[test]
fn lifted_functions_inside_aggregates_and_one_value_calls_stay_scalar() {
    let g = grid(&[
        ("A1", "1.4"),
        ("A2", "2.6"),
        ("B1", "abc"),
        ("B2", "de"),
        ("C1", "=SUM(ROUND(A1:A2,0))"),
        ("C2", "=SUM(LEN(B1:B2))"),
        ("C3", "=ROUND(SUM(A1:A2),0)"),
        ("C4", "=LEN(B1)"),
        ("C5", "=MAX(INT(A1:A2*10))"),
    ]);
    assert_eq!(
        shows(&g, &["C1", "C2", "C3", "C4", "C5"]),
        ["4", "5", "4", "3", "26"]
    );
    // Only nothing here spills: every result is one value.
    assert!(g.spills.is_empty(), "{:?}", g.spills);
}

#[test]
fn array_functions_keep_an_error_in_its_element() {
    let g = grid(&[
        ("A1", "3"),
        ("A2", "!#N/A"),
        ("A3", "1"),
        ("A4", "3"),
        ("B1", "c"),
        ("B2", "a"),
        ("B3", "b"),
        ("B4", "d"),
        ("C1", "=FILTER(A1:A4,B1:B4<>\"b\")"),
        ("D1", "=SORT(A1:A4)"),
        ("E1", "=SORT(A1:A4,1,-1)"),
        ("F1", "=UNIQUE(A1:A4)"),
        ("G1", "=SORTBY(B1:B4,A1:A4)"),
        ("H1", "=IFERROR(SORT(A1:A4),\"-\")"),
    ]);
    assert_eq!(shows(&g, &["C1", "C2", "C3"]), ["3", "#N/A", "3"]);
    assert_eq!(
        shows(&g, &["D1", "D2", "D3", "D4"]),
        ["1", "3", "3", "#N/A"]
    );
    assert_eq!(
        shows(&g, &["E1", "E2", "E3", "E4"]),
        ["3", "3", "1", "#N/A"]
    );
    assert_eq!(shows(&g, &["F1", "F2", "F3", "F4"]), ["3", "#N/A", "1", ""]);
    assert_eq!(shows(&g, &["G1", "G2", "G3", "G4"]), ["b", "c", "d", "a"]);
    assert_eq!(shows(&g, &["H1", "H2", "H3", "H4"]), ["1", "3", "3", "-"]);
}

#[test]
fn an_error_in_a_setting_of_an_array_function_is_the_result() {
    let g = grid(&[
        ("A1", "3"),
        ("A2", "1"),
        ("B1", "!#N/A"),
        ("B2", "1"),
        ("C1", "=FILTER(A1:A2,B1:B2)"),
        ("D1", "=SORT(A1:A2,B1)"),
        ("E1", "=SEQUENCE(B1)"),
        ("F1", "=IFERROR(FILTER(A1:A2,B1:B2),\"x\")"),
    ]);
    assert_eq!(
        shows(&g, &["C1", "D1", "E1", "F1"]),
        ["#N/A", "#N/A", "#N/A", "x"]
    );
}

#[test]
fn logicals_survive_filter_and_sort() {
    let g = with_123(&[
        ("C1", "=SUM(FILTER(A1:A3>1,A1:A3<>2))"),
        ("C2", "=SUM(--FILTER(A1:A3>1,A1:A3<>2))"),
        ("C3", "=SUM(SORT(A1:A3>1))"),
    ]);
    assert_eq!(shows(&g, &["C1", "C2", "C3"]), ["0", "1", "0"]);
}

#[test]
fn wrappers_around_xlookup_are_array_formulas_a_bare_xlookup_is_not() {
    let t = |f: &str| is_array_formula(&tokenize(f).unwrap());
    assert!(t("=IFERROR(XLOOKUP(1,A1:A3,B1:B3),\"\")"));
    assert!(t("=IFNA(XLOOKUP(1,A1:A3,B1:B3),0)"));
    assert!(t("=ROUND(XLOOKUP(1,A1:A3,B1:B3),0)"));
    assert!(!t("=XLOOKUP(1,A1:A3,B1:B3)"));
    assert!(!t("=(XLOOKUP(1,A1:A3,B1:B3))"));
    assert!(!t("=SUM(XLOOKUP(1,A1:A3,B1:B3))"));
    assert!(!t("=IFERROR(VLOOKUP(1,A1:B3,2,0),\"\")"));
    assert!(!t("=ROUND(SUM(A1:A3),0)"));
    let g = with_123(&[
        ("B1", "10"),
        ("B2", "20"),
        ("B3", "30"),
        ("C1", "=IFERROR(XLOOKUP(2,A1:A3,B1:B3),\"-\")"),
        ("C2", "=IFERROR(XLOOKUP(9,A1:A3,B1:B3),\"-\")"),
        ("C3", "=XLOOKUP(3,A1:A3,B1:B3)"),
    ]);
    assert_eq!(shows(&g, &["C1", "C2", "C3"]), ["20", "-", "30"]);
    // One-cell dynamic arrays for the wrapped ones; the bare XLOOKUP is a plain value.
    assert_eq!(g.spills.get(&(1, 3)), Some(&(1, 1)));
    assert_eq!(g.spills.get(&(2, 3)), Some(&(1, 1)));
    assert_eq!(g.spills.get(&(3, 3)), None);
}

#[test]
fn a_text_that_may_be_a_number_takes_no_fallback_in_a_range() {
    use crate::evaluator::try_formula::{column, eval};
    let cells = &[
        ("A1", "12"),
        ("A2", "abc"),
        ("B1", "12"),
        ("B2", "1/2/2025"),
    ];
    // No value is saved for `-` and for an error with `??`.
    let none = |shown: &String| shown == "-" || shown.ends_with("??");
    assert!(none(&eval(cells, "=IFERROR(VALUE(B2),0)")));
    for f in ["VALUE(X)", "ROUND(X,0)", "ABS(X)", "X*1", "X+1", "-X"] {
        let of = |list: &str| format!("=IFERROR({},0)", f.replace('X', list));
        assert_eq!(column(cells, &of("A1:A2"), 2)[1], "0", "{f}");
        let shown = column(cells, &of("B1:B2"), 2);
        // The first cell has the formula; without a value it fills no others.
        let filled = !none(&shown[1]) && !shown[1].is_empty();
        assert!(none(&shown[0]) && !filled, "{f}: {shown:?}");
    }
    for f in ["VALUE(X)", "ROUND(X,0)", "X*1"] {
        let of = |list: &str| format!("=SUMPRODUCT(--ISNUMBER({}))", f.replace('X', list));
        assert_eq!(eval(cells, &of("A1:A2")), "1", "{f}");
        let count = eval(cells, &of("B1:B2"));
        assert!(none(&count), "{f}: {count}");
    }
    // Without a function that answers for it, the array has an error there.
    assert_eq!(column(cells, "=B1:B2*1", 2)[0], "12");
}
