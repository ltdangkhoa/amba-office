use super::super::super::{evaluate_workbook, SheetGrid, Val};

fn grid(cells: &[(&str, &str)]) -> SheetGrid {
    let mut g = SheetGrid::named("S");
    fill(&mut g, cells);
    g.evaluate_all();
    g
}

fn fill(g: &mut SheetGrid, cells: &[(&str, &str)]) {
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
}

fn val(g: &SheetGrid, at: &str) -> Option<Val> {
    let (c, r) = crate::a1::parse_cell_ref(at).unwrap();
    g.formula_value(r, c)
}

#[test]
fn sum_of_a_sequence() {
    let g = grid(&[
        ("A1", "=SUM(SEQUENCE(3))"),
        ("A2", "=SUM(SEQUENCE(3)*2,10)"),
    ]);
    assert_eq!(val(&g, "A1"), Some(Val::Num(6.0)));
    assert_eq!(val(&g, "A2"), Some(Val::Num(22.0)));
    assert!(g.external.is_empty(), "no scratch sheet is left behind");
}

#[test]
fn iferror_catches_an_empty_filter() {
    let g = grid(&[
        ("A1", "1"),
        ("A2", "2"),
        ("B1", "=IFERROR(FILTER(A1:A2,A1:A2>5),\"none\")"),
        ("B2", "=IFERROR(FILTER(A1:A2,A1:A2>1),\"none\")"),
    ]);
    assert_eq!(val(&g, "B1"), Some(Val::Text("none".into())));
    assert_eq!(val(&g, "B2"), Some(Val::Num(2.0)));
}

#[test]
fn counta_unique_index_sort_and_rows() {
    let g = grid(&[
        ("A1", "b"),
        ("A2", "a"),
        ("A3", "b"),
        ("A4", "c"),
        ("C1", "=COUNTA(UNIQUE(A1:A4))"),
        ("C2", "=INDEX(SORT(A1:A4),1)"),
        ("C3", "=INDEX(SORT(A1:A4,1,-1),2)"),
        ("C4", "=ROWS(A1:A4)"),
        ("C5", "=ROWS(UNIQUE(A1:A4))"),
        ("C6", "=COLUMNS(SEQUENCE(1,4))"),
        ("E1", "=SEQUENCE(5)"),
        ("C7", "=ROWS(E1#)"),
    ]);
    assert_eq!(val(&g, "C1"), Some(Val::Num(3.0)));
    assert_eq!(val(&g, "C2"), Some(Val::Text("a".into())));
    assert_eq!(val(&g, "C3"), Some(Val::Text("b".into())));
    assert_eq!(val(&g, "C4"), Some(Val::Num(4.0)));
    assert_eq!(val(&g, "C5"), Some(Val::Num(3.0)));
    assert_eq!(val(&g, "C6"), Some(Val::Num(4.0)));
    assert_eq!(val(&g, "C7"), Some(Val::Num(5.0)));
}

#[test]
fn a_spill_of_another_sheet_is_read_with_a_hash() {
    let mut one = SheetGrid::named("Sheet1");
    let mut two = SheetGrid::named("Sheet2");
    fill(&mut two, &[("A1", "=SEQUENCE(4)")]);
    fill(
        &mut one,
        &[
            ("A1", "=SUM(Sheet2!A1#)"),
            ("B1", "=ROWS(Sheet2!A1#)"),
            ("C1", "=Sheet2!A1#"),
        ],
    );
    let mut sheets = vec![one, two];
    evaluate_workbook(&mut sheets);
    assert_eq!(val(&sheets[0], "A1"), Some(Val::Num(10.0)));
    assert_eq!(val(&sheets[0], "B1"), Some(Val::Num(4.0)));
    assert_eq!(sheets[0].spills.get(&(1, 3)), Some(&(4, 1)));
}
