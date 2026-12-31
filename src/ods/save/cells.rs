//! Cells: the edited cells written from the twin, cached results of other formulas
//! refreshed, and merged cells rewritten to the twin's merges.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{Duration, NaiveDate};

use super::super::content::{date_serial, duration_days};
use super::super::xtree::{contains, XEl, XNode};
use super::grid::{self, CELL, COLS_REPEATED, COVERED, ROWS};
use super::of;
use super::styles_out::norm;
use super::{fail, Book, SaveError};
use crate::ods::twin::TwinView;
use crate::xlsx::read::Value;
use crate::xlsx::scope::EditScope;
use crate::xlsx::style_table::CellStyle;
use crate::xml_chars::lines;

/// A cell value, owned.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::ods) enum TVal {
    Empty,
    Num(f64),
    /// A number shown as a date or time: its serial.
    Date(f64),
    Text(String),
    Bool(bool),
    Err(String),
}

impl TVal {
    pub fn of(v: &Value<'_>) -> TVal {
        match v {
            Value::Empty => TVal::Empty,
            Value::Number(n) => TVal::Num(*n),
            Value::DateTime(d) => TVal::Date(d.serial),
            Value::Text(t) => TVal::Text(t.to_string()),
            Value::Bool(b) => TVal::Bool(*b),
            Value::Error(e) => TVal::Err(e.to_string()),
        }
    }

    /// Two values a reader shows the same (a date and its serial are one number; characters
    /// the file cannot hold do not count).
    pub fn same(&self, other: &TVal) -> bool {
        let num = |v: &TVal| match v {
            TVal::Num(n) | TVal::Date(n) => Some(*n),
            _ => None,
        };
        match (num(self), num(other)) {
            (Some(a), Some(b)) => a == b,
            _ => match (self, other) {
                (TVal::Text(a), TVal::Empty) | (TVal::Empty, TVal::Text(a)) => lines(a).is_empty(),
                (TVal::Text(a), TVal::Text(b)) => lines(a) == lines(b),
                (a, b) => a == b,
            },
        }
    }
}

/// Value attributes a cell write replaces.
const VALUE_ATTRS: [&str; 10] = [
    "office:value-type",
    "office:value",
    "office:date-value",
    "office:time-value",
    "office:boolean-value",
    "office:string-value",
    "office:currency",
    "calcext:value-type",
    "table:formula",
    "office:time-value",
];

/// Text content elements of a cell.
fn is_text(name: &str) -> bool {
    matches!(
        name,
        "text:p" | "text:h" | "text:list" | "text:soft-page-break"
    )
}

/// The paragraph text of a cell as the converter reads it (white space collapsed,
/// `text:s`, `text:tab` and line breaks kept).
fn paragraphs(cell: &XEl) -> String {
    fn walk(e: &XEl, out: &mut String, tail: &mut bool) {
        for c in &e.children {
            match c {
                XNode::Text(t) if !t.starts_with("<!--") && !t.starts_with("<?") => {
                    for ch in super::super::xtree::unesc(t).chars() {
                        if matches!(ch, ' ' | '\t' | '\n' | '\r') {
                            let at_start = out.is_empty() || out.ends_with('\n');
                            if !*tail && !at_start {
                                out.push(' ');
                                *tail = true;
                            }
                        } else {
                            out.push(ch);
                            *tail = false;
                        }
                    }
                }
                XNode::El(x) => match x.name.as_str() {
                    "text:s" => {
                        let n = super::super::xtree::count(x.attr("text:c")).min(1000);
                        out.push_str(&" ".repeat(n as usize));
                        *tail = false;
                    }
                    "text:tab" => {
                        out.push('\t');
                        *tail = false;
                    }
                    "text:line-break" => {
                        out.push('\n');
                        *tail = false;
                    }
                    "office:annotation" | "draw:frame" | "draw:custom-shape" => {}
                    _ => walk(x, out, tail),
                },
                _ => {}
            }
        }
    }
    let mut out = String::new();
    let mut first = true;
    for p in cell
        .elements()
        .filter(|e| e.name == "text:p" || e.name == "text:h")
    {
        if !first {
            out.push('\n');
        }
        first = false;
        let mut tail = false;
        walk(p, &mut out, &mut tail);
        if tail {
            out.pop();
        }
    }
    out
}

