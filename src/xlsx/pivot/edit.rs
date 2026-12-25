//! Changing an existing pivot table (X2P-P2B): move, add or remove fields, change a value's
//! aggregate or number format, the layout or the grand totals. The pivot keeps its parts,
//! name, style and every attribute the change does not touch; the cache part stays, its
//! shared items only grow (as a refresh grows them), so other pivots on the same cache keep
//! their item indexes. The old area is cleared and the new one laid out by the same code
//! create and refresh use, then a refresh checks the result reproduces exactly.

use std::collections::{BTreeSet, HashMap};

use crate::verifier::xml::{El, Node};
use serde::{Deserialize, Serialize};

use super::super::scope::{EditScope, Obj};
use super::super::{cell_name, EResult, Workbook};
use super::create::{
    group_el, new_group, resolve_axis, used_once, value_fields, AxisSpec, CellShape, Form,
    GroupSpec, ValueSpec,
};
use super::data::{shared_items, Val};
use super::def::{Agg, PivotDef};
use super::group::{By, Group, Rule};
use super::layout::{cmp_labels, compute, Captions};
use super::refusal::{PivotRefusal, PivotWrite};
use super::write::{items_of, remove_cells, write_cache, write_records, write_table};
use super::PivotParts;

const MAX_ROWS: u32 = 1_048_576;
const MAX_COLS: u32 = 16_384;

/// What to change on an existing pivot; a `None` list or setting stays as it is.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct PivotEdit {
    /// Sheet of the pivot; default every sheet.
    #[serde(default)]
    pub sheet: Option<String>,
    /// Pivot name; may be left out when only one pivot matches (the `create_pivot` op
    /// itself requires `source` or `name`, so an agent's forgotten source is not an edit).
    #[serde(default)]
    pub name: Option<String>,
    /// Row fields, outermost first. A `{field, group: null}` row removes the grouping.
    #[serde(default)]
    pub rows: Option<Vec<AxisSpec>>,
    /// Column fields.
    #[serde(default)]
    pub cols: Option<Vec<AxisSpec>>,
    /// Value fields.
    #[serde(default)]
    pub values: Option<Vec<ValueSpec>>,
    /// Page filter fields.
    #[serde(default)]
    pub filters: Option<Vec<String>>,
    /// `compact`, `outline` or `tabular`.
    #[serde(default)]
    pub layout: Option<String>,
    /// Grand totals on rows and columns.
    #[serde(default)]
    pub totals: Option<bool>,
}

/// What an edit changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Edited {
    /// Sheet holding the pivot.
    pub sheet: String,
    /// Pivot table name.
    pub name: String,
    /// `location ref` after the edit.
    pub location: String,
    /// Source records.
    pub records: usize,
}

/// The error of a refused edit.
fn refuse_edit(r: PivotRefusal) -> String {
    r.message(PivotWrite::Edit)
}

/// A create refusal from the shared field checks, as an edit refusal.
fn as_edit(e: String) -> String {
    e.replace("pivot_create_refused[", "pivot_edit_refused[")
}

fn agg_word(a: Agg) -> &'static str {
    match a {
        Agg::Sum => "sum",
        Agg::Count => "count",
        Agg::Average => "average",
        Agg::Max => "max",
        Agg::Min => "min",
        Agg::Product => "product",
        Agg::CountNums => "countNums",
    }
}

/// The layout the row fields use now.
fn current_form(def: &PivotDef) -> Form {
    let f = def
        .rows
        .iter()
        .find(|&&f| f >= 0)
        .map(|&f| &def.fields[f as usize]);
    match f.map(|f| (f.compact, f.outline)) {
        Some((true, true)) | None => Form::Compact,
        Some((false, true)) => Form::Outline,
        _ => Form::Tabular,
    }
}

/// Whether a regrouping asks for the grouping the field already has (same unit or step).
fn same_rule(old: &Option<Group>, new: &Option<Group>) -> bool {
    match (old, new) {
        (None, None) => true,
        (Some(a), Some(b)) => match (&a.rule, &b.rule) {
            (Rule::Range(x), Rule::Range(y)) => {
                a.base == b.base && x.by == y.by && x.interval == y.interval
            }
            _ => false,
        },
        _ => false,
    }
}

