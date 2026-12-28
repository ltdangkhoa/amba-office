//! Number criteria against numeric text (codes such as `"111"` stored as text), as in Excel:
//! `=` and `<>` treat numeric text as its number; `<`, `<=`, `>`, `>=` compare numbers only.

use super::super::{general, SheetGrid, Val};

/// `'` before a value stores it as text; `TRUE`/`FALSE` are logicals; other numbers are numbers.
fn eval(cells: &[(&str, &str)], formula: &str) -> String {
    let mut g = SheetGrid::named("S");
    let mut all = cells.to_vec();
    all.push(("Z1", formula));
    for (at, v) in all {
        let (c, r) = crate::a1::parse_cell_ref(at).unwrap();
        if let Some(t) = v.strip_prefix('\'') {
            g.set_text(r, c, t.to_string());
        } else if v == "TRUE" || v == "FALSE" {
            g.set_bool(r, c, v == "TRUE");
        } else if v.starts_with('=') {
            g.set_formula(r, c, v.to_string(), None);
        } else {
            g.set_number(r, c, v.parse().unwrap());
        }
    }
    g.evaluate_all();
    let (c, r) = crate::a1::parse_cell_ref("Z1").unwrap();
    if let Some(e) = g.formula_error(r, c) {
        return e.to_string();
    }
    match g.formula_value(r, c) {
        Some(Val::Num(n)) => general(n),
        Some(Val::Text(t)) => t,
        other => format!("{other:?}"),
    }
}

/// A1:A8 = "111", 111, "112", 112, "131", empty, TRUE, "abc"; B1:B8 = 10, 20, 40, …, 1280.
const CODES: &[(&str, &str)] = &[
    ("A1", "'111"),
    ("A2", "111"),
    ("A3", "'112"),
    ("A4", "112"),
    ("A5", "'131"),
    ("A7", "TRUE"),
    ("A8", "'abc"),
    ("B1", "10"),
    ("B2", "20"),
    ("B3", "40"),
    ("B4", "80"),
    ("B5", "160"),
    ("B6", "320"),
    ("B7", "640"),
    ("B8", "1280"),
];

fn at(f: &str) -> String {
    eval(CODES, f)
}

#[test]
fn equality_matches_numbers_and_numeric_text() {
    assert_eq!(at("=SUMIF(A1:A8,111,B1:B8)"), "30");
    assert_eq!(at("=SUMIF(A1:A8,\"111\",B1:B8)"), "30");
    assert_eq!(at("=SUMIF(A1:A8,\"=111\",B1:B8)"), "30");
    assert_eq!(at("=SUMIF(A1:A8,A1,B1:B8)"), "30", "a text criterion cell");
    assert_eq!(
        at("=SUMIF(A1:A8,A2,B1:B8)"),
        "30",
        "a number criterion cell"
    );
    assert_eq!(at("=COUNTIF(A1:A8,111)"), "2");
    assert_eq!(at("=COUNTIF(A1:A8,131)"), "1");
    assert_eq!(at("=SUMIFS(B1:B8,A1:A8,112)"), "120");
    assert_eq!(at("=COUNTIFS(A1:A8,\"111\",B1:B8,\">15\")"), "1");
    assert_eq!(at("=AVERAGEIF(A1:A8,111,B1:B8)"), "15");
    assert_eq!(at("=AVERAGEIFS(B1:B8,A1:A8,\"112\")"), "60");
}

#[test]
fn not_equal_excludes_numeric_text_too() {
    // 2550 in all, less the two 111 rows; empty, TRUE and "abc" are all unequal.
    assert_eq!(at("=SUMIF(A1:A8,\"<>111\",B1:B8)"), "2520");
    assert_eq!(at("=COUNTIF(A1:A8,\"<>112\")"), "6");
    assert_eq!(at("=SUMIFS(B1:B8,A1:A8,\"<>111\",A1:A8,\"<>112\")"), "2400");
}

