//! Defined names (`Rate`, `Sheet2!Rate`) read as what they stand for, for every calculation of a
//! formula: after an edit ([`crate::xlsx::recalc`]) and for display ([`crate::xlsx::view`]).
//!
//! A name is resolved when it stands for cells with a fixed place on a sheet of the workbook
//! (`Inputs!$B$2`, `Inputs!$B$3:$B$9`, `Inputs!$A:$C`), for a part of a table (`Sales[Qty]`: the cells
//! that has now, see `structured_eval`) or for one number, text or logical. Its text
//! is put in its place, in brackets where the formula would be read in another way. A name of the
//! formula's own sheet goes before one of the workbook, and `Sheet2!Rate` is only that sheet's.
//! Upper and lower case count as equal.
//!
//! Any other name is left as it is, and the formula has no value here: one that stands for a
//! formula, for another name, for several areas, for whole rows or for cells of another file; one with
//! `#REF!`; and one with a relative reference (`Sales[@Qty]` too), which means other cells in every cell
//! that uses it. So are a name beside `:` (`Start:End`) or before `#`, and all names of a
//! formula with `LAMBDA`, or with a `LET` that cannot be written out: their variables may
//! be called like one.

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};

use super::sheet_key;
use super::structured_eval::{resolve_absolute, TableRefs};
use crate::a1::{parse_cell_ref, parse_col_ref};
use crate::let_vars::written_out;
use crate::verifier::xml::El;

/// The defined names of a workbook.
#[derive(Clone, Debug, Default)]
pub struct Names {
    /// By [`name_key`], and the [`sheet_key`] of the sheet a name is local to: the text it stands
    /// for, `None` when it is not resolved.
    list: HashMap<(String, Option<String>), Option<String>>,
}

/// Key of a name: upper and lower case are the same.
pub(crate) fn name_key(name: &str) -> String {
    name.to_lowercase()
}

