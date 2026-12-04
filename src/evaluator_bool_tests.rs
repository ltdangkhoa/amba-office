//! F-x-bool: `TRUE`/`FALSE` as a value type, with Excel's rules for ranges, direct
//! arguments, coercion, comparison order and formula results.

use super::{evaluate_formula_value, evaluate_workbook, CellEntry, SheetGrid, Val};

/// A1:A4 = 1, TRUE, 3, FALSE; B1 = "x"; B2 = TRUE.
fn grid() -> SheetGrid {
    let mut g = SheetGrid::named("S");
    g.set_number(1, 1, 1.0);
    g.set_bool(2, 1, true);
    g.set_number(3, 1, 3.0);
    g.set_bool(4, 1, false);
    g.set_text(1, 2, "x".into());
    g.set_bool(2, 2, true);
    g
}

fn eval(f: &str) -> Option<Val> {
    evaluate_formula_value(f, &mut grid())
}

fn num(f: &str) -> f64 {
    match eval(f) {
        Some(Val::Num(n)) => n,
        other => panic!("{f}: {other:?}"),
    }
}

fn logical(f: &str) -> bool {
    match eval(f) {
        Some(Val::Bool(b)) => b,
        other => panic!("{f}: {other:?}"),
    }
}

#[test]
fn aggregates_skip_logicals_in_ranges_and_references() {
    assert_eq!(num("=SUM(A1:A4)"), 4.0);
    assert_eq!(num("=AVERAGE(A1:A4)"), 2.0);
    assert_eq!(num("=MIN(A1:A4)"), 1.0);
    assert_eq!(num("=MAX(A1:A4)"), 3.0);
    assert_eq!(num("=COUNT(A1:A4)"), 2.0);
    assert_eq!(num("=PRODUCT(A1:A4)"), 3.0);
    assert_eq!(num("=SUM(A2)"), 0.0, "a reference to a logical is skipped");
    assert_eq!(num("=COUNT(A2,B2)"), 0.0);
    assert_eq!(num("=COUNTA(A1:B4)"), 6.0, "COUNTA counts logicals");
    assert_eq!(num("=COUNTBLANK(A1:B4)"), 2.0);
}

#[test]
fn typed_arguments_and_arithmetic_coerce() {
    assert_eq!(num("=SUM(TRUE,1)"), 2.0);
    assert_eq!(num("=COUNT(TRUE,FALSE,\"a\")"), 2.0);
    assert_eq!(num("=MAX(TRUE,0)"), 1.0);
    assert_eq!(num("=N(A2)"), 1.0);
    assert_eq!(num("=N(A4)"), 0.0);
    assert_eq!(num("=N(B1)"), 0.0);
    assert_eq!(num("=--A2"), 1.0);
    assert_eq!(num("=A2+1"), 2.0);
    assert_eq!(num("=A2*5"), 5.0);
    assert_eq!(num("=SUMPRODUCT(--(A1:A4=TRUE))"), 1.0);
}

#[test]
fn logical_functions_and_comparisons_answer_logicals() {
    assert!(logical("=A1<3"));
    assert!(!logical("=A1=\"1\""), "a number is not a text");
    assert!(logical("=TRUE"));
    assert!(logical("=TRUE()"));
    assert!(!logical("=FALSE()"));
    assert!(logical("=AND(A2,A1>0)"));
    assert!(!logical("=AND(A1:A4)"), "AND reads the logicals of a range");
    assert!(logical("=OR(A1:A4)"));
    assert!(logical("=NOT(A4)"));
    assert!(logical("=ISBLANK(C9)"));
    assert!(!logical("=ISBLANK(A4)"));
    assert!(logical("=ISLOGICAL(A2)"));
    assert!(logical("=ISNUMBER(A1)"));
    assert!(logical("=ISTEXT(B1)"));
    assert!(!logical("=IF(A1>2,5)"), "IF without else is FALSE");
    assert_eq!(num("=IF(A1>2,5,)"), 0.0, "an empty else is 0");
    assert_eq!(num("=IF(A2,7,8)"), 7.0);
    assert_eq!(
        eval("=\"is \"&A2&\"/\"&(1>2)"),
        Some(Val::Text("is TRUE/FALSE".into()))
    );
    assert_eq!(eval("=TEXT(A2,\"0\")"), Some(Val::Text("TRUE".into())));
}

