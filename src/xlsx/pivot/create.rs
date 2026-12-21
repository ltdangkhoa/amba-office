//! Creating a pivot table from a source range (X2P-P2A): the cache (shared items, groups,
//! records), the pivot table definition and its cells, with every part, relationship,
//! content type and workbook `<pivotCaches>` entry Excel needs to open it as a real pivot.
//! The cells come from the same layout code refresh uses, so a refresh reproduces them.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::verifier::xml::El;
use serde::Deserialize;

use super::super::cells::CellValue;
use super::super::scope::{EditScope, Obj};
use super::super::styles::StyleChange;
use super::super::{
    cell_name, insert_ordered, parse_range, EResult, Workbook, NS_MAIN, NS_REL, WORKBOOK,
};
use super::data::{Table, Val};
use super::def::{PivotDef, Source};
use super::edit::PivotEdit;
use super::group::{By, Group, Range};
use super::layout::{cmp_labels, compute, Captions, Cell, Kind, Layout};
use super::write::{items_of, write_cache, write_records, write_table};

const CT: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.";
const MAX_ROWS: u32 = 1_048_576;
const MAX_COLS: u32 = 16_384;

/// A row or column field: its source header, optionally grouped. A name that is not a
/// header may carry its grouping after a colon: `Date:months`, `Price:range:10`.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum AxisSpec {
    /// Just the header name.
    Name(String),
    /// A header with a grouping.
    Grouped {
        /// Source header name.
        field: String,
        /// `years`, `quarters`, `months`, or a number range.
        #[serde(default)]
        group: Option<GroupSpec>,
    },
}

/// How a row or column field is grouped.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum GroupSpec {
    /// `years`, `quarters` or `months` of a date column.
    Unit(String),
    /// Number ranges of `interval`; open bounds follow the data.
    Range {
        /// First bound; default the smallest value.
        #[serde(default)]
        start: Option<f64>,
        /// Last bound; default the largest value.
        #[serde(default)]
        end: Option<f64>,
        /// Width of each range.
        interval: f64,
    },
}

/// A value field: header name (summed), `agg:header` (`count:Amount`), or header with an
/// aggregate and number format.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum ValueSpec {
    /// Sum of this header.
    Name(String),
    /// A header with its aggregate.
    Full {
        /// Source header name.
        field: String,
        /// `sum` (default), `count`, `average`, `min` or `max`.
        #[serde(default)]
        agg: Option<String>,
        /// Number format code of the value cells.
        #[serde(default)]
        format: Option<String>,
    },
}

/// What to build: the agent op's fields and the grid dialog's choices.
#[derive(Clone, Debug, Default)]
pub struct PivotSpec {
    /// `Sheet!A1:D20` with a header row, or a table name.
    pub source: String,
    /// Row fields, outermost first.
    pub rows: Vec<AxisSpec>,
    /// Column fields, outermost first.
    pub cols: Vec<AxisSpec>,
    /// Value fields.
    pub values: Vec<ValueSpec>,
    /// Page filter fields (all items shown).
    pub filters: Vec<String>,
    /// Top-left cell (`Sheet!H2`) of the pivot with its filters; `None`: a new sheet (JSON
    /// `to`).
    pub at: Option<String>,
    /// `compact` (default), `outline` or `tabular`.
    pub layout: Option<String>,
    /// Grand totals; default on.
    pub totals: Option<bool>,
}

/// The `create_pivot` op: a new pivot from `source`, or, without one, a change to the
/// existing pivot `name` (X2P-P2B).
#[derive(Clone, Debug, Deserialize)]
#[serde(from = "PivotWire")]
pub enum PivotOp {
    /// Build a new pivot.
    Create(PivotSpec),
    /// Change an existing one.
    Edit(PivotEdit),
}

/// The fields of the op's nested `pivot` object.
#[derive(Clone, Debug, Default, Deserialize)]
struct PivotFields {
    #[serde(default, alias = "row_fields")]
    rows: Option<Vec<AxisSpec>>,
    #[serde(default, alias = "col_fields", alias = "columns")]
    cols: Option<Vec<AxisSpec>>,
    #[serde(default)]
    values: Option<Vec<ValueSpec>>,
    #[serde(default)]
    filters: Option<Vec<String>>,
    #[serde(default)]
    layout: Option<String>,
    #[serde(default)]
    totals: Option<bool>,
}

/// The JSON form of [`PivotOp`]: `{source, to?, pivot: {rows, cols?, values, filters?,
/// layout?}}` creates; `{name?, sheet?, pivot: {…}}` edits.
#[derive(Deserialize)]
struct PivotWire {
    #[serde(default)]
    source: Option<String>,
    #[serde(default, alias = "at")]
    to: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    sheet: Option<String>,
    /// Required, as the op table says: a create or an edit without it has nothing to do.
    pivot: PivotFields,
}

impl From<PivotWire> for PivotOp {
    fn from(w: PivotWire) -> Self {
        let f = w.pivot;
        match w.source.filter(|s| !s.trim().is_empty()) {
            Some(source) => PivotOp::Create(PivotSpec {
                source,
                rows: f.rows.unwrap_or_default(),
                cols: f.cols.unwrap_or_default(),
                values: f.values.unwrap_or_default(),
                filters: f.filters.unwrap_or_default(),
                at: w.to,
                layout: f.layout,
                totals: f.totals,
            }),
            None => PivotOp::Edit(PivotEdit {
                sheet: w.sheet,
                name: w.name,
                rows: f.rows,
                cols: f.cols,
                values: f.values,
                filters: f.filters,
                layout: f.layout,
                totals: f.totals,
            }),
        }
    }
}

