//! `XLOOKUP` / `XMATCH` against the examples of Microsoft's documentation of both functions
//! (country codes, employee records, a tax-bracket table, product names), and the lookups
//! the financial statements rely on (`INDEX`/`MATCH` with each type, approximate
//! `VLOOKUP`/`HLOOKUP`, `IFNA`).

use super::super::super::{evaluate_formula_result, SheetGrid, Val};
use super::{x_find, Line, MatchMode, SearchMode};

type R = Result<Val, Option<&'static str>>;

fn eval(f: &str, g: &mut SheetGrid) -> R {
    evaluate_formula_result(f, g)
}

fn num(n: f64) -> R {
    Ok(Val::Num(n))
}

fn text(t: &str) -> R {
    Ok(Val::Text(t.into()))
}

/// Column `col` from row `top` down.
fn column(g: &mut SheetGrid, col: usize, top: usize, vals: &[Val]) {
    for (i, v) in vals.iter().enumerate() {
        match v {
            Val::Num(n) => g.set_number(top + i, col, *n),
            Val::Text(t) => g.set_text(top + i, col, t.clone()),
            Val::Bool(b) => g.set_bool(top + i, col, *b),
            Val::Empty => {}
        }
    }
}

fn t(s: &str) -> Val {
    Val::Text(s.into())
}

fn n(x: f64) -> Val {
    Val::Num(x)
}

/// Countries in A2:A6, dialling codes in B2:B6, capitals in C2:C6.
fn countries() -> SheetGrid {
    let mut g = SheetGrid::new();
    column(
        &mut g,
        1,
        2,
        &[
            t("China"),
            t("India"),
            t("United States"),
            t("Indonesia"),
            t("Brazil"),
        ],
    );
    column(&mut g, 2, 2, &[n(86.0), n(91.0), n(1.0), n(62.0), n(55.0)]);
    column(
        &mut g,
        3,
        2,
        &[
            t("Beijing"),
            t("New Delhi"),
            t("Washington"),
            t("Jakarta"),
            t("Brasília"),
        ],
    );
    g
}

/// Tax brackets: rates in A2:A7, income ceilings in B2:B7 (ascending).
fn brackets() -> SheetGrid {
    let mut g = SheetGrid::new();
    column(
        &mut g,
        1,
        2,
        &[n(0.10), n(0.12), n(0.22), n(0.24), n(0.32), n(0.35)],
    );
    column(
        &mut g,
        2,
        2,
        &[
            n(9_700.0),
            n(39_475.0),
            n(84_200.0),
            n(160_725.0),
            n(204_100.0),
            n(510_300.0),
        ],
    );
    g
}

#[test]
fn exact_match_finds_text_without_regard_to_case() {
    let mut g = countries();
    assert_eq!(eval("=XLOOKUP(\"Brazil\",A2:A6,B2:B6)", &mut g), num(55.0));
    assert_eq!(
        eval("=XLOOKUP(\"INDIA\",A2:A6,C2:C6)", &mut g),
        text("New Delhi")
    );
    assert_eq!(
        eval("=_xlfn.XLOOKUP(\"china\",A2:A6,B2:B6)", &mut g),
        num(86.0)
    );
    assert_eq!(
        eval("=XLOOKUP(62,B2:B6,A2:A6)", &mut g),
        text("Indonesia"),
        "a number finds a number"
    );
    assert_eq!(
        eval("=XLOOKUP(\"Ind*\",A2:A6,B2:B6)", &mut g),
        Err(Some("#N/A")),
        "match_mode 0 reads * as a character"
    );
}

#[test]
fn numbers_and_texts_never_match_each_other() {
    let mut g = SheetGrid::new();
    column(&mut g, 1, 1, &[t("1"), n(1.0), t("2")]);
    column(
        &mut g,
        2,
        1,
        &[t("text one"), t("number one"), t("text two")],
    );
    assert_eq!(eval("=XLOOKUP(1,A1:A3,B1:B3)", &mut g), text("number one"));
    assert_eq!(
        eval("=XLOOKUP(\"1\",A1:A3,B1:B3)", &mut g),
        text("text one")
    );
    assert_eq!(eval("=XLOOKUP(2,A1:A3,B1:B3)", &mut g), Err(Some("#N/A")));
    assert_eq!(eval("=XMATCH(\"2\",A1:A3)", &mut g), num(3.0));
    assert_eq!(eval("=XMATCH(2,A1:A3,1)", &mut g), Err(Some("#N/A")));
}

