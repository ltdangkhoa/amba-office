//! Conditional formats compared by what they highlight (TASK-572). A `cf_added` expectation
//! names rules literally (`H2:H21 type=cellIs op=lessThan f=["-0.05"]`); an output may reach
//! the same result another way, e.g. one `expression` rule `OR($H2<-0.05,$G2<-200000)` over
//! whole rows instead of two `cellIs` rules. Both sides are evaluated on the output's cached
//! values: the rows that get highlighted must be the same, and the new rules must cover
//! every row of the target range and carry a visible format. Supported: `cellIs` with
//! constant operands, and `expression` rules made of AND / OR / NOT, comparisons, numbers,
//! strings, TRUE/FALSE and cell references relative to the rule's top-left cell.

use std::cmp::Ordering;
use std::collections::BTreeSet;

use calamine::{Data, DataType, Range};

use crate::verifier::refs;

/// One rule of the model's `cond_formats` form (or a `cf_added` prefix).
#[derive(Debug)]
pub(super) struct Rule {
    areas: Vec<(u32, u32, u32, u32)>,
    kind: String,
    op: String,
    formulas: Vec<String>,
    formatted: bool,
}

pub(super) fn parse(s: &str) -> Option<Rule> {
    let t = s.find(" type=")?;
    let areas = s[..t]
        .split_whitespace()
        .map(area)
        .collect::<Option<Vec<_>>>()?;
    let rest = &s[t + 6..];
    let o = rest.find(" op=")?;
    let kind = rest[..o].to_string();
    let rest = &rest[o + 4..];
    let (op, formulas, dxf) = match rest.find(" f=[") {
        Some(f) => {
            let after = &rest[f + 3..];
            let (list, dxf) = match after.find("] dxf=") {
                Some(d) => (&after[..=d], Some(&after[d + 6..])),
                None => (after.trim_end(), None),
            };
            (
                &rest[..f],
                serde_json::from_str::<Vec<String>>(list).ok()?,
                dxf,
            )
        }
        None => (
            rest.split_whitespace().next().unwrap_or(""),
            vec![],
            rest.find("dxf=").map(|d| &rest[d + 4..]),
        ),
    };
    // A `cf_added` prefix names no format; an output rule must show one.
    let formatted =
        dxf.is_none_or(|d| d.contains("bgColor") || d.contains("fgColor") || d.contains("color["));
    Some(Rule {
        areas,
        kind,
        op: op.trim().to_string(),
        formulas,
        formatted,
    })
}

fn area(a: &str) -> Option<(u32, u32, u32, u32)> {
    let (x, y) = a.split_once(':').unwrap_or((a, a));
    let (x, y) = (refs::parse_cell(x)?, refs::parse_cell(y)?);
    Some((
        x.row.min(y.row),
        x.col.min(y.col),
        x.row.max(y.row),
        x.col.max(y.col),
    ))
}

#[derive(Clone, Debug, PartialEq)]
enum V {
    Num(f64),
    Text(String),
    Bool(bool),
    Blank,
}

fn cell(values: Option<&Range<Data>>, row: u32, col: u32) -> V {
    match values.and_then(|r| r.get_value((row, col))) {
        Some(Data::Int(i)) => V::Num(*i as f64),
        Some(Data::Float(f)) => V::Num(*f),
        Some(Data::String(s)) => V::Text(s.clone()),
        Some(Data::Bool(b)) => V::Bool(*b),
        Some(Data::Empty) | None => V::Blank,
        Some(other) => other.as_f64().map(V::Num).unwrap_or(V::Blank),
    }
}

/// Excel's comparison order: numbers < text < logicals; a blank is 0 or "" as needed.
fn compare(a: &V, b: &V) -> Ordering {
    let rank = |v: &V| match v {
        V::Num(_) => 0,
        V::Text(_) => 1,
        V::Bool(_) => 2,
        V::Blank => 3,
    };
    match (a, b) {
        (V::Blank, V::Blank) => Ordering::Equal,
        (V::Blank, V::Num(_)) => compare(&V::Num(0.0), b),
        (V::Num(_), V::Blank) => compare(a, &V::Num(0.0)),
        (V::Blank, _) => compare(&V::Text(String::new()), b),
        (_, V::Blank) => compare(a, &V::Text(String::new())),
        (V::Num(x), V::Num(y)) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
        (V::Text(x), V::Text(y)) => x.to_lowercase().cmp(&y.to_lowercase()),
        (V::Bool(x), V::Bool(y)) => x.cmp(y),
        _ => rank(a).cmp(&rank(b)),
    }
}

