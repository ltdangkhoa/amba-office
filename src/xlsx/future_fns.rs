//! Excel's "future functions" (F-xlookup): functions newer than the 2007 file format, such as
//! `XLOOKUP`, `IFNA` or `TEXTJOIN`, are stored in a workbook as `_xlfn.XLOOKUP(…)` (and
//! `_xlfn._xlws.FILTER(…)`); Excel shows `#NAME?` for one written without the prefix. People
//! type and read them without it, so formulas get the prefix when written to a cell and lose
//! it wherever formula text is shown.
//!
//! Names inside string literals (`"XLOOKUP"`), quoted sheet names, structured references
//! (`Table1[IFS]`) and names not followed by `(` (defined names) are left alone.

use std::borrow::Cow;

use crate::let_vars::{mark_variables, VARIABLE};

/// Excel's documented future functions (the list rust_xlsxwriter and Excel itself use).
const FUTURE: &[&str] = &[
    "ACOT",
    "ACOTH",
    "AGGREGATE",
    "ARABIC",
    "ARRAYTOTEXT",
    "BASE",
    "BETA.DIST",
    "BETA.INV",
    "BINOM.DIST",
    "BINOM.DIST.RANGE",
    "BINOM.INV",
    "BITAND",
    "BITLSHIFT",
    "BITOR",
    "BITRSHIFT",
    "BITXOR",
    "CEILING.MATH",
    "CEILING.PRECISE",
    "CHISQ.DIST",
    "CHISQ.DIST.RT",
    "CHISQ.INV",
    "CHISQ.INV.RT",
    "CHISQ.TEST",
    "COMBINA",
    "CONCAT",
    "CONFIDENCE.NORM",
    "CONFIDENCE.T",
    "COT",
    "COTH",
    "COVARIANCE.P",
    "COVARIANCE.S",
    "CSC",
    "CSCH",
    "DAYS",
    "DECIMAL",
    "ERF.PRECISE",
    "ERFC.PRECISE",
    "EXPON.DIST",
    "F.DIST",
    "F.DIST.RT",
    "F.INV",
    "F.INV.RT",
    "F.TEST",
    "FIELDVALUE",
    "FILTERXML",
    "FLOOR.MATH",
    "FLOOR.PRECISE",
    "FORECAST.ETS",
    "FORECAST.ETS.CONFINT",
    "FORECAST.ETS.SEASONALITY",
    "FORECAST.ETS.STAT",
    "FORECAST.LINEAR",
    "FORMULATEXT",
    "GAMMA",
    "GAMMA.DIST",
    "GAMMA.INV",
    "GAMMALN.PRECISE",
    "GAUSS",
    "HYPGEOM.DIST",
    "IFNA",
    "IFS",
    "IMAGE",
    "IMCOSH",
    "IMCOT",
    "IMCSC",
    "IMCSCH",
    "IMSEC",
    "IMSECH",
    "IMSINH",
    "IMTAN",
    "ISFORMULA",
    "ISOMITTED",
    "ISOWEEKNUM",
    "LET",
    "LOGNORM.DIST",
    "LOGNORM.INV",
    "MAXIFS",
    "MINIFS",
    "MODE.MULT",
    "MODE.SNGL",
    "MUNIT",
    "NEGBINOM.DIST",
    "NORM.DIST",
    "NORM.INV",
    "NORM.S.DIST",
    "NORM.S.INV",
    "NUMBERVALUE",
    "PDURATION",
    "PERCENTILE.EXC",
    "PERCENTILE.INC",
    "PERCENTRANK.EXC",
    "PERCENTRANK.INC",
    "PERMUTATIONA",
    "PHI",
    "POISSON.DIST",
    "PQSOURCE",
    "PYTHON_STR",
    "PYTHON_TYPE",
    "PYTHON_TYPENAME",
    "QUARTILE.EXC",
    "QUARTILE.INC",
    "QUERYSTRING",
    "RANK.AVG",
    "RANK.EQ",
    "RRI",
    "SEC",
    "SECH",
    "SHEET",
    "SHEETS",
    "SKEW.P",
    "STDEV.P",
    "STDEV.S",
    "T.DIST",
    "T.DIST.2T",
    "T.DIST.RT",
    "T.INV",
    "T.INV.2T",
    "T.TEST",
    "TEXTAFTER",
    "TEXTBEFORE",
    "TEXTJOIN",
    "UNICHAR",
    "UNICODE",
    "VALUETOTEXT",
    "VAR.P",
    "VAR.S",
    "WEBSERVICE",
    "WEIBULL.DIST",
    "XMATCH",
    "XOR",
    "Z.TEST",
    // Dynamic-array functions.
    "ANCHORARRAY",
    "BYCOL",
    "BYROW",
    "CHOOSECOLS",
    "CHOOSEROWS",
    "DROP",
    "EXPAND",
    "HSTACK",
    "LAMBDA",
    "MAKEARRAY",
    "MAP",
    "RANDARRAY",
    "REDUCE",
    "SCAN",
    "SEQUENCE",
    "SINGLE",
    "SORTBY",
    "SWITCH",
    "TAKE",
    "TEXTSPLIT",
    "TOCOL",
    "TOROW",
    "UNIQUE",
    "VSTACK",
    "WRAPCOLS",
    "WRAPROWS",
    "XLOOKUP",
];