#[test]
fn not_found_is_na_unless_if_not_found_is_given() {
    let mut g = countries();
    g.set_text(1, 5, "Japan".into());
    assert_eq!(eval("=XLOOKUP(E1,A2:A6,B2:B6)", &mut g), Err(Some("#N/A")));
    assert_eq!(
        eval("=XLOOKUP(E1,A2:A6,B2:B6,\"ID not found\")", &mut g),
        text("ID not found")
    );
    assert_eq!(eval("=XLOOKUP(E1,A2:A6,B2:B6,0)", &mut g), num(0.0));
    assert_eq!(eval("=XLOOKUP(E1,A2:A6,B2:B6,C2)", &mut g), text("Beijing"));
    assert_eq!(
        eval("=XLOOKUP(E1,A2:A6,B2:B6,,0)", &mut g),
        Err(Some("#N/A")),
        "an omitted if_not_found is not given"
    );
    assert_eq!(
        eval("=XLOOKUP(\"Brazil\",A2:A6,B2:B6,\"none\")", &mut g),
        num(55.0)
    );
    assert_eq!(eval("=IFNA(XLOOKUP(E1,A2:A6,B2:B6),-1)", &mut g), num(-1.0));
    assert_eq!(eval("=IFERROR(XMATCH(E1,A2:A6),\"-\")", &mut g), text("-"));
    assert_eq!(eval("=XMATCH(E1,A2:A6)", &mut g), Err(Some("#N/A")));
}

#[test]
fn arrays_of_different_sizes_and_bad_modes_are_value_errors() {
    let mut g = countries();
    let v = Err(Some("#VALUE!"));
    assert_eq!(eval("=XLOOKUP(\"India\",A2:A6,B2:B5)", &mut g), v);
    assert_eq!(eval("=XLOOKUP(\"India\",A2:A6,B1:B6)", &mut g), v);
    assert_eq!(
        eval("=XLOOKUP(\"India\",A2:B6,C2:C6)", &mut g),
        v,
        "2-D lookup"
    );
    assert_eq!(eval("=XLOOKUP(\"India\",A2:A6,B2:B6,,3)", &mut g), v);
    assert_eq!(eval("=XLOOKUP(\"India\",A2:A6,B2:B6,,0,0)", &mut g), v);
    assert_eq!(eval("=XMATCH(\"India\",A2:A6,0,3)", &mut g), v);
    assert_eq!(
        eval("=XMATCH(\"In*\",A2:A6,2,2)", &mut g),
        v,
        "wildcards are linear"
    );
    assert_eq!(
        eval("=IFERROR(XLOOKUP(\"India\",A2:A6,B2:B5),\"size\")", &mut g),
        text("size")
    );
    assert_eq!(
        eval("=IFNA(XLOOKUP(\"India\",A2:A6,B2:B5),\"na\")", &mut g),
        v,
        "IFNA lets #VALUE! through"
    );
}

#[test]
fn a_return_block_of_several_columns_gives_the_first_cell_of_the_row() {
    // Employee ID → name and department (Microsoft's example, C5:D14 returned whole).
    let mut g = SheetGrid::new();
    column(&mut g, 2, 5, &[n(4390.0), n(8604.0), n(8331.0)]);
    column(
        &mut g,
        3,
        5,
        &[t("Ned Lanning"), t("Margo Hendrix"), t("Dianne Pugh")],
    );
    column(&mut g, 4, 5, &[t("Marketing"), t("Sales"), t("Finance")]);
    g.set_number(2, 2, 8604.0);
    assert_eq!(
        eval("=XLOOKUP(B2,B5:B7,C5:D7)", &mut g),
        text("Margo Hendrix")
    );
    assert_eq!(eval("=XLOOKUP(B2,B5:B7,D5:D7)", &mut g), text("Sales"));
    assert_eq!(
        eval("=LEN(XLOOKUP(B2,B5:B7,C5:D7))", &mut g),
        num(13.0),
        "LEN lifts over the returned row (F-x-spill3); its first element is the value"
    );
    assert_eq!(eval("=SUM(XLOOKUP(B2,B5:B7,B5:B7))", &mut g), num(8604.0));
}

