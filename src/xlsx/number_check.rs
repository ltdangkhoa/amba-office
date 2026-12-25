//! "Kiểm số" (KS1): compare the cached value of every formula cell with a fresh
//! recalculation of a copy ([`recalc_package`], the ADR-054 evaluator); checking never writes
//! the file. Numbers within [`NUMBER_TOLERANCE`] (or float noise) are equal; text, logicals
//! and errors compare exactly. A cell the evaluator cannot compute is "unchecked", not a
//! difference. A formula without any cached value has nothing stored to compare and is left
//! out. [`accept`] writes the recalculated values of chosen cells, and only those.

use std::collections::{HashMap, HashSet};

use crate::verifier::refs;
use crate::verifier::xml::{El, Node};
use serde::Serialize;

use super::recalc::{recalc_package, sst_texts, RecalcStats, UnresolvedCell};
use super::scope::EditScope;
use super::{cell_name, fmt_num, sheet_key, EResult, Workbook};
use crate::edit::Edited;

/// Numbers closer than this are equal (half a đồng: rounding in a report, not an error).
pub const NUMBER_TOLERANCE: f64 = 0.005;
/// Differences listed in [`NumberCheck::diffs`]; `diff_total` counts them all.
pub const MAX_DIFFS: usize = 2_000;

/// A cached formula value.
#[derive(Debug, Clone, PartialEq)]
pub enum Cached {
    /// No `<v>`.
    Empty,
    /// A number (`t` absent or `n`).
    Number(f64),
    /// A text result (`t="str"`).
    Text(String),
    /// A logical (`t="b"`).
    Bool(bool),
    /// An error code (`t="e"`, `#DIV/0!`).
    Error(String),
}

impl Cached {
    /// How the value reads in a cell (`TRUE`, `#DIV/0!`, `1234.5`).
    pub fn display(&self) -> String {
        match self {
            Cached::Empty => String::new(),
            Cached::Number(n) => fmt_num(*n),
            Cached::Text(s) | Cached::Error(s) => s.clone(),
            Cached::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
        }
    }

    fn same(&self, other: &Cached) -> bool {
        match (self, other) {
            (Cached::Number(a), Cached::Number(b)) => {
                let d = (a - b).abs();
                d <= NUMBER_TOLERANCE || d <= 1e-9 * a.abs().max(b.abs())
            }
            _ => self == other,
        }
    }
}

/// A formula cell whose cached value differs from the recalculated one.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct NumberDiff {
    /// Sheet name.
    pub sheet: String,
    /// 0-based.
    pub row: u32,
    /// 0-based.
    pub col: u32,
    /// The value the file stores.
    pub stored: String,
    /// The value a recalculation gives.
    pub fresh: String,
}

/// What [`check`] found.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NumberCheck {
    /// Formula cells compared.
    pub checked: usize,
    /// The differing cells in sheet order, at most [`MAX_DIFFS`].
    pub diffs: Vec<NumberDiff>,
    /// How many cells differ.
    pub diff_total: usize,
    /// Formula cells the evaluator could not compute.
    pub unchecked: usize,
    /// Some of them with why (unsupported function, circular reference).
    pub unchecked_cells: Vec<UnresolvedCell>,
    /// The workbook is too large to evaluate; nothing was compared.
    pub skipped: bool,
}

/// Formula cells of one sheet with a cached value: (row, col) → value.
struct SheetCache {
    name: String,
    part: String,
    cells: Vec<((u32, u32), Cached)>,
}

fn cached_of(c: &El, sst: &[String]) -> Cached {
    let v = c.child("v").map(|v| v.text());
    let inline = || c.find_all("t").iter().map(|t| t.text()).collect::<String>();
    match (c.get("t"), v) {
        (Some("inlineStr"), _) => Cached::Text(inline()),
        (_, None) => Cached::Empty,
        (Some("str"), Some(v)) => Cached::Text(v),
        (Some("s"), Some(v)) => Cached::Text(
            v.parse::<usize>()
                .ok()
                .and_then(|i| sst.get(i).cloned())
                .unwrap_or_default(),
        ),
        (Some("b"), Some(v)) => Cached::Bool(v.trim() != "0"),
        (Some("e"), Some(v)) => Cached::Error(v),
        (_, Some(v)) if v.is_empty() => Cached::Empty,
        (_, Some(v)) => v
            .parse::<f64>()
            .map(Cached::Number)
            .unwrap_or(Cached::Text(v)),
    }
}

fn read_caches(wb: &mut Workbook) -> EResult<Vec<SheetCache>> {
    let sst = sst_texts(wb)?;
    let sheets: Vec<_> = wb
        .sheets()?
        .into_iter()
        .filter(|s| !s.part.is_empty() && wb.has_part(&s.part))
        .collect();
    let mut out = vec![];
    for s in sheets {
        let d = wb.doc(&s.part)?;
        let mut cells = vec![];
        for row in d
            .root
            .child("sheetData")
            .map(|sd| sd.els())
            .into_iter()
            .flatten()
        {
            for c in row.els() {
                if c.child("f").is_none() {
                    continue;
                }
                if let Some(p) = c.get("r").and_then(refs::parse_cell) {
                    cells.push(((p.row, p.col), cached_of(c, &sst)));
                }
            }
        }
        out.push(SheetCache {
            name: s.name,
            part: s.part,
            cells,
        });
    }
    Ok(out)
}

/// The error a recalculation gave, from an unresolved cell's reason (`#N/A: MATCH: no match`).
fn error_of(reason: &str) -> Option<String> {
    let code = reason.split(": ").next()?;
    let ok = code.starts_with('#')
        && code.len() > 1
        && code[1..]
            .chars()
            .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || "/!?.".contains(ch));
    ok.then(|| code.to_string())
}

