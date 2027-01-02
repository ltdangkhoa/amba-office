//! What a formula reads (its precedent areas on its own sheet) and which formulas of a
//! sheet depend, transitively, on a set of cells: the scope of the cell splice's
//! recalculation.
//!
//! A formula whose precedents cannot be known from its text is flagged instead: defined
//! names, structured references, `INDIRECT`/`OFFSET`, volatile functions, references to
//! other sheets, spill references (`A1#`). The caller decides what a flag means (the splice
//! falls back to the engine's whole-sheet recalculation).

use crate::let_vars::written_out;
use std::collections::{HashMap, HashSet};

use super::sheet_key;
use crate::verifier::refs;

/// Last 0-based row and column of a sheet.
pub(crate) const LAST_ROW: u32 = 1_048_575;
pub(crate) const LAST_COL: u32 = 16_383;

/// A rectangle of cells, 0-based and inclusive, with the `$` of each bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Area {
    pub r0: u32,
    pub c0: u32,
    pub r1: u32,
    pub c1: u32,
    /// `$` on r0, c0, r1, c1.
    pub abs: [bool; 4],
    /// A whole-column (`A:C`) or whole-row (`1:3`) reference.
    pub whole: bool,
}

impl Area {
    pub(crate) fn contains(&self, row: u32, col: u32) -> bool {
        (self.r0..=self.r1).contains(&row) && (self.c0..=self.c1).contains(&col)
    }

    /// The area of a shared formula member `(dr, dc)` away from its master; `None` when a
    /// bound leaves the sheet (the member reads `#REF!` there).
    pub(crate) fn shifted(&self, dr: i64, dc: i64) -> Option<Area> {
        let mv = |v: u32, abs: bool, d: i64, max: u32| -> Option<u32> {
            if abs || d == 0 {
                return Some(v);
            }
            let n = v as i64 + d;
            (0..=max as i64).contains(&n).then_some(n as u32)
        };
        let whole_cols = self.whole && self.r0 == 0 && self.r1 == LAST_ROW;
        let whole_rows = self.whole && self.c0 == 0 && self.c1 == LAST_COL;
        let (r0, r1) = if whole_cols {
            (self.r0, self.r1)
        } else {
            (
                mv(self.r0, self.abs[0], dr, LAST_ROW)?,
                mv(self.r1, self.abs[2], dr, LAST_ROW)?,
            )
        };
        let (c0, c1) = if whole_rows {
            (self.c0, self.c1)
        } else {
            (
                mv(self.c0, self.abs[1], dc, LAST_COL)?,
                mv(self.c1, self.abs[3], dc, LAST_COL)?,
            )
        };
        Some(Area {
            r0: r0.min(r1),
            c0: c0.min(c1),
            r1: r0.max(r1),
            c1: c0.max(c1),
            ..*self
        })
    }
}

/// What a formula's text says about its precedents.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct FormulaInfo {
    /// Areas on the formula's own sheet (unqualified or qualified with its name).
    pub areas: Vec<Area>,
    /// Sheets other than its own it names (keys of [`sheet_key`]).
    pub other_sheets: Vec<String>,
    /// Areas on those sheets: index in `other_sheets`, area.
    pub outside: Vec<(usize, Area)>,
    /// A name that is not a function, a reference or a logical: a defined name, a `LET`
    /// variable.
    pub names: bool,
    /// `[…]`: a structured reference or an external workbook.
    pub structured: bool,
    /// Precedents computed at evaluation (`INDIRECT`, `OFFSET`, `A1:INDEX(…)`), or on every sheet
    /// between two (`Jan:Mar!A1`).
    pub dynamic_refs: bool,
    /// `RAND`, `NOW`, `TODAY`…: a new value on every calculation.
    pub volatile: bool,
    /// `SUBTOTAL` or `AGGREGATE`: the value depends on hidden rows.
    pub subtotal: bool,
    /// A spill reference (`A1#`).
    pub spill_ref: bool,
}

