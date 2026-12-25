//! Find and replace over a workbook as the owner sees it, the pure part (X2): which cells a
//! query matches and what each would hold afterwards, as the typed input the owner's cell edit
//! writes (`=formula`, text with a leading `'`, a number as typed, `""` to clear).
//!
//! - **Look in** (Excel's choice): `Formulas` matches the stored input of every cell (the
//!   formula text with its `=`, a number as [`StyleTable::find_text`] gives it, text as it is); `Values`
//!   matches what the cell shows and leaves formula cells alone.
//! - **Entire cell** matches only when the whole text equals the query; **match case** is
//!   off by default and folds per character, so offsets never move.
//! - A formula whose new text no longer parses, or names a sheet that does not exist, is
//!   [`Outcome::Skipped`]: it is listed as a match but never written.
//! - A number whose new text still reads as a number (as typing it would) is written as one;
//!   otherwise the cell becomes text, as in Excel. Text cells stay text.
//! - In `Values`, the new text of a number is read by the signs of the display: `1.500` is 1500 in
//!   vi-VN and `13,345` is 13.345. A part of it is replaced in the number of the cell, with the
//!   digits or the time its format hides. Where that gives no certain number, the cell is
//!   [`Outcome::Skipped`].
//!
//! Coordinates are 0-based sheet rows and columns, row-major.

use crate::verifier::refs;
use serde::{Deserialize, Serialize};

use crate::numfmt::{
    decimal_point_kept, parse_grouped_number, parse_input, typed_number, FormatOptions, InputClass,
};
use crate::xlsx::paint::paint_cell;
use crate::xlsx::style_table::StyleTable;
use crate::xlsx::view::{CellValue, TileCell, ViewSheet, ViewWorkbook};

/// Which text of a cell the query is matched against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LookIn {
    /// The stored input: formulas with their `=`, numbers as the editor shows them.
    #[default]
    Formulas,
    /// What the cell shows; formula cells are not replaced.
    Values,
    /// Find only ([`crate::preview::FindOptions::look_in`]): a cell matches when its shown
    /// text or, for a formula cell, `=` and its formula matches; each cell counts once.
    /// JSON `"both"`. A replace has no single text to rewrite for it: [`scan`] refuses it,
    /// and so does a find with [`crate::preview::FindOptions::for_replace`].
    Both,
}

/// Why [`scan`] (and a find for replace) refuses [`LookIn::Both`].
pub const BOTH_NOT_FOR_REPLACE: &str =
    "lookIn \"both\" is for find only: a replace needs one text per cell (\"values\" or \"formulas\")";

/// Where to look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Within {
    /// The shown sheet.
    #[default]
    Sheet,
    /// Every sheet, in tab order.
    Workbook,
}

/// The dialog's choices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    /// Upper and lower case differ.
    pub match_case: bool,
    /// The whole text of the cell must equal the query.
    pub entire_cell: bool,
    /// Which text is matched.
    pub look_in: LookIn,
    /// Which sheets are visited.
    pub within: Within,
}

/// What a match would become.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The typed input to write.
    Replace(String),
    /// A formula whose result would not parse, or a shown number that would be none any more.
    Skipped,
}

/// One matching cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// Name of its sheet.
    pub sheet: String,
    /// Row, 0-based.
    pub row: u32,
    /// Column, 0-based.
    pub col: u32,
    /// What it would become.
    pub outcome: Outcome,
}

/// The matches of one scan.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scan {
    /// Matches, sheet by sheet, row-major.
    pub hits: Vec<Hit>,
    /// More cells would be replaced than the limit allowed; the rest were not scanned.
    pub capped: bool,
}

impl Scan {
    /// Cells that would be written.
    pub fn replaced(&self) -> usize {
        self.hits
            .iter()
            .filter(|h| matches!(h.outcome, Outcome::Replace(_)))
            .count()
    }

    /// Matching cells left alone because their result would not be valid.
    pub fn skipped(&self) -> usize {
        self.hits.len() - self.replaced()
    }
}

/// Lowercase of `c` when it is one char, so folding keeps every offset.
pub(crate) fn fold(c: char) -> char {
    let mut l = c.to_lowercase();
    match (l.next(), l.next()) {
        (Some(a), None) => a,
        _ => c,
    }
}

