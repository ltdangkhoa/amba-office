//! Values with the name of a function are those of its published documentation.

use super::super::super::try_formula::{check, column, grid, show};

const CELLS: &[(&str, &str)] = &[
    ("A1", "1"),
    ("B1", "2"),
    ("A2", "3"),
    ("B2", "4"),
    ("A3", "5"),
    ("B3", "!#N/A"),
    ("A4", "x"),
];

/// What a formula in D1 shows in the block of `rows` and `cols` from there, row by row.
fn block(formula: &str, rows: usize, cols: usize) -> Vec<String> {
    let mut all = CELLS.to_vec();
    all.push(("D1", formula));
    let g = grid(&all);
    (1..=rows)
        .map(|r| {
            let line: Vec<String> = (0..cols)
                .map(|c| show(&g, &format!("{}{r}", ["D", "E", "F", "G"][c])))
                .collect();
            line.join("|")
        })
        .collect()
}

#[test]
fn take_and_drop() {
    assert_eq!(block("=TAKE(A1:B3,2)", 3, 2), ["1|2", "3|4", "|"]);
    assert_eq!(block("=TAKE(A1:B2,-1)", 2, 2), ["3|4", "|"]);
    assert_eq!(block("=TAKE(A1:B3,,1)", 3, 2), ["1|", "3|", "5|"]);
    assert_eq!(block("=TAKE(A1:B2,9,-1)", 2, 2), ["2|", "4|"]);
    assert_eq!(block("=DROP(A1:B2,1)", 2, 2), ["3|4", "|"]);
    assert_eq!(block("=DROP(A1:B2,,-1)", 2, 2), ["1|", "3|"]);
    assert_eq!(block("=DROP(A1:B2,0)", 2, 2), ["1|2", "3|4"]);
    check(
        CELLS,
        &[
            ("=TAKE(A1:B2,0)", "#CALC! ?"),
            ("=DROP(A1:B2,2)", "#CALC! ?"),
            ("=SUM(TAKE(A1:B2,-1))", "7"),
            ("=SUM(TAKE(SORT(A1:A3,,-1),2))", "8"),
            ("=TAKE(A1:B2,\"x\")", "#VALUE! ??"),
            ("=TAKE(A1:B2)", "-"),
        ],
    );
}

#[test]
fn lines_are_chosen() {
    assert_eq!(block("=CHOOSECOLS(A1:B2,2,1,-1)", 2, 3), ["2|1|2", "4|3|4"]);
    assert_eq!(block("=CHOOSEROWS(A1:B2,-1,1)", 2, 2), ["3|4", "1|2"]);
    assert_eq!(block("=CHOOSEROWS(A1:A3,A1:B1)", 2, 1), ["1", "3"]);
    check(
        CELLS,
        &[
            ("=CHOOSECOLS(A1:B2,3)", "#VALUE! ??"),
            ("=CHOOSEROWS(A1:B2,0)", "#VALUE! ??"),
        ],
    );
}

#[test]
fn stacks() {
    assert_eq!(block("=VSTACK(A1:B1,A3:B3)", 2, 2), ["1|2", "5|#N/A ?"]);
    assert_eq!(block("=VSTACK(A1:B1,9)", 2, 2), ["1|2", "9|#N/A ?"]);
    assert_eq!(
        block("=HSTACK(A1:A2,B1:B2,7)", 2, 3),
        ["1|2|7", "3|4|#N/A ?"]
    );
    assert_eq!(block("=VSTACK(\"a\",\"b\")", 2, 1), ["a", "b"]);
    check(CELLS, &[("=SUM(VSTACK(A1:A3,B1:B2))", "15")]);
}

#[test]
fn one_line_and_back() {
    assert_eq!(block("=TOCOL(A1:B2)", 4, 1), ["1", "2", "3", "4"]);
    assert_eq!(block("=TOCOL(A1:B2,,TRUE)", 4, 1), ["1", "3", "2", "4"]);
    assert_eq!(block("=TOCOL(A3:B4,3)", 3, 1), ["5", "x", ""]);
    assert_eq!(block("=TOCOL(A4:B4)", 2, 1), ["x", "0"]);
    assert_eq!(block("=TOROW(A1:B2)", 1, 4), ["1|2|3|4"]);
    assert_eq!(block("=WRAPROWS(A1:A3,2)", 2, 2), ["1|3", "5|#N/A ?"]);
    assert_eq!(block("=WRAPROWS(A1:A3,2,\"-\")", 2, 2), ["1|3", "5|-"]);
    assert_eq!(block("=WRAPCOLS(A1:A3,2,0)", 2, 2), ["1|5", "3|0"]);
    assert_eq!(block("=WRAPROWS(A1:A3,5)", 1, 4), ["1|3|5|"]);
    assert_eq!(block("=EXPAND(A1:B1,2,3,0)", 2, 3), ["1|2|0", "0|0|0"]);
    check(
        CELLS,
        &[
            ("=TOCOL(B4:B5,1)", "#CALC! ?"),
            ("=WRAPROWS(A1:B2,2)", "#VALUE! ??"),
            ("=WRAPROWS(A1:A3,0)", "#NUM! ??"),
            ("=EXPAND(A1:B2,1)", "#VALUE! ??"),
        ],
    );
}

#[test]
fn a_text_is_split() {
    assert_eq!(
        block("=TEXTSPLIT(\"Dakota Lennon\",\" \")", 1, 3),
        ["Dakota|Lennon|"]
    );
    assert_eq!(
        block("=TEXTSPLIT(\"1=2=3;4=5\",\"=\",\";\")", 2, 3),
        ["1|2|3", "4|5|#N/A ?"]
    );
    assert_eq!(
        block("=TEXTSPLIT(\"1=2=3;4=5\",\"=\",\";\",,,\"none\")", 2, 3),
        ["1|2|3", "4|5|none"]
    );
    assert_eq!(block("=TEXTSPLIT(\"a,,b\",\",\")", 1, 3), ["a||b"]);
    assert_eq!(block("=TEXTSPLIT(\"a,,b\",\",\",,TRUE)", 1, 3), ["a|b|"]);
    assert_eq!(block("=TEXTSPLIT(\"1X2x3\",\"x\",,,1)", 1, 3), ["1|2|3"]);
    assert_eq!(column(&[], "=TEXTSPLIT(\"a-b\",,\"-\")", 2), ["a", "b"]);
    check(
        CELLS,
        &[
            ("=TEXTSPLIT(\"a\",\"\")", "#VALUE! ??"),
            ("=TEXTSPLIT(A1:A2,\"-\")", "-"),
            ("=COUNTA(TEXTSPLIT(\"a b c\",\" \"))", "3"),
        ],
    );
}