impl Names {
    /// `names`: the name, the tab index of the sheet it is local to, and its text; `sheets`: all
    /// sheet names in tab order; `tables`: the tables of all sheets, only needed when a text has a
    /// bracket ([`in_table`]); `clock`: the calculation knows what time it is, so a name that stands
    /// for `TODAY()` or `NOW()` is resolved too.
    pub(crate) fn new<'a>(
        names: impl IntoIterator<Item = (&'a str, Option<usize>, &'a str)>,
        sheets: &[String],
        tables: &[TableRefs],
        clock: bool,
    ) -> Self {
        let keys: Vec<String> = sheets.iter().map(|s| sheet_key(s)).collect();
        let mut list = HashMap::new();
        for (name, local, text) in names {
            let local = match local.map(|i| keys.get(i)) {
                None => None,
                Some(Some(key)) => Some(key.clone()),
                // Local to a sheet that is not there.
                Some(None) => continue,
            };
            list.entry((name_key(name), local)).or_insert_with(|| {
                let time = if clock { time_function(text) } else { None };
                time.or_else(|| stands_for(text, &keys, tables))
            });
        }
        Self { list }
    }

    /// The names in the root element of `xl/workbook.xml`. One that stands for a part of a table is not
    /// resolved: that needs the tables.
    pub fn of_workbook(root: &El) -> Self {
        Self::of_workbook_with(root, &[], false)
    }

    /// [`Names::of_workbook`] with the tables of all sheets, and with `clock` as in [`Names::new`].
    pub(crate) fn of_workbook_with(root: &El, tables: &[TableRefs], clock: bool) -> Self {
        let Some(names) = root.child("definedNames") else {
            return Self::default();
        };
        let sheets: Vec<String> = root
            .child("sheets")
            .map(|s| s.els().map(|e| e.get("name").unwrap_or("").to_string()))
            .into_iter()
            .flatten()
            .collect();
        let found: Vec<(&str, Option<usize>, String)> = names
            .els()
            .filter_map(|e| {
                // Not a number: local to a sheet that is not known.
                let local = e
                    .get("localSheetId")
                    .map(|i| i.parse().unwrap_or(usize::MAX));
                Some((e.get("name")?, local, e.text()))
            })
            .collect();
        Self::new(
            found.iter().map(|(n, local, text)| (*n, *local, &**text)),
            &sheets,
            tables,
            clock,
        )
    }

    /// `formula` of a cell on `sheet` with the text of each resolved name in its place, and every `LET` written
    /// out.
    pub fn resolve<'a>(&self, formula: &'a str, sheet: &str) -> Cow<'a, str> {
        match written_out(formula) {
            Cow::Borrowed(text) => self.put_in(text, sheet),
            Cow::Owned(text) => Cow::Owned(self.put_in(&text, sheet).into_owned()),
        }
    }

    /// The text of the cells that `name` stands for in a formula on `sheet`. It may have its own sheet before it
    /// (`Sheet2!Rate`).
    pub(crate) fn cells_of(&self, name: &str, sheet: &str) -> Option<&str> {
        match &words(name)[..] {
            [w] if (w.from, w.to) == (0, name.len()) => {
                let text = self.find(w, &sheet_key(sheet))?;
                let inner = text.strip_prefix('(').and_then(|t| t.strip_suffix(')'));
                Some(inner.unwrap_or(text))
            }
            _ => None,
        }
    }

    fn put_in<'a>(&self, formula: &'a str, sheet: &str) -> Cow<'a, str> {
        if self.list.is_empty() {
            return Cow::Borrowed(formula);
        }
        let own = sheet_key(sheet);
        let mut out = String::new();
        let mut done = 0;
        for w in words(formula) {
            if let (false, Some(text)) = (w.joined, self.find(&w, &own)) {
                out.push_str(&formula[done..w.from]);
                out.push_str(text);
                done = w.to;
            }
        }
        if done == 0 {
            return Cow::Borrowed(formula);
        }
        out.push_str(&formula[done..]);
        Cow::Owned(out)
    }

    fn find(&self, w: &Word<'_>, own: &str) -> Option<&str> {
        let name = name_key(w.name);
        let text = match &w.sheet {
            Some(sheet) => self.list.get(&(name, Some(sheet_key(sheet)))),
            // A name of the sheet hides the workbook's, also when it is not resolved.
            None => match self.list.get(&(name.clone(), Some(own.to_string()))) {
                Some(local) => Some(local),
                None => self.list.get(&(name, None)),
            },
        };
        text?.as_deref()
    }
}

/// Whether `formula` holds one of `names` ([`name_key`]), on whichever sheet they are.
pub(crate) fn uses_any(formula: &str, names: &BTreeSet<String>) -> bool {
    !names.is_empty()
        && words(&written_out(formula))
            .iter()
            .any(|w| names.contains(&name_key(w.name)))
}

/// The names `formula` holds ([`name_key`]), resolved or not.
pub(crate) fn used_names(formula: &str) -> Vec<String> {
    let formula = written_out(formula);
    words(&formula).iter().map(|w| name_key(w.name)).collect()
}

/// Whether the text of a name may stand for a part of a table.
pub(crate) fn in_table(text: &str) -> bool {
    text.contains('[')
}

/// What is put in place of a name with the text `text`; `None`: it is not resolved.
fn stands_for(text: &str, sheets: &[String], tables: &[TableRefs]) -> Option<String> {
    let text = text.trim();
    let text = text.strip_prefix('=').unwrap_or(text).trim();
    if text.eq_ignore_ascii_case("TRUE") || text.eq_ignore_ascii_case("FALSE") {
        return Some(text.to_ascii_uppercase());
    }
    if let Some(inner) = text.strip_prefix('"') {
        let inner = inner.strip_suffix('"')?;
        return (!inner.replace("\"\"", "").contains('"')).then(|| text.to_string());
    }
    if in_table(text) {
        // On no sheet, so that the cells come with theirs; a this-row form has no fixed row.
        return cells(&resolve_absolute(text, "", 0, 0, tables), sheets);
    }
    number(text).or_else(|| cells(text, sheets))
}

