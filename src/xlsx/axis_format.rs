//! Whole-column, whole-row and whole-sheet formats, stored the way Excel stores them.
//!
//! A range that spans every row (`A1:A1048576`, `A:A`) is whole columns, one that spans every
//! column (`A1:XFD1`, `1:1`) whole rows, and both the whole sheet. Formatting one never walks
//! its cells: columns get a column style (`<col style>`), rows a row style
//! (`<row s customFormat="1">`), the sheet both; the cells that exist in the span take the
//! change on their own format. The cost is O(columns + rows + existing cells).
//!
//! An empty cell shows its row style, else its column style, else the default, so two kinds
//! of empty cell get a cell of their own (as Excel writes them):
//! - whole columns over a row that has a row style (the row style would hide the new column
//!   style);
//! - whole rows over a column whose style differs from the one the new row style starts from
//!   (the row style would hide that column's own format).

use std::collections::{HashMap, HashSet};

use super::cells::{check_cell_count, read_cols, write_spans, ColSpans, StyleChange};
use super::{fmt_num, parse_range, EResult, Workbook};
use crate::verifier::refs;
use crate::verifier::xml::{El, Node};

/// The last row, 0-based.
pub const LAST_ROW: u32 = 1_048_575;
/// The last column (`XFD`), 0-based.
pub const LAST_COL: u32 = 16_383;
/// The width a new `<col>` gets when the sheet sets no default (what `rust_xlsxwriter` and
/// Excel write for the Calibri 11 default).
const DEFAULT_WIDTH: f64 = 9.140625;

/// The whole-axis span of a range, 0-based and inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whole {
    /// Every row of columns `.0..=.1`.
    Cols(u32, u32),
    /// Every column of rows `.0..=.1`.
    Rows(u32, u32),
    /// Every cell.
    Sheet,
}

fn classify(r0: u32, r1: u32, c0: u32, c1: u32) -> Option<Whole> {
    let all_rows = r0 == 0 && r1 >= LAST_ROW;
    let all_cols = c0 == 0 && c1 >= LAST_COL;
    match (all_rows, all_cols) {
        (true, true) => Some(Whole::Sheet),
        (true, false) => Some(Whole::Cols(c0, c1)),
        (false, true) => Some(Whole::Rows(r0, r1)),
        (false, false) => None,
    }
}

/// The whole-axis span of an A1 range (`A1:B1048576`, `C:D`, `3:7`, `A1:XFD1048576`), or
/// `None` for a range of cells.
pub fn whole_of(range: &str) -> EResult<Option<Whole>> {
    let r = range.trim().replace('$', "").to_ascii_uppercase();
    let (x, y) = r.split_once(':').unwrap_or((&r, &r));
    let letters = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_uppercase());
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if letters(x) && letters(y) {
        let col = |s: &str| refs::letters_to_col(s).ok_or_else(|| format!("bad column '{s}'"));
        let (a, b) = (col(x)?, col(y)?);
        return Ok(classify(0, LAST_ROW, a.min(b), a.max(b)));
    }
    if digits(x) && digits(y) {
        let row = |s: &str| -> EResult<u32> {
            match s.parse::<u32>() {
                Ok(n) if (1..=LAST_ROW + 1).contains(&n) => Ok(n - 1),
                _ => Err(format!("row {s} out of range 1–1048576")),
            }
        };
        let (a, b) = (row(x)?, row(y)?);
        return Ok(classify(a.min(b), a.max(b), 0, LAST_COL));
    }
    let (a, b) = parse_range(&r)?;
    Ok(classify(a.row, b.row, a.col, b.col))
}

/// How a whole-axis edit changes a format.
#[derive(Clone, Debug)]
pub(crate) enum Restyle {
    /// `set_format` / `set_cell_xf`: start from `from` (else the current format, or the
    /// default when the change says so) and apply `change` on top.
    Map {
        from: Option<u32>,
        change: Box<StyleChange>,
    },
    /// The format painter: position `p` (a column for whole columns, a row for whole rows)
    /// takes `styles[(p - first) % len]`, whatever it had.
    Fixed { first: u32, styles: Vec<u32> },
}

struct Styler<'r> {
    how: &'r Restyle,
    cache: HashMap<u32, u32>,
}