/// Where `find` stands in `text`, in characters: each match from its first to behind its last one, in
/// order, one after the other.
pub fn matches_in(text: &str, find: &str, o: &Options) -> Vec<(usize, usize)> {
    let t: Vec<char> = text.chars().collect();
    let f: Vec<char> = find.chars().collect();
    let mut out = Vec::new();
    if f.is_empty() {
        return out;
    }
    let eq = |a: char, b: char| {
        if o.match_case {
            a == b
        } else {
            fold(a) == fold(b)
        }
    };
    let at =
        |i: usize| t.len() - i >= f.len() && f.iter().enumerate().all(|(k, c)| eq(t[i + k], *c));
    if o.entire_cell {
        if t.len() == f.len() && at(0) {
            out.push((0, t.len()));
        }
        return out;
    }
    let mut i = 0;
    while i < t.len() {
        if at(i) {
            out.push((i, i + f.len()));
            i += f.len();
        } else {
            i += 1;
        }
    }
    out
}

/// `text` with `find` replaced by `with`, or `None` when there is no match (or `find` is empty).
pub fn replace_in_text(text: &str, find: &str, with: &str, o: &Options) -> Option<String> {
    let found = matches_in(text, find, o);
    if found.is_empty() {
        return None;
    }
    let t: Vec<char> = text.chars().collect();
    let (mut out, mut from) = (String::with_capacity(text.len()), 0);
    for (a, b) in found {
        out.extend(&t[from..a]);
        out.push_str(with);
        from = b;
    }
    out.extend(&t[from..]);
    Some(out)
}

/// Whether typing `s` into a cell stores a number or a boolean (the owner edit's own reading).
fn reads_as_typed(s: &str, opts: &FormatOptions) -> bool {
    let t = s.trim();
    if t.eq_ignore_ascii_case("true")
        || t.eq_ignore_ascii_case("false")
        || parse_grouped_number(t, opts).is_some()
    {
        return true;
    }
    let plain = !t.is_empty()
        && t.chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E'));
    (plain && t.parse::<f64>().is_ok_and(f64::is_finite)) || parse_input(t, opts).is_some()
}

/// Whether typing `s` into a cell stores a date or a time.
fn reads_as_date(s: &str, opts: &FormatOptions) -> bool {
    !s.contains('%') && parse_grouped_number(s, opts).is_none() && parse_input(s, opts).is_some()
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Formula,
    Text,
    /// A number by its own digits, with a decimal point.
    Decimal,
    /// A number by what the cell shows.
    Shown,
    Typed,
}

/// The number that `text`, a changed text of a cell's number format, shows. There one sign is always
/// the decimal one and the other stands between thousands (`13,345` is 13.345 in vi-VN and `1.500` is
/// 1500), unlike in typed text. `None` for a date and for signs that stand otherwise.
fn shown_number(text: &str, opts: &FormatOptions) -> Option<f64> {
    let digit = |c: char| c.is_ascii_digit();
    let (from, to) = (text.find(digit)?, text.rfind(digit)? + 1);
    let point = opts.locale.decimal();
    let group = if point == ',' { '.' } else { ',' };
    let core = &text[from..to];
    let (int, decimals) = core.split_once(point).unwrap_or((core, ""));
    let mut groups = int.split(group);
    let head = groups.next()?;
    let grouped = groups.all(|g| g.len() == 3) && (!int.contains(group) || head.len() <= 3);
    let int = int.replace(group, "");
    if !grouped || !int.chars().chain(decimals.chars()).all(digit) {
        return None;
    }
    let minus = if text[..from].contains(['-', '(']) {
        "-"
    } else {
        ""
    };
    let hundredths = if text[to..].contains('%') { "e-2" } else { "" };
    format!("{minus}{int}.{decimals}0{hundredths}").parse().ok()
}

/// The size of `n` to 15 digits, which is all a sheet knows of it.
fn digits15(n: f64) -> String {
    format!("{:.14e}", n.abs())
}

/// Whether both texts have a point or comma, with other numbers of digits on either side of it.
fn moves_a_sign(find: &str, with: &str) -> bool {
    let sides = |t: &str| {
        t.split_once(['.', ','])
            .map(|(l, r)| (l.chars().count(), r.chars().count()))
    };
    let (Some(old), Some(new)) = (sides(find), sides(with)) else {
        return false;
    };
    old.0 != new.0 && old.1 != new.1
}

