//! `#N/A` is a lookup that surely finds nothing, `#N/A ?` one that may find something in a spreadsheet.
//! The answers follow from the rule, they were not measured in a spreadsheet.

use super::super::try_formula::{check, eval, show};
use super::super::{evaluate_workbook, SheetGrid};
use super::*;

const CELLS: &[(&str, &str)] = &[
    ("A1", "K1"),
    ("A2", "K2"),
    ("A3", "7"),
    ("A4", "TRUE"),
    // A5 is empty.
    ("A6", "!#DIV/0!"),
    ("B1", "10"),
    ("B2", "20"),
    ("B3", "30"),
    ("D1", "K9"),
    ("D2", "=NOSUCH(1)"),
    ("D3", "=1/0"),
    ("D4", "'7"),
    ("D5", "=LEFT(D1,1)&3"),
    ("E1", "1"),
    ("F1", "2"),
    ("G1", "3"),
];

#[test]
fn an_exact_lookup_that_finds_nothing_is_sure_of_it() {
    check(
        CELLS,
        &[
            ("=VLOOKUP(D1,A1:B6,2,0)", "#N/A"),
            ("=VLOOKUP(D1,$A$1:$B$6,2,FALSE)", "#N/A"),
            ("=VLOOKUP(D1,A:B,2,)", "#N/A"),
            ("=VLOOKUP(\"k1\",A1:B6,2,0)", "10"),
            ("=VLOOKUP(D5,A1:B6,2,0)", "#N/A"),
            ("=HLOOKUP(4,E1:G2,2,0)", "#N/A"),
            ("=HLOOKUP(4,E1:G2,2,FALSE)", "#N/A"),
            ("=MATCH(D1,A1:A6,0)", "#N/A"),
            ("=MATCH(4,E1:G1,0)", "#N/A"),
            ("=XMATCH(D1,A1:A6)", "#N/A"),
            ("=XMATCH(D1,A1:A6,0,-1)", "#N/A"),
            ("=XLOOKUP(D1,A1:A6,B1:B6)", "#N/A"),
            ("=_xlfn.XLOOKUP(D1,A1:A6,B1:B6,,0,1)", "#N/A"),
            ("=XLOOKUP(D1,A1:A6,B1:B6,\"none\")", "none"),
            // A number and a text are not equal, and a logical is neither.
            ("=VLOOKUP(D4,A1:B6,2,0)", "#N/A"),
            ("=VLOOKUP(FALSE,A1:B6,2,0)", "#N/A"),
            ("=VLOOKUP(1,A1:B6,2,0)", "#N/A"),
            // Taken over by what passes errors on, and caught as before.
            ("=VLOOKUP(D1,A1:B6,2,0)*2+1", "#N/A"),
            ("=SUM(VLOOKUP(D1,A1:B6,2,0),1)", "#N/A"),
            ("=IF(1=1,MATCH(D1,A1:A6,0),0)", "#N/A"),
            ("=IFERROR(VLOOKUP(D1,A1:B6,2,0),5)", "5"),
            ("=IFNA(MATCH(D1,A1:A6,0),5)", "5"),
            ("=ISNA(MATCH(D1,A1:A6,0))", "TRUE"),
            (
                "=CONCATENATE(D1,TEXT(1,0),TEXT(VLOOKUP(D1,A1:B6,2,0),\"000\"))",
                "#N/A",
            ),
            ("=TEXT(D3,\"0\")", "#DIV/0!"),
            ("=TEXT(\"a\",D3)", "#DIV/0!"),
        ],
    );
}

