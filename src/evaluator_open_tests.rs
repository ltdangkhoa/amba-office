use super::super::try_formula::{check, eval, grid, show};
use super::super::{evaluate_workbook, SheetGrid};

/// An array function over a function that is not known.
const OPEN: &str = "=SORT(NOSUCH(A1:A3))";

#[test]
fn a_cell_that_an_array_without_a_value_may_fill_is_not_empty() {
    let cells = &[("A1", "1"), ("A2", "2"), ("A3", "3"), ("C1", OPEN)];
    check(
        cells,
        &[
            ("=C2+1", "-"),
            ("=D3", "-"),
            ("=SUM(C2:C9)", "-"),
            ("=SUM(C:C)", "-"),
            ("=COUNTA(C2:C5)", "-"),
            ("=COUNTBLANK(C2:C5)", "-"),
            ("=SUMIF(C2:C5,\"\",A1:A4)", "-"),
            ("=SUMPRODUCT(C2:C4*2)", "-"),
            ("=IFERROR(C2,7)", "-"),
            ("=IF(C2=\"\",1,2)", "-"),
            // Cells it does not fill.
            ("=B9+1", "1"),
            ("=SUM(A1:B9)", "6"),
            ("=ROWS(C2:C5)", "4"),
        ],
    );
}

#[test]
fn a_filled_cell_bounds_the_array() {
    let cells = &[("A1", "1"), ("C1", OPEN), ("C2", "5")];
    check(
        cells,
        &[
            ("=C3+1", "1"),
            ("=D2+1", "1"),
            ("=SUM(C2:C9)", "5"),
            ("=D1+1", "-"),
        ],
    );
}

#[test]
fn an_array_with_a_value_or_an_error_leaves_the_others_empty() {
    let known = &[("C1", "=SEQUENCE(2)")];
    check(known, &[("=C2+1", "3"), ("=C3+1", "1"), ("=SUM(C:C)", "3")]);
    let none = &[("A1", "1"), ("C1", "=FILTER(A1:A3,A1:A3>9)")];
    assert_eq!(eval(none, "=C2+1"), "1");
    let one = &[("C1", "=SUM(NOSUCH(A1:A3))")];
    assert_eq!(eval(one, "=C2+1"), "1");
}

/// F1 reads what E1 is calculated from, and E1 reads a cell that F1 does not fill.
#[test]
fn an_array_that_depends_on_the_reader_is_not_in_its_way() {
    let g = grid(&[
        ("C1", "=SEQUENCE(E1)"),
        ("E1", "=H5+2"),
        ("F1", "=SORT(C1:C2)"),
    ]);
    let shown: Vec<_> = ["C1", "C2", "E1", "F1", "F2"]
        .iter()
        .map(|at| show(&g, at))
        .collect();
    assert_eq!(shown, ["1", "2", "2", "1", "2"]);
}

/// B1 comes first, and what it needs is filled by F1.
#[test]
fn an_array_is_calculated_before_a_cell_it_fills_is_read() {
    let g = grid(&[
        ("B1", "=SEQUENCE(D1)"),
        ("D1", "=F2*1"),
        ("F1", "=SEQUENCE(3)"),
    ]);
    assert_eq!(show(&g, "D1"), "2");
    assert_eq!(show(&g, "B2"), "2");
    assert_eq!(show(&g, "B3"), "");
}

#[test]
fn a_reader_in_another_sheet_has_no_value_either() {
    let mut s = SheetGrid::named("S");
    s.set_number(1, 1, 1.0);
    s.set_formula(1, 3, OPEN.into(), None);
    // This one waits for the other sheet, and has a value then.
    s.set_formula(1, 6, "=SEQUENCE(T!B1)".into(), None);
    let mut t = SheetGrid::named("T");
    t.set_number(1, 2, 3.0);
    for (r, f) in [
        "=S!C2+1",
        "=SUM(S!C:C)",
        "=COUNTIF(S!C2:C5,0)",
        "=S!B9+1",
        "=S!F3+1",
    ]
    .iter()
    .enumerate()
    {
        t.set_formula(r + 1, 1, f.to_string(), None);
    }
    let mut grids = [s, t];
    evaluate_workbook(&mut grids);
    let shown: Vec<_> = (1..=5).map(|r| show(&grids[1], &format!("A{r}"))).collect();
    assert_eq!(shown, ["-", "-", "-", "1", "4"]);
}