impl Styler<'_> {
    fn get(&mut self, wb: &mut Workbook, pos: u32, base: u32) -> EResult<u32> {
        match self.how {
            Restyle::Fixed { first, styles } => {
                let i = pos.saturating_sub(*first) as usize % styles.len().max(1);
                Ok(styles.get(i).copied().unwrap_or(0))
            }
            Restyle::Map { from, change } => {
                let b = from.unwrap_or(if change.from_default { 0 } else { base });
                if change.is_empty() {
                    return Ok(b);
                }
                if let Some(d) = self.cache.get(&b) {
                    return Ok(*d);
                }
                let d = wb.derive_style(b, change)?;
                self.cache.insert(b, d);
                Ok(d)
            }
        }
    }
}

fn truthy(v: Option<&str>) -> bool {
    matches!(v, Some("1" | "true"))
}

fn num(v: Option<&str>) -> Option<u32> {
    v.and_then(|s| s.parse().ok())
}

fn col_style(e: Option<&El>) -> u32 {
    e.and_then(|e| num(e.get("style"))).unwrap_or(0)
}

/// The span element covering 1-based column `col` (spans sorted, non-overlapping).
fn span_at(spans: &ColSpans, col: u32) -> Option<&El> {
    let i = spans.partition_point(|(a, _, _)| *a <= col);
    let (a, b, e) = spans.get(i.checked_sub(1)?)?;
    (*a <= col && col <= *b).then_some(e)
}

/// `spans` with 1-based columns `a..=b` replaced by `cols` (one element per column).
fn splice(spans: ColSpans, a: u32, b: u32, cols: Vec<El>) -> ColSpans {
    let mut out: ColSpans = Vec::with_capacity(spans.len() + cols.len());
    for (x, y, e) in spans {
        if y < a || x > b {
            out.push((x, y, e));
            continue;
        }
        if x < a {
            out.push((x, a - 1, e.clone()));
        }
        if y > b {
            out.push((b + 1, y, e));
        }
    }
    out.extend(cols.into_iter().zip(a..=b).map(|(e, c)| (c, c, e)));
    out.sort_by_key(|s| s.0);
    out
}

fn set_style_attr(e: &mut El, s: u32) {
    if s == 0 {
        e.remove("style");
    } else {
        e.set("style", &s.to_string());
    }
}

/// One `<row>` of the sheet as read for an edit: its 0-based number and its row style.
#[derive(Clone, Copy)]
struct RowInfo {
    row: u32,
    style: Option<u32>,
}

/// What a whole-axis edit reads from the worksheet before it changes anything.
struct Snapshot {
    spans: ColSpans,
    width: f64,
    rows: Vec<RowInfo>,
    /// Existing cells (row, col, style) inside the span.
    cells: Vec<(u32, u32, u32)>,
}

fn row_info(row: &El) -> Option<RowInfo> {
    let r = num(row.get("r")).filter(|r| *r >= 1)? - 1;
    let style = truthy(row.get("customFormat")).then(|| num(row.get("s")).unwrap_or(0));
    Some(RowInfo { row: r, style })
}

fn snapshot(root: &El, keep: impl Fn(u32, u32) -> bool) -> Snapshot {
    let width = root
        .child("sheetFormatPr")
        .and_then(|f| f.get("defaultColWidth"))
        .and_then(|w| w.parse::<f64>().ok())
        .unwrap_or(DEFAULT_WIDTH);
    let mut rows = vec![];
    let mut cells = vec![];
    for row in root.child("sheetData").into_iter().flat_map(|sd| sd.els()) {
        let Some(info) = row_info(row) else { continue };
        rows.push(info);
        for c in row.els() {
            let Some(at) = c.get("r").and_then(refs::parse_cell) else {
                continue;
            };
            if keep(at.row, at.col) {
                cells.push((at.row, at.col, num(c.get("s")).unwrap_or(0)));
            }
        }
    }
    Snapshot {
        spans: read_cols(root),
        width,
        rows,
        cells,
    }
}

