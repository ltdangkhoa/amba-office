//! Row and column items of a pivot and the cells of its location, computed from a record
//! table the way Excel lays them out (compact, outline and tabular fields, subtotals,
//! grand totals, the Values field last on its axis).

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};

use crate::verifier::xml::El;

use super::data::{Table, Val};
use super::def::{Agg, PivotDef, Sort};
use super::group::Group;

/// Kind of one row or column item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// An item line (leaf, or a parent shown on its own line).
    Data,
    /// The subtotal line of a parent (`t="default"`).
    Default,
    Grand,
}

/// One `<i>` of `rowItems` / `colItems`.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub kind: Kind,
    /// Leading levels shared with the previous line.
    pub r: usize,
    /// Item indexes from level `r` on (data-field index on the Values level).
    pub xs: Vec<usize>,
    /// Data field index.
    pub i: usize,
    /// Full item path from level 0 (internal; not compared).
    pub path: Vec<usize>,
    /// Whether the line's data cells hold values.
    pub values: bool,
}

impl Line {
    /// `(kind, r, xs, i)`: what `rowItems` stores.
    pub fn stored(&self) -> (Kind, usize, &[usize], usize) {
        (self.kind, self.r, &self.xs, self.i)
    }

    pub fn to_el(&self) -> El {
        let mut e = El::new("i");
        match self.kind {
            Kind::Default => e.set("t", "default"),
            Kind::Grand => e.set("t", "grand"),
            Kind::Data => {}
        }
        if self.r > 0 {
            e.set("r", &self.r.to_string());
        }
        if self.i > 0 {
            e.set("i", &self.i.to_string());
        }
        for &x in &self.xs {
            let mut c = El::new("x");
            if x > 0 {
                c.set("v", &x.to_string());
            }
            e.children.push(crate::verifier::xml::Node::El(c));
        }
        e
    }
}

/// Parses an existing `rowItems` / `colItems` element.
pub fn parse_lines(e: Option<&El>) -> Vec<Line> {
    let Some(e) = e else { return vec![] };
    e.els()
        .map(|i| {
            let n = |k: &str| i.get(k).and_then(|v| v.parse().ok()).unwrap_or(0usize);
            Line {
                kind: match i.get("t") {
                    Some("default") => Kind::Default,
                    Some("grand") => Kind::Grand,
                    _ => Kind::Data,
                },
                r: n("r"),
                xs: i
                    .els()
                    .map(|x| x.get("v").and_then(|v| v.parse().ok()).unwrap_or(0))
                    .collect(),
                i: n("i"),
                path: vec![],
                values: true,
            }
        })
        .collect()
}

/// A cell value of the location grid.
#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Num(f64),
    Text(String),
    Bool(bool),
    Err(String),
}

/// Captions taken from the existing pivot (they follow Excel's UI language).
#[derive(Clone, Debug)]
pub struct Captions {
    pub grand: String,
    pub sub_prefix: String,
    pub sub_suffix: String,
    /// Before a data field's name on its grand total (`Total Sum of Amount`).
    pub total_prefix: String,
    pub blank: String,
}

impl Default for Captions {
    fn default() -> Self {
        Self {
            grand: "Grand Total".into(),
            sub_prefix: String::new(),
            sub_suffix: " Total".into(),
            total_prefix: "Total ".into(),
            blank: "(blank)".into(),
        }
    }
}

/// Computed items and cells; cell keys are offsets inside the location.
#[derive(Debug)]
pub struct Layout {
    pub rows: Vec<Line>,
    pub cols: Vec<Line>,
    pub cells: BTreeMap<(u32, u32), Cell>,
    /// Location size (rows, cols).
    pub size: (u32, u32),
}

/// Per-field labels (item index → value) and value → item index. A grouped field indexes
/// its items by group item (`g<n>`) and places a record through its group.
pub struct Items {
    pub labels: Vec<Vec<Val>>,
    pub index: Vec<HashMap<String, usize>>,
    /// Per field: its group and the base field's shared item index by value key.
    pub groups: Vec<Option<(Group, HashMap<String, usize>)>>,
}