fn holds(op: &str, ord: Ordering) -> Option<bool> {
    Some(match op {
        "<" | "lessThan" => ord == Ordering::Less,
        "<=" | "lessThanOrEqual" => ord != Ordering::Greater,
        ">" | "greaterThan" => ord == Ordering::Greater,
        ">=" | "greaterThanOrEqual" => ord != Ordering::Less,
        "=" | "equal" => ord == Ordering::Equal,
        "<>" | "notEqual" => ord != Ordering::Equal,
        _ => return None,
    })
}

#[derive(Debug)]
enum E {
    Lit(V),
    Ref(refs::CellRef),
    Cmp(Box<E>, String, Box<E>),
    All(Vec<E>),
    Any(Vec<E>),
    Not(Box<E>),
}

struct P<'a> {
    toks: Vec<&'a str>,
    i: usize,
}

fn tokens(s: &str) -> Option<Vec<&str>> {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let start = i;
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if c == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' {
                i += 1;
            }
            i += 1;
        } else if matches!(c, b'<' | b'>') {
            i += 1;
            if i < b.len() && (b[i] == b'=' || (c == b'<' && b[i] == b'>')) {
                i += 1;
            }
        } else if matches!(c, b'=' | b'(' | b')' | b',' | b'-' | b'%') {
            i += 1;
        } else if c.is_ascii_alphanumeric() || matches!(c, b'$' | b'.' | b'_') {
            while i < b.len()
                && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'$' | b'.' | b'_'))
            {
                i += 1;
            }
        } else {
            return None;
        }
        out.push(s.get(start..i.min(s.len()))?);
    }
    Some(out)
}

impl<'a> P<'a> {
    fn peek(&self) -> Option<&'a str> {
        self.toks.get(self.i).copied()
    }
    fn next(&mut self) -> Option<&'a str> {
        let t = self.peek();
        self.i += 1;
        t
    }
    /// A number followed by `%` is a percentage (`$H2<-5%` is `$H2<-0.05`, M117).
    fn percent(&mut self, n: f64) -> f64 {
        if self.peek() == Some("%") {
            self.i += 1;
            n / 100.0
        } else {
            n
        }
    }
    fn expr(&mut self) -> Option<E> {
        let left = self.operand()?;
        match self.peek() {
            Some(op @ ("<" | "<=" | ">" | ">=" | "=" | "<>")) => {
                self.i += 1;
                Some(E::Cmp(
                    Box::new(left),
                    op.to_string(),
                    Box::new(self.operand()?),
                ))
            }
            _ => Some(left),
        }
    }
    fn operand(&mut self) -> Option<E> {
        let t = self.next()?;
        let upper = t.to_ascii_uppercase();
        if t == "-" {
            let n: f64 = self.next()?.parse().ok()?;
            return Some(E::Lit(V::Num(-self.percent(n))));
        }
        if t == "(" {
            let e = self.expr()?;
            return (self.next()? == ")").then_some(e);
        }
        if let Some(s) = t.strip_prefix('"') {
            return Some(E::Lit(V::Text(s.strip_suffix('"')?.to_string())));
        }
        if matches!(upper.as_str(), "AND" | "OR" | "NOT") && self.peek() == Some("(") {
            self.i += 1;
            let mut args = vec![self.expr()?];
            while self.peek() == Some(",") {
                self.i += 1;
                args.push(self.expr()?);
            }
            if self.next()? != ")" {
                return None;
            }
            return match upper.as_str() {
                "AND" => Some(E::All(args)),
                "OR" => Some(E::Any(args)),
                _ if args.len() == 1 => Some(E::Not(Box::new(args.pop()?))),
                _ => None,
            };
        }
        match upper.as_str() {
            "TRUE" => return Some(E::Lit(V::Bool(true))),
            "FALSE" => return Some(E::Lit(V::Bool(false))),
            _ => {}
        }
        if let Ok(n) = t.parse::<f64>() {
            return Some(E::Lit(V::Num(self.percent(n))));
        }
        refs::parse_cell(t).map(E::Ref)
    }
}

fn parse_expression(f: &str) -> Option<E> {
    let mut p = P {
        toks: tokens(f.trim().trim_start_matches('='))?,
        i: 0,
    };
    let e = p.expr()?;
    (p.i == p.toks.len()).then_some(e)
}