/// Sets row styles (`s`, `customFormat="1"`; `None` removes both), creating missing rows in
/// order.
fn set_row_styles(root: &mut El, rows: &[(u32, Option<u32>)]) -> EResult<()> {
    if rows.is_empty() {
        return Ok(());
    }
    let sd = root
        .child_mut("sheetData")
        .ok_or("worksheet has no sheetData")?;
    let at: HashMap<u32, usize> = sd
        .children
        .iter()
        .enumerate()
        .filter_map(|(i, n)| match n {
            Node::El(e) => Some((num(e.get("r"))?, i)),
            _ => None,
        })
        .collect();
    let put = |e: &mut El, s: Option<u32>| match s {
        Some(s) => {
            e.set("s", &s.to_string());
            e.set("customFormat", "1");
        }
        None => {
            e.remove("s");
            e.remove("customFormat");
        }
    };
    let mut missing = vec![];
    for &(r, s) in rows {
        match at.get(&(r + 1)) {
            Some(&i) => {
                if let Node::El(e) = &mut sd.children[i] {
                    put(e, s);
                }
            }
            None if s.is_some() => {
                let mut e = El::new("row").with_attr("r", &(r + 1).to_string());
                put(&mut e, s);
                missing.push(e);
            }
            None => {}
        }
    }
    if !missing.is_empty() {
        let mut els: Vec<El> = std::mem::take(&mut sd.children)
            .into_iter()
            .filter_map(|n| match n {
                Node::El(e) => Some(e),
                _ => None,
            })
            .chain(missing)
            .collect();
        els.sort_by_key(|e| num(e.get("r")).unwrap_or(0));
        sd.children = els.into_iter().map(Node::El).collect();
    }
    Ok(())
}

/// Counts cells an edit creates against the per-op bound.
struct Created(usize);

impl Created {
    fn add(&mut self) -> EResult<()> {
        self.0 += 1;
        check_cell_count(self.0)
    }
}

/// What a whole-axis edit writes.
#[derive(Default)]
struct Plan {
    /// New column elements for 1-based columns `.0..=.1`.
    cols: Option<(u32, u32, Vec<El>)>,
    rows: Vec<(u32, Option<u32>)>,
    cells: Vec<(u32, u32, u32)>,
}

impl Workbook {
    /// Formats the whole columns, rows or sheet `whole` of worksheet `part` by `how`;
    /// returns the cells it wrote (existing cells and the ones it had to create).
    pub(crate) fn format_whole(
        &mut self,
        part: &str,
        whole: Whole,
        how: &Restyle,
    ) -> EResult<Vec<(u32, u32)>> {
        let snap = {
            let d = self.doc(part)?;
            snapshot(&d.root, |r, c| match whole {
                Whole::Cols(a, b) => (a..=b).contains(&c),
                Whole::Rows(a, b) => (a..=b).contains(&r),
                Whole::Sheet => true,
            })
        };
        let mut st = Styler {
            how,
            cache: HashMap::new(),
        };
        let mut plan = Plan::default();
        match whole {
            Whole::Cols(c0, c1) => {
                plan.cols = Some(self.restyle_cols(&snap, c0, c1, &mut st)?);
                for &(r, c, s) in &snap.cells {
                    plan.cells.push((r, c, st.get(self, c, s)?));
                }
                let have: HashSet<(u32, u32)> = snap.cells.iter().map(|c| (c.0, c.1)).collect();
                let mut created = Created(0);
                let uniform = matches!(how, Restyle::Map { .. });
                for info in &snap.rows {
                    let Some(rs) = info.style else { continue };
                    if uniform && st.get(self, c0, rs)? == rs {
                        continue;
                    }
                    for c in c0..=c1 {
                        let v = st.get(self, c, rs)?;
                        if v != rs && !have.contains(&(info.row, c)) {
                            created.add()?;
                            plan.cells.push((info.row, c, v));
                        }
                    }
                }
            }
            Whole::Rows(r0, r1) => self.plan_rows(&snap, r0, r1, &mut st, &mut plan)?,
            Whole::Sheet => {
                plan.cols = Some(self.restyle_cols(&snap, 0, LAST_COL, &mut st)?);
                for info in &snap.rows {
                    if let Some(rs) = info.style {
                        plan.rows
                            .push((info.row, Some(st.get(self, info.row, rs)?)));
                    }
                }
                for &(r, c, s) in &snap.cells {
                    plan.cells.push((r, c, st.get(self, c, s)?));
                }
            }
        }
        self.write_plan(part, snap.spans, plan)
    }

