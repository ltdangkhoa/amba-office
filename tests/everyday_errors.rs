//! Formulas as people write them around errors: a lookup with a fallback, a division that may have no
//! divisor, texts that may be numbers. Each with the value a spreadsheet gives.
//!
//! ```text
//! cargo test -p amba-office --test everyday_errors -- --nocapture
//! ```

use amba_office::evaluator::{evaluate_formula_result, SheetGrid, Val};

/// A: names, B: prices (the last is 0), C: amounts (the second is empty), D: texts, E: an error and two
/// numbers, F: 0.3 and 0.1 + 0.2. Column G is empty.
fn sheet() -> SheetGrid {
    let mut g = SheetGrid::named("Data");
    for (r, name) in ["Apple", "Pear", "Plum"].iter().enumerate() {
        g.set_text(r + 1, 1, name.to_string());
    }
    for (r, price) in [10.0, 20.0, 0.0].iter().enumerate() {
        g.set_number(r + 1, 2, *price);
    }
    g.set_number(1, 3, 2.0);
    g.set_number(3, 3, 3.0);
    for (r, text) in ["12", "$5", "2025-01-31", "A12"].iter().enumerate() {
        g.set_text(r + 1, 4, text.to_string());
    }
    g.set_formula(1, 5, "=B1/B3".into(), None);
    g.set_number(2, 5, 1.0);
    g.set_number(3, 5, 2.0);
    g.set_number(1, 6, 0.3);
    g.set_number(2, 6, 0.1 + 0.2);
    g
}