impl Items {
    /// The item of field `f` a record falls in.
    fn of(&self, f: usize, row: &[Val]) -> Option<usize> {
        match self.groups.get(f).and_then(|g| g.as_ref()) {
            Some((g, base_index)) => {
                let v = row.get(g.base).unwrap_or(&Val::Blank);
                let gi = g.bucket(v, base_index.get(&v.key()).copied())?;
                self.index.get(f)?.get(&format!("g{gi}")).copied()
            }
            None => self.index.get(f)?.get(&row.get(f)?.key()).copied(),
        }
    }
}

#[derive(Clone, Copy)]
enum Level {
    Field(usize),
    Values,
}

fn rank(v: &Val) -> u8 {
    match v {
        Val::Num(_) | Val::Date(_) => 0,
        Val::Text(_) => 1,
        Val::Bool(_) => 2,
        Val::Err(_) => 3,
        Val::Blank => 4,
    }
}

pub(super) fn cmp_labels(a: &Val, b: &Val) -> Ordering {
    rank(a).cmp(&rank(b)).then_with(|| match (a, b) {
        (Val::Num(x) | Val::Date(x), Val::Num(y) | Val::Date(y)) => x.total_cmp(y),
        (Val::Text(x), Val::Text(y)) => x.to_lowercase().cmp(&y.to_lowercase()),
        (Val::Bool(x), Val::Bool(y)) => x.cmp(y),
        _ => Ordering::Equal,
    })
}

struct Ctx<'a> {
    def: &'a PivotDef,
    items: &'a Items,
    table: &'a Table,
    /// Per record: item index of every field.
    rec_items: Vec<Vec<usize>>,
}