#[test]
fn comparison_orders_numbers_texts_then_logicals() {
    assert!(logical("=TRUE>\"zzz\""));
    assert!(logical("=\"a\">99999"));
    assert!(logical("=TRUE>FALSE"));
    assert!(logical("=C9=FALSE"), "an empty cell equals FALSE");
    assert!(!logical("=A2=1"), "TRUE is not the number 1");
    assert_eq!(num("=COUNTIF(A1:A4,TRUE)"), 1.0);
    assert_eq!(num("=COUNTIF(A1:A4,\"FALSE\")"), 1.0);
    assert_eq!(
        num("=COUNTIF(A1:A4,\">0\")"),
        2.0,
        "logicals are not numbers"
    );
    assert_eq!(num("=MATCH(TRUE,A1:A4,0)"), 2.0);
}

#[test]
fn formula_results_are_logicals_and_travel_to_other_sheets() {
    let mut s = grid();
    s.set_formula(1, 3, "=A1>0".into(), None); // C1 TRUE
    s.set_formula(2, 3, "=SUM(C1:C1)".into(), None); // 0: a logical result is skipped
    s.set_formula(3, 3, "=C1+1".into(), None); // 2
    let mut t = SheetGrid::named("T");
    t.set_formula(1, 1, "=S!C1".into(), None);
    t.set_formula(2, 1, "=SUM(S!A1:A4)".into(), None);
    t.set_formula(3, 1, "=OR(S!A1:A4)".into(), None);
    let mut sheets = [s, t];
    evaluate_workbook(&mut sheets);
    assert_eq!(sheets[0].formula_value(1, 3), Some(Val::Bool(true)));
    assert_eq!(sheets[0].formula_value(2, 3), Some(Val::Num(0.0)));
    assert_eq!(sheets[0].formula_value(3, 3), Some(Val::Num(2.0)));
    assert_eq!(sheets[1].formula_value(1, 1), Some(Val::Bool(true)));
    assert_eq!(sheets[1].formula_value(2, 1), Some(Val::Num(4.0)));
    assert_eq!(sheets[1].formula_value(3, 1), Some(Val::Bool(true)));
}

#[test]
fn arrays_of_logicals_spill_as_logicals_and_not_lifts_in_sumproduct() {
    let mut g = grid();
    g.set_formula(1, 5, "=A1:A4>1".into(), None);
    g.set_formula(1, 6, "=SORT(A1:B2)".into(), None);
    g.set_formula(1, 8, "=SUMPRODUCT(NOT(A1:A4>1))".into(), None);
    g.set_formula(2, 8, "=SUMPRODUCT(--NOT(A1:A4>1))".into(), None);
    g.set_formula(3, 8, "=SUM(--A1:A4)".into(), None);
    g.evaluate_all();
    assert_eq!(g.formula_value(1, 5), Some(Val::Bool(false)));
    assert_eq!(g.get(2, 5), Some(&CellEntry::Bool(true)), "TRUE > 1");
    assert_eq!(g.get(3, 5), Some(&CellEntry::Bool(true)));
    assert_eq!(g.get(4, 5), Some(&CellEntry::Bool(true)), "FALSE > 1");
    // SORT by the first column: numbers, then logicals.
    assert_eq!(g.formula_value(1, 6), Some(Val::Num(1.0)));
    assert_eq!(g.get(2, 6), Some(&CellEntry::Bool(true)));
    assert_eq!(g.get(2, 7), Some(&CellEntry::Bool(true)));
    assert_eq!(g.formula_value(1, 8), Some(Val::Num(0.0)));
    assert_eq!(
        g.formula_value(2, 8),
        Some(Val::Num(1.0)),
        "only A1 is not > 1"
    );
    assert_eq!(g.formula_value(3, 8), Some(Val::Num(5.0)), "1+1+3+0");
}