/// The value of an ODS cell as the converter reads it.
pub(in crate::ods) fn cell_value(cell: &XEl, date1904: bool) -> TVal {
    let num = |v: Option<String>| {
        v.and_then(|v| v.parse::<f64>().ok())
            .filter(|n| n.is_finite())
            .map_or(TVal::Empty, TVal::Num)
    };
    if cell.attr("calcext:value-type").as_deref() == Some("error") {
        return TVal::Err(paragraphs(cell));
    }
    match cell.attr("office:value-type").as_deref() {
        Some("float" | "percentage" | "currency") => num(cell.attr("office:value")),
        Some("date") => match cell
            .attr("office:date-value")
            .and_then(|d| date_serial(&d, date1904))
        {
            Some(n) => TVal::Date(n),
            None => TVal::Text(paragraphs(cell)),
        },
        Some("time") => match cell
            .attr("office:time-value")
            .and_then(|t| duration_days(&t))
        {
            Some(n) => TVal::Date(n),
            None => TVal::Text(paragraphs(cell)),
        },
        Some("boolean") => TVal::Bool(cell.attr("office:boolean-value").as_deref() == Some("true")),
        Some("string") => TVal::Text(
            cell.attr("office:string-value")
                .unwrap_or_else(|| paragraphs(cell)),
        ),
        _ => {
            let t = paragraphs(cell);
            if t.is_empty() {
                TVal::Empty
            } else {
                TVal::Text(t)
            }
        }
    }
}

/// `text:p` elements showing `text` (one per line), with runs of spaces, leading and
/// trailing spaces and tabs as `text:s` and `text:tab` so a reader collapses nothing.
fn text_paragraphs(text: &str) -> Vec<XEl> {
    text.split('\n')
        .map(|line| {
            let mut p = XEl::new("text:p");
            let chars: Vec<char> = line.trim_end_matches('\r').chars().collect();
            let mut buf = String::new();
            let flush = |p: &mut XEl, buf: &mut String| {
                if !buf.is_empty() {
                    p.children.push(XNode::Text(esc_text(buf)));
                    buf.clear();
                }
            };
            let mut i = 0;
            while i < chars.len() {
                let c = chars[i];
                if c == '\t' {
                    flush(&mut p, &mut buf);
                    p.push(XEl::new("text:tab"));
                    i += 1;
                    continue;
                }
                if c == ' ' {
                    let run = chars[i..].iter().take_while(|&&x| x == ' ').count();
                    let inner = i > 0 && i + run < chars.len() && chars[i - 1] != '\t';
                    if run == 1 && inner {
                        buf.push(' ');
                    } else {
                        flush(&mut p, &mut buf);
                        let mut s = XEl::new("text:s");
                        if run > 1 {
                            s.set("text:c", &run.to_string());
                        }
                        p.push(s);
                    }
                    i += run;
                    continue;
                }
                buf.push(c);
                i += 1;
            }
            flush(&mut p, &mut buf);
            p
        })
        .collect()
}

/// Character data escaped (line breaks never reach here).
fn esc_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c if (c as u32) < 0x20 || !crate::xml_chars::allowed(c) => {}
            c => out.push(c),
        }
    }
    out
}

/// A number as written in `office:value`: the shortest text that reads back the same.
fn number(n: f64) -> String {
    format!("{n}")
}