/// Formula and what a spreadsheet shows. A `?` before the value: it depends on the region, or is not
/// certain. A `-` before it: this crate does not know a function of the formula. A `~` before it: the
/// evaluator names an error and does not call it sure, so that a saved value stays; a line with it
/// gives its reason.
const FORMULAS: &[(&str, &str)] = &[
    // A lookup with a fallback.
    ("=IFERROR(VLOOKUP(\"Apple\",A1:B3,2,FALSE),0)", "10"),
    ("=IFERROR(VLOOKUP(\"Fig\",A1:B3,2,FALSE),\"none\")", "none"),
    ("=IFERROR(VLOOKUP(\"Fig\",A1:B3,2,0),0)", "0"),
    ("=IFNA(VLOOKUP(\"Fig\",A1:B3,2,0),\"-\")", "-"),
    ("=IFERROR(INDEX(B1:B3,MATCH(\"Pear\",A1:A3,0)),0)", "20"),
    ("=IFERROR(INDEX(B1:B3,MATCH(\"Fig\",A1:A3,0)),\"\")", ""),
    ("=IFNA(MATCH(\"Fig\",A1:A3,0),0)", "0"),
    ("=IFERROR(XLOOKUP(\"Fig\",A1:A3,B1:B3),\"none\")", "none"),
    ("=IFERROR(HLOOKUP(\"Fig\",A1:B3,2,0),0)", "0"),
    ("=IF(ISNA(MATCH(\"Fig\",A1:A3,0)),\"new\",\"known\")", "new"),
    (
        "=IF(ISERROR(MATCH(\"Pear\",A1:A3,0)),\"new\",\"known\")",
        "known",
    ),
    (
        "=IF(ISNUMBER(MATCH(\"Fig\",A1:A3,0)),\"known\",\"new\")",
        "new",
    ),
    (
        "=IFERROR(IFERROR(VLOOKUP(\"Fig\",A1:B3,2,0),VLOOKUP(\"Pear\",A1:B3,2,0)),0)",
        "20",
    ),
    (
        "=IFERROR(VLOOKUP(\"Fig\",A1:B3,2,0),IFERROR(B1/B3,\"none\"))",
        "none",
    ),
    // A division whose divisor may be empty or 0.
    ("=IFERROR(B1/C1,0)", "5"),
    ("=IFERROR(B1/C2,0)", "0"),
    ("=IFERROR(B1/B3,\"\")", ""),
    ("=IFERROR((B2-B1)/B1,0)", "1"),
    ("=IFERROR((B1-B3)/B3,\"n/a\")", "n/a"),
    ("=IFERROR(ROUND(B1/C3,2),0)", "3.33"),
    ("=IF(ISERROR(B1/B3),0,B1/B3)", "0"),
    ("=IFERROR(IF(B1>5,B1/B3,1),0)", "0"),
    ("=IFERROR(SUM(B1:B3)/COUNT(C1:C3),0)", "15"),
    ("=IFERROR(AVERAGE(G1:G5),0)", "0"),
    ("=IFERROR(AVERAGEIF(A1:A3,\"Fig\",B1:B3),0)", "0"),
    ("=IFERROR(B1/COUNTIF(A1:A3,\"Fig\"),0)", "0"),
    ("=IFERROR(E1,0)", "0"),
    ("=IFERROR(SUM(E1:E3),0)", "0"),
    ("=IF(ISERROR(E1),\"check\",\"ok\")", "check"),
    ("=COUNTIF(E1:E3,\"<>x\")", "3"),
    // 0.1 + 0.2 - 0.3 is 5.5E-17, which a spreadsheet takes for 0 in some places and not in others: the
    // result is the fallback or a very large number.
    ("=IFERROR(B1/(F2-F1),0)", "~#DIV/0!"),
    // Texts that may be numbers or dates.
    ("=IFERROR(VALUE(D1),0)", "12"),
    ("=IFERROR(D1*2,0)", "24"),
    ("=ISNUMBER(D1)", "FALSE"),
    ("=ISNUMBER(VALUE(D1))", "TRUE"),
    ("=IFERROR(VALUE(\"abc\"),0)", "0"),
    ("=IFERROR(VALUE(D4),0)", "0"),
    ("=ISNUMBER(--LEFT(D4,2))", "FALSE"),
    ("=IFERROR(LEFT(A1,3)*1,0)", "0"),
    ("=IFERROR(RIGHT(\"P-01\",2)*1,0)", "1"),
    ("=IFERROR(VALUE(\"P-01\"),0)", "0"),
    ("=IFERROR(VALUE(\"090-123-4567\"),0)", "0"),
    ("=IFERROR(VALUE(\"1.2.3.4\"),0)", "0"),
    // An amount in dollars is read as with the settings of the United States.
    ("=IFERROR(VALUE(D2),0)", "5"),
    ("=IFERROR(D2*B1,0)", "50"),
    ("=IFERROR(YEAR(D3),0)", "2025"),
    ("=IFERROR(DATE(2025,1,31)-D3,0)", "0"),
    ("=IFERROR(YEAR(\"abc\"),0)", "0"),
    ("=IFERROR(DATEVALUE(D3),\"\")", "-45688"),
    ("=IFERROR(DATEVALUE(\"abc\"),\"\")", "-"),
    ("=IF(ISNUMBER(SEARCH(\"pp\",A1)),\"yes\",\"no\")", "-yes"),
    ("=IF(ISNUMBER(SEARCH(\"zz\",A1)),\"yes\",\"no\")", "-no"),
    // Empty cells.
    ("=IF(ISBLANK(C2),\"missing\",C2)", "missing"),
    ("=ISBLANK(C1)", "FALSE"),
    ("=IF(ISNUMBER(C2),C2*2,0)", "0"),
    ("=IF(ISNUMBER(C1),C1*2,0)", "4"),
    ("=IFERROR(VALUE(G1),0)", "0"),
    ("=SUMPRODUCT(--ISNUMBER(C1:C3))", "2"),
    // Criteria.
    ("=COUNTIF(C1:C3,\">=50%\")", "2"),
    ("=IFERROR(B1/COUNTIF(C1:C3,\"<50%\"),0)", "0"),
    ("=IFERROR(B1/COUNTIF(C1:C3,\">=1/2/2025\"),0)", "?0"),
];

#[test]
fn everyday_formulas_have_the_value_of_a_spreadsheet() {
    let mut g = sheet();
    let mut bad = Vec::new();
    for (formula, want) in FORMULAS {
        let got = match evaluate_formula_result(formula, &mut g) {
            Ok(Val::Num(n)) => format!("{}", (n * 1e9).round() / 1e9),
            Ok(Val::Text(t)) => t,
            Ok(Val::Bool(b)) => b.to_string().to_uppercase(),
            Ok(Val::Empty) => "empty".into(),
            Err(Some(e)) => {
                let mut one = sheet();
                one.set_formula(9, 9, formula.to_string(), None);
                one.evaluate_all();
                let sign = one.sure_error(9, 9).map_or('~', |_| '!');
                format!("{sign}{e}")
            }
            Err(None) => "not calculated".into(),
        };
        println!("{formula} | {want} | {got}");
        // The fallback "-" of a lookup is a value.
        let open = want.starts_with('?') || (want.starts_with('-') && !formula.contains("\"-\""));
        let right = match open {
            true => got == "not calculated",
            false => got == *want,
        };
        if !right {
            bad.push(format!("{formula}: {got}, not {want}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