    /// New column elements for 0-based columns `c0..=c1`.
    fn restyle_cols(
        &mut self,
        snap: &Snapshot,
        c0: u32,
        c1: u32,
        st: &mut Styler,
    ) -> EResult<(u32, u32, Vec<El>)> {
        let mut out = Vec::with_capacity((c1 - c0 + 1) as usize);
        for c in c0..=c1 {
            let old = span_at(&snap.spans, c + 1);
            let s = st.get(self, c, col_style(old))?;
            let mut e = old.cloned().unwrap_or_else(|| El::new("col"));
            if e.get("width").is_none() {
                e.set("width", &fmt_num(snap.width));
            }
            set_style_attr(&mut e, s);
            out.push(e);
        }
        Ok((c0 + 1, c1 + 1, out))
    }

    fn plan_rows(
        &mut self,
        snap: &Snapshot,
        r0: u32,
        r1: u32,
        st: &mut Styler,
        plan: &mut Plan,
    ) -> EResult<()> {
        let n = (r1 - r0 + 1) as usize;
        if check_cell_count(n).is_err() {
            return Err(format!(
                "formatting {n} whole rows at once is over the limit of {}; format whole columns or the whole sheet instead",
                super::cells::MAX_CELLS_PER_OP
            ));
        }
        // The column style most columns have: rows without a style of their own start from
        // it, so only columns that differ need cells of their own.
        let mut counts: HashMap<u32, u64> = HashMap::new();
        let mut covered = 0u64;
        for (a, b, e) in &snap.spans {
            *counts.entry(col_style(Some(e))).or_default() += (b - a + 1) as u64;
            covered += (b - a + 1) as u64;
        }
        *counts.entry(0).or_default() += (LAST_COL as u64 + 1).saturating_sub(covered);
        let common = counts
            .iter()
            .max_by_key(|(s, n)| (**n, u32::MAX - **s))
            .map(|(s, _)| *s)
            .unwrap_or(0);
        let mut differ: Vec<(u32, u32, u32)> = vec![];
        let mut next = 0u32;
        for (a, b, e) in &snap.spans {
            let (a, b) = (a - 1, b - 1);
            if a > next && common != 0 {
                differ.push((next, a - 1, 0));
            }
            let s = col_style(Some(e));
            if s != common {
                differ.push((a, b, s));
            }
            next = b + 1;
        }
        if next <= LAST_COL && common != 0 {
            differ.push((next, LAST_COL, 0));
        }
        let styled: HashMap<u32, Option<u32>> =
            snap.rows.iter().map(|i| (i.row, i.style)).collect();
        let have: HashSet<(u32, u32)> = snap.cells.iter().map(|c| (c.0, c.1)).collect();
        let mut created = Created(0);
        for r in r0..=r1 {
            let own = styled.get(&r).copied().flatten();
            let rs = st.get(self, r, own.unwrap_or(common))?;
            plan.rows.push((r, Some(rs)));
            if own.is_some() {
                continue;
            }
            for &(a, b, cs) in &differ {
                let v = st.get(self, r, cs)?;
                if v == rs {
                    continue;
                }
                for c in a..=b {
                    if !have.contains(&(r, c)) {
                        created.add()?;
                        plan.cells.push((r, c, v));
                    }
                }
            }
        }
        for &(r, c, s) in &snap.cells {
            plan.cells.push((r, c, st.get(self, r, s)?));
        }
        Ok(())
    }

    fn write_plan(&mut self, part: &str, spans: ColSpans, plan: Plan) -> EResult<Vec<(u32, u32)>> {
        let d = self.doc(part)?;
        if let Some((a, b, cols)) = plan.cols {
            write_spans(&mut d.root, splice(spans, a, b, cols));
        }
        set_row_styles(&mut d.root, &plan.rows)?;
        self.set_styles(part, &plan.cells)?;
        self.touch(part);
        Ok(plan.cells.iter().map(|c| (c.0, c.1)).collect())
    }