impl Ctx<'_> {
    fn levels(&self, axis: &[i32]) -> Vec<Level> {
        axis.iter()
            .map(|&f| {
                if f < 0 {
                    Level::Values
                } else {
                    Level::Field(f as usize)
                }
            })
            .collect()
    }

    /// Visible items of field `f` in display order; a value sort ranks them over `recs`,
    /// the records under the parent line.
    fn ordered(&self, f: usize, recs: &[usize]) -> Vec<usize> {
        let fld = &self.def.fields[f];
        let mut v: Vec<usize> = (0..fld.items.len())
            .filter(|&k| !fld.items[k].hidden)
            .collect();
        let desc = fld.sort == Sort::Descending;
        if fld.sort == Sort::Manual {
            return v;
        }
        if let Some(vs) = &fld.value_sort {
            let d = &self.def.data[vs.data];
            let value = |k: usize| {
                let vals: Vec<&Val> = recs
                    .iter()
                    .filter(|&&r| {
                        let it = &self.rec_items[r];
                        it[f] == k && vs.filters.iter().all(|&(g, x)| it[g] == x)
                    })
                    .map(|&r| self.table[r].get(d.fld).unwrap_or(&Val::Blank))
                    .collect();
                match aggregate(d.agg, &vals) {
                    Some(Cell::Num(n)) => Some(n),
                    _ => None,
                }
            };
            // Ascending keeps ties in item order and descending is its reverse, as in Excel;
            // items without a value go last.
            let (mut with, without): (Vec<_>, Vec<_>) = v
                .iter()
                .map(|&k| (k, value(k)))
                .partition(|(_, x)| x.is_some());
            with.sort_by(|a, b| a.1.unwrap_or(0.0).total_cmp(&b.1.unwrap_or(0.0)));
            if desc {
                with.reverse();
            }
            return with.into_iter().chain(without).map(|(k, _)| k).collect();
        }
        if self.items.groups.get(f).is_some_and(|g| g.is_some()) {
            // Group items sort in their own order (Jan before Feb, 0-9 before 10-19).
            v.sort_by_key(|&k| fld.items[k].x);
            if desc {
                v.reverse();
            }
            return v;
        }
        let l = &self.items.labels[f];
        v.sort_by(|&a, &b| {
            let o = cmp_labels(&l[a], &l[b]);
            if desc && rank(&l[a]) < 4 && rank(&l[b]) < 4 {
                o.reverse()
            } else {
                o
            }
        });
        v
    }

    /// Lines of level `l` and below. Only row fields give a parent its own line (compact
    /// and outline); column fields are always laid out tabular. A field has subtotals only
    /// over a real field below it, not over the Values field alone.
    #[allow(clippy::too_many_arguments)]
    fn walk(
        &self,
        lv: &[Level],
        on_rows: bool,
        l: usize,
        recs: &[usize],
        path: &mut Vec<usize>,
        start: usize,
        out: &mut Vec<Line>,
    ) {
        let has_values = matches!(lv.last(), Some(Level::Values));
        let children: Vec<(usize, Vec<usize>)> = match lv[l] {
            Level::Values => (0..self.def.data.len())
                .map(|k| (k, recs.to_vec()))
                .collect(),
            Level::Field(f) => {
                let show_all = self.def.fields[f].show_all;
                self.ordered(f, recs)
                    .into_iter()
                    .map(|k| {
                        (
                            k,
                            recs.iter()
                                .copied()
                                .filter(|&r| self.rec_items[r][f] == k)
                                .collect::<Vec<_>>(),
                        )
                    })
                    .filter(|(_, sub)| show_all || !sub.is_empty())
                    .collect()
            }
        };
        for (ci, (item, sub)) in children.into_iter().enumerate() {
            let s = if ci == 0 { start } else { l };
            path.push(item);
            let leaf_i = if has_values && l + 1 == lv.len() {
                item
            } else {
                0
            };
            let line = |kind, r: usize, values, path: &[usize]| Line {
                kind,
                r,
                xs: path[r..].to_vec(),
                i: leaf_i,
                path: path.to_vec(),
                values,
            };
            let collapsed = match lv[l] {
                Level::Field(f) => self.def.fields[f].items[item].collapsed,
                Level::Values => false,
            };
            if l + 1 == lv.len() || collapsed {
                out.push(line(Kind::Data, s, true, path));
            } else {
                let Level::Field(f) = lv[l] else {
                    unreachable!("Values is last")
                };
                let fld = &self.def.fields[f];
                let own = on_rows && fld.outline;
                let subtotal = fld.default_subtotal
                    && lv[l + 1..].iter().any(|x| matches!(x, Level::Field(_)));
                if own {
                    let shown = subtotal && fld.subtotal_top && !has_values;
                    out.push(line(Kind::Data, s, shown, path));
                    self.walk(lv, on_rows, l + 1, &sub, path, l + 1, out);
                } else {
                    self.walk(lv, on_rows, l + 1, &sub, path, s, out);
                }
                if subtotal && (!own || !fld.subtotal_top || has_values) {
                    let n = if has_values { self.def.data.len() } else { 1 };
                    for k in 0..n {
                        out.push(Line {
                            i: k,
                            ..line(Kind::Default, l, true, path)
                        });
                    }
                }
            }
            path.pop();
        }
    }

    fn lines(&self, axis: &[i32], on_rows: bool, grand: bool, recs: &[usize]) -> Vec<Line> {
        let lv = self.levels(axis);
        if lv.is_empty() {
            return vec![Line {
                kind: Kind::Data,
                r: 0,
                xs: vec![],
                i: 0,
                path: vec![],
                values: true,
            }];
        }
        let mut out = vec![];
        self.walk(&lv, on_rows, 0, recs, &mut vec![], 0, &mut out);
        if grand && lv.iter().any(|l| matches!(l, Level::Field(_))) {
            let n = if matches!(lv.last(), Some(Level::Values)) {
                self.def.data.len()
            } else {
                1
            };
            for k in 0..n {
                out.push(Line {
                    kind: Kind::Grand,
                    r: 0,
                    xs: vec![k],
                    i: k,
                    path: vec![],
                    values: true,
                });
            }
        }
        out
    }

    fn label(&self, lv: Level, item: usize, caps: &Captions) -> Cell {
        match lv {
            Level::Values => Cell::Text(self.def.data[item].name.clone()),
            Level::Field(f) => match &self.items.labels[f][item] {
                Val::Num(n) | Val::Date(n) => Cell::Num(*n),
                Val::Text(t) => Cell::Text(t.clone()),
                Val::Bool(b) => Cell::Text(if *b { "TRUE" } else { "FALSE" }.into()),
                Val::Err(e) => Cell::Err(e.clone()),
                Val::Blank => Cell::Text(caps.blank.clone()),
            },
        }
    }

    fn label_text(&self, lv: Level, item: usize, caps: &Captions) -> String {
        match self.label(lv, item, caps) {
            Cell::Num(n) => super::super::fmt_num(n),
            Cell::Text(t) | Cell::Err(t) => t,
            Cell::Bool(b) => if b { "TRUE" } else { "FALSE" }.into(),
        }
    }

    fn matches(&self, rec: usize, axis: &[Level], path: &[usize]) -> bool {
        axis.iter().zip(path).all(|(lv, &k)| match lv {
            Level::Field(f) => self.rec_items[rec][*f] == k,
            Level::Values => true,
        })
    }
}