/// The number the cell gets when a part of the text it shows is replaced: its own number with that
/// part changed, also where the text is rounded or hides a time (1234.5678 shown as `1.234,57`, with
/// `2` for `1`, is 2234.5678). `None` when nobody can say which number that is.
fn number_of_part(
    cell: &TileCell<'_>,
    n: f64,
    (old, new): (&str, &str),
    signs: bool,
    sheet: &ViewSheet,
    table: &StyleTable,
) -> Option<f64> {
    let opts = &table.format_options();
    // The signs between thousands count only where the replacement has one itself: `1.2340`, from
    // `1.234` with `40` for `4`, is 12340.
    let group = if opts.locale.decimal() == ',' {
        '.'
    } else {
        ','
    };
    let plain = |t: &str| match signs {
        true => t.to_string(),
        false => t.replace(group, ""),
    };
    let (a, b) = (plain(old), plain(new));
    let digit = |c: char| c.is_ascii_digit();
    let around = |t: &str| {
        let (from, to) = (t.find(digit)?, t.rfind(digit)? + 1);
        Some((t[..from].replace('-', ""), t[to..].to_string()))
    };
    let number = shown_number(&a, opts).zip(shown_number(&b, opts));
    let (was, is) = match number {
        // What the format puts around a number is not the cell's to change, but for a minus.
        Some(_) if around(&a) != around(&b) => return None,
        Some(read) => read,
        None if reads_as_date(old, opts) && reads_as_date(new, opts) => {
            (typed_number(old, opts)?, typed_number(new, opts)?)
        }
        None => return None,
    };
    if (was < 0.0) != (n < 0.0) {
        return None;
    }
    if digits15(was) == digits15(n) {
        return Some(is);
    }
    // Digits are hidden, and a percentage hides them in another place than its number has them.
    if number.is_some() && old.contains('%') {
        return None;
    }
    // The last digit shown is rounded, so it has to stay.
    let tail = |t: &str| {
        let core = &t[..t.rfind(digit).map_or(0, |i| i + 1)];
        let decimals = core.split_once(opts.locale.decimal()).map(|p| p.1.len());
        (decimals, core.chars().last())
    };
    if number.is_some() && tail(&a) != tail(&b) {
        return None;
    }
    let decimals = format!("{n}").split_once('.').map_or(0, |p| p.1.len());
    let size = is.abs() + (n.abs() - was.abs());
    let size: f64 = format!("{size:.decimals$}").parse().ok()?;
    let value = if is < 0.0 { -size } else { size };
    let mut changed = cell.clone();
    changed.value = CellValue::Number(value);
    let shows = paint_cell(table, sheet, &changed).formatted?.text;
    let same = match number {
        Some(_) => plain(&shows) == b,
        None => shows == new,
    };
    same.then_some(value)
}

/// The text of `cell` to match, and what kind of input it is; `None` when the cell is not
/// looked at (empty, an error, a formula in `Values`).
fn candidate(
    cell: &TileCell<'_>,
    sheet: &ViewSheet,
    table: &StyleTable,
    look_in: LookIn,
) -> Option<(String, Kind)> {
    if let Some(f) = cell.formula.as_deref() {
        return (look_in == LookIn::Formulas).then(|| (format!("={f}"), Kind::Formula));
    }
    match cell.value {
        CellValue::Text(s) => Some((s.to_string(), Kind::Text)),
        CellValue::Number(n) => {
            let (text, kind) = match look_in {
                LookIn::Formulas => {
                    let text = table.find_text(cell.style, n);
                    let decimal = text.contains('.');
                    (text, if decimal { Kind::Decimal } else { Kind::Typed })
                }
                LookIn::Values | LookIn::Both => {
                    let shown = paint_cell(table, sheet, cell).formatted?;
                    (shown.text, Kind::Shown)
                }
            };
            // In a text cell the new text is written as it is.
            let as_text = table.num_format(cell.style).input_class() == InputClass::Text;
            Some((text, if as_text { Kind::Typed } else { kind }))
        }
        CellValue::Bool(b) => Some((if b { "TRUE" } else { "FALSE" }.to_string(), Kind::Typed)),
        CellValue::Empty | CellValue::Error(_) => None,
    }
}

/// The number `n` as it is typed: `new` as it stands where that gives the same.
fn number_text(new: String, n: f64, table: &StyleTable, style: u32) -> Outcome {
    if typed_number(&new, &table.format_options()) == Some(n) {
        return Outcome::Replace(new);
    }
    let text = table.edit_text(style, n);
    Outcome::Replace(text.unwrap_or_else(|| format!("{n}")))
}