/// Whether `asked` is the grouping `saved` has: its unit, or its step and every bound that
/// `asked` names.
pub(super) fn is_saved(asked: &GroupSpec, saved: &Group) -> bool {
    let Rule::Range(r) = &saved.rule else {
        return false;
    };
    match asked {
        GroupSpec::Unit(u) => By::of_word(u) == Some(r.by),
        GroupSpec::Range {
            start,
            end,
            interval,
        } => {
            r.by == By::Numbers
                && r.interval == *interval
                && start.is_none_or(|x| x == r.start)
                && end.is_none_or(|x| x == r.end)
        }
    }
}

fn set_or_remove(e: &mut El, k: &str, v: Option<&str>) {
    match v {
        Some(v) => e.set(k, v),
        None => e.attrs.retain(|(a, _)| a != k),
    }
}

fn is_data_item(i: &El) -> bool {
    matches!(i.get("t"), None | Some("data"))
}

fn fields_el(name: &str, list: &[i32]) -> El {
    let mut e = El::new(name).with_attr("count", &list.len().to_string());
    for &f in list {
        e = e.with_child(El::new("field").with_attr("x", &f.to_string()));
    }
    e
}

/// Children of a pivot table definition kept after the field lists, in schema order.
/// `formats`, `conditionalFormats` and `chartFormats` point at field areas that move, so
/// they are dropped.
const KEPT_TAIL: [&str; 6] = [
    "pivotHierarchies",
    "pivotTableStyleInfo",
    "filters",
    "rowHierarchiesUsage",
    "colHierarchiesUsage",
    "extLst",
];

impl Workbook {
    /// The one pivot named `name` (on `sheet`), or the only pivot when `name` is `None`.
    fn find_pivot(&mut self, sheet: Option<&str>, name: Option<&str>) -> EResult<PivotParts> {
        let sheet = match sheet {
            Some(s) => Some(self.sheet(s)?.name),
            None => None,
        };
        let mut hits = vec![];
        for p in self.pivot_parts()? {
            if sheet.as_ref().is_some_and(|s| *s != p.sheet) {
                continue;
            }
            let pn = self
                .doc(&p.table)?
                .root
                .get("name")
                .unwrap_or("")
                .to_string();
            if name.is_some_and(|n| !pn.eq_ignore_ascii_case(n.trim())) {
                continue;
            }
            hits.push(p);
        }
        match (hits.len(), name) {
            (1, _) => Ok(hits.remove(0)),
            (0, Some(n)) => Err(format!("no pivot table named '{n}'")),
            (0, None) => Err("no pivot table to edit".into()),
            _ => Err("several pivot tables match: give the pivot's name".into()),
        }
    }

