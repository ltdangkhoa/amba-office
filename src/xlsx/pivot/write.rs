//! Refresh: checks the layout against the pivot as saved, recomputes it from the source and
//! rewrites the cache parts, the pivot table part and the location's cells.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::verifier::xml::{El, Node};

use super::super::cells::CellValue;
use super::super::recalc::counts_from_1904;
use super::super::scope::{EditScope, Obj};
use super::super::{cell_name, EResult, Workbook};
use super::data::{iso, read_records, shared_items, Table, Val};
use super::def::{Item, PivotDef};
use super::group::{Group, Rule};
use super::layout::{compute, parse_lines, Captions, Cell, Items, Kind, Layout, Line};
use super::refusal::{PivotRefusal, PivotWrite};
use super::PivotParts;

/// What one refresh changed.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Refreshed {
    /// Sheet holding the pivot.
    pub sheet: String,
    /// Pivot table name.
    pub name: String,
    /// Location before the refresh.
    pub old_ref: String,
    /// Location after the refresh.
    pub new_ref: String,
    /// Source records counted.
    pub records: usize,
}

type Grid = BTreeMap<(u32, u32), (Option<Cell>, Option<u32>)>;

fn to_cell(v: serde_json::Value, err: bool) -> Option<Cell> {
    match v {
        serde_json::Value::Number(n) => Some(Cell::Num(n.as_f64().unwrap_or(0.0))),
        serde_json::Value::Bool(b) => Some(Cell::Bool(b)),
        serde_json::Value::String(s) if err => Some(Cell::Err(s)),
        serde_json::Value::String(s) => Some(Cell::Text(s)),
        _ => None,
    }
}

/// Whether a saved cell can stay as it is: a total of a million millions that grew by one is another.
fn unchanged(a: &Cell, b: &Cell) -> bool {
    match (a, b) {
        (Cell::Num(x), Cell::Num(y)) => crate::evaluator::decimal::same_number(*x, *y),
        _ => a == b,
    }
}

/// Whether two cells count as one when a saved layout is recognised; sums in another order differ a
/// little.
fn same(a: &Cell, b: &Cell) -> bool {
    match (a, b) {
        (Cell::Num(x), Cell::Num(y)) => (x - y).abs() <= 1e-9 * x.abs().max(y.abs()).max(1.0),
        _ => a == b,
    }
}

fn cell_text(c: &Cell) -> String {
    match c {
        Cell::Num(n) => super::super::fmt_num(*n),
        Cell::Text(t) | Cell::Err(t) => t.clone(),
        Cell::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
    }
}

/// Whether a location offset belongs to the computed part (not the kept captions).
fn computed(def: &PivotDef, (r, c): (u32, u32)) -> bool {
    r >= def.first_data_row || (r >= def.first_header_row && c >= def.first_data_col)
}

/// Style role of an offset: (row line kind and depth, column line kind and depth).
fn role(def: &PivotDef, rows: &[Line], cols: &[Line], (r, c): (u32, u32)) -> Option<(i64, i64)> {
    let key =
        |l: &Line| (l.kind as i64) * 1000 + (l.r + l.xs.len()) as i64 * 10 + l.i.min(9) as i64;
    let rk = if r < def.first_data_row {
        -1 - r as i64
    } else {
        key(rows.get((r - def.first_data_row) as usize)?)
    };
    let ck = if c < def.first_data_col {
        -1 - c as i64
    } else {
        key(cols.get((c - def.first_data_col) as usize)?)
    };
    Some((rk, ck))
}

fn refuse(r: PivotRefusal) -> String {
    r.message(PivotWrite::Refresh)
}

fn shared_lists(shared: &[(Option<Vec<Val>>, bool)]) -> Vec<Option<Vec<Val>>> {
    shared.iter().map(|s| s.0.clone()).collect()
}

