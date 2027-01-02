use super::super::try_formula::check;
use super::super::{evaluate_workbook, stored_form, SheetGrid, StoredForm, Val};

const CELLS: &[(&str, &str)] = &[
    ("A1", "1"),
    ("A2", "2"),
    ("A3", "3"),
    ("A4", "4"),
    ("A5", "=A4+1"),
    ("B1", "10"),
    ("B2", "20"),
    ("B3", "30"),
    ("C1", "2"),
    ("C2", "A3"),
    ("C3", "word"),
    ("C4", "!#N/A"),
    ("C5", "TRUE"),
];

#[test]
fn offset() {
    check(
        CELLS,
        &[
            ("=OFFSET(A1,2,0)", "3"),
            ("=OFFSET(A1,2,1)", "30"),
            ("=OFFSET($A$5,-3,0)", "2"),
            ("=OFFSET(A1,C1,0)*2", "6"),
            ("=OFFSET(A1,,1)", "10"),
            ("=OFFSET(A1,1.9,0)", "2"),
            ("=OFFSET(A1,9,0)+1", "1"),
            ("=SUM(OFFSET(A1,1,0,3))", "9"),
            ("=SUM(OFFSET(A1,0,0,3,2))", "66"),
            ("=SUM(OFFSET(A1:A3,1,0))", "9"),
            ("=SUM(OFFSET(A1:B1,1,0))", "22"),
            ("=SUM(OFFSET(A1:B1,1,0,,1))", "2"),
            // A negative size goes up.
            ("=SUM(OFFSET(A5,0,0,-3))", "12"),
            ("=SUM(OFFSET(B:B,0,-1))", "15"),
            ("=SUM(OFFSET(A:A,0,1,2))", "30"),
            ("=SUM(OFFSET(A1,0,0,COUNTA(A:A)))", "15"),
            ("=SUM(OFFSET(A1,MATCH(3,A1:A5,0)-1,0,2))", "7"),
            ("=SUM(OFFSET(OFFSET(A1,1,0),1,0,2))", "7"),
            ("=AVERAGE(OFFSET(INDIRECT(C2),0,0,2))", "3.5"),
            ("=SUM(A1:OFFSET(A1,2,0))", "6"),
            ("=SUM(OFFSET(A1,1,0):A4)", "9"),
            ("=ROW(OFFSET(A1,4,0))", "5"),
            ("=COUNT(OFFSET(C1,0,0,4))", "1"),
            ("=SUM(OFFSET(A1,0,0,2)*10)", "30"),
            ("=MATCH(20,OFFSET(A1:A3,0,1),0)", "2"),
            ("=OFFSET(A1,-1,0)", "#REF!"),
            ("=OFFSET(A1,0,-1)", "#REF!"),
            ("=SUM(OFFSET(A1,0,0,0))", "#REF!"),
            ("=OFFSET(A1,C4,0)", "#N/A"),
            (
                "=IFERROR(OFFSET(A1,MATCH(\"x\",A1:A5,0),0),\"none\")",
                "none",
            ),
            // Only what is needed.
            ("=IF(C5,1,OFFSET(A1,C3,0))", "1"),
            ("=OFFSET(A1,C3,0)", "-"),
            ("=OFFSET(A1,-0.5,0)", "-"),
            ("=SUM(OFFSET(A1,A1:A3,0))", "-"),
            ("=OFFSET(Nowhere,1,0)", "-"),
            ("=OFFSET(A1,1)", "-"),
        ],
    );
}

#[test]
fn indirect() {
    check(
        CELLS,
        &[
            ("=INDIRECT(\"A2\")", "2"),
            ("=INDIRECT(\"$b$\"&C1)", "20"),
            ("=INDIRECT(C2)", "3"),
            ("=INDIRECT(C2,TRUE)+1", "4"),
            ("=SUM(INDIRECT(\"A\"&C1&\":A4\"))", "9"),
            ("=SUM(INDIRECT(\"B:B\"))", "60"),
            ("=SUM(INDIRECT(\"S!A1:A3\"))", "6"),
            ("=SUM(INDIRECT(\"'S'!A1:A3\"))", "6"),
            ("=SUM(A1:INDIRECT(\"A\"&C1))", "3"),
            ("=INDIRECT(\"\")", "#REF!"),
            ("=INDIRECT(E1)", "#REF!"),
            ("=INDIRECT(C4)", "#N/A"),
            // Perhaps a name; the other style; a sheet that is not there.
            ("=INDIRECT(C3)", "-"),
            ("=INDIRECT(\"R1C1\",FALSE)", "-"),
            ("=INDIRECT(\" A1\")", "-"),
            ("=INDIRECT(\"A1+1\")", "-"),
            ("=INDIRECT(\"T!A1\")", "-"),
            ("=INDIRECT(A1)", "-"),
        ],
    );
}

#[test]
fn a_plain_formula_takes_its_own_row() {
    let mut g = SheetGrid::named("S");
    for r in 1..=5 {
        g.set_number(r, 1, r as f64);
    }
    g.set_plain_formula(2, 3, "=OFFSET(A1,0,0,3)".into());
    g.set_plain_formula(4, 3, "=OFFSET(A1,0,0,3)".into());
    g.set_plain_formula(3, 3, "=SUM(OFFSET(A1,0,0,3))".into());
    g.set_plain_formula(5, 3, "=SUM(OFFSET(A1,0,0,3)*2)".into());
    g.evaluate_all();
    assert_eq!(g.formula_value(2, 3), Some(Val::Num(2.0)));
    assert_eq!(g.formula_value(4, 3), None);
    assert_eq!(g.formula_value(3, 3), Some(Val::Num(6.0)));
    assert_eq!(g.formula_value(5, 3), None);
}

#[test]
fn other_sheets_and_circles() {
    let mut a = SheetGrid::named("One");
    a.set_formula(1, 1, "=INDIRECT(\"'Two words'!B\"&2)+1".into(), None);
    a.set_formula(2, 1, "=SUM(OFFSET('Two words'!B1,0,0,2))".into(), None);
    a.set_formula(3, 1, "=SUM(OFFSET(A1,0,0,3))".into(), None);
    let mut b = SheetGrid::named("Two words");
    b.set_number(1, 2, 5.0);
    b.set_formula(2, 2, "=B1*2".into(), None);
    let mut all = [a, b];
    evaluate_workbook(&mut all);
    assert_eq!(all[0].formula_value(1, 1), Some(Val::Num(11.0)));
    assert_eq!(all[0].formula_value(2, 1), Some(Val::Num(15.0)));
    assert!(all[0].circular);
}

#[test]
fn how_a_new_one_is_stored() {
    for (formula, form) in [
        ("=OFFSET(A1,1,0)", StoredForm::Plain),
        ("=OFFSET(A1,1,0,1,1)", StoredForm::Plain),
        ("=INDIRECT(\"A1\")*2", StoredForm::Plain),
        ("=SUM(OFFSET(A1,0,0,3))", StoredForm::Plain),
        ("=SUM(OFFSET(A1,0,0,3)*2)", StoredForm::Array),
        ("=SUM(INDIRECT(\"A1:A\"&B1)*2)", StoredForm::Array),
        ("=OFFSET(A1,0,0,3)", StoredForm::Several),
    ] {
        assert_eq!(stored_form(formula), form, "{formula}");
    }
}