    /// The format cell (`row`, `col`) shows: its own, else its row's, else its column's.
    fn shown_style(&mut self, part: &str, row: u32, col: u32) -> EResult<u32> {
        let d = self.doc(part)?;
        if let Some(c) = super::cells::find_cell(&d.root, row, col) {
            return Ok(num(c.get("s")).unwrap_or(0));
        }
        let rnum = (row + 1).to_string();
        let row_style = d
            .root
            .child("sheetData")
            .and_then(|sd| sd.els().find(|r| r.get("r") == Some(rnum.as_str())))
            .and_then(row_info)
            .and_then(|i| i.style);
        Ok(row_style.unwrap_or_else(|| col_style(span_at(&read_cols(&d.root), col + 1))))
    }

    /// The format painter onto whole columns, rows or the sheet `to`. The source must fit
    /// the target's shape: one row (or whole columns) for whole columns, one column (or
    /// whole rows) for whole rows, one cell for the sheet; it tiles across the target.
    pub(crate) fn copy_format_whole(
        &mut self,
        part: &str,
        from: &str,
        to: Whole,
    ) -> EResult<Vec<(u32, u32)>> {
        let src = whole_of(from)?;
        // Source cells (first row, first col, height, width) when it is not a whole span.
        let (r0, c0, h, w) = match src {
            Some(_) => (0, 0, 0, 0),
            None => {
                let (a, b) = parse_range(&from.to_ascii_uppercase())?;
                (a.row, a.col, b.row - a.row + 1, b.col - a.col + 1)
            }
        };
        match (to, src) {
            (Whole::Cols(t0, t1), Some(Whole::Cols(f0, f1))) => {
                self.copy_whole_cols(part, (f0, f1), (t0, t1))
            }
            (Whole::Rows(t0, t1), Some(Whole::Rows(f0, f1))) => {
                self.copy_whole_rows(part, (f0, f1), (t0, t1))
            }
            (Whole::Sheet, Some(Whole::Sheet)) => Ok(vec![]),
            (Whole::Cols(t0, _), None) if h == 1 => {
                let mut styles = vec![];
                for c in c0..c0 + w {
                    styles.push(self.shown_style(part, r0, c)?);
                }
                let how = Restyle::Fixed { first: t0, styles };
                self.format_whole(part, to, &how)
            }
            (Whole::Rows(t0, _), None) if w == 1 => {
                let mut styles = vec![];
                for r in r0..r0 + h {
                    styles.push(self.shown_style(part, r, c0)?);
                }
                let how = Restyle::Fixed { first: t0, styles };
                self.format_whole(part, to, &how)
            }
            (Whole::Sheet, None) if h == 1 && w == 1 => {
                let how = Restyle::Fixed {
                    first: 0,
                    styles: vec![self.shown_style(part, r0, c0)?],
                };
                self.format_whole(part, to, &how)
            }
            _ => Err(format!(
                "copy_format: the formats of {from} cannot fill whole {}; copy from one {} or from whole {} instead",
                match to {
                    Whole::Cols(..) => "columns",
                    Whole::Rows(..) => "rows",
                    Whole::Sheet => "sheet",
                },
                match to {
                    Whole::Cols(..) => "row",
                    Whole::Rows(..) => "column",
                    Whole::Sheet => "cell",
                },
                match to {
                    Whole::Cols(..) => "columns",
                    Whole::Rows(..) => "rows",
                    Whole::Sheet => "sheet",
                },
            )),
        }
    }