fn key_index(vals: &[Val]) -> HashMap<String, usize> {
    // The first of equal keys wins, as Excel matches items.
    let mut m = HashMap::new();
    for (k, v) in vals.iter().enumerate() {
        m.entry(v.key()).or_insert(k);
    }
    m
}

/// Item labels and lookups of every pivot field: shared items, or group items for a
/// grouped field. `None` when an item points past its list.
pub(super) fn items_of(
    def: &PivotDef,
    shared: &[Option<Vec<Val>>],
    groups: &[Option<Group>],
) -> Option<Items> {
    let mut labels = vec![];
    let mut index = vec![];
    let mut grouped = vec![];
    for (f, fld) in def.fields.iter().enumerate() {
        let group = groups.get(f).and_then(|g| g.as_ref());
        let list = match group {
            Some(g) => Some(&g.items),
            None => shared.get(f)?.as_ref(),
        };
        let l: Vec<Val> = if fld.items.is_empty() {
            vec![]
        } else {
            let s = list?;
            fld.items
                .iter()
                .map(|it| s.get(it.x).cloned())
                .collect::<Option<_>>()?
        };
        index.push(match group {
            Some(_) => fld
                .items
                .iter()
                .enumerate()
                .map(|(k, it)| (format!("g{}", it.x), k))
                .collect(),
            None => l
                .iter()
                .enumerate()
                .map(|(k, v)| (v.key(), k))
                .collect::<HashMap<_, _>>(),
        });
        labels.push(l);
        grouped.push(group.map(|g| {
            let base = shared.get(g.base).and_then(|s| s.as_deref()).unwrap_or(&[]);
            (g.clone(), key_index(base))
        }));
    }
    Some(Items {
        labels,
        index,
        groups: grouped,
    })
}

/// The items of a grouped field after its group was refreshed: saved items under their new
/// group index (`remap`), and an item for every group item in `used` (or every group item
/// of a moved range) that has none. Range group items stay in group order; `None` when
/// the saved items were not in that order.
fn regroup_items(
    saved: &[Item],
    remap: &[Option<usize>],
    g: &Group,
    moved: bool,
    used: impl Iterator<Item = usize>,
) -> Option<Vec<Item>> {
    if saved.is_empty() {
        return Some(vec![]); // a field off every axis lists no items
    }
    let mut items: Vec<Item> = saved
        .iter()
        .filter_map(|it| {
            let x = (*remap.get(it.x)?)?;
            Some(Item { x, ..it.clone() })
        })
        .collect();
    let have: BTreeSet<usize> = items.iter().map(|it| it.x).collect();
    let range = matches!(g.rule, Rule::Range(_));
    let want: BTreeSet<usize> = if moved && range {
        (0..g.items.len()).collect()
    } else {
        used.collect()
    };
    let missing: Vec<usize> = want.difference(&have).copied().collect();
    if missing.is_empty() && items.len() == saved.len() {
        return Some(items);
    }
    if range && saved.windows(2).any(|w| w[0].x >= w[1].x) {
        return None;
    }
    items.extend(missing.into_iter().map(|x| Item {
        x,
        hidden: false,
        src: None,
        collapsed: false,
    }));
    if range {
        items.sort_by_key(|it| it.x);
    }
    Some(items)
}

impl Workbook {
    fn read_grid(&mut self, part: &str, loc: (u32, u32, u32, u32)) -> EResult<Grid> {
        let sst = self.sst_texts()?;
        let root = &self.doc(part)?.root;
        let mut g = Grid::new();
        for r in root
            .child("sheetData")
            .map(|s| s.els().collect::<Vec<_>>())
            .unwrap_or_default()
        {
            for c in r.els() {
                let Some(p) = c.get("r").and_then(crate::verifier::refs::parse_cell) else {
                    continue;
                };
                if p.row < loc.0 || p.row > loc.2 || p.col < loc.1 || p.col > loc.3 {
                    continue;
                }
                let v = to_cell(
                    super::super::inspect::cell_value(c, &sst),
                    c.get("t") == Some("e"),
                );
                let s = c.get("s").and_then(|s| s.parse().ok());
                g.insert((p.row - loc.0, p.col - loc.1), (v, s));
            }
        }
        Ok(g)
    }