impl FormulaInfo {
    /// Whether every precedent is one of `areas` or on `other_sheets`.
    pub(crate) fn known(&self) -> bool {
        !(self.names || self.structured || self.dynamic_refs || self.spill_ref)
    }
}

const VOLATILE: [&str; 7] = [
    "RAND",
    "RANDBETWEEN",
    "RANDARRAY",
    "NOW",
    "TODAY",
    "CELL",
    "INFO",
];

/// Functions whose precedents are computed at evaluation.
const DYNAMIC: [&str; 2] = ["INDIRECT", "OFFSET"];

/// Whether `formula` calls a function with another value on every occasion, for which a spreadsheet writes
/// the attribute `ca` itself. It does so for `OFFSET` and `INDIRECT` too, but these have a value that holds:
/// calculated here they lose the attribute, as any other formula, and one that is kept has it.
pub(crate) fn is_volatile(formula: &str) -> bool {
    calls(formula, |name| {
        VOLATILE.iter().any(|f| name.eq_ignore_ascii_case(f))
    })
}

/// Whether `formula` calls a function whose name, without `_xlfn.`, `is` one that is looked for.
pub(crate) fn calls(formula: &str, mut is: impl FnMut(&str) -> bool) -> bool {
    let b = formula.as_bytes();
    let (mut word, mut i) = (0, 0);
    while i < b.len() {
        match b[i] {
            quote @ (b'"' | b'\'') => {
                i += 1;
                i += b[i..].iter().take_while(|c| **c != quote).count() + 1;
                word = i;
            }
            b'(' => {
                // Without `_xlfn.`; no other function ends in a dot and one of these names.
                let name = formula[word..i].rsplit('.').next().unwrap_or_default();
                if is(name) {
                    return true;
                }
                i += 1;
                word = i;
            }
            c if c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.') || !c.is_ascii() => i += 1,
            _ => {
                i += 1;
                word = i;
            }
        }
    }
    false
}

/// One bound of an area token: (row, col) parts with their `$`.
type Bound = (Option<(bool, u32)>, Option<(bool, u32)>);

fn parse_bound(s: &str) -> Option<Bound> {
    if let Some(c) = refs::parse_cell(s) {
        return Some((Some((c.abs_row, c.row)), Some((c.abs_col, c.col))));
    }
    let (abs, rest) = s.strip_prefix('$').map(|r| (true, r)).unwrap_or((false, s));
    if !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()) {
        let r: u32 = rest.parse().ok()?;
        return (1..=LAST_ROW + 1)
            .contains(&r)
            .then_some((Some((abs, r - 1)), None));
    }
    if !rest.is_empty() && rest.len() <= 3 && rest.bytes().all(|b| b.is_ascii_alphabetic()) {
        let c = refs::letters_to_col(&rest.to_ascii_uppercase())?;
        return (c <= LAST_COL).then_some((None, Some((abs, c))));
    }
    None
}

/// The area of an A1 token (`B2`, `$A$1:C9`, `A:C`, `1:3`), if it is one.
pub(crate) fn parse_area(tok: &str) -> Option<Area> {
    let mut parts = tok.split(':');
    let a = parts.next()?;
    let b = parts.next();
    if parts.next().is_some() || a.is_empty() || b.is_some_and(str::is_empty) {
        return None;
    }
    let (ra, ca) = parse_bound(a)?;
    let (rb, cb) = match b {
        Some(b) => parse_bound(b)?,
        None => (ra, ca),
    };
    let ((ar0, r0), (ac0, c0), (ar1, r1), (ac1, c1), whole) = match (ra, ca, rb, cb) {
        (Some(r0), Some(c0), Some(r1), Some(c1)) => (r0, c0, r1, c1, false),
        (None, Some(c0), None, Some(c1)) if b.is_some() => {
            ((true, 0), c0, (true, LAST_ROW), c1, true)
        }
        (Some(r0), None, Some(r1), None) if b.is_some() => {
            (r0, (true, 0), r1, (true, LAST_COL), true)
        }
        _ => return None,
    };
    Some(Area {
        r0: r0.min(r1),
        c0: c0.min(c1),
        r1: r0.max(r1),
        c1: c0.max(c1),
        abs: [ar0, ac0, ar1, ac1],
        whole,
    })
}

