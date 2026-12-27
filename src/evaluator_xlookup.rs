//! `XLOOKUP` and `XMATCH` (F-xlookup), the lookups of financial statements made in Excel 365:
//! `XLOOKUP(lookup_value, lookup_array, return_array, [if_not_found], [match_mode],
//! [search_mode])` and `XMATCH(lookup_value, lookup_array, [match_mode], [search_mode])`.
//!
//! Excel's rules: a text matches without regard to case, a number never matches a text, a
//! cell holding an Excel error never matches, an empty lookup value finds the first empty
//! cell. Nothing found is `#N/A` (or `if_not_found`), which is sure for an exact match from the first
//! cell or the last one under the conditions of [`super::super::miss`]; arrays of different sizes, a lookup
//! block of several rows and columns and an unknown mode are `#VALUE!`.
//!
//! A `return_array` of several columns (or rows) gives the whole row (or column) found,
//! which spills (F-spill, `evaluator_spill.rs`) when the call is the whole formula; inside
//! another expression (`SUM(XLOOKUP(…))`) such a result is not computable here.

use std::cmp::Ordering;

use super::super::miss::{is_whole, Passed, Sought};
use super::super::{compare, Parser, Val};
use super::lookup::same_kind;
use super::{wildcard, Arg, Rect};

/// `match_mode`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum MatchMode {
    /// 0: an equal value.
    Exact,
    /// -1: an equal value, else the largest one below it.
    OrSmaller,
    /// 1: an equal value, else the smallest one above it.
    OrLarger,
    /// 2: `*`, `?` and `~` in a text are wildcards.
    Wildcard,
}

/// `search_mode`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum SearchMode {
    /// 1: from the first cell.
    First,
    /// -1: from the last cell.
    Last,
    /// 2: binary search of a list sorted ascending.
    Ascending,
    /// -2: binary search of a list sorted descending.
    Descending,
}

/// The cells of a lookup vector through the used rows (`None` for an error cell), and the
/// vector's full length (the cells past `vals` are empty).
pub(super) struct Line {
    pub(super) vals: Vec<Option<Val>>,
    pub(super) len: usize,
}

fn blank(v: &Val) -> bool {
    match v {
        Val::Empty => true,
        Val::Text(t) => t.is_empty(),
        Val::Num(_) | Val::Bool(_) => false,
    }
}

/// Position (0-based) of `want` in `line`, by Excel's rules for the modes.
pub(super) fn x_find(line: &Line, want: &Val, m: MatchMode, s: SearchMode) -> Option<usize> {
    let n = line.vals.len();
    if blank(want) {
        // An empty lookup value finds the first empty cell in the search order.
        let hit = |i: &usize| line.vals[*i].as_ref().is_some_and(blank);
        let beyond = line.len > n;
        return match s {
            SearchMode::Last => {
                if beyond {
                    Some(line.len - 1)
                } else {
                    (0..n).rev().find(hit)
                }
            }
            _ => (0..n).find(hit).or(if beyond { Some(n) } else { None }),
        };
    }
    let comparable = |v: &Val| !matches!(v, Val::Empty) && same_kind(v, want);
    if matches!(s, SearchMode::Ascending | SearchMode::Descending) {
        let list: Vec<(usize, &Val)> = line
            .vals
            .iter()
            .enumerate()
            .filter_map(|(i, v)| v.as_ref().filter(|v| comparable(v)).map(|v| (i, v)))
            .collect();
        let asc = s == SearchMode::Ascending;
        // First element not before `want` in the list's order.
        let k = list.partition_point(|(_, v)| {
            let o = compare(v, want);
            if asc {
                o == Ordering::Less
            } else {
                o == Ordering::Greater
            }
        });
        if list
            .get(k)
            .is_some_and(|(_, v)| compare(v, want) == Ordering::Equal)
        {
            return Some(list[k].0);
        }
        let (below, above) = (
            k.checked_sub(1).map(|j| list[j].0),
            list.get(k).map(|e| e.0),
        );
        return match (m, asc) {
            (MatchMode::OrSmaller, true) | (MatchMode::OrLarger, false) => below,
            (MatchMode::OrLarger, true) | (MatchMode::OrSmaller, false) => above,
            _ => None,
        };
    }
    let pattern = match (m, want) {
        (MatchMode::Wildcard, Val::Text(t)) => Some(t.to_lowercase()),
        _ => None,
    };
    let order: Box<dyn Iterator<Item = usize>> = if s == SearchMode::Last {
        Box::new((0..n).rev())
    } else {
        Box::new(0..n)
    };
    let mut best: Option<(usize, &Val)> = None;
    for i in order {
        let Some(v) = line.vals[i].as_ref() else {
            continue;
        };
        if let Some(p) = &pattern {
            if let Val::Text(t) = v {
                if wildcard(p, &t.to_lowercase()) {
                    return Some(i);
                }
            }
            continue;
        }
        if !comparable(v) {
            continue;
        }
        let o = compare(v, want);
        if o == Ordering::Equal {
            return Some(i);
        }
        let closer = |b: &Val, keep: Ordering| compare(v, b) == keep;
        match (m, o) {
            (MatchMode::OrSmaller, Ordering::Less)
                if best.is_none_or(|(_, b)| closer(b, Ordering::Greater)) =>
            {
                best = Some((i, v))
            }
            (MatchMode::OrLarger, Ordering::Greater)
                if best.is_none_or(|(_, b)| closer(b, Ordering::Less)) =>
            {
                best = Some((i, v))
            }
            _ => {}
        }
    }
    best.map(|(i, _)| i)
}