/// What a create made.
#[derive(Clone, Debug, PartialEq)]
pub struct Created {
    /// Sheet holding the pivot.
    pub sheet: String,
    /// Whether that sheet was created for it.
    pub new_sheet: bool,
    /// Pivot table name.
    pub name: String,
    /// `location ref` of the pivot.
    pub location: String,
    /// Source records.
    pub records: usize,
}

/// The error string of a refused create: `pivot_create_refused[code]: notice`.
pub(super) fn refuse(code: &str, notice: impl AsRef<str>) -> String {
    format!("pivot_create_refused[{code}]: {}", notice.as_ref())
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Form {
    Compact,
    Outline,
    Tabular,
}

impl Form {
    pub(super) fn parse(s: &str) -> EResult<Self> {
        match s {
            "compact" => Ok(Form::Compact),
            "outline" => Ok(Form::Outline),
            "tabular" => Ok(Form::Tabular),
            other => Err(format!(
                "unknown pivot layout '{other}' (compact, outline, tabular)"
            )),
        }
    }
}

pub(super) struct ValueField {
    pub(super) fld: usize,
    pub(super) agg: &'static str,
    pub(super) name: String,
    pub(super) format: Option<String>,
}

/// A cell block `(top, left, bottom, right)`, 0-based.
type Block = (u32, u32, u32, u32);

impl Workbook {
    /// Source of a create: `Sheet!A1:D9` or a table / defined name. A range that is exactly
    /// an Excel table's header and data rows becomes the table's name, as Excel's
    /// Insert ▸ PivotTable from a table does: the cache then follows the table as it grows.
    fn create_source(&mut self, src: &str) -> EResult<(Source, String, String)> {
        let source = match src.rsplit_once('!') {
            Some((s, r)) => {
                let s = s.trim_matches('\'').replace("''", "'");
                let sheet = self.sheet(&s)?.name;
                let range = r.replace('$', "");
                match self.table_of_block(&sheet, &range)? {
                    Some(name) => Source::Name(name),
                    None => Source::Range { sheet, range },
                }
            }
            None if parse_range(src).is_ok() => {
                return Err(refuse(
                    "source",
                    "Vùng nguồn cần ghi rõ sheet (Sheet!A1:D20) hoặc tên bảng",
                ))
            }
            None => Source::Name(src.to_string()),
        };
        let (sheet, range) = self.source_block(&source)?;
        Ok((source, sheet, range))
    }

    /// The Excel table on `sheet` whose header and data rows (no totals row) are `range`.
    fn table_of_block(&mut self, sheet: &str, range: &str) -> EResult<Option<String>> {
        let Ok(want) = parse_range(range) else {
            return Ok(None);
        };
        let part = self.sheet_part(sheet)?;
        for rel in self
            .rels_of(&part)?
            .into_iter()
            .filter(|r| r.kind == "table")
        {
            let t = &self.doc(&rel.target)?.root;
            let count =
                |k: &str, def: u32| t.get(k).and_then(|v| v.parse::<u32>().ok()).unwrap_or(def);
            if count("headerRowCount", 1) == 0 {
                continue;
            }
            let Ok((a, mut b)) = parse_range(t.get("ref").unwrap_or("")) else {
                continue;
            };
            b.row = b.row.saturating_sub(count("totalsRowCount", 0)).max(a.row);
            if (a.row, a.col, b.row, b.col) == (want.0.row, want.0.col, want.1.row, want.1.col) {
                let name = t.get("displayName").or(t.get("name")).unwrap_or("");
                if !name.is_empty() {
                    return Ok(Some(name.to_string()));
                }
            }
        }
        Ok(None)
    }

    /// Per source column: whether every number under the header is date-formatted.
    fn date_columns(&mut self, sheet: &str, range: &str) -> EResult<Vec<bool>> {
        let (a, b) = parse_range(range)?;
        let part = self.sheet_part(sheet)?;
        let mut styles: Vec<(u32, Option<u32>)> = vec![];
        if let Some(sd) = self.doc(&part)?.root.child("sheetData") {
            for c in sd.els().flat_map(|r| r.els()) {
                let Some(p) = c.get("r").and_then(crate::verifier::refs::parse_cell) else {
                    continue;
                };
                let numeric = matches!(c.get("t"), None | Some("n")) && c.child("v").is_some();
                if numeric && p.row > a.row && p.row <= b.row && p.col >= a.col && p.col <= b.col {
                    styles.push((p.col - a.col, c.get("s").and_then(|s| s.parse().ok())));
                }
            }
        }
        let mut is_date: HashMap<u32, bool> = HashMap::new();
        let mut out = vec![None::<bool>; (b.col - a.col + 1) as usize];
        for (col, s) in styles {
            let d = match s {
                Some(s) => match is_date.get(&s) {
                    Some(&d) => d,
                    None => {
                        let code = self.num_format_of(s)?;
                        let d = crate::numfmt::NumFormat::parse(&code).is_date_time();
                        is_date.insert(s, d);
                        d
                    }
                },
                None => false,
            };
            let slot = &mut out[col as usize];
            *slot = Some(slot.unwrap_or(true) && d);
        }
        Ok(out.into_iter().map(|d| d == Some(true)).collect())
    }

    /// Creates a pivot table from `spec`; refuses with a coded Vietnamese notice when the
    /// source or the target does not allow it.
    pub fn create_pivot(&mut self, spec: &PivotSpec, scope: &mut EditScope) -> EResult<Created> {
        let form = Form::parse(spec.layout.as_deref().unwrap_or("compact"))?;
        let (source, src_sheet, src_range) = self.create_source(spec.source.trim())?;
        let (a, b) = parse_range(&src_range)?;
        if b.row <= a.row {
            return Err(refuse(
                "no_data",
                "Vùng nguồn cần một dòng tiêu đề và ít nhất một dòng dữ liệu",
            ));
        }
        let dates = self.date_columns(&src_sheet, &src_range)?;
        let (header, table) = self.read_source(&source, &dates)?;
        let mut seen = HashSet::new();
        for (i, h) in header.iter().enumerate() {
            if h.trim().is_empty() {
                return Err(refuse(
                    "empty_header",
                    format!(
                        "Ô tiêu đề {} trống — mỗi cột nguồn cần một tên",
                        cell_name(a.row, a.col + i as u32)
                    ),
                ));
            }
            if !seen.insert(h.to_lowercase()) {
                return Err(refuse(
                    "duplicate_header",
                    format!("Tiêu đề \"{h}\" bị trùng — mỗi cột nguồn cần một tên riêng"),
                ));
            }
        }
        let field = |name: &str| {
            header
                .iter()
                .position(|h| h.to_lowercase() == name.trim().to_lowercase())
                .ok_or_else(|| {
                    refuse(
                        "unknown_field",
                        format!("Không có cột \"{name}\" trong vùng nguồn"),
                    )
                })
        };
        let rows = resolve_axis(&spec.rows, &field)?;
        let cols = resolve_axis(&spec.cols, &field)?;
        let pages: Vec<usize> = spec
            .filters
            .iter()
            .map(|n| field(n))
            .collect::<EResult<_>>()?;
        let used = used_once(&rows, &cols, &pages, &header)?;
        if rows.is_empty() {
            return Err(refuse("no_rows", "Chọn ít nhất một cột cho Hàng"));
        }
        let values = value_fields(&spec.values, &header, &field)?;
        if values.is_empty() {
            return Err(refuse("no_values", "Chọn ít nhất một cột cho Giá trị"));
        }

        // Groups, shared items and the items of every axis field.
        let n = header.len();
        let mut groups: Vec<Option<Group>> = vec![None; n];
        for (f, g) in rows.iter().chain(&cols) {
            if let Some(g) = g {
                groups[*f] = Some(new_group(*f, g, &table, dates[*f], &header[*f])?);
            }
        }
        let shared: Vec<Option<Vec<Val>>> = (0..n)
            .map(|f| {
                let text = table.iter().any(|r| matches!(r[f], Val::Text(_)));
                (used.contains(&f) || text).then(|| {
                    let mut keys = HashSet::new();
                    table
                        .iter()
                        .map(|r| r[f].clone())
                        .filter(|v| keys.insert(v.key()))
                        .collect()
                })
            })
            .collect();

        // The definition, read back through the refresh reader.
        let col_axis: Vec<i32> = cols
            .iter()
            .map(|c| c.0 as i32)
            .chain((values.len() > 1).then_some(-2))
            .collect();
        let row_axis: Vec<i32> = rows.iter().map(|r| r.0 as i32).collect();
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
        let name = self.new_pivot_name()?;
        let cache_id = self.next_cache_id()?;
        let fmt_ids: Vec<Option<(u32, u32)>> = values
            .iter()
            .map(|v| {
                v.format
                    .as_deref()
                    .map(|f| self.format_style(f))
                    .transpose()
            })
            .collect::<EResult<_>>()?;
        let mut pt = table_el(&TableSpec {
            name: &name,
            cache_id,
            form,
            totals: spec.totals.unwrap_or(true),
            loc: (fhr, fdr, fdc, pages.len()),
            header: &header,
            dates: &dates,
            shared: &shared,
            groups: &groups,
            rows: &row_axis,
            cols: &col_axis,
            pages: &pages,
            values: &values,
            fmt_ids: &fmt_ids,
        });
        let cache_el = cache_el(&src_sheet, &src_range, &source, &header, &dates, &groups);
        let def = PivotDef::parse(&pt, &cache_el)?;
        if let Some(r) = &def.refusal {
            return Err(format!(
                "internal pivot shape not refreshable: {}",
                r.notice
            ));
        }
        let items = items_of(&def, &shared, &groups).ok_or("pivot items")?;
        let lay = compute(&def, &items, &table, &Captions::default()).map_err(|e| e.to_string())?;

        // Target: the filters, a blank row, then the pivot.
        let page_rows = if pages.is_empty() {
            0
        } else {
            pages.len() as u32 + 1
        };
        let (sheet, top, left, new_sheet) = match &spec.at {
            Some(at) => {
                let (s, c) = at
                    .rsplit_once('!')
                    .unwrap_or((src_sheet.as_str(), at.as_str()));
                let s = s.trim_matches('\'').replace("''", "'");
                let p = crate::verifier::refs::parse_cell(&c.replace('$', ""))
                    .ok_or_else(|| format!("pivot target '{at}' is not a cell"))?;
                (self.sheet(&s)?.name, p.row, p.col, false)
            }
            None => (
                self.new_pivot_sheet_name()?,
                2u32.saturating_sub(page_rows),
                0,
                true,
            ),
        };
        let (r0, c0) = (top + page_rows, left);
        let width = lay.size.1.max(if pages.is_empty() { 0 } else { 2 });
        let end = (r0 + lay.size.0 - 1, c0 + width - 1);
        if end.0 >= MAX_ROWS || end.1 >= MAX_COLS {
            return Err(refuse(
                "too_big",
                "Pivot vượt quá giới hạn của sheet (1.048.576 dòng × 16.384 cột)",
            ));
        }
        if !new_sheet {
            self.check_target_free(&sheet, (top, left, end.0, end.1), None)?;
        }

        // Cells.
        let part = if new_sheet {
            let p = self.add_sheet(&sheet)?;
            scope.add_sheet(&sheet);
            p
        } else {
            self.sheet_part(&sheet)?
        };
        let shape = CellShape {
            header: &header,
            values: &values,
            form,
            pages: &pages,
            dates: &dates,
            groups: &groups,
            used: &used,
            fmt_ids: &fmt_ids,
            labels: ("Row Labels", "Column Labels"),
        };
        let at = (top, r0, c0);
        let sc = (!new_sheet).then_some(&mut *scope);
        self.put_pivot_cells(&def, &lay, &shape, &part, &sheet, at, sc)?;

        // Parts and relationships.
        let loc = cell_name(r0, c0) + ":" + &cell_name(r0 + lay.size.0 - 1, c0 + lay.size.1 - 1);
        write_table(&mut pt, &def, &lay, &loc);
        let (k, cache_part) = self.next_part("xl/pivotCache/pivotCacheDefinition", ".xml");
        let records_part = format!("xl/pivotCache/pivotCacheRecords{k}.xml");
        let (t, table_part) = self.next_part("xl/pivotTables/pivotTable", ".xml");
        let mut cache = cache_el;
        let none: Vec<Option<Group>> = vec![None; n];
        write_cache(&mut cache, &shared, &groups, &none, &table);
        let mut records = El::new("pivotCacheRecords")
            .with_attr("xmlns", NS_MAIN)
            .with_attr("xmlns:r", NS_REL);
        write_records(&mut records, &shared, &table);
        self.put_new(&cache_part, cache);
        self.put_new(&records_part, records);
        self.put_new(&table_part, pt);
        let rid = self.add_rel(
            &cache_part,
            "pivotCacheRecords",
            &format!("pivotCacheRecords{k}.xml"),
        )?;
        self.doc(&cache_part)?.root.set("r:id", &rid);
        self.add_rel(
            &table_part,
            "pivotCacheDefinition",
            &format!("../pivotCache/pivotCacheDefinition{k}.xml"),
        )?;
        self.add_rel(
            &part,
            "pivotTable",
            &format!("../pivotTables/pivotTable{t}.xml"),
        )?;
        let wb_rid = self.add_rel(
            WORKBOOK,
            "pivotCacheDefinition",
            &format!("pivotCache/pivotCacheDefinition{k}.xml"),
        )?;
        self.add_content_type(&cache_part, &format!("{CT}pivotCacheDefinition+xml"))?;
        self.add_content_type(&records_part, &format!("{CT}pivotCacheRecords+xml"))?;
        self.add_content_type(&table_part, &format!("{CT}pivotTable+xml"))?;
        let r = self.r_prefix(WORKBOOK)?;
        let entry = El::new("pivotCache")
            .with_attr("cacheId", &cache_id.to_string())
            .with_attr(&format!("{r}:id"), &wb_rid);
        let root = &mut self.doc(WORKBOOK)?.root;
        match root.child_mut("pivotCaches") {
            Some(pcs) => pcs.children.push(crate::verifier::xml::Node::El(entry)),
            None => insert_ordered(
                root,
                El::new("pivotCaches").with_child(entry),
                &[
                    "smartTagPr",
                    "smartTagTypes",
                    "webPublishing",
                    "fileRecoveryPr",
                    "webPublishObjects",
                    "extLst",
                ],
            ),
        }
        self.touch(WORKBOOK);
        scope.object(&sheet, Obj::Pivots);
        scope.pivot_caches = true;
        Ok(Created {
            sheet,
            new_sheet,
            name,
            location: loc,
            records: table.len(),
        })
    }

    /// Writes a laid-out pivot's cells: the filters from row `top`, then the captions and
    /// the computed part from (`r0`, `c0`), with date and value formats. Every cell is
    /// recorded in `scope` when given.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn put_pivot_cells(
        &mut self,
        def: &PivotDef,
        lay: &Layout,
        s: &CellShape,
        part: &str,
        sheet: &str,
        (top, r0, c0): (u32, u32, u32),
        mut scope: Option<&mut EditScope>,
    ) -> EResult<()> {
        let date_style = if s
            .dates
            .iter()
            .enumerate()
            .any(|(f, &d)| d && s.groups[f].is_none() && s.used.contains(&f))
        {
            Some(self.format_style("m/d/yyyy")?.0)
        } else {
            None
        };
        let mut cells = captions(def, s.header, s.values, s.form, s.labels);
        let styled = cell_styles(def, lay, s.dates, s.groups, date_style, s.fmt_ids);
        for (k, &f) in s.pages.iter().enumerate() {
            let r = top + k as u32;
            cells.insert((r as i64 - r0 as i64, 0), Cell::Text(s.header[f].clone()));
            cells.insert((r as i64 - r0 as i64, 1), Cell::Text("(All)".into()));
        }
        for (&(r, c), v) in &lay.cells {
            cells.insert((r as i64, c as i64), v.clone());
        }
        let mut writes = vec![];
        for ((r, c), v) in cells {
            let (row, col) = ((r0 as i64 + r) as u32, (c0 as i64 + c) as u32);
            let cv = match v {
                Cell::Num(n) => CellValue::Number(n),
                Cell::Bool(b) => CellValue::Bool(b),
                Cell::Text(t) | Cell::Err(t) => CellValue::Text(t),
            };
            let st = (r >= 0 && c >= 0)
                .then(|| styled.get(&(r as u32, c as u32)).copied())
                .flatten();
            writes.push((row, col, cv, st));
            if let Some(sc) = scope.as_deref_mut() {
                sc.cell(sheet, row, col);
            }
        }
        self.write_cells(part, &writes)
    }

    fn new_pivot_name(&mut self) -> EResult<String> {
        let mut names = HashSet::new();
        for p in self.pivot_parts()? {
            names.insert(
                self.doc(&p.table)?
                    .root
                    .get("name")
                    .unwrap_or("")
                    .to_lowercase(),
            );
        }
        Ok((1..)
            .map(|i| format!("PivotTable{i}"))
            .find(|n| !names.contains(&n.to_lowercase()))
            .unwrap_or_default())
    }

    fn new_pivot_sheet_name(&mut self) -> EResult<String> {
        let taken: HashSet<String> = self
            .sheets()?
            .into_iter()
            .map(|s| s.name.to_lowercase())
            .collect();
        Ok(std::iter::once("Pivot".to_string())
            .chain((2..).map(|i| format!("Pivot {i}")))
            .find(|n| !taken.contains(&n.to_lowercase()))
            .unwrap_or_default())
    }

    fn next_cache_id(&mut self) -> EResult<u32> {
        let root = &self.doc(WORKBOOK)?.root;
        Ok(root
            .child("pivotCaches")
            .map(|p| {
                p.els()
                    .filter_map(|c| c.get("cacheId")?.parse::<u32>().ok())
                    .max()
                    .unwrap_or(0)
            })
            .unwrap_or(0)
            + 1)
    }

    /// A cell format with number format `code` (on the default format): its `cellXfs`
    /// index and `numFmtId`.
    pub(super) fn format_style(&mut self, code: &str) -> EResult<(u32, u32)> {
        let xf = self.derive_style(
            0,
            &StyleChange {
                num_format: Some(code.to_string()),
                ..Default::default()
            },
        )?;
        let id = self
            .doc("xl/styles.xml")?
            .root
            .child("cellXfs")
            .and_then(|x| x.els().nth(xf as usize))
            .and_then(|x| x.get("numFmtId")?.parse().ok())
            .unwrap_or(0);
        Ok((xf, id))
    }

    /// Refuses when the target block holds a value or meets another pivot; `skip` names a
    /// pivot and blocks (its old area) left out of the check.
    pub(super) fn check_target_free(
        &mut self,
        sheet: &str,
        b: (u32, u32, u32, u32),
        skip: Option<(&str, &[Block])>,
    ) -> EResult<()> {
        let inside =
            |r: u32, c: u32, k: (u32, u32, u32, u32)| r >= k.0 && r <= k.2 && c >= k.1 && c <= k.3;
        for p in self.pivot_list()?.into_iter().filter(|p| p.sheet == sheet) {
            if skip.is_some_and(|(n, _)| n.eq_ignore_ascii_case(&p.name)) {
                continue;
            }
            let Ok((x, y)) = parse_range(&p.location) else {
                continue;
            };
            if x.row <= b.2 && y.row >= b.0 && x.col <= b.3 && y.col >= b.1 {
                return Err(refuse(
                    "target_overlap",
                    format!(
                        "Vùng đích chồng lên pivot {} ({}) — chọn chỗ trống khác",
                        p.name, p.location
                    ),
                ));
            }
        }
        let part = self.sheet_part(sheet)?;
        let sst = self.sst_texts()?;
        let root = &self.doc(&part)?.root;
        for c in root
            .child("sheetData")
            .map(|s| s.els().flat_map(|r| r.els()).collect::<Vec<_>>())
            .unwrap_or_default()
        {
            let Some(p) = c.get("r").and_then(crate::verifier::refs::parse_cell) else {
                continue;
            };
            if !inside(p.row, p.col, b)
                || skip.is_some_and(|(_, ks)| ks.iter().any(|&k| inside(p.row, p.col, k)))
            {
                continue;
            }
            let has =
                c.child("f").is_some() || !super::super::inspect::cell_value(c, &sst).is_null();
            if has {
                return Err(refuse(
                    "target_overlap",
                    format!(
                        "Ô {} trong vùng đích đã có dữ liệu — chọn chỗ trống khác",
                        cell_name(p.row, p.col)
                    ),
                ));
            }
        }
        Ok(())
    }
}

