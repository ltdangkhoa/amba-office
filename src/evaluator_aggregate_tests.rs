//! `AGGREGATE`. Values with the name of a function are those of its published documentation.

use crate::evaluator::try_formula::{check, grid, show};

const CELLS: &[(&str, &str)] = &[
    ("A1", "!#DIV/0!"),
    ("A2", "72"),
    ("A3", "30"),
    ("A4", "!#NUM!"),
    ("A5", "31"),
    ("A6", "96"),
    ("A7", "32"),
    ("A8", "81"),
    ("A9", "33"),
    ("A10", "53"),
    ("A11", "34"),
    ("B1", "82"),
    ("B2", "65"),
    ("B3", "95"),
    ("B4", "63"),
    ("B5", "53"),
    ("B6", "71"),
    ("B7", "55"),
    ("B8", "83"),
    ("B9", "100"),
    ("B10", "91"),
    ("B11", "89"),
    ("C1", "x"),
    ("C2", "y"),
    ("C3", "x"),
    ("C4", "x"),
    ("D1", "1"),
    ("D2", "=SUBTOTAL(9,D1)"),
    ("D3", "5"),
    ("D4", "word"),
    ("D5", "5"),
];

#[test]
fn errors_are_left_out() {
    check(
        CELLS,
        &[
            ("=AGGREGATE(4,6,A1:A11)", "96"),
            ("=AGGREGATE(14,6,A1:A11,3)", "72"),
            ("=AGGREGATE(12,6,A1:A11,B1:B11)", "68"),
            ("=AGGREGATE(9,6,A1:A11)", "462"),
            ("=AGGREGATE(2,2,A1:A11)", "9"),
            ("=AGGREGATE(9,4,A1:A3)", "#DIV/0! ?"),
            ("=AGGREGATE(9,0,A1:A3)", "#DIV/0! ?"),
            ("=AGGREGATE(15,6,A1:A11,20)", "#NUM! ?"),
            ("=AGGREGATE(1,6,A1:A1)", "#DIV/0! ?"),
        ],
    );
}

#[test]
fn of_an_array() {
    check(
        CELLS,
        &[
            ("=AGGREGATE(14,6,B1:B4/(C1:C4=\"x\"),1)", "95"),
            ("=AGGREGATE(15,6,B1:B4/(C1:C4=\"x\"),2)", "82"),
            ("=AGGREGATE(15,6,ROW(C1:C4)/(C1:C4=\"x\"),3)", "4"),
            (
                "=IFERROR(AGGREGATE(15,6,ROW(C1:C4)/(C1:C4=\"x\"),4),\"none\")",
                "none",
            ),
            (
                "=INDEX(B:B,AGGREGATE(15,6,ROW(C1:C4)/(C1:C4=\"y\"),1))",
                "65",
            ),
            ("=AGGREGATE(9,6,B1:B4*2)", "-"),
        ],
    );
}

#[test]
fn the_other_functions() {
    check(
        CELLS,
        &[
            // D2 is a subtotal itself.
            ("=AGGREGATE(9,0,D1:D5)", "11"),
            ("=AGGREGATE(9,,D1:D5)", "11"),
            ("=AGGREGATE(9,4,D1:D5)", "12"),
            ("=AGGREGATE(3,0,D1:D5)", "4"),
            ("=AGGREGATE(13,4,D1:D5)", "1"),
            ("=AGGREGATE(13,0,D1:D5)", "5"),
            ("=AGGREGATE(16,4,B1:B3,0.5)", "82"),
            ("=AGGREGATE(17,4,B1:B3,0)", "65"),
            ("=AGGREGATE(18,4,B1:B3,0.5)", "82"),
            ("=AGGREGATE(19,4,B1:B3,2)", "82"),
            ("=AGGREGATE(20,4,B1:B3)", "-"),
            ("=AGGREGATE(9,8,B1:B3)", "-"),
            ("=AGGREGATE(14,4,B1:B3)", "-"),
            ("=AGGREGATE(9,4)", "-"),
        ],
    );
}

#[test]
fn hidden_rows() {
    let value = |formula: &str, filtered: bool| {
        let mut cells = CELLS.to_vec();
        cells.push(("F20", formula));
        let mut g = grid(&cells[..cells.len() - 1]);
        g.hidden_rows.insert(2);
        if filtered {
            g.filter_rows(2, 2);
        }
        g.set_formula(20, 6, formula.into(), None);
        g.evaluate_all();
        show(&g, "F20")
    };
    assert_eq!(value("=AGGREGATE(9,5,B1:B3)", false), "177");
    assert_eq!(value("=AGGREGATE(9,7,A1:A3)", false), "30");
    assert_eq!(value("=AGGREGATE(9,4,B1:B3)", false), "242");
    assert_eq!(value("=AGGREGATE(9,5,B1:B3)", true), "177");
    // Whether what a filter hides counts then is not certain.
    assert_eq!(value("=AGGREGATE(9,4,B1:B3)", true), "-");
    assert_eq!(value("=AGGREGATE(9,4,B3:B4)", true), "158");
}