/// `TODAY()` or `NOW()`, when that is all of the text of a name.
fn time_function(text: &str) -> Option<String> {
    let text = text.trim();
    let text = text.strip_prefix('=').unwrap_or(text).trim();
    let known = ["TODAY()", "NOW()"];
    let found = known.iter().find(|f| text.eq_ignore_ascii_case(f))?;
    Some((*found).to_string())
}

/// A number, with its sign in brackets: `2^Rate` and `-Rate` mean the number as a whole.
fn number(text: &str) -> Option<String> {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let plain = digits.strip_suffix('%').unwrap_or(digits);
    if !plain.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        return None;
    }
    plain.parse::<f64>().ok().filter(|n| n.is_finite())?;
    Some(if negative {
        format!("(-{digits})")
    } else {
        digits.to_string()
    })
}

/// Cells with a fixed place on one of `sheets` (keys).
fn cells(text: &str, sheets: &[String]) -> Option<String> {
    let (sheet, area) = if text.starts_with('\'') {
        let end = after_quotes(text.as_bytes(), 0);
        (unquoted(&text[..end]), text[end..].strip_prefix('!')?)
    } else {
        let (sheet, area) = text.split_once('!')?;
        (sheet.to_string(), area)
    };
    if !sheets.contains(&sheet_key(&sheet)) {
        return None;
    }
    // `$A$1`, or `$A` as a part of whole columns.
    let fixed = |corner: &str| corner.strip_prefix('$').is_some_and(|c| c.contains('$'));
    let cell = |corner: &str| fixed(corner) && parse_cell_ref(corner).is_some();
    let column = |corner: &str| corner.starts_with('$') && parse_col_ref(corner).is_some();
    let read = match area.split_once(':') {
        None => cell(area),
        Some((a, b)) => (cell(a) && cell(b)) || (column(a) && column(b)),
    };
    read.then(|| format!("'{}'!{area}", sheet.replace('\'', "''")))
}

/// A word of a formula that may be a defined name.
struct Word<'a> {
    /// Its place, the sheet before it included.
    from: usize,
    to: usize,
    /// The sheet named before it.
    sheet: Option<String>,
    name: &'a str,
    /// It stands beside `:` or before `#`, or the sheet before it was not read.
    joined: bool,
}

/// The words of `formula` that are no function, cell, logical, table or part of another file; none
/// when it has variables of its own (`LET`, `LAMBDA`).
fn words(formula: &str) -> Vec<Word<'_>> {
    scan(formula, false)
}