    /// Applies `e` to an existing pivot; see the module docs. Refuses with a coded
    /// Vietnamese notice (`pivot_edit_refused[code]: notice`) and changes nothing then.
    pub fn edit_pivot(&mut self, e: &PivotEdit, scope: &mut EditScope) -> EResult<Edited> {
        let p = self.find_pivot(e.sheet.as_deref(), e.name.as_deref())?;
        let def = self.pivot_def(&p)?;
        if let Some(r) = &def.refusal {
            return Err(refuse_edit(r.clone()));
        }
        let source = def
            .source
            .clone()
            // Refused above already; a text of its own, so not from the table.
            .ok_or("pivot_edit_refused[external_source]: Pivot dùng dữ liệu từ nguồn ngoài — chưa sửa được")?;
        let old_pt = self.doc(&p.table)?.root.clone();
        let days = self.calendar()?;
        let mut cache = self.doc(&p.cache)?.root.clone();
        let shared = shared_items(&cache, days);
        let dates: Vec<bool> = shared.iter().map(|s| s.1).collect();
        let (header, table) = self.read_source(&source, &dates)?;
        let same_cols = header.len() == def.db_fields
            && header
                .iter()
                .zip(&def.cache_names)
                .all(|(a, b)| a.eq_ignore_ascii_case(b));
        if !same_cols {
            return Err(refuse_edit(PivotRefusal::SourceChanged));
        }
        let names = def.cache_names.clone();
        let n = names.len();
        let field = |s: &str| {
            names
                .iter()
                .position(|h| h.eq_ignore_ascii_case(s.trim()))
                .ok_or_else(|| {
                    refuse_edit(PivotRefusal::UnknownField {
                        name: s.to_string(),
                    })
                })
        };

        // The new field lists; a list left out stays as it is.
        let axis_now = |list: &[i32]| -> Vec<AxisSpec> {
            list.iter()
                .filter(|&&f| f >= 0)
                .map(|&f| AxisSpec::Name(names[f as usize].clone()))
                .collect()
        };
        let rows_spec = e.rows.clone().unwrap_or_else(|| axis_now(&def.rows));
        let cols_spec = e.cols.clone().unwrap_or_else(|| axis_now(&def.cols));
        let rows = resolve_axis(&rows_spec, &field)?;
        let cols = resolve_axis(&cols_spec, &field)?;
        let pages: Vec<usize> = match &e.filters {
            Some(list) => list.iter().map(|s| field(s)).collect::<EResult<_>>()?,
            None => def.pages.iter().map(|p| p.0).collect(),
        };
        let used = used_once(&rows, &cols, &pages, &names).map_err(as_edit)?;
        if rows.is_empty() {
            return Err(refuse_edit(PivotRefusal::NoRows));
        }
        let values_spec = e.values.clone().unwrap_or_else(|| {
            def.data
                .iter()
                .map(|d| ValueSpec::Full {
                    field: names[d.fld].clone(),
                    agg: Some(agg_word(d.agg).to_string()),
                    format: None,
                })
                .collect()
        });
        let mut values = value_fields(&values_spec, &names, &field).map_err(as_edit)?;
        if values.is_empty() {
            return Err(refuse_edit(PivotRefusal::NoValues));
        }
        if let Some(v) = values.iter().find(|v| v.fld >= def.db_fields) {
            return Err(refuse_edit(PivotRefusal::ValueField {
                field: names[v.fld].clone(),
            }));
        }
        let form = match &e.layout {
            Some(l) => Form::parse(l)?,
            None => current_form(&def),
        };

        // A value field that stays (same column and aggregate) keeps its saved element.
        let old_dfs: Vec<El> = old_pt
            .child("dataFields")
            .map(|d| d.els().cloned().collect())
            .unwrap_or_default();
        let mut taken = vec![false; old_dfs.len()];
        let mut kept: Vec<Option<El>> = vec![];
        for v in &mut values {
            let k = (0..def.data.len().min(old_dfs.len())).find(|&k| {
                !taken[k] && def.data[k].fld == v.fld && agg_word(def.data[k].agg) == v.agg
            });
            kept.push(k.map(|k| {
                taken[k] = true;
                v.name = def.data[k].name.clone();
                old_dfs[k].clone()
            }));
        }
        for i in 0..values.len() {
            if kept[i].is_some() {
                continue;
            }
            let clash = |s: &str, vs: &[super::create::ValueField]| {
                vs.iter()
                    .enumerate()
                    .any(|(j, o)| j != i && o.name.eq_ignore_ascii_case(s))
            };
            if clash(&values[i].name, &values) {
                let base = values[i].name.clone();
                values[i].name = (2..)
                    .map(|k| format!("{base}{k}"))
                    .find(|s| !clash(s, &values))
                    .unwrap_or(base);
            }
        }
        let data_changed = values.len() != def.data.len()
            || values
                .iter()
                .zip(&def.data)
                .any(|(v, d)| v.fld != d.fld || v.agg != agg_word(d.agg));
        let mut fmt_ids: Vec<Option<(u32, u32)>> = vec![];
        for (v, k) in values.iter().zip(&kept) {
            let saved = k
                .as_ref()
                .and_then(|el| el.get("numFmtId")?.parse::<u32>().ok())
                .filter(|&id| id != 0);
            fmt_ids.push(match (&v.format, saved) {
                (Some(code), _) => Some(self.format_style(code)?),
                (None, Some(id)) => {
                    let code = self.num_format_code(id)?;
                    Some((self.format_style(&code)?.0, id))
                }
                (None, None) => None,
            });
        }

        // Groups: a row or column with a grouping regroups its field; `group: null` ungroups.
        let mut groups = def.groups.clone();
        let mut changed = vec![false; n];
        for ((f, g), spec) in rows
            .iter()
            .chain(&cols)
            .zip(rows_spec.iter().chain(&cols_spec))
        {
            // A field that groups another has no column in the source, so no values to group:
            // it keeps the grouping it has and gets no other.
            if let Some(g) = g.as_ref().filter(|_| *f >= def.db_fields) {
                if groups[*f].as_ref().is_some_and(|saved| is_saved(g, saved)) {
                    continue;
                }
                return Err(refuse_edit(PivotRefusal::GroupField {
                    field: names[*f].clone(),
                }));
            }
            let want = match (g, spec) {
                (Some(g), _) => Some(Some(
                    new_group(*f, g, &table, dates[*f].then_some(days), &names[*f])
                        .map_err(as_edit)?,
                )),
                (None, AxisSpec::Grouped { group: None, .. }) if groups[*f].is_some() => Some(None),
                _ => None,
            };
            let Some(want) = want else { continue };
            if same_rule(&groups[*f], &want) {
                continue;
            }
            if *f >= def.db_fields || groups[*f].as_ref().is_some_and(|g| g.base != *f) {
                return Err(refuse_edit(PivotRefusal::GroupField {
                    field: names[*f].clone(),
                }));
            }
            groups[*f] = want;
            changed[*f] = true;
        }
        if changed.iter().any(|&c| c) {
            let sharing = self
                .pivot_parts()?
                .iter()
                .filter(|q| q.cache == p.cache)
                .count();
            if sharing > 1 {
                return Err(refuse_edit(PivotRefusal::CacheShared));
            }
        }

        // Shared items only grow: saved indexes stay valid for every pivot on the cache.
        let mut new_shared: Vec<Option<Vec<Val>>> = shared.iter().map(|s| s.0.clone()).collect();
        let mut added: Vec<Vec<usize>> = vec![vec![]; n];
        for f in 0..def.db_fields {
            if new_shared[f].is_none() && !used.contains(&f) {
                continue;
            }
            let list = new_shared[f].get_or_insert_with(Vec::new);
            let mut seen: HashMap<String, usize> =
                list.iter().enumerate().map(|(k, v)| (v.key(), k)).collect();
            for row in &table {
                let v = &row[f];
                if let std::collections::hash_map::Entry::Vacant(e) = seen.entry(v.key()) {
                    e.insert(list.len());
                    added[f].push(list.len());
                    list.push(v.clone());
                }
            }
        }

        // The cache: regrouped fields get their new `fieldGroup`.
        if let Some(cfs) = cache.child_mut("cacheFields") {
            for (f, cf) in cfs.els_mut().enumerate() {
                if new_shared.get(f).is_some_and(|s| s.is_some())
                    && cf.child("sharedItems").is_none()
                {
                    cf.children.insert(0, Node::El(El::new("sharedItems")));
                }
                if !changed[f] {
                    continue;
                }
                cf.children
                    .retain(|c| !matches!(c, Node::El(x) if x.local() == "fieldGroup"));
                if let Some(g) = &groups[f] {
                    let at = cf
                        .children
                        .iter()
                        .position(|c| matches!(c, Node::El(x) if x.local() == "sharedItems"))
                        .map_or(0, |i| i + 1);
                    cf.children.insert(at, Node::El(group_el(f, g)));
                }
            }
        }
        write_cache(&mut cache, &new_shared, &groups, &def.groups, &table, days);

        // The table definition.
        let row_axis: Vec<i32> = rows.iter().map(|r| r.0 as i32).collect();
        let col_axis: Vec<i32> = cols
            .iter()
            .map(|c| c.0 as i32)
            .chain((values.len() > 1).then_some(-2))
            .collect();
        let (fhr, fdr) = match col_axis.as_slice() {
            [] => (1, 1),
            [-2] => (0, 1),
            c => (1, 1 + c.len() as u32),
        };
        let fdc = if form == Form::Compact {
            1
        } else {
            rows.len() as u32
        };
        let mut pt = old_pt.clone();
        if let Some(t) = e.totals {
            let v = (!t).then_some("0");
            set_or_remove(&mut pt, "rowGrandTotals", v);
            set_or_remove(&mut pt, "colGrandTotals", v);
        }
        if e.layout.is_some() {
            let (c, o) = match form {
                Form::Compact => (None, Some("1")),
                Form::Outline => (Some("0"), Some("1")),
                Form::Tabular => (Some("0"), None),
            };
            for (k, v) in [
                ("compact", c),
                ("compactData", c),
                ("outline", o),
                ("outlineData", o),
            ] {
                set_or_remove(&mut pt, k, v);
            }
        }
        for k in ["dataOnRows", "dataPosition"] {
            set_or_remove(&mut pt, k, None);
        }
        if let Some(l) = pt.child_mut("location") {
            l.set("firstHeaderRow", &fhr.to_string());
            l.set("firstDataRow", &fdr.to_string());
            l.set("firstDataCol", &fdc.to_string());
            let np = (!pages.is_empty()).then(|| pages.len().to_string());
            set_or_remove(l, "rowPageCount", np.as_deref());
            set_or_remove(l, "colPageCount", np.as_ref().map(|_| "1"));
        }
        if let Some(pfs) = pt.child_mut("pivotFields") {
            for (f, el) in pfs.els_mut().enumerate() {
                let fi = f as i32;
                let axis = if row_axis.contains(&fi) {
                    Some("axisRow")
                } else if col_axis.contains(&fi) {
                    Some("axisCol")
                } else if pages.contains(&f) {
                    Some("axisPage")
                } else {
                    None
                };
                set_or_remove(el, "axis", axis);
                let data = values.iter().any(|v| v.fld == f);
                set_or_remove(el, "dataField", data.then_some("1"));
                if e.layout.is_some() {
                    let (c, o) = match form {
                        Form::Compact => (None, None),
                        Form::Outline => (Some("0"), None),
                        Form::Tabular => (Some("0"), Some("0")),
                    };
                    set_or_remove(el, "compact", c);
                    set_or_remove(el, "outline", o);
                }
                if data_changed {
                    el.children
                        .retain(|c| !matches!(c, Node::El(x) if x.local() == "autoSortScope"));
                }
                let has_items = el.child("items").is_some_and(|i| i.els().any(is_data_item));
                if axis.is_some() && (changed[f] || !has_items) {
                    let order: Vec<usize> = match (&groups[f], &new_shared[f]) {
                        (Some(g), _) => (0..g.items.len()).collect(),
                        (None, Some(list)) => {
                            let mut ix: Vec<usize> = (0..list.len()).collect();
                            ix.sort_by(|&a, &b| cmp_labels(&list[a], &list[b]));
                            ix
                        }
                        (None, None) => vec![],
                    };
                    let subtotal = el.get("defaultSubtotal").is_none_or(|v| v != "0");
                    let mut items = El::new("items");
                    for x in order {
                        items = items.with_child(El::new("item").with_attr("x", &x.to_string()));
                    }
                    if subtotal {
                        items = items.with_child(El::new("item").with_attr("t", "default"));
                    }
                    let count = items.els().count();
                    items.set("count", &count.to_string());
                    el.children
                        .retain(|c| !matches!(c, Node::El(x) if x.local() == "items"));
                    el.children.insert(0, Node::El(items));
                } else if axis.is_some() && groups[f].is_none() && !added[f].is_empty() {
                    let items = el.child_mut("items").expect("has items");
                    let at = items
                        .children
                        .iter()
                        .rposition(|c| matches!(c, Node::El(i) if is_data_item(i)))
                        .map_or(0, |i| i + 1);
                    let new = added[f]
                        .iter()
                        .map(|x| Node::El(El::new("item").with_attr("x", &x.to_string())));
                    items.children.splice(at..at, new);
                    let count = items.els().count();
                    items.set("count", &count.to_string());
                } else if axis.is_none() && changed[f] {
                    el.children
                        .retain(|c| !matches!(c, Node::El(x) if x.local() == "items"));
                }
            }
        }
        let old_pages: HashMap<usize, El> = old_pt
            .child("pageFields")
            .map(|pf| {
                pf.els()
                    .filter_map(|x| Some((x.get("fld")?.parse().ok()?, x.clone())))
                    .collect()
            })
            .unwrap_or_default();
        let mut head = vec![];
        let mut tail = vec![];
        for c in std::mem::take(&mut pt.children) {
            let Node::El(x) = c else { continue };
            match x.local() {
                "location" | "pivotFields" => head.push(x),
                l if KEPT_TAIL.contains(&l) => tail.push(x),
                _ => {}
            }
        }
        let mut kids = head;
        if !row_axis.is_empty() {
            kids.push(fields_el("rowFields", &row_axis));
        }
        kids.push(El::new("rowItems").with_attr("count", "0"));
        if !col_axis.is_empty() {
            kids.push(fields_el("colFields", &col_axis));
        }
        kids.push(El::new("colItems").with_attr("count", "0"));
        if !pages.is_empty() {
            let mut pf = El::new("pageFields").with_attr("count", &pages.len().to_string());
            for &f in &pages {
                pf = pf.with_child(old_pages.get(&f).cloned().unwrap_or_else(|| {
                    El::new("pageField")
                        .with_attr("fld", &f.to_string())
                        .with_attr("hier", "-1")
                }));
            }
            kids.push(pf);
        }
        let mut dfs = El::new("dataFields").with_attr("count", &values.len().to_string());
        for ((v, k), id) in values.iter().zip(&kept).zip(&fmt_ids) {
            let d = match k {
                Some(el) => {
                    let mut el = el.clone();
                    el.set("name", &v.name);
                    if let (Some(_), Some((_, id))) = (&v.format, id) {
                        el.set("numFmtId", &id.to_string());
                    }
                    el
                }
                None => {
                    let mut d = El::new("dataField")
                        .with_attr("name", &v.name)
                        .with_attr("fld", &v.fld.to_string());
                    if v.agg != "sum" {
                        d = d.with_attr("subtotal", v.agg);
                    }
                    d = d.with_attr("baseField", "0").with_attr("baseItem", "0");
                    if let Some((_, id)) = id {
                        d = d.with_attr("numFmtId", &id.to_string());
                    }
                    d
                }
            };
            dfs = dfs.with_child(d);
        }
        kids.push(dfs);
        kids.extend(tail);
        pt.children = kids.into_iter().map(Node::El).collect();

        // Lay it out through the refresh reader.
        let def2 = PivotDef::parse(&pt, &cache, days)?;
        if let Some(r) = &def2.refusal {
            return Err(refuse_edit(r.clone()));
        }
        let layout_refused = || refuse_edit(PivotRefusal::LayoutEdit);
        let items = items_of(&def2, &new_shared, &groups).ok_or_else(layout_refused)?;
        let mut caps = Captions::default();
        if let Some(g) = pt.get("grandTotalCaption") {
            caps.grand = g.to_string();
        }
        let lay = compute(&def2, &items, &table, &caps).map_err(|_| layout_refused())?;

        // Where: the filters, a blank row, then the pivot, from the old top-left.
        let (lr, lc) = (def.loc.0, def.loc.1);
        let old_np = def.pages.len() as u32;
        let page_box = (old_np > 0).then(|| {
            (
                lr.saturating_sub(old_np + 1),
                lc,
                lr.saturating_sub(2),
                lc + 1,
            )
        });
        let old_boxes: Vec<(u32, u32, u32, u32)> =
            std::iter::once(def.loc).chain(page_box).collect();
        let np = pages.len() as u32;
        let page_rows = if np == 0 { 0 } else { np + 1 };
        let width = lay.size.1.max(if np == 0 { 0 } else { 2 });
        let skip = Some((def.name.as_str(), old_boxes.as_slice()));
        let fits = |wb: &mut Workbook, top: u32| -> EResult<()> {
            let r0 = top + page_rows;
            let end = (r0 + lay.size.0 - 1, lc + width - 1);
            if end.0 >= MAX_ROWS || end.1 >= MAX_COLS {
                return Err(refuse_edit(PivotRefusal::TooBig));
            }
            wb.check_target_free(&p.sheet, (top, lc, end.0, end.1), skip)
                .map_err(|e| {
                    as_edit(e).replace(
                        "[target_overlap]: ",
                        "[target_overlap]: Pivot mới sẽ ghi đè dữ liệu — ",
                    )
                })
        };
        // The table stays on its row when the filters fit above it (as in Excel); else the
        // filters start where the old ones did and the table moves down.
        let above = (lr >= page_rows).then(|| lr - page_rows);
        let top = match above {
            Some(t) if fits(self, t).is_ok() => t,
            _ => {
                let t = page_box.map_or(lr, |b| b.0);
                fits(self, t)?;
                t
            }
        };
        let r0 = top + page_rows;

        // Cells: clear the old area, write the new one.
        let part = p.sheet_part.clone();
        let mut gone = BTreeSet::new();
        for b in &old_boxes {
            for r in b.0..=b.2 {
                for c in b.1..=b.3 {
                    gone.insert((r, c));
                    scope.cell(&p.sheet, r, c);
                }
            }
        }
        remove_cells(&mut self.doc(&part)?.root, &gone);
        self.touch(&part);
        let row_label = pt
            .get("rowHeaderCaption")
            .unwrap_or("Row Labels")
            .to_string();
        let col_label = pt
            .get("colHeaderCaption")
            .unwrap_or("Column Labels")
            .to_string();
        let shape = CellShape {
            header: &names,
            values: &values,
            form,
            pages: &pages,
            dates: &dates,
            groups: &groups,
            used: &used,
            fmt_ids: &fmt_ids,
            labels: (&row_label, &col_label),
        };
        self.put_pivot_cells(
            &def2,
            &lay,
            &shape,
            &part,
            &p.sheet,
            (top, r0, lc),
            Some(scope),
        )?;

        // Parts.
        let loc = cell_name(r0, lc) + ":" + &cell_name(r0 + lay.size.0 - 1, lc + lay.size.1 - 1);
        write_table(&mut pt, &def2, &lay, &loc);
        self.doc(&p.table)?.root = pt;
        self.touch(&p.table);
        self.doc(&p.cache)?.root = cache;
        self.touch(&p.cache);
        if let Some(rp) = &p.records {
            let d = self.doc(rp)?;
            write_records(&mut d.root, &new_shared, &table, days);
            self.touch(rp);
        }
        scope.object(&p.sheet, Obj::Pivots);
        scope.pivot_caches = true;

        // The edited pivot must refresh to itself; this also moves stale group ranges.
        let r = self.refresh_one(&p, scope)?;
        Ok(Edited {
            sheet: p.sheet,
            name: def.name,
            location: r.new_ref,
            records: table.len(),
        })
    }