    /// Refreshes one pivot from its source; see the module docs.
    pub(super) fn refresh_one(
        &mut self,
        p: &PivotParts,
        scope: &mut EditScope,
    ) -> EResult<Refreshed> {
        let def = self.pivot_def(p)?;
        if let Some(r) = &def.refusal {
            return Err(r.message(PivotWrite::Refresh));
        }
        let source = def
            .source
            .clone()
            .ok_or_else(|| refuse(PivotRefusal::ExternalSource))?;
        let mut cache = self.doc(&p.cache)?.root.clone();
        let mut pt = self.doc(&p.table)?.root.clone();
        let shared = shared_items(&cache);
        let layout_refusal = || refuse(PivotRefusal::Layout);
        let old_items =
            items_of(&def, &shared_lists(&shared), &def.groups).ok_or_else(layout_refusal)?;
        let old_rows = parse_lines(pt.child("rowItems"));
        let old_cols = parse_lines(pt.child("colItems"));
        let old_ref = cell_name(def.loc.0, def.loc.1) + ":" + &cell_name(def.loc.2, def.loc.3);
        let old = self.read_grid(&p.sheet_part, def.loc)?;
        let caps = captions(&def, &pt, &old, &old_rows, &old_cols, &old_items);

        // Guard: recomputing the saved records must give the pivot exactly as saved.
        if let Some(rp) = &p.records {
            let recs = read_records(&cache, &self.doc(rp)?.root)?;
            let lay = compute(&def, &old_items, &recs, &caps).map_err(|_| layout_refusal())?;
            if !matches_saved(&def, &lay, &old, &old_rows, &old_cols) {
                return Err(layout_refusal());
            }
        } else if old_rows.is_empty() || old_cols.is_empty() {
            return Err(layout_refusal());
        }

        // Recompute from the source.
        let dates: Vec<bool> = shared.iter().map(|s| s.1).collect();
        if dates.contains(&true) && counts_from_1904(self)? {
            // The dates of the cache are written as those of the 1900 system.
            return Err(layout_refusal());
        }
        let (header, table) = self.read_source(&source, &dates)?;
        let same_cols = header.len() == def.db_fields
            && header
                .iter()
                .zip(&def.cache_names)
                .all(|(a, b)| a.eq_ignore_ascii_case(b));
        if !same_cols {
            return Err(refuse(PivotRefusal::SourceChanged));
        }
        let mut def2 = def.clone();
        let mut new_shared = shared_lists(&shared);
        for (f, list) in new_shared.iter_mut().enumerate().take(def.db_fields) {
            let Some(list) = list else { continue };
            let mut seen: HashMap<String, usize> =
                list.iter().enumerate().map(|(k, v)| (v.key(), k)).collect();
            // A grouped field's items are its group items, not the values.
            let own_items = def.groups[f].is_none() && !def2.fields[f].items.is_empty();
            for row in &table {
                let v = &row[f];
                if let std::collections::hash_map::Entry::Vacant(e) = seen.entry(v.key()) {
                    e.insert(list.len());
                    if own_items {
                        def2.fields[f].items.push(Item {
                            x: list.len(),
                            hidden: false,
                            src: None,
                            collapsed: false,
                        });
                    }
                    list.push(v.clone());
                }
            }
        }
        let mut groups2 = def.groups.clone();
        for (f, g) in def.groups.iter().enumerate() {
            let Some(g) = g else { continue };
            let vals: Vec<&Val> = table.iter().filter_map(|r| r.get(g.base)).collect();
            let base_shared = new_shared[g.base].as_deref().unwrap_or(&[]);
            let (g2, remap) = g
                .refreshed(&vals, base_shared)
                .ok_or_else(|| refuse(PivotRefusal::GroupLabels))?;
            let base_index = key_index(base_shared);
            let used = vals
                .iter()
                .filter_map(|v| g2.bucket(v, base_index.get(&v.key()).copied()));
            def2.fields[f].items = regroup_items(&def.fields[f].items, &remap, &g2, *g != g2, used)
                .ok_or_else(layout_refusal)?;
            groups2[f] = Some(g2);
        }
        let items2 = items_of(&def2, &new_shared, &groups2).ok_or_else(layout_refusal)?;
        let lay = compute(&def2, &items2, &table, &caps).map_err(|_| layout_refusal())?;

        // Cells.
        let (r0, c0) = (def.loc.0, def.loc.1);
        let new_end = (r0 + lay.size.0 - 1, c0 + lay.size.1 - 1);
        let sheet_part = p.sheet_part.clone();
        let around = self.read_grid(
            &sheet_part,
            (r0, c0, new_end.0.max(def.loc.2), new_end.1.max(def.loc.3)),
        )?;
        let in_old = |(r, c): (u32, u32)| r <= def.loc.2 - r0 && c <= def.loc.3 - c0;
        for (&pos, (v, _)) in &around {
            if !in_old(pos) && pos.0 < lay.size.0 && pos.1 < lay.size.1 && v.is_some() {
                let cell = cell_name(r0 + pos.0, c0 + pos.1);
                return Err(refuse(PivotRefusal::GrowthBlocked { cell }));
            }
        }
        let mut styles: HashMap<(i64, i64), u32> = HashMap::new();
        for (&pos, (_, s)) in &old {
            if let (Some(k), Some(s)) = (role(&def, &old_rows, &old_cols, pos), s) {
                styles.entry(k).or_insert(*s);
            }
        }
        let mut writes = vec![];
        let mut clear = vec![];
        let span_r = lay.size.0.max(def.loc.2 - r0 + 1);
        let span_c = lay.size.1.max(def.loc.3 - c0 + 1);
        for r in 0..span_r {
            for c in 0..span_c {
                let pos = (r, c);
                let inside = r < lay.size.0 && c < lay.size.1;
                let want = if !inside {
                    None
                } else if computed(&def, pos) {
                    lay.cells.get(&pos).cloned()
                } else {
                    old.get(&pos).and_then(|x| x.0.clone())
                };
                let had = old.get(&pos).filter(|_| in_old(pos));
                if inside && !computed(&def, pos) {
                    continue; // captions stay byte-for-byte
                }
                // A cell keeps its own format while its role stays; a new or moved one takes
                // the format of a saved cell with the same role.
                let new_role = role(&def, &lay.rows, &lay.cols, pos);
                let style = match had {
                    Some(h)
                        if new_role.is_some()
                            && role(&def, &old_rows, &old_cols, pos) == new_role =>
                    {
                        h.1
                    }
                    _ => new_role
                        .and_then(|k| styles.get(&k).copied())
                        .or_else(|| had.and_then(|h| h.1)),
                };
                match want {
                    Some(v) => {
                        if had.is_some_and(|h| {
                            h.0.as_ref().is_some_and(|o| unchanged(o, &v)) && h.1 == style
                        }) {
                            continue;
                        }
                        let cv = match v {
                            Cell::Num(n) => CellValue::Number(n),
                            Cell::Bool(b) => CellValue::Bool(b),
                            Cell::Text(t) | Cell::Err(t) => CellValue::Text(t),
                        };
                        writes.push((r0 + r, c0 + c, cv, style));
                    }
                    None if inside => {
                        if had.is_some_and(|h| h.0.is_some()) {
                            writes.push((r0 + r, c0 + c, CellValue::Blank, style));
                        }
                    }
                    None => {
                        if had.is_some() {
                            clear.push((r0 + r, c0 + c));
                        }
                    }
                }
                scope.cell(&p.sheet, r0 + r, c0 + c);
            }
        }
        if !writes.is_empty() {
            self.write_cells(&sheet_part, &writes)?;
        }
        if !clear.is_empty() {
            remove_cells(
                &mut self.doc(&sheet_part)?.root,
                &clear.into_iter().collect(),
            );
            self.touch(&sheet_part);
        }

        // Pivot table part.
        let new_ref = cell_name(r0, c0) + ":" + &cell_name(new_end.0, new_end.1);
        write_table(&mut pt, &def2, &lay, &new_ref);
        self.doc(&p.table)?.root = pt;
        self.touch(&p.table);

        // Cache definition and records.
        write_cache(&mut cache, &new_shared, &groups2, &def.groups, &table);
        self.doc(&p.cache)?.root = cache;
        self.touch(&p.cache);
        if let Some(rp) = &p.records {
            let d = self.doc(rp)?;
            write_records(&mut d.root, &new_shared, &table);
            self.touch(rp);
        }
        scope.object(&p.sheet, Obj::Pivots);
        scope.pivot_caches = true;
        Ok(Refreshed {
            sheet: p.sheet.clone(),
            name: def.name,
            old_ref,
            new_ref,
            records: table.len(),
        })
    }
}