/// `origin` is the rule's top-left cell, `at` the cell being formatted.
fn eval(e: &E, values: Option<&Range<Data>>, origin: (u32, u32), at: (u32, u32)) -> V {
    let truthy = |v: V| match v {
        V::Bool(b) => b,
        V::Num(n) => n != 0.0,
        _ => false,
    };
    match e {
        E::Lit(v) => v.clone(),
        E::Ref(r) => {
            let row = if r.abs_row {
                r.row
            } else {
                (r.row + at.0).saturating_sub(origin.0)
            };
            let col = if r.abs_col {
                r.col
            } else {
                (r.col + at.1).saturating_sub(origin.1)
            };
            cell(values, row, col)
        }
        E::Cmp(a, op, b) => {
            let ord = compare(&eval(a, values, origin, at), &eval(b, values, origin, at));
            V::Bool(holds(op, ord).unwrap_or(false))
        }
        E::All(xs) => V::Bool(xs.iter().all(|x| truthy(eval(x, values, origin, at)))),
        E::Any(xs) => V::Bool(xs.iter().any(|x| truthy(eval(x, values, origin, at)))),
        E::Not(x) => V::Bool(!truthy(eval(x, values, origin, at))),
    }
}

impl Rule {
    fn cells(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.areas.iter().flat_map(|&(r1, c1, r2, c2)| {
            (r1..=r2).flat_map(move |r| (c1..=c2).map(move |c| (r, c)))
        })
    }

    fn rows(&self) -> BTreeSet<u32> {
        self.areas
            .iter()
            .flat_map(|&(r1, _, r2, _)| r1..=r2)
            .collect()
    }

    /// The rows in which the rule formats at least one cell; `None` when not supported.
    fn highlighted_rows(&self, values: Option<&Range<Data>>) -> Option<BTreeSet<u32>> {
        let mut out = BTreeSet::new();
        match self.kind.as_str() {
            "cellIs" => {
                let num = |i: usize| {
                    self.formulas
                        .get(i)
                        .and_then(|f| f.trim_start_matches('=').parse::<f64>().ok())
                };
                let (lo, hi) = (num(0)?, num(1));
                for (r, c) in self.cells() {
                    let v = cell(values, r, c);
                    let fires = match self.op.as_str() {
                        "between" | "notBetween" => {
                            let hi = hi?;
                            let inside = compare(&v, &V::Num(lo.min(hi))) != Ordering::Less
                                && compare(&v, &V::Num(lo.max(hi))) != Ordering::Greater;
                            inside == (self.op == "between")
                        }
                        op => holds(op, compare(&v, &V::Num(lo)))?,
                    };
                    if fires {
                        out.insert(r);
                    }
                }
            }
            "expression" => {
                let e = parse_expression(self.formulas.first()?)?;
                let origin = self.areas.first().map(|a| (a.0, a.1))?;
                for (r, c) in self.cells() {
                    if matches!(eval(&e, values, origin, (r, c)), V::Bool(true)) {
                        out.insert(r);
                    }
                }
            }
            _ => return None,
        }
        Some(out)
    }
}

fn show(rows: &BTreeSet<u32>) -> String {
    let v: Vec<String> = rows.iter().map(|r| (r + 1).to_string()).collect();
    format!("[{}]", v.join(", "))
}