fn aggregate(agg: Agg, vals: &[&Val]) -> Option<Cell> {
    if vals.is_empty() {
        return None;
    }
    if let Some(Val::Err(e)) = vals.iter().find(|v| matches!(v, Val::Err(_))) {
        return Some(Cell::Err(e.clone()));
    }
    let nums: Vec<f64> = vals.iter().filter_map(|v| v.num()).collect();
    let filled = vals.iter().filter(|v| !matches!(v, Val::Blank)).count();
    // A cell no value contributes to stays empty, as in Excel.
    if (agg == Agg::Count && filled == 0) || (agg != Agg::Count && nums.is_empty()) {
        return None;
    }
    Some(match agg {
        Agg::Count => Cell::Num(filled as f64),
        Agg::CountNums => Cell::Num(nums.len() as f64),
        Agg::Sum => Cell::Num(nums.iter().sum()),
        Agg::Product => Cell::Num(nums.iter().product()),
        Agg::Max => Cell::Num(
            nums.iter()
                .copied()
                .fold(None, |m: Option<f64>, x| Some(m.map_or(x, |m| m.max(x))))
                .unwrap_or(0.0),
        ),
        Agg::Min => Cell::Num(
            nums.iter()
                .copied()
                .fold(None, |m: Option<f64>, x| Some(m.map_or(x, |m| m.min(x))))
                .unwrap_or(0.0),
        ),
        Agg::Average => Cell::Num(nums.iter().sum::<f64>() / nums.len() as f64),
    })
}

/// Columns of the row labels per row level: a compact field puts the next level in its own
/// column. `None` when that does not give the pivot's `firstDataCol`.
fn label_cols(def: &PivotDef) -> Option<Vec<u32>> {
    let mut cols = vec![];
    let mut c = 0u32;
    for (l, &f) in def.rows.iter().enumerate() {
        if l > 0 {
            let prev = def.rows[l - 1];
            let compact =
                prev >= 0 && def.fields[prev as usize].compact && def.fields[prev as usize].outline;
            if !compact {
                c += 1;
            }
        }
        let _ = f;
        cols.push(c);
    }
    let need = cols.last().map_or(0, |c| c + 1);
    (def.rows.is_empty() || need == def.first_data_col).then_some(cols)
}