/// A call that is being read, with its arguments so far.
#[derive(Default)]
struct Call {
    name: String,
    args: Vec<Arg>,
}

/// An argument of a [`Call`].
#[derive(Clone, Copy, Default)]
struct Arg {
    /// How many areas there were before it, on the own sheet and on others.
    before: (usize, usize),
    tokens: usize,
    /// The whole number it begins with.
    number: Option<u32>,
}

impl Call {
    fn token(&mut self) -> &mut Arg {
        let last = self.args.last_mut().expect("a call has an argument");
        last.tokens += 1;
        last
    }

    /// The area that argument `i` is, on its own: `true` for one of another sheet, and its place.
    fn area(&self, i: usize, out: &FormulaInfo) -> Option<(bool, usize)> {
        let a = self.args.get(i).filter(|a| a.tokens == 1)?;
        let end = match self.args.get(i + 1) {
            Some(next) => next.before,
            None => (out.areas.len(), out.outside.len()),
        };
        match (end.0 - a.before.0, end.1 - a.before.1) {
            (1, 0) => Some((false, a.before.0)),
            (0, 1) => Some((true, a.before.1)),
            _ => None,
        }
    }
}

fn area_at(out: &mut FormulaInfo, (other, i): (bool, usize)) -> &mut Area {
    match other {
        true => &mut out.outside[i].1,
        false => &mut out.areas[i],
    }
}

/// What a function reads of its areas when that is not all of them, or more: `VLOOKUP` the column it
/// searches and the one it returns, `SUMIF` as many cells to add as it has to compare.
fn read_by(call: &Call, out: &mut FormulaInfo) {
    match call.name.as_str() {
        "VLOOKUP" => {
            let column = call.args.get(2).filter(|a| a.tokens == 1);
            let (Some(at), Some(n)) = (call.area(1, out), column.and_then(|a| a.number)) else {
                return;
            };
            let a = *area_at(out, at);
            let width = a.c1 - a.c0 + 1;
            if !(1..=width).contains(&n) || width < 3 {
                return;
            }
            let column = |c: u32| Area {
                c0: c,
                c1: c,
                abs: [a.abs[0], a.abs[1], a.abs[2], a.abs[1]],
                whole: a.whole && a.r1 == LAST_ROW,
                ..a
            };
            *area_at(out, at) = column(a.c0);
            let returned = column(a.c0 + n - 1);
            match at {
                (true, i) => out.outside.push((out.outside[i].0, returned)),
                (false, _) => out.areas.push(returned),
            }
        }
        "SUMIF" | "AVERAGEIF" if call.args.len() > 2 => {
            let (Some(tested), Some(added)) = (call.area(0, out), call.area(2, out)) else {
                out.dynamic_refs = true;
                return;
            };
            let t = *area_at(out, tested);
            let a = area_at(out, added);
            let (rows, cols) = (t.r1 - t.r0, t.c1 - t.c0);
            if rows > a.r1 - a.r0 || cols > a.c1 - a.c0 {
                a.r1 = a.r1.max(a.r0.saturating_add(rows).min(LAST_ROW));
                a.c1 = a.c1.max(a.c0.saturating_add(cols).min(LAST_COL));
                a.abs = [a.abs[0], a.abs[1], a.abs[0], a.abs[1]];
                // Copied along, a range that grows has another size in each cell.
                out.dynamic_refs |= t.abs[0] != t.abs[2] || t.abs[1] != t.abs[3];
            }
        }
        _ => {}
    }
}