/// [`words`]; with `all` those of a formula with variables too (a file writes its variables as `_xlpm.x`, never like a
/// name), names that are called like a function, and the names of `[0]!Rate`, this workbook, whose sheet
/// is then an empty text.
fn scan(formula: &str, all: bool) -> Vec<Word<'_>> {
    let b = formula.as_bytes();
    let word_end = |from: usize| {
        let rest = b.get(from..).unwrap_or_default();
        from + rest.iter().take_while(|c| in_name(**c)).count()
    };
    let next_sign = |from: usize| b[from..].iter().find(|c| !c.is_ascii_whitespace()).copied();
    let mut out = Vec::new();
    // The sheet just before and where it starts; the last sign before that.
    let mut sheet: Option<(usize, String)> = None;
    let mut before = 0;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            c if c.is_ascii_whitespace() => {
                i += 1;
                continue;
            }
            b'"' => i = after_quotes(b, i),
            b'\'' => {
                let end = after_quotes(b, i);
                let quoted = &formula[i..end];
                let is_sheet = b.get(end) == Some(&b'!');
                if is_sheet && !quoted.contains('[') {
                    sheet = Some((i, unquoted(quoted)));
                    i = end + 1;
                    continue;
                }
                // A sheet of another file.
                i = if is_sheet { word_end(end + 1) } else { end };
            }
            // A table's column, or another file and what is named of it.
            b'[' if all && formula[i..].starts_with("[0]!") => {
                sheet = Some((i, String::new()));
                i += 4;
                continue;
            }
            b'[' => {
                i = word_end(after_brackets(b, i));
                if b.get(i) == Some(&b'!') {
                    i = word_end(i + 1);
                }
            }
            // An error (`#N/A`), or the sign after the first cell of a spill.
            b'#' => {
                i += 1;
                let of_error = |c: &&u8| c.is_ascii_alphanumeric() || b"/!?_".contains(c);
                i += b[i..].iter().take_while(of_error).count();
            }
            c if c.is_ascii_digit() || c == b'.' => {
                let end = word_end(i);
                // The sign of an exponent: `1.5E-3`.
                let exponent =
                    matches!(b[end - 1], b'e' | b'E') && matches!(b.get(end), Some(b'+' | b'-'));
                i = if exponent { word_end(end + 1) } else { end };
            }
            c if in_name(c) => {
                let (start, end) = (i, word_end(i));
                let name = &formula[start..end];
                i = end;
                let at_once = b.get(end).copied();
                if at_once == Some(b'!') {
                    sheet = Some((start, name.to_string()));
                    i = end + 1;
                    continue;
                }
                let next = next_sign(end);
                if next == Some(b'(') && !all {
                    let up = name.to_ascii_uppercase();
                    let plain = up.trim_start_matches("_XLFN.").trim_start_matches("_XLWS.");
                    if matches!(plain, "LET" | "LAMBDA") {
                        return Vec::new();
                    }
                } else if at_once != Some(b'[')
                    && !name.contains('$')
                    && parse_cell_ref(name).is_none()
                    && !name.eq_ignore_ascii_case("TRUE")
                    && !name.eq_ignore_ascii_case("FALSE")
                {
                    let (from, sheet) = match sheet.take() {
                        Some((from, sheet)) => (from, Some(sheet)),
                        None => (start, None),
                    };
                    out.push(Word {
                        from,
                        to: end,
                        sheet,
                        name,
                        joined: matches!(before, b':' | b'!')
                            || next == Some(b':')
                            || at_once == Some(b'#'),
                    });
                }
            }
            _ => i += 1,
        }
        sheet = None;
        before = b[i - 1];
    }
    out
}

fn in_name(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'$' | b'\\' | b'?') || b >= 0x80
}

/// The name in `quoted`, a sheet in single quotes.
fn unquoted(quoted: &str) -> String {
    let name = quoted.strip_prefix('\'').unwrap_or(quoted);
    let name = name.strip_suffix('\'').unwrap_or(name);
    name.replace("''", "'")
}

/// Index just past the text in quotes that starts at `from`; a doubled quote is part of it.
pub(super) fn after_quotes(b: &[u8], from: usize) -> usize {
    let quote = b[from];
    let mut i = from + 1;
    while i < b.len() {
        if b[i] == quote {
            if b.get(i + 1) != Some(&quote) {
                return i + 1;
            }
            i += 1;
        }
        i += 1;
    }
    b.len()
}