/// Future functions Excel stores as `_xlfn._xlws.NAME`.
const WORKSHEET: &[&str] = &["FILTER", "PY", "SORT"];

const XLFN: &str = "_xlfn.";
const XLWS: &str = "_xlws.";

fn ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '.'
}

/// Calls `f(token, followed_by_paren)` for each name outside string literals, quoted sheet
/// names and structured references, copying everything else to the output.
fn rewrite(formula: &str, mut f: impl FnMut(&str, bool, &mut String)) -> String {
    let mut out = String::with_capacity(formula.len() + 8);
    let chars: Vec<(usize, char)> = formula.char_indices().collect();
    let mut i = 0;
    let mut bracket = 0usize;
    while i < chars.len() {
        let (at, c) = chars[i];
        match c {
            '"' | '\'' if bracket == 0 => {
                // A literal or a quoted sheet name; a doubled quote stays inside it.
                let mut j = i + 1;
                while j < chars.len() {
                    if chars[j].1 == c {
                        if chars.get(j + 1).map(|x| x.1) == Some(c) {
                            j += 2;
                            continue;
                        }
                        break;
                    }
                    j += 1;
                }
                let end = chars.get(j + 1).map_or(formula.len(), |x| x.0);
                out.push_str(&formula[at..end]);
                i = j + 1;
            }
            '[' => {
                bracket += 1;
                out.push(c);
                i += 1;
            }
            ']' => {
                bracket = bracket.saturating_sub(1);
                out.push(c);
                i += 1;
            }
            c if bracket == 0 && ident_char(c) => {
                let mut j = i;
                while j < chars.len() && ident_char(chars[j].1) {
                    j += 1;
                }
                let end = chars.get(j).map_or(formula.len(), |x| x.0);
                let paren = chars.get(j).map(|x| x.1) == Some('(');
                f(&formula[at..end], paren, &mut out);
                i = j;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &s[prefix.len()..])
}

/// `formula` as Excel stores it: every future function called in it carries `_xlfn.` (and
/// `_xlws.` where Excel adds it), and every variable of a `LET` or `LAMBDA` `_xlpm.`. A name already prefixed is left as it is.
pub fn with_future_prefixes(formula: &str) -> String {
    let formula = &anchors_to_calls(&mark_variables(formula));
    rewrite(formula, |token, paren, out| {
        let upper = token.to_ascii_uppercase();
        if paren && !upper.starts_with("_XL") {
            if FUTURE.contains(&upper.as_str()) {
                out.push_str(XLFN);
                out.push_str(&upper);
                return;
            }
            if WORKSHEET.contains(&upper.as_str()) {
                out.push_str(XLFN);
                out.push_str(XLWS);
                out.push_str(&upper);
                return;
            }
        }
        out.push_str(token);
    })
}

/// `formula` as people read and type it: the `_xlfn.`, `_xlws.` and `_xlpm.` prefixes removed.
pub fn without_future_prefixes(formula: &str) -> Cow<'_, str> {
    let lower = formula.to_ascii_lowercase();
    if !lower.contains(XLFN) && !lower.contains(XLWS) && !lower.contains(VARIABLE) {
        return Cow::Borrowed(formula);
    }
    let formula = &calls_to_anchors(formula);
    Cow::Owned(rewrite(formula, |token, _, out| {
        let mut t = token;
        if let Some(rest) = strip_prefix_ci(t, XLFN) {
            t = rest;
        }
        if let Some(rest) = strip_prefix_ci(t, XLWS) {
            t = rest;
        }
        if let Some(rest) = strip_prefix_ci(t, VARIABLE) {
            t = rest;
        }
        out.push_str(t);
    }))
}

/// `A1#` (the spill range of A1) as the file stores it: `_xlfn.ANCHORARRAY(A1)`.
fn anchors_to_calls(formula: &str) -> String {
    if !formula.contains('#') {
        return formula.to_string();
    }
    let mut out = String::with_capacity(formula.len() + 16);
    let mut in_text = false;
    for c in formula.chars() {
        if c == '"' {
            in_text = !in_text;
        }
        if c != '#' || in_text {
            out.push(c);
            continue;
        }
        // The reference before the `#`: a name made of letters, digits, `$` and `.`, with
        // an optional sheet prefix (`Sheet1!` or `'My sheet'!`).
        let mut start = out.len();
        let body: Vec<(usize, char)> = out.char_indices().collect();
        let mut i = body.len();
        while i > 0 && (body[i - 1].1.is_alphanumeric() || "$_.".contains(body[i - 1].1)) {
            i -= 1;
        }
        start = body.get(i).map_or(start, |b| b.0);
        if i > 0 && body[i - 1].1 == '!' {
            i -= 1;
            if i > 0 && body[i - 1].1 == '\'' {
                // Back to the opening quote (`''` stays inside the name).
                i -= 1;
                while i > 0 {
                    if body[i - 1].1 == '\'' {
                        if i > 1 && body[i - 2].1 == '\'' {
                            i -= 2;
                            continue;
                        }
                        i -= 1;
                        break;
                    }
                    i -= 1;
                }
            } else {
                while i > 0 && (body[i - 1].1.is_alphanumeric() || "_.".contains(body[i - 1].1)) {
                    i -= 1;
                }
            }
            start = body.get(i).map_or(start, |b| b.0);
        }
        if start >= out.len() {
            out.push(c);
            continue;
        }
        let reference = out.split_off(start);
        out.push_str(&format!("{XLFN}ANCHORARRAY({reference})"));
    }
    out
}

/// The reverse of [`anchors_to_calls`], for display.
fn calls_to_anchors(formula: &str) -> String {
    const CALL: &str = "_xlfn.anchorarray(";
    let lower = formula.to_ascii_lowercase();
    let mut out = String::with_capacity(formula.len());
    let mut at = 0;
    while let Some(p) = lower[at..].find(CALL) {
        let p = at + p;
        let inner_start = p + CALL.len();
        let outside = formula[..p].matches('"').count().is_multiple_of(2);
        let close = formula[inner_start..].find(')').map(|e| inner_start + e);
        match close {
            Some(e) if outside && !formula[inner_start..e].contains('(') => {
                out.push_str(&formula[at..p]);
                out.push_str(&formula[inner_start..e]);
                out.push('#');
                at = e + 1;
            }
            _ => {
                out.push_str(&formula[at..inner_start]);
                at = inner_start;
            }
        }
    }
    out.push_str(&formula[at..]);
    out
}

#[cfg(test)]
mod tests {
    use super::{with_future_prefixes as add, without_future_prefixes as strip};

    #[test]
    fn spill_references_round_trip_through_anchorarray() {
        assert_eq!(add("SUM(A1#)"), "SUM(_xlfn.ANCHORARRAY(A1))");
        assert_eq!(add("A1#*2"), "_xlfn.ANCHORARRAY(A1)*2");
        assert_eq!(
            add("COUNTIF($B$2#,\">1\")"),
            "COUNTIF(_xlfn.ANCHORARRAY($B$2),\">1\")"
        );
        assert_eq!(add("SUM(Sheet2!A1#)"), "SUM(_xlfn.ANCHORARRAY(Sheet2!A1))");
        assert_eq!(
            add("SORT('My ''x'' sheet'!A1#)"),
            "_xlfn._xlws.SORT(_xlfn.ANCHORARRAY('My ''x'' sheet'!A1))"
        );
        assert_eq!(add("\"#\"&A1"), "\"#\"&A1", "a # in a text stays");
        assert_eq!(add("IFERROR(1,#N/A)"), "IFERROR(1,#N/A)");
        for f in ["SUM(A1#)", "A1#*2", "SORT(Sheet2!A1#)", "SORT('a b'!A1#)"] {
            assert_eq!(strip(&add(f)), f, "round trip of {f}");
        }
    }

    #[test]
    fn future_functions_get_the_prefix_once() {
        assert_eq!(add("XLOOKUP(A1,B:B,C:C)"), "_xlfn.XLOOKUP(A1,B:B,C:C)");
        assert_eq!(
            add("IFNA(xmatch(A1,B1:B9),0)+SUM(A1)"),
            "_xlfn.IFNA(_xlfn.XMATCH(A1,B1:B9),0)+SUM(A1)"
        );
        assert_eq!(add("_xlfn.XLOOKUP(1,A:A,B:B)"), "_xlfn.XLOOKUP(1,A:A,B:B)");
        assert_eq!(add("_XLFN.IFS(A1>0,1)"), "_XLFN.IFS(A1>0,1)");
        assert_eq!(
            add("FILTER(A1:A9,B1:B9>0)"),
            "_xlfn._xlws.FILTER(A1:A9,B1:B9>0)"
        );
        assert_eq!(
            add("TEXTJOIN(\",\",TRUE,A1:A3)&STDEV.S(B1:B3)"),
            "_xlfn.TEXTJOIN(\",\",TRUE,A1:A3)&_xlfn.STDEV.S(B1:B3)"
        );
        assert_eq!(
            add("SUM(A1:A3)*VLOOKUP(1,A:B,2,0)"),
            "SUM(A1:A3)*VLOOKUP(1,A:B,2,0)"
        );
    }

    #[test]
    fn literals_sheet_names_tables_and_defined_names_are_left_alone() {
        assert_eq!(
            add("IF(A1=\"XLOOKUP(\",\"say \"\"IFS(\"\"\",XLOOKUP(A1,B:B,C:C))"),
            "IF(A1=\"XLOOKUP(\",\"say \"\"IFS(\"\"\",_xlfn.XLOOKUP(A1,B:B,C:C))"
        );
        assert_eq!(
            add("'IFS(x'!A1+SWITCH(1,1,2)"),
            "'IFS(x'!A1+_xlfn.SWITCH(1,1,2)"
        );
        assert_eq!(
            add("SUM(Table1[CONCAT])+CONCAT"),
            "SUM(Table1[CONCAT])+CONCAT"
        );
        assert_eq!(add("MAXIFS+1"), "MAXIFS+1", "a defined name");
    }

    #[test]
    fn the_prefix_is_removed_for_display() {
        assert_eq!(strip("_xlfn.XLOOKUP(A1,B:B,C:C)"), "XLOOKUP(A1,B:B,C:C)");
        assert_eq!(strip("_xlfn._xlws.SORT(A1:A9)"), "SORT(A1:A9)");
        assert_eq!(
            strip("_xlfn.IFNA(1,\"_xlfn.IFNA\")"),
            "IFNA(1,\"_xlfn.IFNA\")",
            "text in a literal stays"
        );
        assert!(matches!(strip("SUM(A1)"), std::borrow::Cow::Borrowed(_)));
        for f in ["XLOOKUP(A1,B:B,C:C,\"XLOOKUP\")", "IFS(A1>0,1)+SUM(A1)"] {
            assert_eq!(strip(&add(f)), f, "round trip of {f}");
        }
    }

    /// Typed through the engine (the path of owner edits, paste, fill and agent ops): the file
    /// stores `_xlfn.`, the view (formula bar, editor) shows the name without it, and the
    /// recalculation computes the value.
    #[test]
    fn a_typed_formula_round_trips_through_the_file() {
        use crate::xlsx::test_support::{part_text, run};
        use crate::xlsx::view::{CellValue, ViewWorkbook};
        use serde_json::json;

        let mut wb = rust_xlsxwriter::Workbook::new();
        let ws = wb.add_worksheet().set_name("S").unwrap();
        for (r, (k, v)) in [("a", 1.0), ("XLOOKUP", 2.0), ("c", 3.0)]
            .iter()
            .enumerate()
        {
            ws.write_string(r as u32, 0, *k).unwrap();
            ws.write_number(r as u32, 1, *v).unwrap();
        }
        let input = wb.save_to_buffer().unwrap();
        let (out, _) = run(
            &input,
            json!([{ "op": "set_cells", "sheet": "S", "cells": [
                { "ref": "D1", "formula": "=XLOOKUP(\"c\",A1:A3,B1:B3)" },
                { "ref": "D2", "formula": "=XLOOKUP(\"XLOOKUP\",A1:A3,B1:B3,\"IFNA(\")" },
                { "ref": "D3", "formula": "=_xlfn.XLOOKUP(\"a\",A1:A3,B1:B3)" },
                { "ref": "D4", "formula": "=ifna(xmatch(\"z\",A1:A3),0)" }
            ] }]),
        );
        let xml = part_text(&out.bytes, "xl/worksheets/sheet1.xml");
        for f in [
            "<f>_xlfn.XLOOKUP(&quot;c&quot;,A1:A3,B1:B3)</f>",
            "<f>_xlfn.XLOOKUP(&quot;XLOOKUP&quot;,A1:A3,B1:B3,&quot;IFNA(&quot;)</f>",
            "<f>_xlfn.XLOOKUP(&quot;a&quot;,A1:A3,B1:B3)</f>",
            "<f>_xlfn.IFNA(_xlfn.XMATCH(&quot;z&quot;,A1:A3),0)</f>",
        ] {
            let alt = f.replace("&quot;", "\"");
            assert!(xml.contains(f) || xml.contains(&alt), "{f} in {xml}");
        }
        assert!(!xml.contains("_xlfn._xlfn."), "{xml}");

        let view = ViewWorkbook::from_bytes(out.bytes).unwrap();
        let s = view.sheet("S").unwrap();
        let shown = |r: u32| s.cell(r, 3).unwrap().formula.map(|f| f.to_string());
        assert_eq!(shown(0).as_deref(), Some("XLOOKUP(\"c\",A1:A3,B1:B3)"));
        assert_eq!(
            shown(1).as_deref(),
            Some("XLOOKUP(\"XLOOKUP\",A1:A3,B1:B3,\"IFNA(\")")
        );
        assert_eq!(shown(2).as_deref(), Some("XLOOKUP(\"a\",A1:A3,B1:B3)"));
        assert_eq!(shown(3).as_deref(), Some("IFNA(XMATCH(\"z\",A1:A3),0)"));
        assert_eq!(s.cell(0, 3).unwrap().value, CellValue::Number(3.0));
        assert_eq!(s.cell(1, 3).unwrap().value, CellValue::Number(2.0));
        assert_eq!(s.cell(3, 3).unwrap().value, CellValue::Number(0.0));
    }

    /// Every newer function that is calculated is written with its prefix, read with it and shown
    /// without it; an older one has none. Typed with the prefix, it is the same.
    #[test]
    fn calculated_functions_go_into_the_file_and_back() {
        use crate::xlsx::test_support::{part_text, run};
        use crate::xlsx::view::{CellValue, ViewWorkbook};
        use serde_json::json;

        let text = |t: &'static str| CellValue::Text(t);
        let num = CellValue::Number;
        // (typed, in the file, value)
        let cases: Vec<(&str, &str, CellValue)> = vec![
            ("IFS(A1>2,1,TRUE,2)", "_xlfn.IFS(A1>2,1,TRUE,2)", num(2.0)),
            ("SWITCH(A1,1,\"x\")", "_xlfn.SWITCH(A1,1,\"x\")", text("x")),
            (
                "TEXTJOIN(\"-\",TRUE,A1:A3)",
                "_xlfn.TEXTJOIN(\"-\",TRUE,A1:A3)",
                text("1-2-4"),
            ),
            ("UNICHAR(66)", "_xlfn.UNICHAR(66)", text("B")),
            ("UNICODE(\"B\")", "_xlfn.UNICODE(\"B\")", num(66.0)),
            ("CHOOSE(2,A1,A2)", "CHOOSE(2,A1,A2)", num(2.0)),
            ("SEARCH(\"b\",\"AB\")", "SEARCH(\"b\",\"AB\")", num(2.0)),
            ("RANK.EQ(A2,A1:A3)", "_xlfn.RANK.EQ(A2,A1:A3)", num(2.0)),
            ("RANK.AVG(A2,A1:A3)", "_xlfn.RANK.AVG(A2,A1:A3)", num(2.0)),
            ("STDEV.S(A1,A1)", "_xlfn.STDEV.S(A1,A1)", num(0.0)),
            ("STDEV.P(A1,A1)", "_xlfn.STDEV.P(A1,A1)", num(0.0)),
            ("VAR.S(A1,A1)", "_xlfn.VAR.S(A1,A1)", num(0.0)),
            ("VAR.P(A1,A1)", "_xlfn.VAR.P(A1,A1)", num(0.0)),
            (
                "PERCENTILE.INC(A1:A3,0.5)",
                "_xlfn.PERCENTILE.INC(A1:A3,0.5)",
                num(2.0),
            ),
            (
                "PERCENTILE.EXC(A1:A3,0.5)",
                "_xlfn.PERCENTILE.EXC(A1:A3,0.5)",
                num(2.0),
            ),
            (
                "QUARTILE.INC(A1:A3,2)",
                "_xlfn.QUARTILE.INC(A1:A3,2)",
                num(2.0),
            ),
            (
                "QUARTILE.EXC(A1:A3,2)",
                "_xlfn.QUARTILE.EXC(A1:A3,2)",
                num(2.0),
            ),
            ("CEILING.MATH(1.2)", "_xlfn.CEILING.MATH(1.2)", num(2.0)),
            ("FLOOR.MATH(1.2)", "_xlfn.FLOOR.MATH(1.2)", num(1.0)),
            ("STDEV(A1,A1)", "STDEV(A1,A1)", num(0.0)),
            ("CEILING(1.2,1)", "CEILING(1.2,1)", num(2.0)),
            (
                "ISOWEEKNUM(\"2012-03-09\")",
                "_xlfn.ISOWEEKNUM(\"2012-03-09\")",
                num(10.0),
            ),
            (
                "WORKDAY.INTL(40909,90,11)",
                "WORKDAY.INTL(40909,90,11)",
                num(41013.0),
            ),
            (
                "NETWORKDAYS.INTL(38718,38748)",
                "NETWORKDAYS.INTL(38718,38748)",
                num(22.0),
            ),
            ("FV(0,3,-10,,1)", "FV(0,3,-10,,1)", num(30.0)),
            (
                "LET(x,SUM(A1:A3),IF(x>5,x*2,\"x\"))",
                "_xlfn.LET(_xlpm.x,SUM(A1:A3),IF(_xlpm.x>5,_xlpm.x*2,\"x\"))",
                num(14.0),
            ),
        ];
        let mut wb = rust_xlsxwriter::Workbook::new();
        let ws = wb.add_worksheet().set_name("S").unwrap();
        for (r, v) in [1.0, 2.0, 4.0].iter().enumerate() {
            ws.write_number(r as u32, 0, *v).unwrap();
        }
        let input = wb.save_to_buffer().unwrap();
        for prefixed in [false, true] {
            let cells: Vec<_> = (1..)
                .zip(&cases)
                .map(|(r, (typed, file, _))| {
                    let f = if prefixed { file } else { typed };
                    json!({ "ref": format!("D{r}"), "formula": format!("={f}") })
                })
                .collect();
            let ops = json!([{ "op": "set_cells", "sheet": "S", "cells": cells }]);
            let (out, _) = run(&input, ops);
            let xml = part_text(&out.bytes, "xl/worksheets/sheet1.xml")
                .replace("&quot;", "\"")
                .replace("&gt;", ">");
            let view = ViewWorkbook::from_bytes(out.bytes).unwrap();
            let sheet = view.sheet("S").unwrap();
            for (r, (typed, file, value)) in (0..).zip(&cases) {
                assert!(xml.contains(&format!("<f>{file}</f>")), "{file} in {xml}");
                let cell = sheet.cell(r, 3).unwrap();
                assert_eq!(cell.formula.as_deref(), Some(*typed));
                assert_eq!(&cell.value, value, "{typed}");
            }
        }
    }
}