/// An ODF date or date-time for a serial, when it reads back to exactly that serial.
pub(crate) fn date_text(serial: f64, date1904: bool) -> Option<String> {
    if !(1.0..2_958_466.0).contains(&serial) {
        return None;
    }
    let days = serial.floor();
    let secs = ((serial - days) * 86_400.0).round();
    let epoch = if date1904 {
        NaiveDate::from_ymd_opt(1904, 1, 1)?
    } else if days < 61.0 {
        NaiveDate::from_ymd_opt(1899, 12, 31)?
    } else {
        NaiveDate::from_ymd_opt(1899, 12, 30)?
    };
    let day = epoch.checked_add_signed(Duration::days(days as i64))?;
    let s = secs as i64;
    let text = if s == 0 {
        day.format("%Y-%m-%d").to_string()
    } else {
        format!(
            "{}T{:02}:{:02}:{:02}",
            day.format("%Y-%m-%d"),
            s / 3600,
            s % 3600 / 60,
            s % 60
        )
    };
    (date_serial(&text, date1904) == Some(serial)).then_some(text)
}

/// An ISO 8601 duration for a time of day, when it reads back to exactly that serial.
fn time_text(serial: f64) -> Option<String> {
    if !(0.0..1.0).contains(&serial) {
        return None;
    }
    let s = (serial * 86_400.0).round() as i64;
    let text = format!("PT{:02}H{:02}M{:02}S", s / 3600, s % 3600 / 60, s % 60);
    (duration_days(&text) == Some(serial)).then_some(text)
}

/// Whether a number format shows a date or time.
fn is_date_format(code: &str) -> bool {
    crate::numfmt::NumFormat::parse(code).is_date_time()
}

/// Sets the value attributes and paragraphs of `cell` for `v`; other attributes and
/// children (notes, frames, validation, spans) stay.
fn set_value(cell: &mut XEl, v: &TVal, display: &str, date_style: bool, date1904: bool) {
    match v {
        TVal::Empty => {}
        TVal::Num(n) | TVal::Date(n) => {
            let date = matches!(v, TVal::Date(_)) || date_style;
            match (
                date,
                date.then(|| date_text(*n, date1904)).flatten(),
                date.then(|| time_text(*n)).flatten(),
            ) {
                (true, Some(d), _) => {
                    cell.set("office:value-type", "date");
                    cell.set("office:date-value", &d);
                    cell.set("calcext:value-type", "date");
                }
                (true, None, Some(t)) => {
                    cell.set("office:value-type", "time");
                    cell.set("office:time-value", &t);
                    cell.set("calcext:value-type", "time");
                }
                _ => {
                    cell.set("office:value-type", "float");
                    cell.set("office:value", &number(*n));
                    cell.set("calcext:value-type", "float");
                }
            }
        }
        TVal::Text(t) => {
            cell.set("office:value-type", "string");
            cell.set("calcext:value-type", "string");
            // Paragraph text cannot hold a carriage return; the attribute keeps it exactly.
            // What no XML can hold is in neither.
            let t = lines(t);
            if t.contains('\r') {
                cell.set("office:string-value", &t);
            }
        }
        TVal::Bool(b) => {
            cell.set("office:value-type", "boolean");
            cell.set("office:boolean-value", if *b { "true" } else { "false" });
            cell.set("calcext:value-type", "boolean");
        }
        TVal::Err(_) => {
            cell.set("office:value-type", "float");
            cell.set("office:value", "0");
            cell.set("calcext:value-type", "error");
        }
    }
    let shown = match v {
        TVal::Empty => None,
        TVal::Text(t) => Some(lines(t).into_owned()),
        TVal::Err(e) => Some(e.clone()),
        _ => Some(display.to_string()),
    };
    // Paragraphs go where the old ones were, after a note.
    let at = cell
        .children
        .iter()
        .position(|c| matches!(c, XNode::El(e) if is_text(&e.name)))
        .unwrap_or(cell.children.len());
    cell.children
        .retain(|c| !matches!(c, XNode::El(e) if is_text(&e.name)));
    let at = at.min(cell.children.len());
    if let Some(s) = shown {
        let ps: Vec<XNode> = text_paragraphs(&s).into_iter().map(XNode::El).collect();
        cell.children.splice(at..at, ps);
    }
}