/// Where an `XLOOKUP` or `XMATCH` landed.
pub(super) enum XHit {
    /// A value: the position `XMATCH` found, the `if_not_found` argument.
    Value(Val),
    /// The line `i` of the return block (a row when `vertical`, else a column).
    Line { ret: Rect, vertical: bool, i: usize },
}

impl Parser<'_> {
    /// `XLOOKUP` or `XMATCH` with their arguments read; `whole` when the call is the whole
    /// formula (a spill, see [`super::spill`], takes the whole line instead).
    pub(super) fn xlookup(&mut self, name: &str, args: &[Arg], whole: bool) -> Option<Val> {
        match self.xlookup_hit(name, args)? {
            XHit::Value(v) => Some(v),
            XHit::Line { ret, vertical, i } => {
                let several = if vertical { ret.cols > 1 } else { ret.rows > 1 };
                if several && !whole {
                    self.note("XLOOKUP: a result of several cells inside another expression");
                    return None;
                }
                let (r, c) = if vertical { (i, 0) } else { (0, i) };
                self.cell_at(&ret, r, c).ok()
            }
        }
    }

    pub(super) fn xlookup_hit(&mut self, name: &str, args: &[Arg]) -> Option<XHit> {
        let x = name == "XLOOKUP";
        let (min, max) = if x { (3, 6) } else { (2, 4) };
        if args.len() < min || args.len() > max {
            self.note(format!("{name}: {} arguments", args.len()));
            return None;
        }
        let want = self.arg_value(&args[0])?;
        let Arg::Range(look) = &args[1] else {
            return self.gap_error("#VALUE!", &format!("{name}: lookup_array is not a range"));
        };
        if look.rows > 1 && look.cols > 1 {
            return self.excel_error(&format!("{name}: lookup_array of several rows and columns"));
        }
        let ret = if x {
            let Arg::Range(r) = &args[2] else {
                return self.gap_error("#VALUE!", "XLOOKUP: return_array is not a range");
            };
            Some(r)
        } else {
            None
        };
        // A lookup column (a single cell counts as one when the return block is a row).
        let vertical = match ret {
            _ if look.rows > 1 => true,
            _ if look.cols > 1 => false,
            Some(r) => r.rows == 1,
            None => true,
        };
        if let Some(r) = ret {
            if (vertical && r.rows != look.rows) || (!vertical && r.cols != look.cols) {
                return self.excel_error("XLOOKUP: lookup_array and return_array differ in size");
            }
        }
        let modes = if x { 4 } else { 2 };
        let (m, m_whole) = self.x_match_mode(args.get(modes))?;
        let (s, s_whole) = self.x_search_mode(args.get(modes + 1))?;
        if m == MatchMode::Wildcard && matches!(s, SearchMode::Ascending | SearchMode::Descending) {
            return self.excel_error(&format!("{name}: wildcards with a binary search"));
        }
        let plain = m == MatchMode::Exact && s == SearchMode::First && !blank(&want);
        let exact = m == MatchMode::Exact
            && matches!(s, SearchMode::First | SearchMode::Last)
            && m_whole
            && s_whole
            && !Self::is_scratch(look)
            && !Self::is_array(&args[0]);
        let sought = exact.then_some(&want);
        let mut passed = Passed::new(sought.and_then(|want| Sought::of(want, false)));
        let known = if plain && vertical && self.may_index(look) {
            let live = self.live_rows(look);
            self.grid.look_up_whole(
                &look.target,
                (look.r1, look.c1),
                live,
                &want,
                passed.sought(),
            )?
        } else {
            None
        };
        let found = match known {
            Some(found) => found,
            None => {
                let line = self.x_line(look, vertical, &mut passed)?;
                x_find(&line, &want, m, s).ok_or_else(|| passed.is_sure())
            }
        };
        let i = match (found, args.get(3)) {
            (Ok(i), _) => i,
            (Err(_), Some(a)) if x && !matches!(a, Arg::Omitted) => {
                return self.arg_value(a).map(XHit::Value)
            }
            (Err(sure), _) => {
                let sure = sure && !self.in_circle(&look.target);
                return self.no_match(name, sure);
            }
        };
        let Some(ret) = ret else {
            return Some(XHit::Value(Val::Num((i + 1) as f64)));
        };
        Some(XHit::Line {
            ret: ret.clone(),
            vertical,
            i,
        })
    }

    /// The mode, and whether it is a whole number for certain.
    fn x_match_mode(&mut self, a: Option<&Arg>) -> Option<(MatchMode, bool)> {
        let (t, whole) = match a {
            None | Some(Arg::Omitted) => return Some((MatchMode::Exact, true)),
            Some(a) => {
                let v = self.arg_value(a)?;
                let whole = is_whole(&v);
                (self.num(v)?.trunc(), whole)
            }
        };
        let mode = match t as i64 {
            0 => MatchMode::Exact,
            -1 => MatchMode::OrSmaller,
            1 => MatchMode::OrLarger,
            2 => MatchMode::Wildcard,
            _ => return self.excel_error(&format!("match_mode {t}")),
        };
        Some((mode, whole))
    }

    /// The mode, and whether it is a whole number for certain.
    fn x_search_mode(&mut self, a: Option<&Arg>) -> Option<(SearchMode, bool)> {
        let (t, whole) = match a {
            None | Some(Arg::Omitted) => return Some((SearchMode::First, true)),
            Some(a) => {
                let v = self.arg_value(a)?;
                let whole = is_whole(&v);
                (self.num(v)?.trunc(), whole)
            }
        };
        let mode = match t as i64 {
            1 => SearchMode::First,
            -1 => SearchMode::Last,
            2 => SearchMode::Ascending,
            -2 => SearchMode::Descending,
            _ => return self.excel_error(&format!("search_mode {t}")),
        };
        Some((mode, whole))
    }

    /// The cells of a one-row or one-column block, through the used rows; `passed` gets each.
    fn x_line(&mut self, rect: &Rect, vertical: bool, passed: &mut Passed) -> Option<Line> {
        let (len, live) = if vertical {
            (rect.rows, self.live_rows(rect))
        } else {
            (rect.cols, rect.cols)
        };
        let mut vals = Vec::with_capacity(live);
        for i in 0..live {
            let (dr, dc) = if vertical { (i, 0) } else { (0, i) };
            let cell = self.lookup_cell(rect, dr, dc)?;
            passed.cell(&cell);
            vals.push(cell.ok());
        }
        Some(Line { vals, len })
    }
}

#[cfg(test)]
#[path = "evaluator_xlookup_tests.rs"]
mod tests;