/// Header indexes of row or column fields, with the grouping a `Date:months` name carries.
pub(super) fn resolve_axis(
    list: &[AxisSpec],
    field: &dyn Fn(&str) -> EResult<usize>,
) -> EResult<Vec<(usize, Option<GroupSpec>)>> {
    list.iter()
        .map(|x| match x {
            AxisSpec::Name(n) => match (field(n), n.split_once(':')) {
                (Ok(f), _) => Ok((f, None)),
                (Err(e), Some((h, g))) => {
                    let f = field(h).map_err(|_| e)?;
                    let g = match g.strip_prefix("range:") {
                        Some(i) => GroupSpec::Range {
                            start: None,
                            end: None,
                            interval: i
                                .trim()
                                .parse()
                                .map_err(|_| format!("pivot group '{g}': write range:<step>"))?,
                        },
                        None => GroupSpec::Unit(g.trim().to_string()),
                    };
                    Ok((f, Some(g)))
                }
                (Err(e), None) => Err(e),
            },
            AxisSpec::Grouped { field: n, group } => Ok((field(n)?, group.clone())),
        })
        .collect()
}

/// The fields on rows, columns and filters; refuses a field placed twice.
pub(super) fn used_once(
    rows: &[(usize, Option<GroupSpec>)],
    cols: &[(usize, Option<GroupSpec>)],
    pages: &[usize],
    header: &[String],
) -> EResult<HashSet<usize>> {
    let mut used = HashSet::new();
    for f in rows
        .iter()
        .map(|r| r.0)
        .chain(cols.iter().map(|c| c.0))
        .chain(pages.iter().copied())
    {
        if !used.insert(f) {
            return Err(refuse(
                "field_twice",
                format!(
                    "Cột \"{}\" chỉ đặt được ở một chỗ: Hàng, Cột hoặc Bộ lọc",
                    header[f]
                ),
            ));
        }
    }
    Ok(used)
}

