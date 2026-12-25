//! ISERROR/ISERR/ISNA, XOR, EXACT, the `IS*` tests and `N` over arrays, and
//! TRUE/FALSE criteria with `>`/`<` in the criteria functions (incl. MAXIFS/MINIFS).

use super::super::super::{general, SheetGrid, Val};
use crate::evaluator::CellEntry;

fn grid(cells: &[(&str, &str)]) -> SheetGrid {
    let mut g = SheetGrid::named("S");
    for (at, v) in cells {
        let (c, r) = crate::a1::parse_cell_ref(at).unwrap();
        if let Some(e) = v.strip_prefix('!') {
            g.set_error(r, c, e);
        } else if *v == "TRUE" || *v == "FALSE" {
            g.set_bool(r, c, *v == "TRUE");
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

fn show(g: &SheetGrid, at: &str) -> String {
    let (c, r) = crate::a1::parse_cell_ref(at).unwrap();
    if let Some(e) = g.formula_error(r, c) {
        return e.to_string();
    }
    let text = |v: Option<Val>| match v {
        Some(Val::Num(n)) => general(n),
        Some(Val::Text(t)) => t,
        Some(Val::Bool(b)) => if b { "TRUE" } else { "FALSE" }.into(),
        Some(Val::Empty) => String::new(),
        None => "-".into(),
    };
    match g.cells.get(&(r, c)) {
        Some(CellEntry::Number(n)) => general(*n),
        Some(CellEntry::Text(t)) => t.clone(),
        Some(CellEntry::Bool(b)) => if *b { "TRUE" } else { "FALSE" }.into(),
        Some(CellEntry::Formula { .. }) => text(g.formula_value(r, c)),
        _ => String::new(),
    }
}

/// The value of `formula` in Z1 over the cells.
fn eval(cells: &[(&str, &str)], formula: &str) -> String {
    let mut all = cells.to_vec();
    all.push(("Z1", formula));
    show(&grid(&all), "Z1")
}

/// A1:A5 = 1, #N/A, "x", empty, #DIV/0!.
const MIXED: &[(&str, &str)] = &[
    ("A1", "1"),
    ("A2", "!#N/A"),
    ("A3", "x"),
    ("A5", "!#DIV/0!"),
];

fn column(cells: &[(&str, &str)], formula: &str, rows: usize) -> Vec<String> {
    let mut all = cells.to_vec();
    all.push(("C1", formula));
    let g = grid(&all);
    (1..=rows).map(|r| show(&g, &format!("C{r}"))).collect()
}

#[test]
fn iserror_iserr_isna_tell_the_kind_of_error() {
    let at = |f: &str| eval(MIXED, f);
    assert_eq!(at("=ISERROR(A2)"), "TRUE");
    assert_eq!(at("=ISERROR(A5)"), "TRUE");
    assert_eq!(at("=ISERROR(A1)"), "FALSE");
    assert_eq!(at("=ISERROR(A3)"), "FALSE");
    assert_eq!(at("=ISERROR(A4)"), "FALSE");
    assert_eq!(at("=ISERR(A2)"), "FALSE", "#N/A is not ISERR");
    assert_eq!(at("=ISERR(A5)"), "TRUE");
    assert_eq!(at("=ISNA(A2)"), "TRUE");
    assert_eq!(at("=ISNA(A5)"), "FALSE");
    assert_eq!(at("=ISERROR(1/0)"), "TRUE");
    assert_eq!(at("=ISERR(1/0)"), "TRUE");
    assert_eq!(at("=ISERROR(\"x\"+1)"), "TRUE", "#VALUE!");
    assert_eq!(at("=ISERROR(SUM(1/0,1))"), "TRUE", "a nested error");
    assert_eq!(at("=ISNA(MATCH(\"zz\",A1:A3,0))"), "TRUE");
    assert_eq!(at("=ISERROR(MATCH(\"zz\",A1:A3,0))"), "TRUE");
    assert_eq!(at("=ISERR(MATCH(\"zz\",A1:A3,0))"), "FALSE");
    assert_eq!(at("=IF(ISERROR(A5),\"bad\",\"ok\")"), "bad");
    assert_eq!(
        at("=ISERROR(A1)+ISERROR(A2)+1"),
        "2",
        "logicals count as numbers"
    );
    assert_eq!(at("=NOT(ISERROR(A2))"), "FALSE");
}

#[test]
fn is_tests_see_an_error_as_a_value() {
    let at = |f: &str| eval(MIXED, f);
    assert_eq!(at("=ISNUMBER(A2)"), "FALSE");
    assert_eq!(at("=ISTEXT(A2)"), "FALSE");
    assert_eq!(at("=ISNONTEXT(A2)"), "TRUE");
    assert_eq!(at("=ISBLANK(A2)"), "FALSE");
    assert_eq!(at("=ISLOGICAL(A5)"), "FALSE");
    assert_eq!(at("=ISNUMBER(1/0)"), "FALSE");
    assert_eq!(at("=ISBLANK(A4)"), "TRUE");
    assert_eq!(at("=ISTEXT(A3)"), "TRUE");
}

#[test]
fn is_tests_lift_over_ranges_and_spill() {
    let col = |f: &str| column(MIXED, f, 5);
    assert_eq!(
        col("=ISERROR(A1:A5)"),
        ["FALSE", "TRUE", "FALSE", "FALSE", "TRUE"]
    );
    assert_eq!(
        col("=ISERR(A1:A5)"),
        ["FALSE", "FALSE", "FALSE", "FALSE", "TRUE"]
    );
    assert_eq!(
        col("=ISNA(A1:A5)"),
        ["FALSE", "TRUE", "FALSE", "FALSE", "FALSE"]
    );
    assert_eq!(
        col("=ISNUMBER(A1:A5)"),
        ["TRUE", "FALSE", "FALSE", "FALSE", "FALSE"]
    );
    assert_eq!(
        col("=ISTEXT(A1:A5)"),
        ["FALSE", "FALSE", "TRUE", "FALSE", "FALSE"]
    );
    assert_eq!(
        col("=ISBLANK(A1:A5)"),
        ["FALSE", "FALSE", "FALSE", "TRUE", "FALSE"]
    );
    assert_eq!(
        col("=ISNONTEXT(A1:A5)"),
        ["TRUE", "TRUE", "FALSE", "TRUE", "TRUE"]
    );
    assert_eq!(col("=ISLOGICAL(A1:A5)"), ["FALSE"; 5]);
    // An array made by an expression: errors per element.
    assert_eq!(
        col("=ISERROR(1/A1:A5)"),
        ["FALSE", "TRUE", "TRUE", "TRUE", "TRUE"]
    );
    assert_eq!(col("=IF(ISERROR(A1:A5),0,1)"), ["1", "0", "1", "1", "0"]);
    assert_eq!(col("=IFERROR(A1:A5,\"e\")"), ["1", "e", "x", "0", "e"]);
}

#[test]
fn is_tests_apply_per_element_inside_aggregates_and_sumproduct() {
    let at = |f: &str| eval(MIXED, f);
    assert_eq!(at("=SUM(--ISERROR(A1:A5))"), "2");
    assert_eq!(at("=SUM(--ISNA(A1:A5))"), "1");
    assert_eq!(at("=SUMPRODUCT(--ISERROR(A1:A5))"), "2");
    assert_eq!(at("=SUMPRODUCT(--ISERR(A1:A5))"), "1");
    assert_eq!(at("=SUMPRODUCT(--ISNUMBER(A1:A5))"), "1");
    assert_eq!(at("=SUMPRODUCT(--ISBLANK(A1:A5))"), "1");
    assert_eq!(
        at("=SUMPRODUCT(--ISERROR(A1:A5/1))"),
        "3",
        "A2, A3 text, A5"
    );
    assert_eq!(at("=SUMPRODUCT(--ISERROR(1/A1:A5))"), "4");
    assert_eq!(at("=SUMPRODUCT(ISERROR(A1:A5)*1)"), "2");
    assert_eq!(at("=COUNT(IF(ISERROR(A1:A5),A1:A5))"), "0");
    assert_eq!(at("=OR(ISERROR(A1:A5))"), "TRUE");
    assert_eq!(at("=AND(ISERROR(A1:A5))"), "FALSE");
    assert_eq!(at("=SUM(IF(ISNUMBER(A1:A5),A1:A5,0))"), "1");
}

#[test]
fn n_lifts_over_arrays() {
    let cells = &[("A1", "5"), ("A2", "!#N/A"), ("A3", "x"), ("A4", "TRUE")];
    assert_eq!(column(cells, "=N(A1:A4)", 4), ["5", "#N/A", "0", "1"]);
    assert_eq!(eval(cells, "=SUM(N(A3:A4))"), "1");
    assert_eq!(eval(cells, "=SUMPRODUCT(N(A3:A4))"), "1");
    assert_eq!(eval(cells, "=N(A1)"), "5");
    assert_eq!(eval(cells, "=N(A2)"), "#N/A");
    assert_eq!(eval(cells, "=N(\"x\")"), "0");
}

#[test]
fn exact_is_a_case_sensitive_text_match() {
    let cells = &[
        ("A1", "Hello"),
        ("A2", "hello"),
        ("A3", "1"),
        ("A4", "!#N/A"),
    ];
    let at = |f: &str| eval(cells, f);
    assert_eq!(at("=EXACT(\"a\",\"a\")"), "TRUE");
    assert_eq!(at("=EXACT(\"a\",\"A\")"), "FALSE");
    assert_eq!(at("=EXACT(A1,A2)"), "FALSE");
    assert_eq!(at("=EXACT(A1,\"Hello\")"), "TRUE");
    assert_eq!(at("=EXACT(\"a \",\"a\")"), "FALSE", "spaces count");
    assert_eq!(at("=EXACT(A3,1)"), "TRUE", "a number is its text");
    assert_eq!(at("=EXACT(1,\"1.0\")"), "FALSE");
    assert_eq!(at("=EXACT(TRUE,\"TRUE\")"), "TRUE");
    assert_eq!(at("=EXACT(A5,\"\")"), "TRUE", "an empty cell is empty text");
    assert_eq!(at("=EXACT(A4,\"a\")"), "#N/A");
    assert_eq!(at("=IFERROR(EXACT(A4,\"a\"),\"e\")"), "e");
    assert_eq!(
        column(cells, "=EXACT(A1:A3,\"hello\")", 3),
        ["FALSE", "TRUE", "FALSE"]
    );
    assert_eq!(
        column(cells, "=EXACT(A1:A3,A2:A4)", 3),
        ["FALSE", "FALSE", "#N/A"]
    );
    assert_eq!(at("=SUMPRODUCT(--EXACT(A1:A3,\"hello\"))"), "1");
}

#[test]
fn xor_counts_true_values_and_is_odd() {
    let cells = &[
        ("A1", "1"),
        ("A2", "0"),
        ("A3", "TRUE"),
        ("A4", "x"),
        ("B1", "!#N/A"),
        ("B2", "y"),
        ("B3", "z"),
    ];
    let at = |f: &str| eval(cells, f);
    assert_eq!(at("=XOR(TRUE,FALSE)"), "TRUE");
    assert_eq!(at("=XOR(TRUE,TRUE)"), "FALSE");
    assert_eq!(at("=XOR(FALSE,FALSE)"), "FALSE");
    assert_eq!(at("=XOR(1,1,1)"), "TRUE");
    assert_eq!(at("=XOR(1>0,2>1,3>2)"), "TRUE");
    assert_eq!(at("=XOR(A1:A3)"), "FALSE", "1, 0 and TRUE: two are true");
    assert_eq!(at("=XOR(A1:A2)"), "TRUE");
    assert_eq!(at("=XOR(A1:A4)"), "FALSE", "text in a range is skipped");
    assert_eq!(at("=XOR(A1,A2)"), "TRUE");
    assert_eq!(at("=XOR(A1:A2,TRUE)"), "FALSE");
    assert_eq!(at("=XOR(\"a\")"), "#VALUE!");
    assert_eq!(at("=XOR(B2:B3)"), "#VALUE!", "no logical value at all");
    assert_eq!(at("=XOR(B1,TRUE)"), "#N/A");
    assert_eq!(at("=XOR(A1:A2>0,TRUE)"), "FALSE");
    assert_eq!(at("=XOR(A1:A2>0)"), "TRUE", "an array of comparisons");
    assert_eq!(at("=IF(XOR(A1>0,A2>0),\"one\",\"no\")"), "one");
}

/// B1:B6 = TRUE, FALSE, TRUE, 1, "TRUE" (text), empty; C = 10, 20, 30, 40, 50, 60.
const FLAGS: &[(&str, &str)] = &[
    ("B1", "TRUE"),
    ("B2", "FALSE"),
    ("B3", "TRUE"),
    ("B4", "1"),
    ("B5", "TRUE "),
    ("C1", "10"),
    ("C2", "20"),
    ("C3", "30"),
    ("C4", "40"),
    ("C5", "50"),
    ("C6", "60"),
];

#[test]
fn logical_criteria_compare_with_logicals_only() {
    let at = |f: &str| eval(FLAGS, f);
    assert_eq!(at("=COUNTIF(B1:B6,TRUE)"), "2");
    assert_eq!(at("=COUNTIF(B1:B6,FALSE)"), "1");
    assert_eq!(at("=COUNTIF(B1:B6,\"TRUE\")"), "2");
    assert_eq!(at("=COUNTIF(B1:B6,\"=true\")"), "2");
    assert_eq!(at("=COUNTIF(B1:B6,\">FALSE\")"), "2");
    assert_eq!(at("=COUNTIF(B1:B6,\">TRUE\")"), "0");
    assert_eq!(at("=COUNTIF(B1:B6,\"<TRUE\")"), "1");
    assert_eq!(at("=COUNTIF(B1:B6,\"<FALSE\")"), "0");
    assert_eq!(at("=COUNTIF(B1:B6,\">=TRUE\")"), "2");
    assert_eq!(at("=COUNTIF(B1:B6,\">=FALSE\")"), "3");
    assert_eq!(at("=COUNTIF(B1:B6,\"<=TRUE\")"), "3");
    assert_eq!(at("=COUNTIF(B1:B6,\"<=FALSE\")"), "1");
    assert_eq!(
        at("=COUNTIF(B1:B6,\"<>TRUE\")"),
        "4",
        "FALSE, 1, text and the empty cell"
    );
    assert_eq!(at("=COUNTIF(B1:B6,\"<>FALSE\")"), "5");
    // Numbers and text never meet a logical criterion; logicals never meet a number one.
    assert_eq!(at("=COUNTIF(B1:B6,\">0\")"), "1");
    assert_eq!(at("=COUNTIF(B1:B6,1)"), "1");
    assert_eq!(at("=COUNTIF(B1:B6,\"<2\")"), "1");
}

#[test]
fn logical_criteria_in_the_other_criteria_functions() {
    let at = |f: &str| eval(FLAGS, f);
    assert_eq!(at("=SUMIF(B1:B6,TRUE,C1:C6)"), "40");
    assert_eq!(at("=SUMIF(B1:B6,\">FALSE\",C1:C6)"), "40");
    assert_eq!(at("=SUMIF(B1:B6,\"<TRUE\",C1:C6)"), "20");
    assert_eq!(at("=SUMIF(B1:B6,\">=FALSE\",C1:C6)"), "60");
    assert_eq!(at("=SUMIFS(C1:C6,B1:B6,\">FALSE\",C1:C6,\">10\")"), "30");
    assert_eq!(at("=COUNTIFS(B1:B6,\">=FALSE\",C1:C6,\">=20\")"), "2");
    assert_eq!(at("=AVERAGEIF(B1:B6,\">FALSE\",C1:C6)"), "20");
    assert_eq!(at("=AVERAGEIFS(C1:C6,B1:B6,\"<=TRUE\")"), "20");
    assert_eq!(at("=AVERAGEIF(B1:B6,\">TRUE\",C1:C6)"), "#DIV/0!");
    assert_eq!(at("=MAXIFS(C1:C6,B1:B6,TRUE)"), "30");
    assert_eq!(at("=MINIFS(C1:C6,B1:B6,TRUE)"), "10");
    assert_eq!(at("=MAXIFS(C1:C6,B1:B6,\">=FALSE\")"), "30");
    assert_eq!(at("=MINIFS(C1:C6,B1:B6,\"<=TRUE\")"), "10");
    assert_eq!(at("=MINIFS(C1:C6,B1:B6,\">FALSE\",C1:C6,\">10\")"), "30");
    assert_eq!(at("=MAXIFS(C1:C6,B1:B6,\">TRUE\")"), "0", "no match is 0");
    assert_eq!(at("=MAXIFS(C1:C6,B1:B6,\"<>TRUE\")"), "60");
    assert_eq!(
        at("=MINIFS(C1:C6,C1:C6,\">25\")"),
        "30",
        "number criteria too"
    );
}

#[test]
fn the_new_functions_save_a_logical_result_and_spill() {
    let g = grid(&[
        ("A1", "1"),
        ("A2", "!#N/A"),
        ("C1", "=ISERROR(A1:A2)"),
        ("D1", "=XOR(TRUE,FALSE)"),
        ("D2", "=EXACT(\"a\",\"A\")"),
    ]);
    assert_eq!(show(&g, "C1"), "FALSE");
    assert_eq!(show(&g, "C2"), "TRUE");
    assert_eq!(show(&g, "D1"), "TRUE");
    assert_eq!(show(&g, "D2"), "FALSE");
    assert!(matches!(g.cells.get(&(2, 3)), Some(CellEntry::Bool(true))));
}

#[test]
fn a_range_with_one_number_is_no_number() {
    use crate::evaluator::try_formula::check;
    let cells = &[("A1", "46022"), ("A3", "46023"), ("B1", "x"), ("B2", "2")];
    check(
        cells,
        &[
            ("=EDATE(A1:A2,1)", "#VALUE! ??"),
            ("=EOMONTH(A1:A2,0)", "#VALUE! ??"),
            ("=EOMONTH(C1:C2,0)", "#VALUE! ??"),
            ("=DAYS(A3,A1:A2)", "#VALUE! ??"),
            ("=DATE(2026,B1:B2,1)", "#VALUE! ??"),
            ("=WEEKNUM(A1:A2)", "#VALUE! ??"),
            ("=DATEDIF(A1:A2,A3,\"d\")", "#VALUE! ??"),
            // One cell written as a range.
            ("=EDATE(A1:A1,1)", "46053"),
            ("=DAYS(A3:A3,$A$1:$A$1)", "1"),
            ("=DATE(2026,B2:B2,1)", "46054"),
            ("=WEEKNUM(B1:B1)", "#VALUE! ?"),
        ],
    );
}

/// Asserts the values of formulas over `cells`; all that are wrong are named at once.
fn all(cells: &[(&str, &str)], wants: &[(&str, &str)]) {
    let wrong: Vec<String> = wants
        .iter()
        .map(|(f, want)| (f, eval(cells, f), want))
        .filter(|(_, got, want)| got != *want)
        .map(|(f, got, want)| format!("{f}: {got}, not {want}"))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The answers are those that public workbooks have saved.
#[test]
fn an_empty_cell_an_empty_text_and_an_equals_sign_are_three_criteria() {
    // A1 and A6 are empty, A2 is the empty text of a formula.
    let cells = &[
        ("A2", "=\"\""),
        ("A3", "0"),
        ("A4", "x"),
        ("A5", "7"),
        ("B1", "1"),
        ("B2", "10"),
        ("B3", "100"),
        ("B4", "1000"),
        ("B5", "10000"),
        ("B6", "100000"),
    ];
    all(
        cells,
        &[
            // An empty cell counts as 0, which no empty cell equals.
            ("=COUNTIF(A1:A6,C1)", "1"),
            ("=COUNTIFS(A1:A6,C1)", "1"),
            ("=SUMIF(A1:A6,C1,B1:B6)", "100"),
            ("=SUMIFS(B1:B6,A1:A6,C1)", "100"),
            ("=AVERAGEIF(A1:A6,C1,B1:B6)", "100"),
            ("=AVERAGEIFS(B1:B6,A1:A6,C1)", "100"),
            ("=MAXIFS(B1:B6,A1:A6,C1)", "100"),
            ("=MINIFS(B1:B6,A1:A6,C1)", "100"),
            ("=COUNTIF(A1,C1)", "0"),
            ("=SUMIFS(B1:B2,A1:A2,C1)", "0"),
            // An empty text finds empty cells and empty texts.
            ("=SUMIFS(B1:B6,A1:A6,\"\")", "100011"),
            ("=SUMIFS(B1:B6,A1:A6,A2)", "100011"),
            ("=COUNTIF(A1:A6,\"\")", "3"),
            // "=" finds empty cells only, "<>" all others.
            ("=SUMIFS(B1:B6,A1:A6,\"=\")", "100001"),
            ("=COUNTIF(A1:A6,\"=\")", "2"),
            ("=COUNTIF(A1:A6,\"<>\")", "4"),
            ("=SUMIFS(B1:B6,A1:A6,\"<>\")", "11110"),
            ("=AVERAGEIFS(B1:B2,A1:A2,\"<>\")", "10"),
            ("=MAXIFS(B1:B6,A1:A6,\"=\")", "100000"),
            ("=MINIFS(B1:B6,A1:A6,\"<>\")", "10"),
            ("=COUNTIF(A2,\"<=\")", "0"),
            ("=COUNTIF(A2,\">=\")", "0"),
            ("=COUNTIF(A1,\">=\")", "0"),
            // Rows below the last used one are empty.
            ("=COUNTIF(A1:A10,\"\")", "7"),
            ("=COUNTIFS(A1:A10,\"\",B1:B10,\"=\")", "4"),
            ("=COUNTIF(D8:E9,\"\")", "4"),
            ("=SUMIF(D8:D13,\"=\",B1:B6)", "111111"),
            // Not touched by it.
            ("=COUNTIF(A1:A6,\"*\")", "2"),
            ("=COUNTIF(A1:A6,0)", "1"),
            ("=COUNTIF(A1:A6,\"<>x\")", "5"),
            // What an order beside a sign without a value makes of a text is not known.
            ("=COUNTIF(A4,\">=\")", "-"),
        ],
    );
}
#[test]
fn an_empty_cell_that_a_lookup_finds_counts_as_false() {
    let cells = &[("A1", "a"), ("A2", "b"), ("B2", "5"), ("C1", "1")];
    all(
        cells,
        &[
            ("=AND(TRUE,VLOOKUP(\"a\",A1:B2,2,FALSE))", "FALSE"),
            ("=AND(VLOOKUP(\"a\",A1:B2,2,FALSE))", "FALSE"),
            ("=AND(TRUE,VLOOKUP(\"b\",A1:B2,2,FALSE))", "TRUE"),
            ("=OR(VLOOKUP(\"a\",A1:B2,2,FALSE))", "FALSE"),
            ("=XOR(TRUE,VLOOKUP(\"a\",A1:B2,2,FALSE))", "TRUE"),
            ("=NOT(VLOOKUP(\"a\",A1:B2,2,FALSE))", "TRUE"),
            ("=IF(VLOOKUP(\"a\",A1:B2,2,FALSE),1,2)", "2"),
            ("=SUM(3,VLOOKUP(\"a\",A1:B2,2,FALSE))", "3"),
            ("=VLOOKUP(\"a\",A1:B2,2,FALSE)&\"x\"", "x"),
            // Whether it is a number to these is not known.
            ("=AVERAGE(10,VLOOKUP(\"a\",A1:B2,2,FALSE))", "-"),
            ("=MIN(10,VLOOKUP(\"a\",A1:B2,2,FALSE))", "-"),
            ("=COUNT(10,VLOOKUP(\"a\",A1:B2,2,FALSE))", "-"),
            // A cell that is referred to is left out while it is empty.
            ("=AND(TRUE,B1)", "TRUE"),
            ("=AND(TRUE,INDEX(B1:B2,1))", "TRUE"),
        ],
    );
}
#[test]
fn months_from_a_date_that_is_empty() {
    all(
        &[],
        &[
            ("=EDATE(A1,1)", "31"),
            ("=EDATE(A1,0)", "0"),
            ("=EDATE(0,12)", "366"),
            ("=EOMONTH(A1,0)", "31"),
            ("=DAY(A1)", "0"),
            ("=MONTH(A1)", "1"),
            ("=YEAR(A1)", "1900"),
            ("=WEEKDAY(A1)", "7"),
            ("=EDATE(DATE(2026,1,31),1)-DATE(2026,2,28)", "0"),
            // February 1900 has a day too many in the calendar of spreadsheets.
            ("=EOMONTH(A1,1)", "-"),
            ("=EDATE(31,1)", "-"),
            ("=WEEKNUM(A1)", "-"),
        ],
    );
}
#[test]
fn errors_that_are_typed_are_counted_as_errors() {
    all(
        &[],
        &[
            ("=COUNT(2,\"A\",\"\",#REF!,#DIV/0!)", "1"),
            ("=COUNTA(2,\"A\",\"\",#REF!,#DIV/0!)", "5"),
            ("=COUNT(#N/A)", "0"),
            ("=COUNTA(#N/A)", "1"),
            ("=COUNT(#N/A+1,3)", "1"),
            ("=COUNT(1/0,3)", "1"),
            ("=COUNT(NOSUCHFN(1),3)", "-"),
            ("=SUM(1,#N/A)", "#N/A"),
        ],
    );
}

/// 17816 is 11 October 1952 in a workbook that counts from 1904, and 16354 in the 1900 system.
#[test]
fn a_workbook_that_counts_its_days_from_1904() {
    let of = |formula: &str, date1904: bool| {
        let mut g = SheetGrid::named("S");
        g.date1904 = date1904;
        g.set_number(1, 1, 17816.607951388887);
        g.set_text(2, 1, "1952-10-11".into());
        g.set_formula(1, 26, formula.to_string(), None);
        g.evaluate_all();
        show(&g, "Z1")
    };
    let wants = [
        (
            "=TEXT(A1,\"dddd d-m-yyyy h:mm\")",
            "Saturday 11-10-1952 14:35",
        ),
        ("=YEAR(A1)", "1952"),
        ("=MONTH(A1)", "10"),
        ("=DAY(A1)", "11"),
        ("=WEEKDAY(A1)", "7"),
        ("=DATE(1952,10,11)", "17816"),
        ("=DATE(1904,1,1)", "0"),
        ("=DATE(1903,12,31)", "-"),
        ("=YEAR(-1)", "-"),
        ("=TEXT(-1,\"yyyy\")", "-"),
        ("=EDATE(A1,1)-DATE(1952,11,11)", "0"),
        ("=EOMONTH(A1,0)-DATE(1952,10,31)", "0"),
        ("=EDATE(0,1)", "31"),
        ("=EOMONTH(0,1)", "59"),
        ("=DATEDIF(A1,DATE(1953,10,11),\"Y\")", "1"),
        ("=DAYS(A1,\"1952-10-01\")", "10"),
        ("=NETWORKDAYS(A1,A1+2)", "1"),
        ("=NETWORKDAYS(A1,A1+2,A1+2)", "0"),
        ("=VALUE(\"1952-10-11\")", "17816"),
        ("=WORKDAY(A1,1)-DATE(1952,10,13)", "0"),
        ("=WORKDAY(DATE(1952,10,13),0)", "17818"),
        (
            "=WORKDAY.INTL(A1,-1,1,DATE(1952,10,10))-DATE(1952,10,9)",
            "0",
        ),
        ("=WORKDAY(DATE(1904,1,4),-3)", "-"),
        ("=NETWORKDAYS.INTL(A1,\"1952-10-13\",1)", "1"),
        ("=ISOWEEKNUM(DATE(1952,1,1))", "1"),
        ("=YEARFRAC(DATE(1952,1,1),DATE(1953,1,1),1)", "1"),
        ("=A2+1", "17817"),
        ("=COUNTIF(A1,\">=1952-10-11\")", "1"),
        ("=COUNTIF(A1,\"<1952-10-11\")", "0"),
        ("=COUNTIF(A2,\"1952/10/11\")", "1"),
        ("=YEAR(\"1952-10-11\")", "1952"),
    ];
    let wrong: Vec<String> = wants
        .iter()
        .map(|(f, want)| (f, of(f, true), want))
        .filter(|(_, got, want)| got != *want)
        .map(|(f, got, want)| format!("{f}: {got}, not {want}"))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(of("=YEAR(A1)", false), "1948");
    assert_eq!(of("=DATE(1948,10,10)", false), "17816");
}
