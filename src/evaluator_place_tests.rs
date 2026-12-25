//! Values with the name of a function are those of its published documentation.

use crate::evaluator::try_formula::{check, column, eval, grid, show};

const COLOURS: &[(&str, &str)] = &[
    ("A2", "4.14"),
    ("A3", "4.19"),
    ("A4", "5.17"),
    ("A5", "5.77"),
    ("A6", "6.39"),
    ("B2", "red"),
    ("B3", "orange"),
    ("B4", "yellow"),
    ("B5", "green"),
    ("B6", "blue"),
];

#[test]
fn lookup_in_a_sorted_list() {
    let mut cells = COLOURS.to_vec();
    cells.extend([
        ("C1", "!#N/A"),
        ("C2", "word"),
        ("D1", "1"),
        ("E1", "2"),
        ("F1", "3"),
        ("D2", "one"),
        ("E2", "two"),
        ("G1", "=SEQUENCE(3)"),
    ]);
    check(
        &cells,
        &[
            // LOOKUP
            ("=LOOKUP(4.19,A2:A6,B2:B6)", "orange"),
            ("=LOOKUP(5.75,A2:A6,B2:B6)", "yellow"),
            ("=LOOKUP(7.66,A2:A6,B2:B6)", "blue"),
            ("=LOOKUP(0,A2:A6,B2:B6)", "#N/A ?"),
            ("=LOOKUP(5,A2:A6)", "4.19"),
            ("=LOOKUP(2.5,D1:F1,D2:F2)", "two"),
            ("=LOOKUP(3,D1:F1,D2:F2)", "0"),
            ("=LOOKUP(2,D1:F1,A2:A4)", "4.19"),
            ("=LOOKUP(2,G1#)", "2"),
            ("=LOOKUP(5,A:A,B:B)", "-"),
            ("=LOOKUP(9,A:A,B:B)", "blue"),
            ("=LOOKUP(5,A2:A30,B2:B30)", "orange"),
            ("=IFERROR(LOOKUP(0,A2:A6,B2:B6),\"none\")", "none"),
            ("=LOOKUP(C1,A2:A6,B2:B6)", "#N/A ?"),
            // Of another kind than the list.
            ("=LOOKUP(\"x\",A2:A6,B2:B6)", "#N/A ?"),
            ("=LOOKUP(D9,A2:A6,B2:B6)", "-"),
            ("=LOOKUP(,A2:A6,B2:B6)", "-"),
            ("=LOOKUP(5,A2:A6,B2:B5)", "-"),
            ("=LOOKUP(5,A2:B6)", "-"),
            ("=LOOKUP(5,5)", "-"),
            ("=LOOKUP(5)", "-"),
        ],
    );
}

#[test]
fn lookup_in_a_list_that_is_not_in_order() {
    let cells = &[
        ("A1", "5"),
        ("A2", "1"),
        ("A3", "9"),
        ("A5", "3"),
        ("B1", "1"),
        ("B3", "2"),
        ("B4", "4"),
        ("C1", "0.3"),
        ("C2", "=0.1+0.2"),
        ("D1", "x"),
        ("D2", "y"),
        ("D3", "x"),
        ("E1", "10"),
        ("E2", "20"),
        ("E3", "30"),
    ];
    check(
        cells,
        &[
            ("=LOOKUP(4,A1:A3)", "-"),
            // Above all there is: the last number, whatever is between.
            ("=LOOKUP(1E+300,A1:A9)", "3"),
            ("=LOOKUP(1E+300,A:A)", "3"),
            ("=LOOKUP(3,B1:B4)", "-"),
            ("=LOOKUP(4,B1:B4)", "4"),
            ("=LOOKUP(0.3,C1:C2)", "-"),
            // The last cell that meets a condition.
            ("=LOOKUP(2,1/(D1:D3=\"x\"),E1:E3)", "30"),
            ("=LOOKUP(2,1/((D1:D3=\"x\")*(E1:E3<20)),E1:E3)", "10"),
            ("=LOOKUP(2,1/(D1:D3=\"z\"),E1:E3)", "#N/A ?"),
            ("=LOOKUP(2,1/(D1:D3*1),E1:E3)", "#VALUE! ??"),
        ],
    );
}