pub(super) fn value_fields(
    specs: &[ValueSpec],
    header: &[String],
    field: &dyn Fn(&str) -> EResult<usize>,
) -> EResult<Vec<ValueField>> {
    let mut out: Vec<ValueField> = vec![];
    for v in specs {
        let (n, agg, format) = match v {
            ValueSpec::Name(n) => match (field(n), n.split_once(':')) {
                (Err(_), Some((agg, h))) if field(h).is_ok() => (h, Some(agg), None),
                _ => (n.as_str(), None, None),
            },
            ValueSpec::Full { field, agg, format } => {
                (field.as_str(), agg.as_deref(), format.clone())
            }
        };
        let fld = field(n)?;
        let (agg, word) = match agg.unwrap_or("sum").to_lowercase().as_str() {
            "sum" => ("sum", "Sum"),
            "count" => ("count", "Count"),
            "average" | "avg" => ("average", "Average"),
            "min" => ("min", "Min"),
            "max" => ("max", "Max"),
            other => {
                return Err(refuse(
                    "aggregate",
                    format!("Hàm tổng hợp \"{other}\" chưa hỗ trợ (sum, count, average, min, max)"),
                ))
            }
        };
        let base = format!("{word} of {}", header[fld]);
        let taken = |s: &str| {
            out.iter().any(|o| o.name.eq_ignore_ascii_case(s))
                || header.iter().any(|h| h.eq_ignore_ascii_case(s))
        };
        let name = std::iter::once(base.clone())
            .chain((2..).map(|i| format!("{base}{i}")))
            .find(|s| !taken(s))
            .unwrap_or(base);
        out.push(ValueField {
            fld,
            agg,
            name,
            format,
        });
    }
    Ok(out)
}