#[test]
fn a_lookup_row_returns_from_the_matching_column() {
    // Months across row 1, revenue in row 2 and cost in row 3.
    let mut g = SheetGrid::new();
    for (i, (m, r, c)) in [("T1", 100.0, 60.0), ("T2", 120.0, 70.0), ("T3", 90.0, 50.0)]
        .iter()
        .enumerate()
    {
        g.set_text(1, i + 2, m.to_string());
        g.set_number(2, i + 2, *r);
        g.set_number(3, i + 2, *c);
    }
    assert_eq!(eval("=XLOOKUP(\"t2\",B1:D1,B2:D2)", &mut g), num(120.0));
    assert_eq!(eval("=XLOOKUP(\"T3\",B1:D1,B3:D3)", &mut g), num(50.0));
    assert_eq!(eval("=XLOOKUP(\"T3\",B1:D1,B2:D3)", &mut g), num(90.0));
    assert_eq!(eval("=XMATCH(\"T3\",B1:D1)", &mut g), num(3.0));
    assert_eq!(
        eval("=XLOOKUP(\"T3\",B1:D1,B2:C2)", &mut g),
        Err(Some("#VALUE!"))
    );
}

#[test]
fn match_modes_minus_one_and_one_take_the_next_value() {
    let mut g = brackets();
    // Income 46,523: the next larger ceiling is 84,200 (22%), the next smaller 39,475 (12%).
    g.set_number(1, 5, 46_523.0);
    assert_eq!(eval("=XLOOKUP(E1,B2:B7,A2:A7,0,1,1)", &mut g), num(0.22));
    assert_eq!(eval("=XLOOKUP(E1,B2:B7,A2:A7,0,-1)", &mut g), num(0.12));
    assert_eq!(eval("=XLOOKUP(E1,B2:B7,A2:A7)", &mut g), Err(Some("#N/A")));
    assert_eq!(
        eval("=XLOOKUP(39475,B2:B7,A2:A7,0,-1)", &mut g),
        num(0.12),
        "an equal value wins"
    );
    assert_eq!(
        eval("=XLOOKUP(5,B2:B7,A2:A7,\"low\",-1)", &mut g),
        text("low")
    );
    assert_eq!(
        eval("=XLOOKUP(600000,B2:B7,A2:A7,\"high\",1)", &mut g),
        text("high")
    );
    assert_eq!(eval("=XMATCH(46523,B2:B7,1)", &mut g), num(3.0));
    assert_eq!(eval("=XMATCH(46523,B2:B7,-1)", &mut g), num(2.0));
}

#[test]
fn next_value_modes_need_no_sorted_list() {
    let mut g = SheetGrid::new();
    column(&mut g, 1, 1, &[n(50.0), n(10.0), n(40.0), n(20.0), n(30.0)]);
    column(&mut g, 2, 1, &[t("a"), t("b"), t("c"), t("d"), t("e")]);
    assert_eq!(eval("=XLOOKUP(25,A1:A5,B1:B5,,-1)", &mut g), text("d"));
    assert_eq!(eval("=XLOOKUP(25,A1:A5,B1:B5,,1)", &mut g), text("e"));
    assert_eq!(eval("=XLOOKUP(45,A1:A5,B1:B5,,1)", &mut g), text("a"));
    // Texts by collation, without case.
    let mut g = SheetGrid::new();
    column(&mut g, 1, 1, &[t("pear"), t("Apple"), t("fig")]);
    assert_eq!(eval("=XMATCH(\"banana\",A1:A3,1)", &mut g), num(3.0));
    assert_eq!(eval("=XMATCH(\"banana\",A1:A3,-1)", &mut g), num(2.0));
}

#[test]
fn search_mode_minus_one_finds_the_last_match() {
    // Sales log: the latest price of a product.
    let mut g = SheetGrid::new();
    column(&mut g, 1, 1, &[t("Pen"), t("Ink"), t("pen"), t("Ink")]);
    column(&mut g, 2, 1, &[n(5.0), n(9.0), n(6.0), n(11.0)]);
    assert_eq!(eval("=XLOOKUP(\"Pen\",A1:A4,B1:B4)", &mut g), num(5.0));
    assert_eq!(
        eval("=XLOOKUP(\"Pen\",A1:A4,B1:B4,,0,-1)", &mut g),
        num(6.0)
    );
    assert_eq!(
        eval("=XLOOKUP(\"Ink\",A1:A4,B1:B4,,,-1)", &mut g),
        num(11.0)
    );
    assert_eq!(eval("=XMATCH(\"ink\",A1:A4,0,-1)", &mut g), num(4.0));
    assert_eq!(eval("=XMATCH(\"ink\",A1:A4,0,1)", &mut g), num(2.0));
}