fn captions(
    def: &PivotDef,
    pt: &El,
    old: &Grid,
    rows: &[Line],
    cols: &[Line],
    items: &Items,
) -> Captions {
    let mut c = Captions::default();
    let text = |pos: (u32, u32)| old.get(&pos).and_then(|x| x.0.as_ref()).map(cell_text);
    // The saved cells win over `grandTotalCaption`: they are what the owner sees.
    let row_grand = rows
        .iter()
        .position(|l| l.kind == Kind::Grand)
        .and_then(|i| text((def.first_data_row + i as u32, 0)));
    let col_grand = (cols.iter().filter(|l| l.kind == Kind::Grand).count() == 1)
        .then(|| cols.iter().position(|l| l.kind == Kind::Grand))
        .flatten()
        .and_then(|j| text((def.first_header_row, def.first_data_col + j as u32)));
    if let Some(g) = row_grand
        .or(col_grand)
        .or(pt.get("grandTotalCaption").map(String::from))
    {
        c.grand = g;
    }
    // Subtotal caption around the item label, from the first saved subtotal line.
    let at_rows = rows
        .iter()
        .enumerate()
        .filter(|(_, l)| l.kind == Kind::Default)
        .map(|(i, l)| (true, i, l));
    let at_cols = cols
        .iter()
        .enumerate()
        .filter(|(_, l)| l.kind == Kind::Default)
        .map(|(j, l)| (false, j, l));
    for (on_rows, i, l) in at_rows.chain(at_cols) {
        let axis = if on_rows { &def.rows } else { &def.cols };
        let (Some(&f), Some(&x)) = (axis.get(l.r), l.xs.first()) else {
            continue;
        };
        let Some(label) = (f >= 0).then(|| items.labels[f as usize].get(x)).flatten() else {
            continue;
        };
        let lt = match label {
            Val::Num(n) | Val::Date(n) => super::super::fmt_num(*n),
            Val::Text(t) => t.clone(),
            _ => continue,
        };
        let found = if on_rows {
            let row = def.first_data_row + i as u32;
            (0..def.first_data_col.max(1)).find_map(|col| text((row, col)))
        } else {
            text((
                def.first_header_row + l.r as u32,
                def.first_data_col + i as u32,
            ))
        };
        if let Some(at) = found.as_ref().and_then(|t| t.find(&lt)) {
            let t = found.unwrap_or_default();
            c.sub_prefix = t[..at].to_string();
            c.sub_suffix = t[at + lt.len()..].to_string();
        }
        break;
    }
    c
}