pub(super) fn new_group(
    f: usize,
    g: &GroupSpec,
    table: &Table,
    date: bool,
    name: &str,
) -> EResult<Group> {
    let nums: Vec<f64> = table
        .iter()
        .filter_map(|r| match &r[f] {
            Val::Num(n) | Val::Date(n) => Some(*n),
            _ => None,
        })
        .collect();
    let lo = nums.iter().copied().fold(f64::INFINITY, f64::min);
    let hi = nums.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    match g {
        GroupSpec::Unit(u) => {
            let by = match u.to_lowercase().as_str() {
                "years" | "year" => By::Years,
                "quarters" | "quarter" => By::Quarters,
                "months" | "month" => By::Months,
                other => {
                    return Err(format!(
                        "unknown pivot group '{other}' (years, quarters, months)"
                    ))
                }
            };
            if !date || nums.is_empty() {
                return Err(refuse(
                    "group_needs_dates",
                    format!(
                        "Nhóm theo năm/quý/tháng cần cột ngày — \"{name}\" không phải cột ngày"
                    ),
                ));
            }
            Ok(Group::new_range(
                f,
                Range {
                    by,
                    start: lo.floor(),
                    end: hi,
                    interval: 1.0,
                    auto_start: true,
                    auto_end: true,
                },
            ))
        }
        GroupSpec::Range {
            start,
            end,
            interval,
        } => {
            if date || nums.is_empty() {
                return Err(refuse(
                    "group_needs_numbers",
                    format!("Nhóm theo khoảng số cần cột số — \"{name}\" không phải cột số"),
                ));
            }
            let s = start.unwrap_or(lo.floor());
            let e = end.unwrap_or(hi);
            if *interval <= 0.0 || interval.fract() != 0.0 || s.fract() != 0.0 || e < s {
                return Err(refuse(
                    "group_range",
                    "Khoảng nhóm cần điểm đầu và bước là số nguyên, bước lớn hơn 0",
                ));
            }
            Ok(Group::new_range(
                f,
                Range {
                    by: By::Numbers,
                    start: s,
                    end: e,
                    interval: *interval,
                    auto_start: start.is_none(),
                    auto_end: end.is_none(),
                },
            ))
        }
    }
}