fn clear_value(cell: &mut XEl) {
    for a in VALUE_ATTRS {
        cell.remove(a);
    }
    cell.remove("table:number-matrix-columns-spanned");
    cell.remove("table:number-matrix-rows-spanned");
}

/// What a declared cell becomes.
struct Want {
    value: TVal,
    formula: Option<String>,
    display: String,
    style: CellStyle,
}

/// The column default style of column `col`.
fn column_default(defaults: &[(u32, u32, Option<String>)], col: u32) -> Option<String> {
    defaults
        .iter()
        .find(|(f, l, _)| (*f..=*l).contains(&col))
        .and_then(|d| d.2.clone())
}

/// Writes every declared cell from the twin; returns how many.
pub(super) fn write(
    book: &mut Book,
    twin: &TwinView<'_>,
    scope: &EditScope,
) -> Result<usize, SaveError> {
    let twin_styles = &twin.styles;
    let mut written = 0;
    let default_style = norm(twin_styles.styles.first().cloned().unwrap_or_default());
    for (name, set) in &scope.cells {
        if set.is_empty() {
            continue;
        }
        let sheet = twin.sheet(name).map_err(|e| fail("ods_edit_failed", e))?;
        let mut wants: HashMap<(u32, u32), Want> = HashMap::with_capacity(set.len());
        let mut rows: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
        for &(r, c) in set {
            let want = match sheet.cell(r, c) {
                Some(cell) => {
                    let formula = match &cell.formula {
                        Some(f) => Some(of::to_of(f).map_err(|why| {
                            fail(
                                "ods_formula_unsupported",
                                format!(
                                    "{name}!{}: ={f} has no OpenFormula form here ({why})",
                                    super::super::a1(r, c)
                                ),
                            )
                        })?),
                        None => None,
                    };
                    Want {
                        value: TVal::of(&cell.value),
                        display: sheet.display_text(&cell),
                        formula,
                        style: twin_styles
                            .styles
                            .get(cell.style as usize)
                            .cloned()
                            .map(norm)
                            .unwrap_or_else(|| default_style.clone()),
                    }
                }
                None => Want {
                    value: TVal::Empty,
                    formula: None,
                    display: String::new(),
                    style: default_style.clone(),
                },
            };
            wants.insert((r, c), want);
            rows.entry(r).or_default().insert(c);
        }
        let row_set: BTreeSet<u32> = rows.keys().copied().collect();
        let date1904 = book.date1904;
        let Book {
            content, styles, ..
        } = book;
        let (root, src) = (&mut content.root, &content.src[..]);
        let table = super::Book::spreadsheet(root)?
            .elements_mut()
            .find(|e| {
                e.name == "table:table" && e.attr("table:name").as_deref() == Some(name.as_str())
            })
            .ok_or_else(|| fail("ods_corrupt", format!("no sheet named {name}")))?;
        let defaults = grid::column_defaults(table);
        grid::edit_rows(table, src, &row_set, &mut |r, row| {
            let cols = &rows[&r];
            grid::edit_cells(row, cols, &mut |c, cell| {
                let w = &wants[&(r, c)];
                let current = cell.attr("table:style-name");
                let key = current.clone().or_else(|| column_default(&defaults, c));
                let chosen = styles.style_for(&w.style, key.as_deref())?;
                if chosen != key {
                    match &chosen {
                        Some(n) => cell.set("table:style-name", n),
                        None => cell.remove("table:style-name"),
                    }
                }
                let date_style = styles
                    .number_format(chosen.as_deref())
                    .is_some_and(|f| is_date_format(&f));
                clear_value(cell);
                if let Some(f) = &w.formula {
                    cell.set("table:formula", f);
                }
                set_value(cell, &w.value, &w.display, date_style, date1904);
                written += 1;
                Ok(())
            })
        })?;
    }
    Ok(written)
}