/// Lays out `def` over `table` (one row per record, one value per cache field).
pub fn compute(
    def: &PivotDef,
    items: &Items,
    table: &Table,
    caps: &Captions,
) -> Result<Layout, &'static str> {
    let nf = def.fields.len();
    let mut rec_items = Vec::with_capacity(table.len());
    for row in table {
        let ix = (0..nf)
            .map(|f| items.of(f, row).unwrap_or(usize::MAX))
            .collect();
        rec_items.push(ix);
    }
    let ctx = Ctx {
        def,
        items,
        table,
        rec_items,
    };
    let filtered: Vec<usize> = (0..table.len())
        .filter(|&r| {
            let it = &ctx.rec_items[r];
            let used = def
                .rows
                .iter()
                .chain(&def.cols)
                .filter(|&&f| f >= 0)
                .map(|&f| f as usize);
            used.chain(def.pages.iter().map(|p| p.0)).all(|f| {
                let k = it[f];
                k != usize::MAX && !def.fields[f].items[k].hidden
            }) && def
                .pages
                .iter()
                .all(|&(f, sel)| sel.is_none_or(|s| it[f] == s))
        })
        .collect();
    let rows = ctx.lines(&def.rows, true, def.row_grand, &filtered);
    let cols = ctx.lines(&def.cols, false, def.col_grand, &filtered);
    let lcols = label_cols(def).ok_or("label columns")?;
    let (fdr, fdc, fhr) = (def.first_data_row, def.first_data_col, def.first_header_row);
    let mut cells = BTreeMap::new();
    let rlv = ctx.levels(&def.rows);
    let clv = ctx.levels(&def.cols);
    let put_labels = |cells: &mut BTreeMap<(u32, u32), Cell>,
                      line: &Line,
                      lv: &[Level],
                      at: &dyn Fn(usize) -> (u32, u32)| {
        match line.kind {
            Kind::Grand => {
                let t = if matches!(lv.last(), Some(Level::Values)) && def.data.len() > 1 {
                    format!("{}{}", caps.total_prefix, def.data[line.i].name)
                } else {
                    caps.grand.clone()
                };
                cells.insert(at(0), Cell::Text(t));
            }
            Kind::Default => {
                let l = line.r;
                let t = ctx.label_text(lv[l], line.path[l], caps);
                cells.insert(
                    at(l),
                    Cell::Text(format!("{}{t}{}", caps.sub_prefix, caps.sub_suffix)),
                );
            }
            Kind::Data => {
                for (l, (&level, &item)) in lv.iter().zip(&line.path).enumerate().skip(line.r) {
                    cells.insert(at(l), ctx.label(level, item, caps));
                }
            }
        }
    };
    // Without row fields the single data row is labelled with the data field's name.
    if def.rows.is_empty() && def.data.len() == 1 && fdc > 0 {
        cells.insert((fdr, 0), Cell::Text(def.data[0].name.clone()));
    }
    for (ri, line) in rows.iter().enumerate() {
        if def.rows.is_empty() {
            continue;
        }
        let row = fdr + ri as u32;
        put_labels(&mut cells, line, &rlv, &|l| (row, lcols[l]));
        // "Repeat item labels" fills a parent's label down into its own column.
        if line.kind == Kind::Data {
            for l in 0..line.r.min(line.path.len()) {
                let filled = matches!(rlv[l], Level::Field(f) if def.fields[f].fill_down);
                if filled && !lcols[line.r..line.path.len()].contains(&lcols[l]) {
                    cells.insert((row, lcols[l]), ctx.label(rlv[l], line.path[l], caps));
                }
            }
        }
    }
    for (cj, line) in cols.iter().enumerate() {
        if !def.cols.is_empty() {
            put_labels(&mut cells, line, &clv, &|l| {
                (fhr + l as u32, fdc + cj as u32)
            });
        }
    }
    for (ri, rl) in rows.iter().enumerate() {
        for (cj, cl) in cols.iter().enumerate() {
            if !rl.values || !cl.values {
                continue;
            }
            let d = &def.data[if matches!(rlv.last(), Some(Level::Values)) {
                rl.i
            } else {
                cl.i
            }];
            let vals: Vec<&Val> = filtered
                .iter()
                .filter(|&&r| ctx.matches(r, &rlv, &rl.path) && ctx.matches(r, &clv, &cl.path))
                .map(|&r| table[r].get(d.fld).unwrap_or(&Val::Blank))
                .collect();
            if let Some(c) = aggregate(d.agg, &vals) {
                cells.insert((fdr + ri as u32, fdc + cj as u32), c);
            }
        }
    }
    let size = (fdr + rows.len() as u32, fdc + cols.len() as u32);
    Ok(Layout {
        rows,
        cols,
        cells,
        size,
    })
}