/// What a pivot's cells are written from.
pub(super) struct CellShape<'a> {
    pub(super) header: &'a [String],
    pub(super) values: &'a [ValueField],
    pub(super) form: Form,
    pub(super) pages: &'a [usize],
    pub(super) dates: &'a [bool],
    pub(super) groups: &'a [Option<Group>],
    pub(super) used: &'a HashSet<usize>,
    pub(super) fmt_ids: &'a [Option<(u32, u32)>],
    /// The compact layout's row and column captions.
    pub(super) labels: (&'a str, &'a str),
}

struct TableSpec<'a> {
    name: &'a str,
    cache_id: u32,
    form: Form,
    totals: bool,
    /// firstHeaderRow, firstDataRow, firstDataCol, page field count.
    loc: (u32, u32, u32, usize),
    header: &'a [String],
    dates: &'a [bool],
    shared: &'a [Option<Vec<Val>>],
    groups: &'a [Option<Group>],
    rows: &'a [i32],
    cols: &'a [i32],
    pages: &'a [usize],
    values: &'a [ValueField],
    fmt_ids: &'a [Option<(u32, u32)>],
}

fn fields_el(name: &str, list: &[i32]) -> El {
    let mut e = El::new(name).with_attr("count", &list.len().to_string());
    for &f in list {
        e = e.with_child(El::new("field").with_attr("x", &f.to_string()));
    }
    e
}