#[test]
fn order_operators_compare_numbers_only() {
    assert_eq!(at("=SUMIF(A1:A8,\">111\",B1:B8)"), "80");
    assert_eq!(at("=SUMIF(A1:A8,\">=111\",B1:B8)"), "100");
    assert_eq!(at("=SUMIF(A1:A8,\"<112\",B1:B8)"), "20");
    assert_eq!(at("=SUMIF(A1:A8,\"<=112\",B1:B8)"), "100");
    assert_eq!(at("=COUNTIF(A1:A8,\"<111\")"), "0");
    assert_eq!(at("=COUNTIFS(A1:A8,\">100\")"), "2");
    assert_eq!(at("=AVERAGEIFS(B1:B8,A1:A8,\">=111\")"), "50");
}

#[test]
fn wildcards_blanks_and_logicals_are_unchanged() {
    assert_eq!(at("=COUNTIF(A1:A8,\"11*\")"), "2", "text only");
    assert_eq!(at("=COUNTIF(A1:A8,\"?3?\")"), "1");
    assert_eq!(at("=COUNTIF(A1:A8,\"\")"), "1");
    assert_eq!(at("=COUNTIF(A1:A8,0)"), "0");
    assert_eq!(at("=COUNTIF(A1:A8,TRUE)"), "1");
    assert_eq!(at("=SUMIF(A1:A8,\"abc\",B1:B8)"), "1280");
    assert_eq!(at("=SUMIF(A1:A8,\">aa\",B1:B8)"), "1280");
}

#[test]
fn number_words_stay_text() {
    let cells = [("A1", "'nan"), ("A2", "'inf"), ("A3", "'0111")];
    assert_eq!(eval(&cells, "=COUNTIF(A1:A3,\"nan\")"), "1");
    assert_eq!(eval(&cells, "=COUNTIF(A1:A3,\"inf\")"), "1");
    // Excel reads the text "0111" as the number 111.
    assert_eq!(eval(&cells, "=COUNTIF(A1:A3,111)"), "1");
}

/// A criterion of signs and spaces is a text: a number, a date and a time all have a digit.
#[test]
fn a_criterion_of_signs_alone_is_a_text() {
    let signs = [
        "-", ".", "/", ",", "%", "+", ":", ";", "(", ")", "$", "'", "!", "&", "--", "- -", "./.",
        "€",
    ];
    for sign in signs {
        let text = format!("'{sign}");
        // Beside a text, a number, 0, a logical and an empty cell; A7 is the criterion.
        let cells = [
            ("A1", text.as_str()),
            ("A2", "'x"),
            ("A3", "5"),
            ("A4", "0"),
            ("A5", "TRUE"),
            ("A7", text.as_str()),
            ("B1", "10"),
            ("B2", "20"),
            ("B3", "40"),
            ("B4", "80"),
            ("B5", "160"),
            ("B6", "320"),
        ];
        assert_eq!(eval(&cells, "=SUMIF(A1:A6,A7,B1:B6)"), "10", "{sign}");
        assert_eq!(eval(&cells, "=COUNTIF(A1:A6,\"=\"&A7)"), "1", "{sign}");
        assert_eq!(eval(&cells, "=COUNTIF(A1:A6,\"<>\"&A7)"), "5", "{sign}");
    }
}

/// A total over a row whose code is `-`, and one over a row whose criterion is an order alone, which has
/// no value here: what a spreadsheet does with it is not known.
#[test]
fn a_total_depends_on_a_criterion_of_one_sign() {
    let mut cells = vec![
        ("A1", "'a"),
        ("A2", "'-"),
        ("A3", "5"),
        ("B1", "10"),
        ("B2", "20"),
        ("B3", "40"),
        ("D1", "'a"),
        ("D2", "'-"),
        ("E1", "=SUMIF(A1:A3,D1,B1:B3)"),
        ("E2", "=SUMIF(A1:A3,D2,B1:B3)"),
    ];
    assert_eq!(eval(&cells, "=SUM(E1:E2)"), "30");
    for order in ["'>", "'<", "'>=", "'<="] {
        cells[7].1 = order;
        assert_eq!(eval(&cells, "=SUM(E1:E2)"), "None", "{order}");
    }
}