fn matches_saved(def: &PivotDef, lay: &Layout, old: &Grid, rows: &[Line], cols: &[Line]) -> bool {
    let eq = |a: &[Line], b: &[Line]| {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.stored() == y.stored())
    };
    if !eq(&lay.rows, rows) || !eq(&lay.cols, cols) {
        return false;
    }
    if (def.loc.2 - def.loc.0 + 1, def.loc.3 - def.loc.1 + 1) != lay.size {
        return false;
    }
    let mut keys: BTreeSet<(u32, u32)> = lay.cells.keys().copied().collect();
    keys.extend(old.iter().filter(|(_, v)| v.0.is_some()).map(|(k, _)| *k));
    keys.into_iter().filter(|&k| computed(def, k)).all(|k| {
        match (lay.cells.get(&k), old.get(&k).and_then(|x| x.0.as_ref())) {
            (Some(a), Some(b)) => same(a, b),
            (None, None) => true,
            _ => false,
        }
    })
}

pub(super) fn remove_cells(root: &mut El, cells: &BTreeSet<(u32, u32)>) {
    let Some(sd) = root.child_mut("sheetData") else {
        return;
    };
    for r in sd.els_mut() {
        r.children.retain(|n| match n {
            Node::El(c) if c.local() == "c" => !c
                .get("r")
                .and_then(crate::verifier::refs::parse_cell)
                .is_some_and(|p| cells.contains(&(p.row, p.col))),
            _ => true,
        });
    }
}