#[test]
fn other_errors_of_a_lookup_are_not_sure() {
    check(
        CELLS,
        &[
            ("=VLOOKUP(D1,A1:B6,3,0)", "#REF! ?"),
            ("=VLOOKUP(D1,A1:B6,0,0)", "#VALUE! ?"),
            ("=XLOOKUP(D3,A1:A6,B1:B6)", "#DIV/0! ?"),
            ("=XLOOKUP(\"K1\",A1:A6,D3:D8)", "#DIV/0! ?"),
            ("=XLOOKUP(D1,A1:A6,B1:B6)+1", "#N/A ?"),
            ("=XLOOKUP(\"K1\",A1:A6,B1:B3)", "#VALUE! ??"),
            // An approximate match, or a kind of match that is not certain.
            ("=VLOOKUP(\"A\",A1:B6,2)", "#N/A ?"),
            ("=VLOOKUP(\"A\",A1:B6,2,TRUE)", "#N/A ?"),
            ("=MATCH(\"A\",A1:A6)", "#N/A ?"),
            ("=MATCH(0,E1:G1,1)", "#N/A ?"),
            ("=MATCH(9,E1:G1,-1)", "#N/A ?"),
            ("=MATCH(D1,A1:A6,\"0\")", "#N/A ?"),
            ("=VLOOKUP(D1,A1:B6,\"2\",0)", "#N/A ?"),
            ("=XMATCH(D1,A1:A6,0,2)", "#N/A ?"),
            ("=XMATCH(\"A\",A1:A6,-1)", "#N/A ?"),
            ("=XMATCH(D1,A1:A6,2)", "#N/A ?"),
            ("=XMATCH(D1,A1:A6,0.5)", "#N/A ?"),
            // Wildcards; `XLOOKUP` has them only when asked.
            ("=VLOOKUP(\"Z*\",A1:B6,2,0)", "#N/A ?"),
            ("=MATCH(\"K~1\",A1:A6,0)", "#N/A ?"),
            ("=XMATCH(\"Z*\",A1:A6)", "#N/A"),
            // The elements of an array.
            ("=MATCH(9,E1:G1*2,0)", "#N/A ?"),
            // An error in the one place and a miss in the other: which comes first is not looked at.
        ],
    );
    let long = "x".repeat(MAX_SOUGHT + 1);
    let find = |t: &str| eval(CELLS, &format!("=MATCH(\"{t}\",A1:A6,0)"));
    assert_eq!(find(&long), "#N/A ?");
    assert_eq!(find(&long[1..]), "#N/A");
}

#[test]
fn a_cell_that_is_not_certain_leaves_a_miss_unsure() {
    let with = |cell: &'static str, f: &str| {
        let mut cells = CELLS.to_vec();
        cells.push(("A5", cell));
        eval(&cells, f)
    };
    for f in [
        "=VLOOKUP(D1,A1:B6,2,0)",
        "=MATCH(D1,A1:A6,0)",
        "=XMATCH(D1,A1:A6)",
        "=XLOOKUP(D1,A1:A6,B1:B6)",
    ] {
        assert_eq!(with("=VALUE(\"x\")", f), "#N/A ?", "{f}");
        assert_eq!(with("=1/0", f), "#N/A", "{f}");
        assert_eq!(with("=MATCH(5,E1:G1,0)", f), "#N/A", "{f}");
        assert_eq!(with("=NOSUCH(1)", f), "-", "{f}");
        // It reads the formula itself.
        assert_eq!(with("=Z50", f), "#N/A ?", "{f}");
    }
    // What stands behind the cells searched, or beside them, is not looked at.
    assert_eq!(with("=VALUE(\"x\")", "=MATCH(D1,A1:A4,0)"), "#N/A");
    assert_eq!(eval(CELLS, "=VLOOKUP(D1,A1:D6,2,0)"), "#N/A");
    // The cell found stands before it.
    assert_eq!(with("=VALUE(\"x\")", "=VLOOKUP(\"K2\",A1:B6,2,0)"), "20");
}

#[test]
fn a_value_that_may_be_equal_leaves_a_miss_unsure() {
    let find = |cell: &str, want: &str| {
        let cells = [("A1", "other"), ("A2", cell), ("B1", want)];
        eval(&cells, "=MATCH(B1,A1:A3,0)")
    };
    for (cell, want) in [
        ("0.3000000001", "0.3"),
        ("1000000000000001", "1000000000000000"),
        ("Hà Nội", "Ha\u{300} Nô\u{323}i"),
        ("a\u{a0}b", "a b"),
        ("ab\u{200b}", "ab"),
        ("ab", "a\u{ad}b"),
        ("ab\r", "ab"),
        ("Straße", "STRASSE"),
        ("ＡＢ１", "ab1"),
        ("ab☃", "ab"),
        ("カ", "か"),
        ("Đa", "da"),
    ] {
        assert_eq!(find(cell, want), "#N/A ?", "{cell:?} {want:?}");
        assert_eq!(find(want, cell), "#N/A ?", "{want:?} {cell:?}");
    }
    for (cell, want) in [
        ("0.31", "0.3"),
        ("1234567890123", "1234567890124"),
        ("999999999999999", "999999999999998"),
        ("ab ", "ab"),
        ("a-b", "ab"),
        ("Hà Nội", "Hà Nam"),
        ("Hà Nội", "HN"),
        ("đường", "đương quy"),
        ("北京", "東京"),
    ] {
        assert_eq!(find(cell, want), "#N/A", "{cell:?} {want:?}");
        assert_eq!(find(want, cell), "#N/A", "{want:?} {cell:?}");
    }
    assert_eq!(find("HÀ NỘI", "hà nội"), "2");
}