/// Whether `find` is the whole of `text`.
fn whole(text: &str, find: &str, o: &Options) -> bool {
    let all = Options {
        entire_cell: true,
        ..*o
    };
    replace_in_text(text, find, "", &all).is_some()
}

/// What `new` (the replaced text of a cell of `kind`) is written as.
fn outcome(new: String, kind: Kind, table: &StyleTable, style: u32, wb: &ViewWorkbook) -> Outcome {
    let opts = &table.format_options();
    match kind {
        Kind::Formula => {
            let f = new.strip_prefix('=').filter(|f| !f.trim().is_empty());
            let valid = f.is_some_and(|f| {
                refs::formula_looks_valid(f).is_ok()
                    && refs::referenced_sheets(f)
                        .iter()
                        .all(|s| wb.sheet_index(s).is_some())
            });
            if valid {
                Outcome::Replace(new)
            } else {
                Outcome::Skipped
            }
        }
        _ if new.is_empty() => Outcome::Replace(new),
        Kind::Shown if new.contains(|c: char| c.is_ascii_digit()) => {
            let typed = typed_number(&new, opts);
            match shown_number(&new, opts) {
                Some(n) if typed.is_some() => number_text(new, n, table, style),
                None if reads_as_date(&new, opts) => Outcome::Replace(new),
                // `1.2340`, `1.200 kg`: a number, but nobody can say which.
                _ => Outcome::Skipped,
            }
        }
        Kind::Decimal | Kind::Typed if reads_as_typed(&new, opts) => {
            let number = match kind {
                // 12.345 with 13 for 12 is 13.345, also where that is typed for 13345.
                Kind::Decimal => decimal_point_kept(&new, opts),
                _ => None,
            };
            Outcome::Replace(number.unwrap_or(new))
        }
        _ => Outcome::Replace(format!("'{new}")),
    }
}

/// Every cell `find` matches, with what it would become. `current` is the shown sheet (the
/// only one unless `o.within` is the workbook); `only` limits the scan to one cell of it; the
/// scan stops once `limit` cells would be replaced and another one matches (`capped`).
#[allow(clippy::too_many_arguments)]
pub fn scan(
    wb: &ViewWorkbook,
    table: &StyleTable,
    current: &str,
    find: &str,
    with: &str,
    o: &Options,
    only: Option<(u32, u32)>,
    limit: usize,
) -> Result<Scan, String> {
    let mut out = Scan::default();
    if o.look_in == LookIn::Both {
        return Err(BOTH_NOT_FOR_REPLACE.to_string());
    }
    if find.is_empty() {
        return Ok(out);
    }
    let names = match (o.within, only) {
        (Within::Workbook, None) => wb.sheet_names(),
        _ => vec![current.to_string()],
    };
    let mut replaced = 0;
    for name in names {
        let sheet = wb.sheet(&name)?;
        let (rows, cols) = only.map_or((0..u32::MAX, 0..u32::MAX), |(r, c)| (r..r + 1, c..c + 1));
        for cell in sheet.cells_in(rows, cols) {
            let Some((text, kind)) = candidate(&cell, &sheet, table, o.look_in) else {
                continue;
            };
            let Some(new) = replace_in_text(&text, find, with, o) else {
                continue;
            };
            let outcome = match cell.value {
                CellValue::Number(n) if kind == Kind::Shown && !whole(&text, find, o) => {
                    let signs = find.contains(['.', ',']) || with.contains(['.', ',']);
                    let digits = new.contains(|c: char| c.is_ascii_digit());
                    let part = (text.as_str(), new.as_str());
                    let number = (!moves_a_sign(find, with))
                        .then(|| number_of_part(&cell, n, part, signs, &sheet, table));
                    match number.flatten() {
                        Some(n) => number_text(new, n, table, cell.style),
                        None if digits => Outcome::Skipped,
                        None => outcome(new, kind, table, cell.style, wb),
                    }
                }
                _ => outcome(new, kind, table, cell.style, wb),
            };
            if matches!(outcome, Outcome::Replace(_)) {
                if replaced >= limit {
                    out.capped = true;
                    return Ok(out);
                }
                replaced += 1;
            }
            out.hits.push(Hit {
                sheet: name.clone(),
                row: cell.row,
                col: cell.col,
                outcome,
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
#[path = "replace_tests.rs"]
mod tests;