/// The `pivotTableDefinition` with empty row and column items (layout fills them).
fn table_el(s: &TableSpec) -> El {
    let compact = s.form == Form::Compact;
    let mut pt = El::new("pivotTableDefinition")
        .with_attr("xmlns", NS_MAIN)
        .with_attr("name", s.name)
        .with_attr("cacheId", &s.cache_id.to_string())
        .with_attr("applyNumberFormats", "0")
        .with_attr("applyBorderFormats", "0")
        .with_attr("applyFontFormats", "0")
        .with_attr("applyPatternFormats", "0")
        .with_attr("applyAlignmentFormats", "0")
        .with_attr("applyWidthHeightFormats", "1")
        .with_attr("dataCaption", "Values");
    if !s.totals {
        pt = pt
            .with_attr("rowGrandTotals", "0")
            .with_attr("colGrandTotals", "0");
    }
    pt = pt
        .with_attr("updatedVersion", "8")
        .with_attr("minRefreshableVersion", "3")
        .with_attr("useAutoFormatting", "1")
        .with_attr("itemPrintTitles", "1")
        .with_attr("createdVersion", "8")
        .with_attr("indent", "0");
    if !compact {
        pt = pt.with_attr("compact", "0").with_attr("compactData", "0");
    }
    if s.form != Form::Tabular {
        pt = pt.with_attr("outline", "1").with_attr("outlineData", "1");
    }
    pt = pt.with_attr("multipleFieldFilters", "0");
    let (fhr, fdr, fdc, npages) = s.loc;
    let mut loc = El::new("location")
        .with_attr("ref", "A1")
        .with_attr("firstHeaderRow", &fhr.to_string())
        .with_attr("firstDataRow", &fdr.to_string())
        .with_attr("firstDataCol", &fdc.to_string());
    if npages > 0 {
        loc = loc
            .with_attr("rowPageCount", &npages.to_string())
            .with_attr("colPageCount", "1");
    }
    let mut pfs = El::new("pivotFields").with_attr("count", &s.header.len().to_string());
    for f in 0..s.header.len() {
        let fi = f as i32;
        let mut e = El::new("pivotField");
        let axis = if s.rows.contains(&fi) {
            Some("axisRow")
        } else if s.cols.contains(&fi) {
            Some("axisCol")
        } else if s.pages.contains(&f) {
            Some("axisPage")
        } else {
            None
        };
        if let Some(a) = axis {
            e = e.with_attr("axis", a);
        }
        if s.values.iter().any(|v| v.fld == f) {
            e = e.with_attr("dataField", "1");
        }
        if !compact {
            e = e.with_attr("compact", "0");
        }
        if s.form == Form::Tabular {
            e = e.with_attr("outline", "0");
        }
        if s.dates[f] && s.groups[f].is_none() {
            e = e.with_attr("numFmtId", "14");
        }
        e = e.with_attr("showAll", "0");
        if axis.is_some() {
            let order: Vec<usize> = match (&s.groups[f], &s.shared[f]) {
                (Some(g), _) => (0..g.items.len()).collect(),
                (None, Some(list)) => {
                    let mut ix: Vec<usize> = (0..list.len()).collect();
                    ix.sort_by(|&a, &b| cmp_labels(&list[a], &list[b]));
                    ix
                }
                (None, None) => vec![],
            };
            let mut items = El::new("items").with_attr("count", &(order.len() + 1).to_string());
            for x in order {
                items = items.with_child(El::new("item").with_attr("x", &x.to_string()));
            }
            e = e.with_child(items.with_child(El::new("item").with_attr("t", "default")));
        }
        pfs = pfs.with_child(e);
    }
    pt = pt.with_child(loc).with_child(pfs);
    if !s.rows.is_empty() {
        pt = pt.with_child(fields_el("rowFields", s.rows));
    }
    pt = pt.with_child(El::new("rowItems").with_attr("count", "0"));
    if !s.cols.is_empty() {
        pt = pt.with_child(fields_el("colFields", s.cols));
    }
    pt = pt.with_child(El::new("colItems").with_attr("count", "0"));
    if !s.pages.is_empty() {
        let mut pf = El::new("pageFields").with_attr("count", &s.pages.len().to_string());
        for &f in s.pages {
            pf = pf.with_child(
                El::new("pageField")
                    .with_attr("fld", &f.to_string())
                    .with_attr("hier", "-1"),
            );
        }
        pt = pt.with_child(pf);
    }
    let mut dfs = El::new("dataFields").with_attr("count", &s.values.len().to_string());
    for (v, id) in s.values.iter().zip(s.fmt_ids) {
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
        dfs = dfs.with_child(d);
    }
    pt.with_child(dfs).with_child(
        El::new("pivotTableStyleInfo")
            .with_attr("name", "PivotStyleLight16")
            .with_attr("showRowHeaders", "1")
            .with_attr("showColHeaders", "1")
            .with_attr("showRowStripes", "0")
            .with_attr("showColStripes", "0")
            .with_attr("showLastColumn", "1"),
    )
}