/// An empty cell looked for is 0 for a spreadsheet, and never an empty cell.
#[test]
fn an_empty_value_is_surely_not_found_where_nothing_is_like_it() {
    let find = |cell: &str| {
        let cells = [("A1", "x"), ("A2", "5"), ("A3", cell)];
        eval(&cells, "=VLOOKUP(H1,A1:B9,2,0)")
    };
    assert_eq!(find("TRUE"), "#N/A");
    for cell in ["0", "FALSE", "=\"\"", "=0.3-0.1-0.2"] {
        assert_eq!(find(cell), "#N/A ?", "{cell}");
    }
}

#[test]
fn a_sheet_in_a_circle_is_not_certain_for_another_one() {
    let run = |circle: bool| {
        let mut data = SheetGrid::named("Data");
        for r in 1..=5 {
            data.set_number(r, 1, r as f64);
        }
        data.set_formula(9, 2, if circle { "=B9+1" } else { "=1+1" }.into(), None);
        let mut g = SheetGrid::named("S");
        g.set_formula(1, 1, "=MATCH(9,Data!A1:A5,0)".into(), None);
        let mut sheets = vec![g, data];
        evaluate_workbook(&mut sheets);
        show(&sheets[0], "A1")
    };
    assert_eq!(run(false), "#N/A");
    assert_eq!(run(true), "#N/A ?");
}

#[test]
fn a_lookup_has_the_error_of_the_value_it_looks_for() {
    check(
        CELLS,
        &[
            ("=VLOOKUP(D3,A1:B6,2,0)", "#DIV/0!"),
            ("=VLOOKUP(D3,A1:B6,2)", "#DIV/0!"),
            ("=VLOOKUP(Data!#REF!,A1:B6,2,0)", "#REF!"),
            ("=HLOOKUP(#REF!,E1:G2,2,0)", "#REF!"),
            ("=MATCH(1/0,A1:A6,0)", "#DIV/0!"),
            ("=MATCH(MATCH(D1,A1:A6,0),E1:G1,0)", "#N/A"),
            ("=IFERROR(VLOOKUP(D3,A1:B6,2,0),5)", "5"),
            // An error of another argument, or one that is not sure itself.
            ("=VLOOKUP(\"k1\",A1:B6,D3,0)", "#DIV/0! ?"),
            ("=VLOOKUP(\"k1\",A1:B6,2,1/0)", "#DIV/0! ?"),
            ("=MATCH(\"k1\",#REF!,0)", "#REF! ?"),
            ("=MATCH(INDEX(B1:B3,D3),E1:G1,0)", "#DIV/0! ?"),
            ("=MATCH(IFERROR(D3,\"k1\"),#REF!,0)", "#REF! ?"),
        ],
    );
}