/// Refreshes the cached result of every formula outside the edit whose twin result
/// differs; returns how many. With `only`, just the formulas listed there are looked at
/// (the cell splice names every formula it recalculated, and its gate proves no other
/// cell of the twin changed).
pub(super) fn recache(
    book: &mut Book,
    twin: &TwinView<'_>,
    scope: &EditScope,
    only: Option<&BTreeMap<String, BTreeSet<(u32, u32)>>>,
) -> Result<usize, SaveError> {
    let mut total = 0;
    let date1904 = book.date1904;
    for name in book.table_names() {
        let only_rows: Option<BTreeSet<u32>> = match only {
            Some(map) => match map.get(&name) {
                Some(cells) if !cells.is_empty() => Some(cells.iter().map(|p| p.0).collect()),
                _ => continue,
            },
            None => None,
        };
        let Ok(sheet) = twin.sheet(&name) else {
            continue;
        };
        let fresh: HashMap<(u32, u32), TVal> = sheet
            .cells()
            .filter(|c| c.formula.is_some())
            .map(|c| ((c.row, c.col), TVal::of(&c.value)))
            .collect();
        if fresh.is_empty() {
            continue;
        }
        let declared = scope.cells.get(&name);
        let (table, src) = book.table(&name)?;
        let mut fixes: BTreeMap<u32, BTreeMap<u32, TVal>> = BTreeMap::new();
        let mut at = 0u32;
        grid::visit(&table.children, ROWS, &mut at, &mut |start, node| {
            if let Some(rows) = &only_rows {
                let n = grid::slot_repeat(node, ROWS).unwrap_or(1);
                if rows.range(start..start.saturating_add(n)).next().is_none() {
                    return Ok(());
                }
            }
            let raw = match node {
                XNode::Row(r) => Some(&src[r.span.clone()]),
                _ => None,
            };
            if raw.is_some_and(|b| !contains(b, b"table:formula")) {
                return Ok(());
            }
            let n = grid::slot_repeat(node, ROWS).unwrap_or(1);
            let el = grid::materialize(src, node.clone())?;
            for (c, k, cell) in grid::cells(&el) {
                if !cell.has("table:formula") {
                    continue;
                }
                let now = cell_value(cell, date1904);
                for r in start..start + n {
                    for col in c..c + k {
                        if declared.is_some_and(|d| d.contains(&(r, col))) {
                            continue;
                        }
                        if let Some(want) = fresh.get(&(r, col)) {
                            if !want.same(&now) {
                                fixes.entry(r).or_default().insert(col, want.clone());
                            }
                        }
                    }
                }
            }
            Ok(())
        })?;
        if fixes.is_empty() {
            continue;
        }
        let rows: BTreeSet<u32> = fixes.keys().copied().collect();
        grid::edit_rows(table, src, &rows, &mut |r, row| {
            let cols: BTreeSet<u32> = fixes[&r].keys().copied().collect();
            grid::edit_cells(row, &cols, &mut |c, cell| {
                let want = &fixes[&r][&c];
                let formula = cell.attr("table:formula");
                clear_value(cell);
                if let Some(f) = formula {
                    cell.set("table:formula", &f);
                }
                let display = match want {
                    TVal::Num(n) | TVal::Date(n) => number(*n),
                    TVal::Bool(b) => {
                        if *b {
                            "TRUE".into()
                        } else {
                            "FALSE".into()
                        }
                    }
                    _ => String::new(),
                };
                set_value(cell, want, &display, false, date1904);
                total += 1;
                Ok(())
            })
        })?;
    }
    Ok(total)
}