/// Reads the precedents of `formula` (without its leading `=`), written on sheet `own`.
pub(crate) fn analyze(formula: &str, own: &str) -> FormulaInfo {
    let own = sheet_key(own);
    let formula = &*written_out(formula);
    let mut out = FormulaInfo::default();
    let chars: Vec<char> = formula.chars().collect();
    let n = chars.len();
    let mut i = 0;
    let qualified = |out: &mut FormulaInfo, sheet: &str, tok: &str| {
        let key = sheet_key(sheet);
        if !sheet.contains(':') && key == own {
            match parse_area(tok) {
                Some(a) => out.areas.push(a),
                // Nothing is read of `Own!#REF!`.
                None => out.names |= !tok.is_empty(),
            }
        } else {
            // `Inputs!Rate`: a name of that sheet may stand for cells of any sheet. Nothing is
            // read here of `Inputs!#REF!`.
            let area = parse_area(tok);
            out.names |= !tok.is_empty() && area.is_none();
            out.dynamic_refs |= sheet.contains(':');
            let i = out.other_sheets.iter().position(|k| *k == key);
            let i = i.unwrap_or_else(|| {
                out.other_sheets.push(key);
                out.other_sheets.len() - 1
            });
            out.outside.extend(area.map(|a| (i, a)));
        }
    };
    let take_ref = |i: &mut usize| -> String {
        let s = *i;
        while *i < n && (chars[*i].is_alphanumeric() || matches!(chars[*i], '$' | ':' | '_' | '.'))
        {
            *i += 1;
        }
        chars[s..*i].iter().collect()
    };
    let mut calls: Vec<Call> = vec![];
    while i < n {
        let c = chars[i];
        if let Some(call) = calls.last_mut() {
            match c {
                ',' => {
                    call.args.push(Arg {
                        before: (out.areas.len(), out.outside.len()),
                        ..Default::default()
                    });
                }
                ')' | '}' | ' ' | '\n' | '\r' | '\t' => {}
                _ => call.token().number = None,
            }
        }
        match c {
            '"' => {
                i += 1;
                while i < n {
                    if chars[i] == '"' {
                        if chars.get(i + 1) == Some(&'"') {
                            i += 2;
                            continue;
                        }
                        break;
                    }
                    i += 1;
                }
                i += 1;
            }
            '[' => {
                out.structured = true;
                let mut depth = 0;
                while i < n {
                    match chars[i] {
                        '[' => depth += 1,
                        ']' => {
                            depth -= 1;
                            if depth == 0 {
                                i += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
            }
            '\'' => {
                let mut name = String::new();
                i += 1;
                while i < n {
                    if chars[i] == '\'' {
                        if chars.get(i + 1) == Some(&'\'') {
                            name.push('\'');
                            i += 2;
                            continue;
                        }
                        break;
                    }
                    name.push(chars[i]);
                    i += 1;
                }
                i += 1;
                if chars.get(i) == Some(&'!') {
                    i += 1;
                    let tok = take_ref(&mut i);
                    qualified(&mut out, &name, &tok);
                    // `Data!#REF!` is no `Data!A1#`.
                    if chars.get(i) == Some(&'#') && !tok.is_empty() {
                        out.spill_ref = true;
                    }
                } else {
                    out.names = true;
                }
            }
            '#' => {
                // An error literal (`#REF!`, `#N/A`, `#DIV/0!`).
                i += 1;
                while i < n && (chars[i].is_alphanumeric() || matches!(chars[i], '/' | '!' | '?')) {
                    i += 1;
                }
            }
            c if c.is_alphanumeric() || c == '_' || c == '$' || c == '\\' => {
                let s = i;
                while i < n
                    && (chars[i].is_alphanumeric()
                        || matches!(chars[i], '_' | '$' | '.' | ':' | '\\'))
                {
                    i += 1;
                }
                let tok: String = chars[s..i].iter().collect();
                if c.is_ascii_digit() && !tok.contains(':') {
                    if let Some(call) = calls.last_mut() {
                        let arg = call.args.last_mut().expect("a call has an argument");
                        arg.number = tok.parse().ok();
                    }
                    // A number; `E` after a digit is its exponent (`1E+3`).
                    if matches!(chars.get(i), Some('+' | '-')) && tok.ends_with(['E', 'e']) {
                        i += 1;
                    }
                    continue;
                }
                if chars.get(i) == Some(&'!') {
                    i += 1;
                    let r = take_ref(&mut i);
                    qualified(&mut out, &tok, &r);
                    // `Data!#REF!` is no `Data!A1#`.
                    if chars.get(i) == Some(&'#') && !r.is_empty() {
                        out.spill_ref = true;
                    }
                    continue;
                }
                if chars.get(i) == Some(&'(') {
                    let up = tok.to_ascii_uppercase();
                    let name = up.trim_start_matches("_XLFN.").trim_start_matches("_XLWS.");
                    out.volatile |= VOLATILE.contains(&name);
                    out.dynamic_refs |= DYNAMIC.contains(&name);
                    out.subtotal |= matches!(name, "SUBTOTAL" | "AGGREGATE");
                    out.names |= matches!(name, "LET" | "LAMBDA");
                    // `A1:INDEX(…)`.
                    out.dynamic_refs |= name.contains(':');
                    calls.push(Call {
                        name: name.to_string(),
                        args: vec![Arg {
                            before: (out.areas.len(), out.outside.len()),
                            ..Default::default()
                        }],
                    });
                    i += 1;
                    continue;
                }
                if let Some(a) = parse_area(&tok) {
                    out.areas.push(a);
                    if chars.get(i) == Some(&'#') {
                        out.spill_ref = true;
                    }
                    continue;
                }
                if !tok.eq_ignore_ascii_case("TRUE") && !tok.eq_ignore_ascii_case("FALSE") {
                    out.names = true;
                }
            }
            '(' | '{' => {
                calls.push(Call {
                    args: vec![Arg::default()],
                    ..Default::default()
                });
                i += 1;
            }
            ')' | '}' => {
                if let Some(call) = calls.pop() {
                    read_by(&call, &mut out);
                }
                i += 1;
            }
            // `INDEX(…):A5`, `A1 : B2`.
            ':' => {
                out.dynamic_refs = true;
                i += 1;
            }
            _ => i += 1,
        }
    }
    out
}

/// Areas taller than this go to the list checked for every cell, not the column buckets.
const TALL: u32 = 4_096;
/// Areas wider than this go to the list checked for every cell.
const WIDE: u32 = 64;

/// Per column: (first row, last row, formula) sorted by first row, and the tallest span.
type Bucket = (Vec<(u32, u32, u32)>, u32);

/// The formulas of one sheet by the cells they read.
#[derive(Debug, Default)]
pub(crate) struct DepIndex {
    /// 0-based (row, col) of each formula.
    pub cells: Vec<(u32, u32)>,
    by_col: HashMap<u32, Bucket>,
    /// Tall or wide areas: (area, formula).
    big: Vec<(Area, u32)>,
}

impl DepIndex {
    /// Adds the formula at `at` that reads `areas`.
    pub(crate) fn add(&mut self, at: (u32, u32), areas: &[Area]) {
        let idx = self.cells.len() as u32;
        self.cells.push(at);
        for a in areas {
            if a.r1 - a.r0 >= TALL || a.c1 - a.c0 >= WIDE {
                self.big.push((*a, idx));
                continue;
            }
            for col in a.c0..=a.c1 {
                let e = self.by_col.entry(col).or_default();
                e.0.push((a.r0, a.r1, idx));
                e.1 = e.1.max(a.r1 - a.r0);
            }
        }
    }

    /// Sorts the buckets; call once after the last [`DepIndex::add`].
    pub(crate) fn finish(&mut self) {
        for (v, _) in self.by_col.values_mut() {
            v.sort_unstable();
        }
    }

    /// Formulas reading cell `(row, col)`, passed to `hit`.
    fn readers(&self, row: u32, col: u32, mut hit: impl FnMut(u32)) {
        if let Some((v, tallest)) = self.by_col.get(&col) {
            let end = v.partition_point(|e| e.0 <= row);
            let floor = row.saturating_sub(*tallest);
            for e in v[..end].iter().rev() {
                if e.0 < floor {
                    break;
                }
                if e.1 >= row {
                    hit(e.2);
                }
            }
        }
        for (a, i) in &self.big {
            if a.contains(row, col) {
                hit(*i);
            }
        }
    }

    /// Formulas (indexes into [`DepIndex::cells`]) that read any of `changed`, directly or
    /// through other formulas, in discovery order; `None` past `limit`.
    pub(crate) fn dependents(&self, changed: &[(u32, u32)], limit: usize) -> Option<Vec<u32>> {
        let mut seen: HashSet<u32> = HashSet::new();
        let mut out = Vec::new();
        let mut work: Vec<(u32, u32)> = changed.to_vec();
        while let Some((r, c)) = work.pop() {
            let mut found = Vec::new();
            self.readers(r, c, |i| found.push(i));
            for i in found {
                if seen.insert(i) {
                    out.push(i);
                    if out.len() > limit {
                        return None;
                    }
                    work.push(self.cells[i as usize]);
                }
            }
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_deleted_reference_reads_nothing_whatever_its_sheet() {
        for f in ["S!#REF!+S!B2", "'S'!#REF!*B2", "Data!#REF!+B2", "#REF!+B2"] {
            let info = analyze(f, "S");
            assert!(info.known(), "{f}");
            assert_eq!(info.areas.len(), 1, "{f}");
        }
        assert!(!analyze("S!Rate", "S").known());
    }

    #[test]
    fn a_volatile_function_is_found_outside_texts_and_sheet_names() {
        for f in [
            "NOW()",
            "1+today()",
            "_xlfn.RANDARRAY(2)",
            "IF(A1=\"a\"\"(\",1,RAND()*2)",
        ] {
            assert!(is_volatile(f), "{f}");
        }
        for f in [
            "SUM(OFFSET(A1,1,0))",
            "\"NOW(\"",
            "'NOW('!A1",
            "KNOWNOW()",
            "SUM(A1)",
            "NOW",
            "",
        ] {
            assert!(!is_volatile(f), "{f}");
        }
    }

    #[test]
    fn precedents_are_read_from_the_text() {
        let f = analyze("SUM(C2:G2)+$A$1*'Data'!B3+Own!Z9+\"A1\"&1E+3", "Own");
        assert_eq!(f.areas.len(), 3, "{f:?}");
        assert_eq!((f.areas[0].r0, f.areas[0].c0, f.areas[0].c1), (1, 2, 6));
        assert!(f.areas[1].abs.iter().all(|a| *a));
        assert_eq!((f.areas[2].r0, f.areas[2].c0), (8, 25));
        assert_eq!(f.other_sheets, vec![sheet_key("Data")]);
        assert!(f.known() && !f.volatile);

        let w = analyze("SUM(C:C)+SUM(2:3)", "S");
        assert!(w.areas.iter().all(|a| a.whole));
        assert_eq!((w.areas[0].r1, w.areas[1].c1), (LAST_ROW, LAST_COL));

        assert!(analyze("Rate*2", "S").names);
        assert!(analyze("SUM(T[Qty])", "S").structured);
        assert!(analyze("INDIRECT(\"A1\")", "S").dynamic_refs);
        assert!(analyze("_xlfn.RANDARRAY(2)", "S").volatile);
        assert!(analyze("SUBTOTAL(9,A1:A3)", "S").subtotal);
        assert!(analyze("A1#", "S").spill_ref);
        assert!(analyze("IFERROR(A1,#N/A)+TRUE", "S").known());
        let several = analyze("Sheet1:Sheet3!A1", "S");
        assert!(several.other_sheets.len() == 1 && !several.known());
        // A name of another sheet may stand for cells of this one.
        assert!(analyze("Inputs!Rate*2", "S").names);
        assert!(analyze("'My inputs'!Rate*2", "S").names);
        assert!(!analyze("Inputs!$B$2+SUM('My inputs'!A:B)", "S").names);
    }

    /// The areas a formula of sheet `S` reads, with the sheet of those outside.
    fn read(formula: &str) -> Vec<String> {
        let f = analyze(formula, "S");
        assert!(f.known(), "{formula}: {f:?}");
        let name = |a: &Area| {
            let cell = |r, c| crate::xlsx::cell_name(r, c);
            format!("{}:{}", cell(a.r0, a.c0), cell(a.r1, a.c1))
        };
        let own = f.areas.iter().map(name);
        let outside = f.outside.iter();
        let outside = outside.map(|(i, a)| format!("{}!{}", f.other_sheets[*i], name(a)));
        own.chain(outside).collect()
    }

    #[test]
    fn a_lookup_reads_two_columns_and_a_conditional_sum_as_many_cells_as_it_tests() {
        for (formula, areas) in [
            (
                "VLOOKUP(A1,Data!$A$2:$D$9,3,0)",
                "A1:A1 data!A2:A9 data!C2:C9",
            ),
            ("VLOOKUP(A1,B2:F9,5,0)*2", "A1:A1 B2:B9 F2:F9"),
            ("VLOOKUP(A1,B2:F9,1,0)", "A1:A1 B2:B9 B2:B9"),
            (
                "IFERROR(VLOOKUP(LEFT(A1,2),B2:F9, 2 ,0),G1)",
                "A1:A1 B2:B9 C2:C9 G1:G1",
            ),
            // The column is not known, or there is none.
            ("VLOOKUP(A1,B2:F9,H1,0)", "A1:A1 B2:F9 H1:H1"),
            ("VLOOKUP(A1,B2:F9,1+2,0)", "A1:A1 B2:F9"),
            ("VLOOKUP(A1,B2:F9,2*H1,0)", "A1:A1 B2:F9 H1:H1"),
            ("VLOOKUP(A1,B2:F9,7,0)", "A1:A1 B2:F9"),
            ("SUMIF(A1:A9,1,B1)", "A1:A9 B1:B9"),
            ("SUMIF(A1:A9,C1,B1:B9)", "A1:A9 C1:C1 B1:B9"),
            ("SUMIF(Data!A1:B9,1,Data!F1:F9)", "data!A1:B9 data!F1:G9"),
            ("SUMIF(A1:A9,1)", "A1:A9"),
            ("SUM({1,2,3},A1)", "A1:A1"),
        ] {
            assert_eq!(read(formula).join(" "), areas, "{formula}");
        }
        for f in [
            "SUM(A1:INDEX(B1:B9,3))",
            "SUM(INDEX(B1:B9,3):B9)",
            "SUMIF(A1:A9,1,CHOOSE(1,B1,C1))",
            "SUMIF($A$1:A9,1,B1)",
        ] {
            assert!(!analyze(f, "S").known(), "{f}");
        }
    }

    #[test]
    fn shared_members_shift_relative_bounds_only() {
        let a = parse_area("$A1:B$2").unwrap();
        let s = a.shifted(3, 2).unwrap();
        assert_eq!((s.r0, s.c0, s.r1, s.c1), (1, 0, 3, 3));
        assert!(parse_area("A1").unwrap().shifted(-1, 0).is_none());
        let col = parse_area("C:C").unwrap().shifted(5, 1).unwrap();
        assert_eq!((col.r0, col.r1, col.c0), (0, LAST_ROW, 3));
    }

    #[test]
    fn dependents_follow_chains_and_long_ranges() {
        let mut ix = DepIndex::default();
        // H1 = SUM(C1:G1), I1 = H1*2, J1 = SUM(H:H), K5 = A5.
        ix.add((0, 7), &[parse_area("C1:G1").unwrap()]);
        ix.add((0, 8), &[parse_area("H1").unwrap()]);
        ix.add((0, 9), &[parse_area("H:H").unwrap()]);
        ix.add((4, 10), &[parse_area("A5").unwrap()]);
        ix.finish();
        let mut d = ix.dependents(&[(0, 3)], 100).unwrap();
        d.sort_unstable();
        assert_eq!(d, [0, 1, 2]);
        assert!(ix.dependents(&[(1, 3)], 100).unwrap().is_empty());
        assert!(ix.dependents(&[(0, 3)], 1).is_none());
        let mut cyc = DepIndex::default();
        cyc.add((0, 0), &[parse_area("B1").unwrap()]);
        cyc.add((0, 1), &[parse_area("A1").unwrap()]);
        cyc.finish();
        assert_eq!(cyc.dependents(&[(0, 0)], 10).unwrap().len(), 2);
    }
}