#[test]
fn binary_search_ascending_and_descending() {
    let mut g = brackets();
    assert_eq!(eval("=XLOOKUP(84200,B2:B7,A2:A7,,0,2)", &mut g), num(0.22));
    assert_eq!(
        eval("=XLOOKUP(84201,B2:B7,A2:A7,,0,2)", &mut g),
        Err(Some("#N/A"))
    );
    assert_eq!(
        eval("=XLOOKUP(100000,B2:B7,A2:A7,,-1,2)", &mut g),
        num(0.22)
    );
    assert_eq!(eval("=XLOOKUP(100000,B2:B7,A2:A7,,1,2)", &mut g), num(0.24));
    assert_eq!(
        eval("=XLOOKUP(1,B2:B7,A2:A7,\"-\",-1,2)", &mut g),
        text("-")
    );
    assert_eq!(eval("=XMATCH(510300,B2:B7,0,2)", &mut g), num(6.0));
    // Descending: the same ceilings from the top.
    let mut g = SheetGrid::new();
    column(&mut g, 1, 1, &[n(500.0), n(200.0), n(100.0), n(50.0)]);
    assert_eq!(eval("=XMATCH(100,A1:A4,0,-2)", &mut g), num(3.0));
    assert_eq!(eval("=XMATCH(150,A1:A4,-1,-2)", &mut g), num(3.0));
    assert_eq!(eval("=XMATCH(150,A1:A4,1,-2)", &mut g), num(2.0));
    assert_eq!(eval("=XMATCH(600,A1:A4,1,-2)", &mut g), Err(Some("#N/A")));
    assert_eq!(eval("=XMATCH(10,A1:A4,-1,-2)", &mut g), Err(Some("#N/A")));
}

#[test]
fn binary_search_trusts_the_order() {
    // Unsorted data: a linear search finds 7, a binary one halves past it, as Excel does.
    let mut g = SheetGrid::new();
    column(&mut g, 1, 1, &[n(9.0), n(7.0), n(1.0), n(3.0), n(5.0)]);
    assert_eq!(eval("=XMATCH(7,A1:A5)", &mut g), num(2.0));
    assert_eq!(eval("=XMATCH(7,A1:A5,0,2)", &mut g), Err(Some("#N/A")));
    // Texts sort without case; empty cells and numbers are left out of a text search.
    let mut g = SheetGrid::new();
    column(
        &mut g,
        1,
        1,
        &[n(1.0), t("apple"), t("Banana"), Val::Empty, t("cherry")],
    );
    assert_eq!(eval("=XMATCH(\"CHERRY\",A1:A5,0,2)", &mut g), num(5.0));
    assert_eq!(eval("=XMATCH(\"blueberry\",A1:A5,-1,2)", &mut g), num(3.0));
    assert_eq!(eval("=XMATCH(\"blueberry\",A1:A5,1,2)", &mut g), num(5.0));
}

#[test]
fn wildcards_in_match_mode_two() {
    let mut g = SheetGrid::new();
    column(
        &mut g,
        1,
        1,
        &[
            t("Apple"),
            t("Grape"),
            t("Banana"),
            t("Grapefruit"),
            t("Pear*"),
            t("Pearl"),
        ],
    );
    assert_eq!(eval("=XMATCH(\"gra*\",A1:A6,2)", &mut g), num(2.0));
    assert_eq!(eval("=XMATCH(\"gra*\",A1:A6,2,-1)", &mut g), num(4.0));
    assert_eq!(eval("=XMATCH(\"?pple\",A1:A6,2)", &mut g), num(1.0));
    assert_eq!(eval("=XMATCH(\"*fruit\",A1:A6,2)", &mut g), num(4.0));
    assert_eq!(
        eval("=XMATCH(\"pear~*\",A1:A6,2)", &mut g),
        num(5.0),
        "~ escapes *"
    );
    assert_eq!(eval("=XMATCH(\"pear?\",A1:A6,2)", &mut g), num(5.0));
    assert_eq!(
        eval("=XMATCH(\"pear~?\",A1:A6,2)", &mut g),
        Err(Some("#N/A"))
    );
    assert_eq!(
        eval("=XMATCH(\"pear*\",A1:A6,0)", &mut g),
        num(5.0),
        "mode 0: literal *"
    );
    assert_eq!(
        eval("=XLOOKUP(\"*an*\",A1:A6,A1:A6,\"?\",2)", &mut g),
        text("Banana")
    );
    assert_eq!(
        eval("=XMATCH(\"kiwi*\",A1:A6,2)", &mut g),
        Err(Some("#N/A"))
    );
}