#[test]
fn lookup_of_texts() {
    let cells = &[
        ("A1", "An"),
        ("A2", "Bình"),
        ("A3", "Cường"),
        ("A4", "Dung"),
        ("B1", "1"),
        ("B2", "2"),
        ("B3", "3"),
        ("B4", "4"),
        ("C1", "co-op"),
        ("C2", "coop"),
        ("D1", "Đạt"),
        ("D2", "Em"),
    ];
    check(
        cells,
        &[
            ("=LOOKUP(\"bình\",A1:A4,B1:B4)", "2"),
            ("=LOOKUP(\"Cz\",A1:A4,B1:B4)", "-"),
            ("=LOOKUP(\"E\",A1:A4,B1:B4)", "4"),
            ("=LOOKUP(\"Bo\",A1:A4,B1:B4)", "-"),
            ("=LOOKUP(\"A\",A1:A4,B1:B4)", "#N/A ?"),
            ("=LOOKUP(\"coo\",C1:C2)", "-"),
            ("=LOOKUP(\"E\",D1:D2)", "-"),
            ("=LOOKUP(\"Bi\u{300}nh\",A1:A4,B1:B4)", "-"),
        ],
    );
}

#[test]
fn row_and_column() {
    let cells = &[
        ("A1", "1"),
        ("A2", "2"),
        ("A3", "3"),
        ("A4", "4"),
        ("B1", "!#N/A"),
        ("B2", "x"),
        ("B3", "y"),
        ("B4", "x"),
    ];
    check(
        cells,
        &[
            ("=ROW()", "50"),
            ("=COLUMN()", "26"),
            // ROW, COLUMN
            ("=ROW(C10)", "10"),
            ("=COLUMN(D10)", "4"),
            ("=ROW($C$10)-ROW()", "-40"),
            ("=ROW(S!C7)", "7"),
            // The value of the cell does not matter.
            ("=ROW(B1)", "1"),
            ("=ROW(Z50)", "50"),
            ("=MOD(ROW(),2)", "0"),
            ("=INDEX(A1:A4,ROW(A2))", "2"),
            // A range where one number is needed.
            ("=ROW(A1:A3)", "-"),
            ("=ROW(5)", "-"),
            ("=ROW(Nowhere!A1)", "-"),
            ("=ROW(A1,A2)", "-"),
            // Among arrays it numbers each row or column.
            ("=SUMPRODUCT((MOD(ROW(A1:A4),2)=0)*A1:A4)", "6"),
            ("=SUMPRODUCT((ROW(A1:A4)>2)*(B1:B4=\"x\"))", "#N/A ?"),
            ("=SUMPRODUCT((ROW(A2:A4)>2)*(B2:B4=\"x\"))", "1"),
            ("=SUMPRODUCT((COLUMN(A2:B2)=1)*A2:B2)", "#VALUE! ?"),
            ("=SUMPRODUCT(--(COLUMN(A2:C2)>1))", "2"),
            ("=SMALL(IF(B2:B4=\"x\",ROW(B2:B4)),2)", "4"),
            (
                "=INDEX(A1:A4,SMALL(IF(B2:B4=\"x\",ROW(B2:B4)),ROW(A1)))",
                "2",
            ),
            ("=SUMPRODUCT(ROW(A:A)*1)", "-"),
        ],
    );
    assert_eq!(
        column(cells, "=IF(A2:A4>2,ROW(A2:A4),0)", 3),
        ["0", "3", "4"]
    );
    // Without a cell of its own there is no row.
    let mut g = grid(cells);
    assert!(crate::evaluator::evaluate_formula_value("=ROW()", &mut g).is_none());
    assert_eq!(show(&g, "A1"), "1");
    assert_eq!(eval(&[], "=COLUMN(XFD1)"), "16384");
}