/// The `pivotCacheDefinition` with empty shared items (`write_cache` fills them).
fn cache_el(
    sheet: &str,
    range: &str,
    source: &Source,
    header: &[String],
    dates: &[bool],
    groups: &[Option<Group>],
) -> El {
    let ws = match source {
        Source::Name(n) => El::new("worksheetSource").with_attr("name", n),
        Source::Range { .. } => El::new("worksheetSource")
            .with_attr("ref", range)
            .with_attr("sheet", sheet),
    };
    let mut cfs = El::new("cacheFields").with_attr("count", &header.len().to_string());
    for (f, h) in header.iter().enumerate() {
        let mut cf = El::new("cacheField")
            .with_attr("name", h)
            .with_attr("numFmtId", if dates[f] { "14" } else { "0" })
            .with_child(El::new("sharedItems"));
        if let Some(g) = &groups[f] {
            cf = cf.with_child(group_el(f, g));
            g.write(&mut cf);
        }
        cfs = cfs.with_child(cf);
    }
    El::new("pivotCacheDefinition")
        .with_attr("xmlns", NS_MAIN)
        .with_attr("xmlns:r", NS_REL)
        .with_attr("r:id", "")
        .with_attr("refreshOnLoad", "0")
        .with_attr("createdVersion", "8")
        .with_attr("refreshedVersion", "8")
        .with_attr("minRefreshableVersion", "3")
        .with_attr("recordCount", "0")
        .with_child(
            El::new("cacheSource")
                .with_attr("type", "worksheet")
                .with_child(ws),
        )
        .with_child(cfs)
}

/// The empty `fieldGroup` of a range group on its own field `f` (`Group::write` fills it).
pub(super) fn group_el(f: usize, g: &Group) -> El {
    let mut rp = El::new("rangePr");
    if let super::group::Rule::Range(r) = &g.rule {
        if !r.auto_start {
            rp = rp.with_attr("autoStart", "0");
        }
        if !r.auto_end {
            rp = rp.with_attr("autoEnd", "0");
        }
        rp = match r.by {
            By::Numbers => rp
                .with_attr("startNum", "0")
                .with_attr("endNum", "0")
                .with_attr("groupInterval", &super::super::fmt_num(r.interval)),
            by => rp
                .with_attr(
                    "groupBy",
                    match by {
                        By::Years => "years",
                        By::Quarters => "quarters",
                        _ => "months",
                    },
                )
                .with_attr("startDate", "")
                .with_attr("endDate", ""),
        };
    }
    El::new("fieldGroup")
        .with_attr("base", &f.to_string())
        .with_child(rp)
        .with_child(El::new("groupItems"))
}

/// The caption cells Excel writes around the computed part (offsets in the location).
pub(super) fn captions(
    def: &PivotDef,
    header: &[String],
    values: &[ValueField],
    form: Form,
    (row_label, col_label): (&str, &str),
) -> BTreeMap<(i64, i64), Cell> {
    let mut out = BTreeMap::new();
    let (fdr, fdc) = (def.first_data_row as i64, def.first_data_col as i64);
    let text = |s: &str| Cell::Text(s.to_string());
    if form == Form::Compact {
        out.insert((fdr - 1, 0), text(row_label));
    } else {
        let mut c = 0;
        for (l, &f) in def.rows.iter().enumerate() {
            if l > 0 {
                c += 1;
            }
            out.insert((fdr - 1, c), text(&header[f as usize]));
        }
    }
    match def.cols.as_slice() {
        [] => {
            out.insert((fdr - 1, fdc), text(&values[0].name));
        }
        [-2] => {}
        cols => {
            if values.len() == 1 {
                out.insert((0, 0), text(&values[0].name));
            }
            if form == Form::Compact {
                out.insert((0, fdc), text(col_label));
            } else {
                for (k, &f) in cols.iter().enumerate() {
                    let t = if f == -2 {
                        "Values".to_string()
                    } else {
                        header[f as usize].clone()
                    };
                    out.insert((0, fdc + k as i64), Cell::Text(t));
                }
            }
        }
    }
    out
}

/// Formats of computed cells: dates on ungrouped date labels, value formats on the data.
pub(super) fn cell_styles(
    def: &PivotDef,
    lay: &Layout,
    dates: &[bool],
    groups: &[Option<Group>],
    date_style: Option<u32>,
    fmt_ids: &[Option<(u32, u32)>],
) -> HashMap<(u32, u32), u32> {
    let mut out = HashMap::new();
    let is_date = |f: i32| f >= 0 && dates[f as usize] && groups[f as usize].is_none();
    let (fhr, fdr, fdc) = (def.first_header_row, def.first_data_row, def.first_data_col);
    if let Some(ds) = date_style {
        // Row labels: the level a line labels sits in its label column (compact: column 0).
        for (ri, line) in lay.rows.iter().enumerate() {
            if line.kind != Kind::Data {
                continue;
            }
            for l in line.r..line.path.len() {
                let col = if def.first_data_col == 1 { 0 } else { l as u32 };
                if def.rows.get(l).copied().is_some_and(is_date) {
                    out.insert((fdr + ri as u32, col), ds);
                }
            }
        }
        for (cj, line) in lay.cols.iter().enumerate() {
            if line.kind != Kind::Data {
                continue;
            }
            for l in line.r..line.path.len() {
                if def.cols.get(l).copied().is_some_and(is_date) {
                    out.insert((fhr + l as u32, fdc + cj as u32), ds);
                }
            }
        }
    }
    for (ri, rl) in lay.rows.iter().enumerate() {
        for (cj, cl) in lay.cols.iter().enumerate() {
            let d = if def.data.len() > 1 { cl.i } else { 0 };
            if let (true, true, Some(Some(s))) = (rl.values, cl.values, fmt_ids.get(d)) {
                out.insert((fdr + ri as u32, fdc + cj as u32), s.0);
            }
        }
    }
    out
}