/// Rewrites the merged cells of sheet `name` to the twin's merges where they differ.
pub(super) fn merges(book: &mut Book, twin: &TwinView<'_>, name: &str) -> Result<(), SaveError> {
    let Ok(sheet) = twin.sheet(name) else {
        return Ok(());
    };
    let want: BTreeSet<(u32, u32, u32, u32)> = sheet
        .merges()
        .iter()
        .map(|m| (m.first_row, m.first_col, m.last_row, m.last_col))
        .collect();
    let (table, src) = book.table(name)?;
    let have: BTreeSet<(u32, u32, u32, u32)> = grid::merges(table, src)?.into_iter().collect();
    if want == have {
        return Ok(());
    }
    // Each cell of a changed merge: what it becomes.
    #[derive(Clone, Copy, PartialEq)]
    enum To {
        Plain,
        Anchor(u32, u32),
        Covered,
    }
    let mut todo: BTreeMap<u32, BTreeMap<u32, To>> = BTreeMap::new();
    let covered_by_want = |r: u32, c: u32| {
        want.iter()
            .any(|m| m.0 <= r && r <= m.2 && m.1 <= c && c <= m.3)
    };
    for m in have.difference(&want) {
        for r in m.0..=m.2 {
            for c in m.1..=m.3 {
                if !covered_by_want(r, c) {
                    todo.entry(r).or_default().insert(c, To::Plain);
                }
            }
        }
    }
    for m in want.difference(&have) {
        if (m.2 - m.0 + 1) as u64 * (m.3 - m.1 + 1) as u64 > 1_000_000 {
            return Err(fail(
                "ods_edit_unsupported",
                "a merged range over a million cells",
            ));
        }
        for r in m.0..=m.2 {
            for c in m.1..=m.3 {
                let to = if (r, c) == (m.0, m.1) {
                    To::Anchor(m.3 - m.1 + 1, m.2 - m.0 + 1)
                } else {
                    To::Covered
                };
                todo.entry(r).or_default().insert(c, to);
            }
        }
    }
    let rows: BTreeSet<u32> = todo.keys().copied().collect();
    grid::edit_rows(table, src, &rows, &mut |r, row| {
        let cols: BTreeSet<u32> = todo[&r].keys().copied().collect();
        grid::edit_cells(row, &cols, &mut |c, cell| {
            match todo[&r][&c] {
                To::Plain => {
                    cell.name = CELL.into();
                    cell.remove("table:number-columns-spanned");
                    cell.remove("table:number-rows-spanned");
                }
                To::Anchor(cs, rs) => {
                    cell.name = CELL.into();
                    cell.set("table:number-columns-spanned", &cs.to_string());
                    cell.set("table:number-rows-spanned", &rs.to_string());
                }
                To::Covered => {
                    cell.name = COVERED.into();
                    cell.remove("table:number-columns-spanned");
                    cell.remove("table:number-rows-spanned");
                }
            }
            debug_assert!(!cell.has(COLS_REPEATED));
            Ok(())
        })
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_survives_white_space_rules() {
        for t in [
            "a b",
            "  lead",
            "trail  ",
            "a  b",
            "x\ty",
            "two\nlines",
            "",
            " ",
            "a & <b>",
        ] {
            let mut cell = XEl::new(CELL);
            set_value(&mut cell, &TVal::Text(t.into()), "", false, false);
            let back =
                super::super::super::xtree::parse_fragment(cell.to_xml(&[]).as_bytes()).unwrap();
            assert_eq!(
                cell_value(&back, false),
                if t.is_empty() {
                    TVal::Text(String::new())
                } else {
                    TVal::Text(t.into())
                },
                "{t:?}"
            );
        }
    }

    #[test]
    fn dates_read_back_exactly() {
        assert_eq!(date_text(45356.0, false).as_deref(), Some("2024-03-05"));
        assert_eq!(
            date_text(45356.5, false).as_deref(),
            Some("2024-03-05T12:00:00")
        );
        assert_eq!(time_text(0.5).as_deref(), Some("PT12H00M00S"));
        assert_eq!(date_text(45356.123456789, false), None);
    }
}