    /// What the grid's field panel shows for the pivot `name` of `sheet`: the source fields
    /// with their kind, and the fields of each zone.
    pub fn pivot_panel(&mut self, sheet: &str, name: &str) -> EResult<PivotPanel> {
        let p = self.find_pivot(Some(sheet), Some(name))?;
        let def = self.pivot_def(&p)?;
        let pt = self.doc(&p.table)?.root.clone();
        let days = self.calendar()?;
        let cache = self.doc(&p.cache)?.root.clone();
        let shared = shared_items(&cache, days);
        let cfs: Vec<&El> = cache
            .child("cacheFields")
            .map(|c| c.els().collect())
            .unwrap_or_default();
        let names = &def.cache_names;
        let kind = |f: usize| -> &'static str {
            let own_group = def.groups[f].as_ref().is_some_and(|g| g.base != f);
            if f >= def.db_fields || own_group {
                return "group";
            }
            if shared.get(f).is_some_and(|s| s.1) {
                return "date";
            }
            let numeric = match shared.get(f).and_then(|s| s.0.as_ref()) {
                Some(list) => list.iter().all(|v| matches!(v, Val::Num(_) | Val::Blank)),
                None => cfs
                    .get(f)
                    .and_then(|c| c.child("sharedItems"))
                    .is_some_and(|si| {
                        si.get("containsNumber") == Some("1")
                            && si.get("containsString") == Some("0")
                    }),
            };
            if numeric {
                "number"
            } else {
                "text"
            }
        };
        let axis = |list: &[i32]| -> Vec<PanelAxis> {
            list.iter()
                .filter(|&&f| f >= 0)
                .map(|&f| PanelAxis {
                    field: names[f as usize].clone(),
                    group: def.groups[f as usize].as_ref().and_then(|g| match &g.rule {
                        Rule::Range(r) => match r.by {
                            By::Years => Some("years".to_string()),
                            By::Quarters => Some("quarters".into()),
                            By::Months => Some("months".into()),
                            By::Numbers => {
                                Some(format!("range:{}", super::super::fmt_num(r.interval)))
                            }
                            _ => None,
                        },
                        Rule::Discrete(_) => None,
                    }),
                })
                .collect()
        };
        let dfs: Vec<&El> = pt
            .child("dataFields")
            .map(|d| d.els().collect())
            .unwrap_or_default();
        let mut values = vec![];
        for (k, d) in def.data.iter().enumerate() {
            let id = dfs
                .get(k)
                .and_then(|e| e.get("numFmtId")?.parse::<u32>().ok())
                .filter(|&id| id != 0);
            values.push(PanelValue {
                field: names[d.fld].clone(),
                agg: agg_word(d.agg).to_string(),
                name: d.name.clone(),
                format: id.map(|id| self.num_format_code(id)).transpose()?,
            });
        }
        Ok(PivotPanel {
            sheet: p.sheet.clone(),
            name: def.name.clone(),
            location: cell_name(def.loc.0, def.loc.1) + ":" + &cell_name(def.loc.2, def.loc.3),
            fields: (0..names.len())
                .map(|f| PanelField {
                    name: names[f].clone(),
                    kind: kind(f).to_string(),
                })
                .collect(),
            rows: axis(&def.rows),
            cols: axis(&def.cols),
            values,
            filters: def.pages.iter().map(|p| names[p.0].clone()).collect(),
            layout: match current_form(&def) {
                Form::Compact => "compact",
                Form::Outline => "outline",
                Form::Tabular => "tabular",
            }
            .to_string(),
            totals: def.row_grand && def.col_grand,
            notice: def.refusal.as_ref().map(|r| r.notice(PivotWrite::Edit)),
            refusal: def.refusal,
        })
    }
}