    /// Whole columns onto whole columns: each target column takes its source column's
    /// element (style, width never narrower than the target's), and every row where either
    /// column holds a cell takes the source's shown format there.
    fn copy_whole_cols(
        &mut self,
        part: &str,
        (f0, f1): (u32, u32),
        (t0, t1): (u32, u32),
    ) -> EResult<Vec<(u32, u32)>> {
        let w = f1 - f0 + 1;
        let src_of = |tc: u32| f0 + (tc - t0) % w;
        let snap = {
            let d = self.doc(part)?;
            snapshot(&d.root, |_, c| {
                (f0..=f1).contains(&c) || (t0..=t1).contains(&c)
            })
        };
        let width = |e: Option<&El>| {
            e.and_then(|e| e.get("width"))
                .and_then(|v| v.parse::<f64>().ok())
        };
        let mut cols = vec![];
        for tc in t0..=t1 {
            let src = span_at(&snap.spans, src_of(tc) + 1);
            let tgt = span_at(&snap.spans, tc + 1);
            let mut e = src.cloned().unwrap_or_else(|| El::new("col"));
            let wide = width(src)
                .unwrap_or(snap.width)
                .max(width(tgt).unwrap_or(snap.width));
            e.set("width", &fmt_num(wide));
            if truthy(tgt.and_then(|t| t.get("customWidth"))) {
                e.set("customWidth", "1");
            }
            cols.push(e);
        }
        let own: HashMap<(u32, u32), u32> =
            snap.cells.iter().map(|&(r, c, s)| ((r, c), s)).collect();
        let row_style: HashMap<u32, Option<u32>> =
            snap.rows.iter().map(|i| (i.row, i.style)).collect();
        let mut wanted: Vec<(u32, u32)> = vec![];
        for &(r, c, _) in &snap.cells {
            if (t0..=t1).contains(&c) {
                wanted.push((r, c));
            }
            if (f0..=f1).contains(&c) {
                for tc in t0..=t1 {
                    if src_of(tc) == c {
                        wanted.push((r, tc));
                    }
                }
            }
        }
        wanted.sort_unstable();
        wanted.dedup();
        check_cell_count(wanted.len())?;
        let cells = wanted
            .into_iter()
            .map(|(r, tc)| {
                let sc = src_of(tc);
                let s = own.get(&(r, sc)).copied().unwrap_or_else(|| {
                    row_style
                        .get(&r)
                        .copied()
                        .flatten()
                        .unwrap_or_else(|| col_style(span_at(&snap.spans, sc + 1)))
                });
                (r, tc, s)
            })
            .collect();
        let plan = Plan {
            cols: Some((t0 + 1, t1 + 1, cols)),
            rows: vec![],
            cells,
        };
        self.write_plan(part, snap.spans, plan)
    }

    /// Whole rows onto whole rows: each target row takes its source row's style (none when
    /// the source has none), and every column where either row holds a cell takes the
    /// source's shown format there.
    fn copy_whole_rows(
        &mut self,
        part: &str,
        (f0, f1): (u32, u32),
        (t0, t1): (u32, u32),
    ) -> EResult<Vec<(u32, u32)>> {
        check_cell_count((t1 - t0 + 1) as usize)?;
        let h = f1 - f0 + 1;
        let src_of = |tr: u32| f0 + (tr - t0) % h;
        let snap = {
            let d = self.doc(part)?;
            snapshot(&d.root, |r, _| {
                (f0..=f1).contains(&r) || (t0..=t1).contains(&r)
            })
        };
        let row_style: HashMap<u32, Option<u32>> =
            snap.rows.iter().map(|i| (i.row, i.style)).collect();
        let own: HashMap<(u32, u32), u32> =
            snap.cells.iter().map(|&(r, c, s)| ((r, c), s)).collect();
        let mut rows = vec![];
        for tr in t0..=t1 {
            rows.push((tr, row_style.get(&src_of(tr)).copied().flatten()));
        }
        let mut wanted: Vec<(u32, u32)> = vec![];
        for &(r, c, _) in &snap.cells {
            if (t0..=t1).contains(&r) {
                wanted.push((r, c));
            }
            if (f0..=f1).contains(&r) {
                for tr in t0..=t1 {
                    if src_of(tr) == r {
                        wanted.push((tr, c));
                    }
                }
            }
        }
        wanted.sort_unstable();
        wanted.dedup();
        check_cell_count(wanted.len())?;
        let cells = wanted
            .into_iter()
            .map(|(tr, c)| {
                let sr = src_of(tr);
                let s = own.get(&(sr, c)).copied().unwrap_or_else(|| {
                    row_style
                        .get(&sr)
                        .copied()
                        .flatten()
                        .unwrap_or_else(|| col_style(span_at(&snap.spans, c + 1)))
                });
                (tr, c, s)
            })
            .collect();
        let plan = Plan {
            cols: None,
            rows,
            cells,
        };
        self.write_plan(part, snap.spans, plan)
    }
}

#[cfg(test)]
#[path = "axis_format_tests.rs"]
mod tests;