#[test]
fn an_empty_lookup_value_finds_the_first_empty_cell() {
    let mut g = SheetGrid::new();
    column(&mut g, 1, 1, &[t("a"), Val::Empty, t("b")]);
    column(&mut g, 2, 1, &[n(1.0), n(2.0), n(3.0)]);
    assert_eq!(eval("=XLOOKUP(D1,A1:A3,B1:B3)", &mut g), num(2.0));
    assert_eq!(eval("=XMATCH(D1,A1:A3)", &mut g), num(2.0));
    // Past the used rows a whole column is empty.
    let mut g = SheetGrid::new();
    column(&mut g, 1, 1, &[t("a"), t("b")]);
    assert_eq!(eval("=XMATCH(D1,A:A)", &mut g), num(3.0));
    assert_eq!(eval("=XMATCH(D1,A1:A2)", &mut g), Err(Some("#N/A")));
    // An empty cell of the lookup column never matches 0, and an empty result reads as 0.
    let mut g = SheetGrid::new();
    column(&mut g, 1, 1, &[Val::Empty, n(0.0)]);
    g.set_number(3, 2, 1.0);
    assert_eq!(eval("=XMATCH(0,A1:A2)", &mut g), num(2.0));
    assert_eq!(eval("=XLOOKUP(0,A1:A2,B1:B2)", &mut g), Ok(Val::Empty));
}

#[test]
fn errors_propagate_and_error_cells_never_match() {
    let mut g = countries();
    g.set_error(3, 1, "#N/A"); // A3 (India) is an error now
    g.set_error(4, 2, "#DIV/0!"); // B4, the code of the United States
    assert_eq!(eval("=XLOOKUP(\"Brazil\",A2:A6,B2:B6)", &mut g), num(55.0));
    assert_eq!(eval("=XMATCH(\"Brazil\",A2:A6)", &mut g), num(5.0));
    assert_eq!(
        eval("=XLOOKUP(\"United States\",A2:A6,B2:B6)", &mut g),
        Err(Some("#DIV/0!")),
        "the error returned travels"
    );
    assert_eq!(
        eval("=XLOOKUP(A3,A2:A6,B2:B6,\"none\")", &mut g),
        Err(Some("#N/A")),
        "an error as lookup value travels, if_not_found or not"
    );
    assert_eq!(
        eval("=XLOOKUP(1/0,A2:A6,B2:B6)", &mut g),
        Err(Some("#DIV/0!"))
    );
    assert_eq!(eval("=MATCH(\"Brazil\",A2:A6,0)", &mut g), num(5.0));
    assert_eq!(
        eval("=VLOOKUP(\"Brazil\",A2:C6,3,FALSE)", &mut g),
        text("Brasília")
    );
}

#[test]
fn xlookup_over_another_sheet_in_a_workbook() {
    use super::super::super::evaluate_workbook;
    let mut cdkt = SheetGrid::named("CDKT");
    for (i, (code, v)) in [("110", 500.0), ("131", 320.0), ("331", 210.0)]
        .iter()
        .enumerate()
    {
        cdkt.set_text(i + 2, 1, code.to_string());
        cdkt.set_number(i + 2, 2, *v);
    }
    let mut bc = SheetGrid::named("Báo cáo");
    bc.set_text(1, 1, "131".into());
    bc.set_formula(
        1,
        2,
        "=XLOOKUP(A1,CDKT!$A$2:$A$4,CDKT!$B$2:$B$4,0)".into(),
        None,
    );
    bc.set_formula(2, 2, "=XLOOKUP(\"999\",CDKT!A:A,CDKT!B:B,0)".into(), None);
    bc.set_formula(3, 2, "=B1+XLOOKUP(\"331\",CDKT!A:A,CDKT!B:B)".into(), None);
    let mut sheets = [cdkt, bc];
    evaluate_workbook(&mut sheets);
    assert_eq!(sheets[1].formula_value(1, 2), Some(Val::Num(320.0)));
    assert_eq!(sheets[1].formula_value(2, 2), Some(Val::Num(0.0)));
    assert_eq!(sheets[1].formula_value(3, 2), Some(Val::Num(530.0)));
}