/// The output's new rules when, together, they highlight the same rows as the expected
/// rules (`want`) and cover the target rows; otherwise why not.
pub(super) fn equivalent<'a>(
    want: &[String],
    new_rules: &[&'a String],
    values: Option<&Range<Data>>,
) -> Result<Vec<&'a String>, String> {
    let mut target = BTreeSet::new();
    let mut expected = BTreeSet::new();
    for w in want {
        let rule = parse(w).ok_or_else(|| format!("rule '{w}' cannot be read"))?;
        expected.extend(
            rule.highlighted_rows(values)
                .ok_or_else(|| format!("rule '{w}' cannot be evaluated"))?,
        );
        target.extend(rule.rows());
    }
    let mut got = BTreeSet::new();
    let mut covered = BTreeSet::new();
    for n in new_rules {
        let rule = parse(n).ok_or_else(|| format!("rule '{n}' cannot be read"))?;
        if !rule.formatted {
            return Err(format!("rule '{n}' shows no fill or font colour"));
        }
        got.extend(
            rule.highlighted_rows(values)
                .ok_or_else(|| format!("rule '{n}' cannot be evaluated"))?,
        );
        covered.extend(rule.rows());
    }
    if new_rules.is_empty() {
        return Err("no conditional format was added".into());
    }
    if got != expected {
        return Err(format!(
            "the added rules highlight rows {} but the request highlights rows {}",
            show(&got),
            show(&expected)
        ));
    }
    let missing: BTreeSet<u32> = target.difference(&covered).copied().collect();
    if !missing.is_empty() {
        return Err(format!(
            "the added rules do not cover rows {}",
            show(&missing)
        ));
    }
    Ok(new_rules.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Column G (index 6) and H (index 7), rows 2..=5 (index 1..=4).
    fn sheet() -> Range<Data> {
        let mut r = Range::new((0, 0), (5, 8));
        let rows = [
            (1, -144000.0, -0.133),
            (2, -250000.0, -0.02),
            (3, 52000.0, 0.011),
            (4, 0.0, 0.0),
        ];
        for (row, g, h) in rows {
            r.set_value((row, 6), Data::Float(g));
            r.set_value((row, 7), Data::Float(h));
        }
        r
    }

    fn want() -> Vec<String> {
        vec![
            r#"H2:H5 type=cellIs op=lessThan f=["-0.05"]"#.into(),
            r#"G2:G5 type=cellIs op=lessThan f=["-200000"]"#.into(),
        ]
    }

    const DXF: &str = r#"dxf=dxf[][fill[][patternFill[("patternType", "none")][bgColor[("rgb", "FFFFC7CE")][]]]] "#;

    #[test]
    fn one_or_expression_over_whole_rows_equals_two_cell_rules() {
        let s = sheet();
        let out = format!(r#"A2:H5 type=expression op= f=["OR($H2<-0.05,$G2<-200000)"] {DXF}"#);
        assert_eq!(
            equivalent(&want(), &[&out], Some(&s)).map(|v| v.len()),
            Ok(1)
        );
        let lower =
            format!(r#"A2:H5 type=expression op= f=["or($h2 < -0.05, $g2 < -200000)"] {DXF}"#);
        assert!(equivalent(&want(), &[&lower], Some(&s)).is_ok());
        let two = [
            format!(r#"H2:H5 type=cellIs op=lessThan f=["-0.05"] {DXF}"#),
            format!(r#"G2:G5 type=cellIs op=lessThan f=["-200000"] {DXF}"#),
        ];
        assert!(equivalent(&want(), &[&two[0], &two[1]], Some(&s)).is_ok());
    }

    #[test]
    fn wrong_rows_missing_rows_and_invisible_rules_are_refused() {
        let s = sheet();
        let and = format!(r#"A2:H5 type=expression op= f=["AND($H2<-0.05,$G2<-200000)"] {DXF}"#);
        let e = equivalent(&want(), &[&and], Some(&s)).unwrap_err();
        assert!(
            e.contains("highlight rows [] but the request highlights rows [2, 3]"),
            "{e}"
        );
        let only_pct = format!(r#"A2:H5 type=expression op= f=["$H2<-0.05"] {DXF}"#);
        assert!(equivalent(&want(), &[&only_pct], Some(&s)).is_err());
        let short = format!(r#"A2:H3 type=expression op= f=["OR($H2<-0.05,$G2<-200000)"] {DXF}"#);
        assert!(equivalent(&want(), &[&short], Some(&s))
            .unwrap_err()
            .contains("do not cover rows [4, 5]"));
        let plain =
            r#"A2:H5 type=expression op= f=["OR($H2<-0.05,$G2<-200000)"] dxf= "#.to_string();
        assert!(equivalent(&want(), &[&plain], Some(&s))
            .unwrap_err()
            .contains("no fill"));
        let scale = format!("A2:H5 type=colorScale op= f=[] {DXF}");
        assert!(equivalent(&want(), &[&scale], Some(&s))
            .unwrap_err()
            .contains("cannot be evaluated"));
        assert!(equivalent(&want(), &[], Some(&s)).is_err());
    }

    #[test]
    fn expressions_parse_relative_and_absolute_refs() {
        let s = sheet();
        let e = parse_expression("=NOT(G2>=0)").unwrap();
        assert_eq!(
            eval(&e, Some(&s), (1, 0), (2, 0)),
            V::Bool(true),
            "G3 = -250000"
        );
        assert_eq!(
            eval(&e, Some(&s), (1, 0), (3, 1)),
            V::Bool(false),
            "the column is relative too: H4 = 0.011"
        );
        let e = parse_expression("$G$3<0").unwrap();
        assert_eq!(eval(&e, Some(&s), (1, 0), (4, 0)), V::Bool(true));
        // A percent literal (GPT-6 Sol, M117: `OR($H2<-5%,$G2<-200000)`).
        let e = parse_expression("=$H2<-5%").unwrap();
        assert_eq!(
            eval(&e, Some(&s), (1, 0), (1, 0)),
            eval(
                &parse_expression("=$H2<-0.05").unwrap(),
                Some(&s),
                (1, 0),
                (1, 0)
            )
        );
        assert!(parse_expression("$H2<%").is_none());
        assert!(parse_expression("SUM(G2:G5)>0").is_none());
        assert!(parse_expression("'Other'!G2<0").is_none());
    }
}