/// Every differing cell (uncapped) with its recalculated value, and the check's counts.
fn compare(bytes: &[u8]) -> EResult<(NumberCheck, Vec<(NumberDiff, Cached)>)> {
    let mut stored = read_caches(&mut Workbook::open(bytes.to_vec())?)?;
    let (out, stats): (Vec<u8>, RecalcStats) = recalc_package(bytes.to_vec())?;
    let mut report = NumberCheck {
        skipped: stats.skipped,
        ..Default::default()
    };
    if stats.skipped {
        return Ok((report, vec![]));
    }
    let fresh = read_caches(&mut Workbook::open(out)?)?;
    let unresolved: HashMap<&str, &str> = stats
        .unresolved_cells
        .iter()
        .map(|u| (u.cell.as_str(), u.reason.as_str()))
        .collect();
    // Cells beyond the reported ones kept their cache: nothing to compare.
    report.unchecked = stats.unresolved_total - stats.unresolved_cells.len();
    let mut diffs = vec![];
    for s in &mut stored {
        let now: HashMap<(u32, u32), &Cached> = fresh
            .iter()
            .find(|f| f.part == s.part)
            .map(|f| f.cells.iter().map(|(p, v)| (*p, v)).collect())
            .unwrap_or_default();
        s.cells.sort_by_key(|(p, _)| *p);
        for ((r, c), old) in &s.cells {
            if *old == Cached::Empty {
                continue;
            }
            let at = format!("{}!{}", s.name, cell_name(*r, *c));
            let new = match unresolved.get(at.as_str()) {
                Some(reason) => match error_of(reason) {
                    Some(code) => Cached::Error(code),
                    None => {
                        report.unchecked += 1;
                        report.unchecked_cells.push(UnresolvedCell {
                            cell: at,
                            reason: reason.to_string(),
                        });
                        continue;
                    }
                },
                None => now
                    .get(&(*r, *c))
                    .map(|v| (*v).clone())
                    .unwrap_or(Cached::Empty),
            };
            report.checked += 1;
            if !old.same(&new) {
                let d = NumberDiff {
                    sheet: s.name.clone(),
                    row: *r,
                    col: *c,
                    stored: old.display(),
                    fresh: new.display(),
                };
                diffs.push((d, new));
            }
        }
    }
    report.diff_total = diffs.len();
    report.diffs = diffs
        .iter()
        .take(MAX_DIFFS)
        .map(|(d, _)| d.clone())
        .collect();
    Ok((report, diffs))
}

/// Compares every cached formula value of the package with a fresh recalculation.
pub fn check(bytes: &[u8]) -> EResult<NumberCheck> {
    Ok(compare(bytes)?.0)
}

/// Writes the recalculated value into the differing cells named in `cells` (`Sheet!A1`;
/// empty: every differing cell); no other cell changes and nothing else is recalculated.
/// `applied` names how many cells took their value.
pub fn accept(input: &[u8], cells: &[String]) -> EResult<Edited> {
    let (_, diffs) = compare(input)?;
    let wanted: HashSet<(String, String)> = cells
        .iter()
        .filter_map(|c| c.rsplit_once('!'))
        .map(|(s, a)| {
            (
                sheet_key(s.trim_matches('\'')),
                a.replace('$', "").to_ascii_uppercase(),
            )
        })
        .collect();
    let chosen: Vec<&(NumberDiff, Cached)> = diffs
        .iter()
        .filter(|(d, _)| {
            cells.is_empty() || wanted.contains(&(sheet_key(&d.sheet), cell_name(d.row, d.col)))
        })
        .collect();
    let mut wb = Workbook::open(input.to_vec())?;
    let parts: HashMap<String, String> = wb
        .sheets()?
        .into_iter()
        .map(|s| (sheet_key(&s.name), s.part))
        .collect();
    let mut scope = EditScope::default();
    let mut by_part: HashMap<&str, HashMap<(u32, u32), &Cached>> = HashMap::new();
    for (d, v) in &chosen {
        let Some(part) = parts.get(&sheet_key(&d.sheet)) else {
            continue;
        };
        by_part.entry(part).or_default().insert((d.row, d.col), v);
        scope.cell(&d.sheet, d.row, d.col);
    }
    for (part, values) in &by_part {
        let doc = wb.doc(part)?;
        for row in doc
            .root
            .child_mut("sheetData")
            .map(|sd| sd.els_mut())
            .into_iter()
            .flatten()
        {
            for c in row.els_mut() {
                let at = c
                    .get("r")
                    .and_then(refs::parse_cell)
                    .map(|p| (p.row, p.col));
                if let Some(v) = at.and_then(|at| values.get(&at)) {
                    set_cached(c, v);
                }
            }
        }
        wb.touch(part);
    }
    Ok(Edited {
        bytes: wb.save()?,
        scope,
        applied: vec![format!("accepted {} recalculated values", chosen.len())],
        recalc: RecalcStats {
            updated: chosen.len(),
            ..Default::default()
        },
    })
}

fn set_cached(c: &mut El, v: &Cached) {
    let (t, text) = match v {
        Cached::Number(n) => (None, fmt_num(*n)),
        Cached::Text(s) => (Some("str"), s.clone()),
        Cached::Bool(b) => (Some("b"), u8::from(*b).to_string()),
        Cached::Error(e) => (Some("e"), e.clone()),
        Cached::Empty => (None, "0".into()),
    };
    match t {
        Some(k) => c.set("t", k),
        None => c.remove("t"),
    }
    c.children
        .retain(|n| !matches!(n, Node::El(e) if matches!(e.local(), "v" | "is")));
    c.children.push(Node::El(El::new("v").with_text(&text)));
}

#[cfg(test)]
#[path = "number_check_tests.rs"]
mod tests;