/// The field panel's view of one pivot ([`Workbook::pivot_panel`]).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct PivotPanel {
    /// Sheet that holds the pivot.
    pub sheet: String,
    /// The pivot's name.
    pub name: String,
    /// Its top-left cell (A1).
    pub location: String,
    /// Every cache field in order.
    pub fields: Vec<PanelField>,
    /// Row fields in order.
    pub rows: Vec<PanelAxis>,
    /// Column fields in order.
    pub cols: Vec<PanelAxis>,
    /// Value fields in order.
    pub values: Vec<PanelValue>,
    /// Filter (page) field names.
    pub filters: Vec<String>,
    /// `compact`, `outline` or `tabular`.
    pub layout: String,
    /// Grand totals on both axes.
    pub totals: bool,
    /// Why this pivot cannot be changed, for the owner.
    pub notice: Option<String>,
    /// The same as `code` and `params`, for a viewer with its own sentences.
    #[serde(flatten)]
    pub refusal: Option<PivotRefusal>,
}

/// A source field of the panel.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub struct PanelField {
    /// Field name.
    pub name: String,
    /// `text`, `number`, `date`, or `group` (a grouping field Excel added).
    pub kind: String,
}

/// A row or column field with its grouping (`years`, `quarters`, `months`, `range:10`).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub struct PanelAxis {
    /// Field name.
    pub field: String,
    /// Grouping, if any.
    pub group: Option<String>,
}

/// A value field: its column, aggregate, caption and number format.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub struct PanelValue {
    /// Source field name.
    pub field: String,
    /// Aggregate (`sum`, `count`, `average`, `min`, `max`).
    pub agg: String,
    /// Caption shown in the pivot.
    pub name: String,
    /// Number format code, if any.
    pub format: Option<String>,
}