fn set_lines(pt: &mut El, name: &str, lines: &[Line]) {
    if let Some(e) = pt.child_mut(name) {
        e.children = lines.iter().map(|l| Node::El(l.to_el())).collect();
        e.set("count", &lines.len().to_string());
    }
}

pub(super) fn write_table(pt: &mut El, def: &PivotDef, lay: &Layout, new_ref: &str) {
    if let Some(l) = pt.child_mut("location") {
        l.set("ref", new_ref);
    }
    if let Some(pf) = pt.child_mut("pivotFields") {
        for (fld, e) in def.fields.iter().zip(pf.els_mut()) {
            let Some(items) = e.child_mut("items") else {
                continue;
            };
            let is_data = |i: &El| matches!(i.get("t"), None | Some("data"));
            let saved: Vec<El> = items.els().filter(|i| is_data(i)).cloned().collect();
            let kept = fld.items.len() == saved.len()
                && fld.items.iter().enumerate().all(|(k, it)| {
                    it.src == Some(k)
                        && saved[k].get("x").and_then(|x| x.parse().ok()) == Some(it.x)
                });
            if kept {
                continue;
            }
            // Saved items keep their attributes (hidden, collapsed) under their new index.
            let data = fld.items.iter().map(|it| {
                let mut el = it
                    .src
                    .and_then(|k| saved.get(k).cloned())
                    .unwrap_or_else(|| El::new("item"));
                el.set("x", &it.x.to_string());
                Node::El(el)
            });
            let rest: Vec<Node> = items
                .children
                .drain(..)
                .filter(|n| matches!(n, Node::El(i) if !is_data(i)))
                .collect();
            items.children = data.chain(rest).collect();
            let n = items.els().count();
            items.set("count", &n.to_string());
        }
    }
    set_lines(pt, "rowItems", &lay.rows);
    set_lines(pt, "colItems", &lay.cols);
}

