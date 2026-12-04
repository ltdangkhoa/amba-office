use super::super::super::{evaluate_workbook, SheetGrid, Val};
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

fn col(g: &SheetGrid, c: usize, rows: usize) -> Vec<Val> {
    (1..=rows)
        .map(|r| match g.cells.get(&(r, c)) {
            Some(CellEntry::Number(n)) => Val::Num(*n),
            Some(CellEntry::Text(t)) => Val::Text(t.clone()),
            _ => g.formula_value(r, c).unwrap_or(Val::Empty),
        })
        .collect()
}

fn nums(v: &[f64]) -> Vec<Val> {
    v.iter().map(|n| Val::Num(*n)).collect()
}

#[test]
fn sequence_spills_down_and_across() {
    let g = grid(&[("A1", "=SEQUENCE(3)"), ("C1", "=SEQUENCE(2,2,10,5)")]);
    assert_eq!(
        col(&g, 1, 4),
        vec![Val::Num(1.0), Val::Num(2.0), Val::Num(3.0), Val::Empty]
    );
    assert_eq!(g.spills.get(&(1, 1)), Some(&(3, 1)));
    assert_eq!(col(&g, 3, 2), nums(&[10.0, 20.0]));
    assert_eq!(col(&g, 4, 2), nums(&[15.0, 25.0]));
}

#[test]
fn range_arithmetic_broadcasts() {
    let g = grid(&[("A1", "1"), ("A2", "2"), ("A3", "3"), ("B1", "=A1:A3*2+1")]);
    assert_eq!(col(&g, 2, 3), nums(&[3.0, 5.0, 7.0]));
}

#[test]
fn filter_sort_unique_transpose() {
    let g = grid(&[
        ("A1", "5"),
        ("A2", "1"),
        ("A3", "5"),
        ("A4", "3"),
        ("C1", "=FILTER(A1:A4,A1:A4>2)"),
        ("D1", "=SORT(A1:A4)"),
        ("E1", "=SORT(A1:A4,1,-1)"),
        ("F1", "=UNIQUE(A1:A4)"),
        ("G1", "=TRANSPOSE(A1:A3)"),
    ]);
    assert_eq!(col(&g, 3, 3), nums(&[5.0, 5.0, 3.0]));
    assert_eq!(col(&g, 4, 4), nums(&[1.0, 3.0, 5.0, 5.0]));
    assert_eq!(col(&g, 5, 4), nums(&[5.0, 5.0, 3.0, 1.0]));
    assert_eq!(col(&g, 6, 3), nums(&[5.0, 1.0, 3.0]));
    assert_eq!(g.spills.get(&(1, 7)), Some(&(1, 3)));
}

#[test]
fn filter_with_nothing_is_calc_error_or_if_empty() {
    let g = grid(&[
        ("A1", "1"),
        ("B1", "=FILTER(A1:A1,A1:A1>5)"),
        ("C1", "=FILTER(A1:A1,A1:A1>5,\"none\")"),
    ]);
    assert_eq!(g.formula_error(1, 2), Some("#CALC!"));
    assert_eq!(g.formula_value(1, 3), Some(Val::Text("none".into())));
}

#[test]
fn a_filled_cell_blocks_the_spill() {
    let g = grid(&[("A2", "9"), ("A1", "=SEQUENCE(3)")]);
    assert_eq!(g.formula_error(1, 1), Some("#SPILL!"));
    assert!(g.spills.is_empty());
    assert_eq!(col(&g, 1, 3), vec![Val::Empty, Val::Num(9.0), Val::Empty]);
}

#[test]
fn spill_reference_reads_the_whole_range() {
    let g = grid(&[
        ("A1", "=SEQUENCE(4)"),
        ("C1", "=SUM(A1#)"),
        ("D1", "=A1#*10"),
        ("F1", "=COUNTIF(A1#,\">2\")"),
    ]);
    assert_eq!(g.formula_value(1, 3), Some(Val::Num(10.0)));
    assert_eq!(col(&g, 4, 4), nums(&[10.0, 20.0, 30.0, 40.0]));
    assert_eq!(g.formula_value(1, 6), Some(Val::Num(2.0)));
}

#[test]
fn a_formula_reading_a_spilled_cell_waits_for_the_spill() {
    let g = grid(&[("A1", "=SEQUENCE(3)"), ("B1", "=A3+1")]);
    assert_eq!(g.formula_value(1, 2), Some(Val::Num(4.0)));
}

#[test]
fn xlookup_returns_a_whole_row() {
    let g = grid(&[
        ("A1", "x"),
        ("B1", "1"),
        ("C1", "2"),
        ("A2", "y"),
        ("B2", "3"),
        ("C2", "4"),
        ("E1", "=XLOOKUP(\"y\",A1:A2,B1:C2)"),
    ]);
    assert_eq!(g.spills.get(&(1, 5)), Some(&(1, 2)));
    assert_eq!(g.formula_value(1, 5), Some(Val::Num(3.0)));
    assert_eq!(g.cells.get(&(1, 6)), Some(&CellEntry::Number(4.0)));
}

#[test]
fn other_functions_still_use_the_scalar_parser() {
    let g = grid(&[
        ("A1", "2"),
        ("A2", "3"),
        ("B1", "=SEQUENCE(SUM(A1:A2))"),
        ("C1", "=SUM(A1:A2)"),
    ]);
    assert_eq!(g.spills.get(&(1, 2)), Some(&(5, 1)));
    assert_eq!(g.formula_value(1, 3), Some(Val::Num(5.0)));
}

#[test]
fn sortby_orders_by_another_column() {
    let g = grid(&[
        ("A1", "a"),
        ("A2", "b"),
        ("A3", "c"),
        ("B1", "3"),
        ("B2", "1"),
        ("B3", "2"),
        ("D1", "=SORTBY(A1:A3,B1:B3)"),
    ]);
    assert_eq!(
        col(&g, 4, 3),
        vec![
            Val::Text("b".into()),
            Val::Text("c".into()),
            Val::Text("a".into())
        ]
    );
}

#[test]
fn workbook_evaluation_places_spills() {
    let mut sheets = vec![grid(&[("A1", "=SEQUENCE(2)")])];
    evaluate_workbook(&mut sheets);
    assert_eq!(sheets[0].spills.len(), 1);
}