/// Index just past the brackets that open at `from`.
pub(super) fn after_brackets(b: &[u8], from: usize) -> usize {
    let mut depth = 0;
    let mut i = from;
    while i < b.len() {
        match b[i] {
            b'\'' => i += 1,
            b'[' => depth += 1,
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    b.len()
}

/// Another name for a defined name.
pub(super) struct Renamed<'a> {
    pub from: &'a str,
    pub to: &'a str,
    /// The sheet it is local to.
    pub local: Option<&'a str>,
    /// For a name of the workbook: the sheets ([`sheet_key`]) with a name of their own that is called the same.
    pub hidden_on: BTreeSet<String>,
    /// It stands for a `LAMBDA`, so it is called like a function.
    pub called: bool,
}

impl Renamed<'_> {
    /// `formula` of the sheet `own` with the new name; `None` when it does not use the name.
    pub(super) fn in_formula(&self, formula: &str, own: Option<&str>) -> Option<String> {
        let key = name_key(self.from);
        let own = own.map(sheet_key);
        let local = self.local.map(sheet_key);
        let b = formula.as_bytes();
        let mut out = String::new();
        let mut done = 0;
        for w in scan(formula, true) {
            if name_key(w.name) != key {
                continue;
            }
            let next = b[w.to..].iter().find(|c| !c.is_ascii_whitespace());
            if next == Some(&b'(') && !self.called {
                continue;
            }
            let on = match &w.sheet {
                Some(s) if s.is_empty() => None,
                Some(s) => Some(sheet_key(s)),
                None => own.clone(),
            };
            let meant = match &local {
                Some(l) => on.as_ref() == Some(l),
                None => !on.is_some_and(|s| self.hidden_on.contains(&s)),
            };
            if meant {
                out.push_str(&formula[done..w.to - w.name.len()]);
                out.push_str(self.to);
                done = w.to;
            }
        }
        (done > 0).then(|| out + &formula[done..])
    }
}

/// `formula` as a name can hold it, the same in every cell: each reference with its sheet, `sheet` where it
/// has none, and with `$` before its columns and rows.
pub fn with_fixed_references(formula: &str, sheet: &str) -> String {
    let b = formula.as_bytes();
    let area_end = |from: usize| {
        let more = |c: &&u8| in_name(**c) || **c == b':';
        from + b[from..].iter().take_while(more).count()
    };
    let corner = |c: &str| -> Option<String> {
        let bare = c.replace('$', "").to_ascii_uppercase();
        let letters = bare.bytes().take_while(u8::is_ascii_alphabetic).count();
        let (col, row) = bare.split_at(letters);
        let digits = !row.is_empty() && row.bytes().all(|d| d.is_ascii_digit());
        let read = match (col.is_empty(), row.is_empty()) {
            (false, false) => parse_cell_ref(&bare).is_some(),
            (false, true) => parse_col_ref(&bare).is_some(),
            (true, _) => digits,
        };
        let sign = |t: &str| {
            if t.is_empty() {
                String::new()
            } else {
                format!("${t}")
            }
        };
        read.then(|| sign(col) + &sign(row))
    };
    let area = |word: &str| -> Option<String> {
        match word.split_once(':') {
            None => corner(word).filter(|_| parse_cell_ref(&word.replace('$', "")).is_some()),
            Some((a, z)) => {
                let kind = |c: &str| {
                    (
                        c.contains(|c: char| c.is_alphabetic()),
                        c.contains(|c: char| c.is_ascii_digit()),
                    )
                };
                if kind(a) != kind(z) {
                    return None;
                }
                Some(format!("{}:{}", corner(a)?, corner(z)?))
            }
        }
    };
    let quoted = format!("'{}'!", sheet.replace('\'', "''"));
    let mut out = String::new();
    let (mut i, mut has_sheet) = (0, false);
    while i < b.len() {
        let from = i;
        match b[i] {
            b'"' | b'\'' => i = after_quotes(b, i),
            b'[' => i = after_brackets(b, i),
            b'#' => {
                i += 1;
                let of_error = |c: &&u8| c.is_ascii_alphanumeric() || b"/!?_".contains(c);
                i += b[i..].iter().take_while(of_error).count();
            }
            c if in_name(c) => {
                i = area_end(i);
                let word = &formula[from..i];
                let free = !matches!(b.get(i), Some(b'(' | b'!' | b'['));
                if let Some(fixed) = area(word).filter(|_| free) {
                    if !has_sheet {
                        out.push_str(&quoted);
                    }
                    out.push_str(&fixed);
                    has_sheet = false;
                    continue;
                }
            }
            _ => i += 1,
        }
        out.push_str(&formula[from..i]);
        has_sheet = b[i - 1] == b'!' && b[from] != b'#';
    }
    out
}

#[cfg(test)]
#[path = "tests_names.rs"]
mod tests;