/// `sharedItems` attributes for a set of values, in Excel's order.
fn shared_attrs(si: &mut El, vals: &[&Val], listed: Option<usize>) {
    let has = |f: &dyn Fn(&Val) -> bool| vals.iter().any(|v| f(v));
    let text = has(&|v| matches!(v, Val::Text(_)));
    let blank = has(&|v| matches!(v, Val::Blank));
    let num = has(&|v| matches!(v, Val::Num(_)));
    let date = has(&|v| matches!(v, Val::Date(_)));
    let other = has(&|v| matches!(v, Val::Bool(_) | Val::Err(_)));
    let nums: Vec<f64> = vals
        .iter()
        .filter_map(|v| if let Val::Num(n) = v { Some(*n) } else { None })
        .collect();
    let kinds = [text, num, date, other].iter().filter(|&&b| b).count();
    si.attrs.clear();
    let mut put = |k: &str, v: String| si.attrs.push((k.to_string(), v));
    if !text && !blank && !other && (num || date) {
        put("containsSemiMixedTypes", "0".into());
    }
    if date && !num && !text && !other {
        put("containsNonDate", "0".into());
    }
    if date {
        put("containsDate", "1".into());
    }
    if !text {
        put("containsString", "0".into());
    }
    if blank {
        put("containsBlank", "1".into());
    }
    if kinds > 1 {
        put("containsMixedTypes", "1".into());
    }
    if num {
        put("containsNumber", "1".into());
        if nums.iter().all(|n| n.fract() == 0.0) {
            put("containsInteger", "1".into());
        }
        let min = nums.iter().copied().fold(f64::INFINITY, f64::min);
        let max = nums.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        put("minValue", super::super::fmt_num(min));
        put("maxValue", super::super::fmt_num(max));
    }
    if date && !num {
        let dates = vals.iter().filter_map(|v| match v {
            Val::Date(n) => Some(*n),
            _ => None,
        });
        let (min, max) = dates.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| {
            (a.min(x), b.max(x))
        });
        put("minDate", iso(min));
        put("maxDate", iso(max));
    }
    if let Some(n) = listed {
        put("count", n.to_string());
    }
    if has(&|v| matches!(v, Val::Text(t) if t.chars().count() > 255)) {
        put("longText", "1".into());
    }
}

pub(super) fn write_cache(
    cache: &mut El,
    shared: &[Option<Vec<Val>>],
    groups: &[Option<Group>],
    saved_groups: &[Option<Group>],
    table: &Table,
) {
    cache.set("recordCount", &table.len().to_string());
    let Some(cfs) = cache.child_mut("cacheFields") else {
        return;
    };
    for (f, cf) in cfs.els_mut().enumerate() {
        if let Some(g) = groups.get(f).and_then(|g| g.as_ref()) {
            if saved_groups.get(f).and_then(|g| g.as_ref()) != Some(g) {
                g.write(cf);
            }
        }
        let Some(si) = cf.child_mut("sharedItems") else {
            continue;
        };
        match shared.get(f).and_then(|s| s.as_ref()) {
            Some(list) => {
                let vals: Vec<&Val> = list.iter().collect();
                shared_attrs(si, &vals, Some(list.len()));
                si.children = list.iter().map(|v| Node::El(v.to_item())).collect();
            }
            None => {
                let vals: Vec<&Val> = table.iter().filter_map(|r| r.get(f)).collect();
                shared_attrs(si, &vals, None);
            }
        }
    }
}

pub(super) fn write_records(root: &mut El, shared: &[Option<Vec<Val>>], table: &Table) {
    let index: Vec<Option<HashMap<String, usize>>> = shared
        .iter()
        .map(|s| {
            s.as_ref().map(|l| {
                l.iter()
                    .enumerate()
                    .rev()
                    .map(|(k, v)| (v.key(), k))
                    .collect()
            })
        })
        .collect();
    root.children
        .retain(|n| !matches!(n, Node::El(e) if e.local() == "r"));
    let at = root
        .children
        .iter()
        .position(|n| matches!(n, Node::El(_)))
        .unwrap_or(root.children.len());
    let recs = table.iter().map(|row| {
        let mut r = El::new("r");
        for (f, v) in row.iter().enumerate() {
            let e = match index
                .get(f)
                .and_then(|m| m.as_ref())
                .and_then(|m| m.get(&v.key()))
            {
                Some(&k) => El::new("x").with_attr("v", &k.to_string()),
                None => v.to_item(),
            };
            r.children.push(Node::El(e));
        }
        Node::El(r)
    });
    let tail = root.children.split_off(at);
    root.children.extend(recs);
    root.children.extend(tail);
    root.set("count", &table.len().to_string());
}