#[test]
fn a_deleted_cell_of_a_sheet_is_a_deleted_cell() {
    for f in [
        "=#REF!",
        "=#REF!+1",
        "=1+#REF!",
        "=-#REF!",
        "=D1&#REF!",
        "=SUM(#REF!)",
        "=SUM(B1:B3,#REF!)",
        "=ROUND(#REF!,2)",
        "=IF(B1>5,#REF!,1)",
        "=IF(B1<5,#REF!,1)",
        "=CONCATENATE(D1,#REF!)",
        "=VLOOKUP(D1,#REF!,2,0)",
        "=SUMIF(#REF!,D1,B1:B3)",
        "=IFERROR(#REF!,5)",
        "=IFNA(#REF!,5)",
        "=ISERROR(#REF!)",
        "=ISNA(#REF!)",
        "=COUNT(#REF!,1)",
        "=COUNTA(#REF!,1)",
        "=#REF!:B2",
        "=SUM(#REF!:B2)",
        "=#REF!B2",
    ] {
        let plain = eval(CELLS, f);
        for sheet in ["Other!", "'My Sheet'!", "'It''s'!", "S!", "'Hà Nội'!"] {
            let f = f.replace("#REF!", &format!("{sheet}#REF!"));
            assert_eq!(eval(CELLS, &f), plain, "{f}");
        }
    }
    check(
        CELLS,
        &[
            ("=Other!#REF!", "#REF!"),
            ("=1+'My Sheet'!#REF!", "#REF!"),
            ("=D1&Other!#REF!", "#REF!"),
            ("=SUM(B1:B3,Other!#REF!)", "#REF!"),
            ("=IF(B1<5,Other!#REF!,1)", "1"),
            ("=IFERROR(Other!#REF!,5)", "5"),
            ("=ISERROR('My Sheet'!#REF!)", "TRUE"),
            ("=CONCATENATE(D1,Other!#REF!)", "#REF!"),
            ("=CONCATENATE(B1:B3,1)", "#VALUE! ??"),
        ],
    );
}

#[test]
fn a_plain_formula_with_a_deleted_cell_of_a_sheet_has_its_error() {
    let mut g = SheetGrid::named("S");
    g.set_text(2, 1, "x".into());
    g.set_plain_formula(2, 2, "=CONCATENATE(A2,Data!#REF!)".into());
    g.set_plain_formula(3, 2, "=Data!#REF!*2".into());
    g.evaluate_all();
    assert_eq!(show(&g, "B2"), "#REF!");
    assert_eq!(show(&g, "B3"), "#REF!");
}

/// Two sheets: a lookup that misses, conditional sums over its column in the other sheet, and an `IF`
/// over those.
#[test]
fn sums_go_past_a_lookup_that_surely_misses() {
    // Few rows are scanned, many have an index.
    for rows in [20, 90] {
        let mut codes = SheetGrid::named("Codes");
        let mut lines = SheetGrid::named("Lines");
        for r in 1..=rows {
            codes.set_text(r, 1, format!("K{r}"));
            codes.set_number(r, 2, (r % 3) as f64);
            // The code of line 5 is none.
            let code = if r == 5 {
                "none".into()
            } else {
                format!("K{r}")
            };
            lines.set_text(r, 1, code);
            let f = format!("=VLOOKUP(A{r},Codes!$A$1:$B${rows},2,0)");
            lines.set_plain_formula(r, 2, f);
            lines.set_number(r, 3, r as f64);
            lines.set_text(r, 4, if r % 5 == 0 { "five" } else { "other" }.into());
        }
        let mut sums = SheetGrid::named("Sums");
        for r in 1..=6 {
            // The error among the cells that are tested.
            let f = format!("=SUMIF(Lines!$B$1:$B${rows},1,Lines!$C$1:$C${rows})");
            sums.set_plain_formula(r, 1, f);
            // Among those that are added, in a row that does not match, and in one that does.
            let f = |t| format!("=SUMIF(Lines!$D$1:$D${rows},\"{t}\",Lines!$B$1:$B${rows})");
            sums.set_plain_formula(r, 2, f("other"));
            sums.set_plain_formula(r, 3, f("five"));
            sums.set_plain_formula(r, 4, format!("=IF(A{r}>0,A{r}+B{r},\"-\")"));
            sums.set_plain_formula(r, 5, format!("=IF(C{r}>0,1,2)"));
        }
        let mut sheets = vec![sums, lines, codes];
        evaluate_workbook(&mut sheets);
        assert_eq!(show(&sheets[1], "B5"), "#N/A");
        let ones: usize = (1..=rows).filter(|r| r % 3 == 1).sum();
        let others: usize = (1..=rows).filter(|r| r % 5 != 0).map(|r| r % 3).sum();
        for r in 1..=6 {
            let shown = |c: &str| show(&sheets[0], &format!("{c}{r}"));
            assert_eq!(shown("A"), ones.to_string());
            assert_eq!(shown("B"), others.to_string());
            assert_eq!(
                shown("C"),
                "#N/A ?",
                "the sum has the error, by no sure rule"
            );
            assert_eq!(shown("D"), (ones + others).to_string());
            assert_eq!(shown("E"), "#N/A ?");
        }
    }
}