#[test]
fn x_find_modes_on_a_line() {
    let line = Line {
        vals: vec![Some(n(1.0)), None, Some(n(3.0)), Some(t("3")), Some(n(3.0))],
        len: 5,
    };
    let three = n(3.0);
    use MatchMode::*;
    use SearchMode::*;
    assert_eq!(x_find(&line, &three, Exact, First), Some(2));
    assert_eq!(x_find(&line, &three, Exact, Last), Some(4));
    assert_eq!(x_find(&line, &t("3"), Exact, First), Some(3));
    assert_eq!(x_find(&line, &n(2.0), OrSmaller, First), Some(0));
    assert_eq!(x_find(&line, &n(2.0), OrLarger, First), Some(2));
    assert_eq!(x_find(&line, &n(2.0), OrLarger, Last), Some(4));
    assert_eq!(x_find(&line, &n(2.0), Exact, Ascending), None);
    assert_eq!(x_find(&line, &n(0.0), OrSmaller, Ascending), None);
    assert_eq!(x_find(&line, &n(9.0), OrSmaller, Ascending), Some(4));
}

#[test]
fn the_older_lookups_with_each_match_type() {
    // MATCH(39,B2:B5,1) on 25,38,40,41 is 2; MATCH(41,…,0) is 4; MATCH(40,…,-1) needs a
    // descending list.
    let mut g = SheetGrid::new();
    column(
        &mut g,
        1,
        2,
        &[t("Bananas"), t("Oranges"), t("Apples"), t("Pears")],
    );
    column(&mut g, 2, 2, &[n(25.0), n(38.0), n(40.0), n(41.0)]);
    assert_eq!(eval("=MATCH(39,B2:B5,1)", &mut g), num(2.0));
    assert_eq!(eval("=MATCH(41,B2:B5,0)", &mut g), num(4.0));
    assert_eq!(eval("=MATCH(39,B2:B5)", &mut g), num(2.0));
    assert_eq!(
        eval("=MATCH(39,B2:B5,)", &mut g),
        Err(Some("#N/A")),
        "omitted is 0"
    );
    assert_eq!(eval("=MATCH(10,B2:B5,1)", &mut g), Err(Some("#N/A")));
    assert_eq!(eval("=MATCH(\"oranges\",A2:A5,0)", &mut g), num(2.0));
    let mut d = SheetGrid::new();
    column(&mut d, 1, 1, &[n(41.0), n(40.0), n(38.0), n(25.0)]);
    assert_eq!(eval("=MATCH(39,A1:A4,-1)", &mut d), num(2.0));
    assert_eq!(eval("=MATCH(50,A1:A4,-1)", &mut d), Err(Some("#N/A")));
    // INDEX/MATCH as the statements write it.
    assert_eq!(
        eval("=INDEX(A2:A5,MATCH(40,B2:B5,0))", &mut g),
        text("Apples")
    );
    // VLOOKUP / HLOOKUP approximate: the last row not above the value.
    let mut v = brackets();
    assert_eq!(eval("=VLOOKUP(50000,B2:B7,1,TRUE)", &mut v), num(39_475.0));
    assert_eq!(eval("=VLOOKUP(50000,B2:B7,1)", &mut v), num(39_475.0));
    assert_eq!(eval("=VLOOKUP(50000,B2:B7,1,)", &mut v), Err(Some("#N/A")));
    assert_eq!(eval("=VLOOKUP(1,B2:B7,1,TRUE)", &mut v), Err(Some("#N/A")));
    let mut h = SheetGrid::new();
    for (i, x) in [0.0, 1000.0, 5000.0].iter().enumerate() {
        h.set_number(1, i + 1, *x);
        h.set_number(2, i + 1, (i as f64 + 1.0) * 0.01);
    }
    assert_eq!(eval("=HLOOKUP(4999,A1:C2,2,TRUE)", &mut h), num(0.02));
    assert_eq!(eval("=HLOOKUP(5000,A1:C2,2)", &mut h), num(0.03));
}

#[test]
fn ifna_catches_only_na() {
    let mut g = SheetGrid::new();
    g.set_number(1, 1, 1.0);
    assert_eq!(
        eval("=IFNA(MATCH(2,A1:A1,0),\"none\")", &mut g),
        text("none")
    );
    assert_eq!(eval("=IFNA(1/0,5)", &mut g), Err(Some("#DIV/0!")));
    assert_eq!(eval("=IFNA(A1*3,5)", &mut g), num(3.0));
    assert_eq!(eval("=IFERROR(1/0,5)", &mut g), num(5.0));
    g.set_error(2, 1, "#N/A");
    assert_eq!(eval("=IFNA(A2,\"x\")", &mut g), text("x"));
    assert_eq!(eval("=IFNA(A2+1,\"x\")&\"!\"", &mut g), text("x!"));
}
