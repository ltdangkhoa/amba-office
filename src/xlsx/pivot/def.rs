//! A pivot table definition (`pivotTableDefinition` + its `pivotCacheDefinition`) read into
//! plain structs, the agent-facing description, and the checks that keep refresh to the
//! shapes it reproduces exactly.

use crate::verifier::xml::El;
use serde_json::{json, Value};

use super::super::{parse_range, EResult};
use super::group::{Group, Rule};

/// Why a pivot cannot be refreshed: a stable code and the owner-facing Vietnamese notice.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    /// Stable machine code (`date_grouping`, `calc_field`, …).
    pub code: &'static str,
    /// Notice shown to the owner.
    pub notice: String,
}

impl Refusal {
    /// A refusal whose notice names the feature (`what`) that blocks refresh.
    pub fn new(code: &'static str, what: &str) -> Self {
        Self {
            code,
            notice: format!("Pivot này dùng {what} — chưa làm mới được"),
        }
    }

    /// The error string an op returns: `pivot_refresh_refused[code]: notice`.
    pub fn message(&self) -> String {
        format!("pivot_refresh_refused[{}]: {}", self.code, self.notice)
    }
}

/// Aggregation of a data field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agg {
    Sum,
    Count,
    Average,
    Max,
    Min,
    Product,
    CountNums,
}

impl Agg {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "sum" => Self::Sum,
            "count" => Self::Count,
            "average" => Self::Average,
            "max" => Self::Max,
            "min" => Self::Min,
            "product" => Self::Product,
            "countNums" => Self::CountNums,
            _ => return None,
        })
    }
}

/// Label sort of a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Manual,
    Ascending,
    Descending,
}

/// One `<item>` of a pivot field (not the trailing subtotal items).
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// Index into the cache field's shared items (group items for a grouped field).
    pub x: usize,
    /// Hidden by the owner (filtered out).
    pub hidden: bool,
    /// Position of the saved `<item>` among the field's items; `None` for a new item.
    pub src: Option<usize>,
    /// Collapsed (`sd="0"`): the item shows one line and none of the levels below it.
    pub collapsed: bool,
}

/// One `<pivotField>`.
#[derive(Clone, Debug)]
pub struct Field {
    pub items: Vec<Item>,
    pub default_subtotal: bool,
    pub compact: bool,
    pub outline: bool,
    pub subtotal_top: bool,
    pub show_all: bool,
    pub sort: Sort,
    /// "Repeat item labels" (`x14:pivotField fillDownLabels`).
    pub fill_down: bool,
    /// Sort by a data field's value instead of the label (`autoSortScope`).
    pub value_sort: Option<ValueSort>,
}

/// The value an `autoSortScope` sorts items by: data field `data`, aggregated over the
/// records of the item that also match every `(field, item)` of `filters`.
#[derive(Clone, Debug, PartialEq)]
pub struct ValueSort {
    pub data: usize,
    pub filters: Vec<(usize, usize)>,
}

/// The `autoSortScope` of a pivot field; `Err` when it names no single data field.
fn value_sort(f: &El) -> Result<Option<ValueSort>, Refusal> {
    let Some(scope) = f.child("autoSortScope") else {
        return Ok(None);
    };
    let refusal = || Refusal::new("value_sort", "sắp xếp theo giá trị");
    let refs = scope
        .child("pivotArea")
        .and_then(|a| a.child("references"))
        .ok_or_else(refusal)?;
    let mut data = None;
    let mut filters = vec![];
    for r in refs.els() {
        let xs: Vec<usize> = r
            .els()
            .filter_map(|x| x.get("v").unwrap_or("0").parse().ok())
            .collect();
        let field: u32 = r
            .get("field")
            .and_then(|v| v.parse().ok())
            .ok_or_else(refusal)?;
        match (field, xs.as_slice()) {
            (4_294_967_294, [d]) if data.is_none() => data = Some(*d),
            (f, [x]) if f < 4_294_967_294 => filters.push((f as usize, *x)),
            _ => return Err(refusal()),
        }
    }
    let data = data.ok_or_else(refusal)?;
    Ok(Some(ValueSort { data, filters }))
}

/// One `<dataField>`.
#[derive(Clone, Debug)]
pub struct DataField {
    pub name: String,
    pub fld: usize,
    pub agg: Agg,
}

/// Where the cache reads its records.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// `sheet` + A1 range.
    Range { sheet: String, range: String },
    /// An Excel table or defined name.
    Name(String),
}

/// A parsed pivot table. Rows and columns are 0-based sheet coordinates.
#[derive(Clone, Debug)]
pub struct PivotDef {
    pub name: String,
    /// `location ref` corners: (row0, col0, row1, col1).
    pub loc: (u32, u32, u32, u32),
    pub first_header_row: u32,
    pub first_data_row: u32,
    pub first_data_col: u32,
    pub fields: Vec<Field>,
    /// Field indexes on rows / columns; `-2` is the Values pseudo-field.
    pub rows: Vec<i32>,
    pub cols: Vec<i32>,
    /// Page fields: (field, selected item index or `None` for all).
    pub pages: Vec<(usize, Option<usize>)>,
    pub data: Vec<DataField>,
    pub row_grand: bool,
    pub col_grand: bool,
    /// Cache field names in order.
    pub cache_names: Vec<String>,
    /// The group of every cache field (`None`: not grouped).
    pub groups: Vec<Option<Group>>,
    /// Cache fields kept in the records; the grouped fields after them are not.
    pub db_fields: usize,
    pub source: Option<Source>,
    /// The first reason refresh would be refused, if any.
    pub refusal: Option<Refusal>,
}

fn flag(e: &El, k: &str, default: bool) -> bool {
    match e.get(k) {
        Some(v) => v == "1" || v == "true",
        None => default,
    }
}

fn num(e: &El, k: &str) -> u32 {
    e.get(k).and_then(|v| v.parse().ok()).unwrap_or(0)
}

fn field_list(root: &El, name: &str) -> Vec<i32> {
    root.child(name)
        .map(|r| {
            r.els()
                .filter_map(|f| f.get("x").and_then(|x| x.parse().ok()))
                .collect()
        })
        .unwrap_or_default()
}

const SUBTOTAL_ATTRS: [&str; 11] = [
    "sumSubtotal",
    "countASubtotal",
    "avgSubtotal",
    "maxSubtotal",
    "minSubtotal",
    "productSubtotal",
    "countSubtotal",
    "stdDevSubtotal",
    "stdDevPSubtotal",
    "varSubtotal",
    "varPSubtotal",
];

impl PivotDef {
    /// Reads a pivot table part and its cache definition part.
    pub fn parse(pt: &El, cache: &El) -> EResult<Self> {
        let loc_el = pt.child("location").ok_or("pivot table without location")?;
        let (a, b) = parse_range(loc_el.get("ref").unwrap_or(""))?;
        let mut refusal = None;
        let mut refuse = |r: Refusal| {
            if refusal.is_none() {
                refusal = Some(r);
            }
        };
        let mut fields = vec![];
        for f in pt
            .child("pivotFields")
            .map(|p| p.els().collect::<Vec<_>>())
            .unwrap_or_default()
        {
            let mut items = vec![];
            for it in f
                .child("items")
                .map(|i| i.els().collect::<Vec<_>>())
                .unwrap_or_default()
            {
                match it.get("t") {
                    None | Some("data") => items.push(Item {
                        x: it.get("x").and_then(|x| x.parse().ok()).unwrap_or(0),
                        hidden: flag(it, "h", false),
                        collapsed: !flag(it, "sd", true),
                        src: Some(items.len()),
                    }),
                    Some("default") => {}
                    Some("blank") | Some("grand") => {}
                    Some(_) => refuse(Refusal::new("custom_subtotal", "tổng phụ tùy chỉnh")),
                }
                if it.get("f") == Some("1") {
                    refuse(Refusal::new("calc_item", "mục tính toán"));
                }
            }
            if SUBTOTAL_ATTRS.iter().any(|k| flag(f, k, false)) {
                refuse(Refusal::new("custom_subtotal", "tổng phụ tùy chỉnh"));
            }
            fields.push(Field {
                items,
                default_subtotal: flag(f, "defaultSubtotal", true),
                compact: flag(f, "compact", true),
                outline: flag(f, "outline", true),
                subtotal_top: flag(f, "subtotalTop", true),
                show_all: flag(f, "showAll", true),
                fill_down: f.child("extLst").is_some_and(|x| {
                    x.find_all("pivotField")
                        .iter()
                        .any(|p| flag(p, "fillDownLabels", false))
                }),
                sort: match f.get("sortType") {
                    Some("ascending") => Sort::Ascending,
                    Some("descending") => Sort::Descending,
                    _ => Sort::Manual,
                },
                value_sort: value_sort(f).unwrap_or_else(|r| {
                    refuse(r);
                    None
                }),
            });
        }
        let pages: Vec<(usize, Option<usize>)> = pt
            .child("pageFields")
            .map(|p| {
                p.els()
                    .map(|f| {
                        (
                            num(f, "fld") as usize,
                            f.get("item").and_then(|i| i.parse().ok()),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut data = vec![];
        for d in pt
            .child("dataFields")
            .map(|p| p.els().collect::<Vec<_>>())
            .unwrap_or_default()
        {
            if d.get("showDataAs").is_some_and(|s| s != "normal") {
                refuse(Refusal::new("show_as", "hiển thị giá trị dạng %"));
            }
            let agg = match Agg::parse(d.get("subtotal").unwrap_or("sum")) {
                Some(a) => a,
                None => {
                    refuse(Refusal::new("custom_subtotal", "hàm tổng hợp chưa hỗ trợ"));
                    Agg::Sum
                }
            };
            data.push(DataField {
                name: d.get("name").unwrap_or("").to_string(),
                fld: num(d, "fld") as usize,
                agg,
            });
        }
        if pt.child("filters").is_some() {
            refuse(Refusal::new("value_filter", "bộ lọc nhãn / giá trị"));
        }
        if pt.child("calculatedItems").is_some() {
            refuse(Refusal::new("calc_item", "mục tính toán"));
        }
        let mut cache_names = vec![];
        let mut groups = vec![];
        let mut db_fields = 0;
        for (i, cf) in cache
            .child("cacheFields")
            .map(|c| c.els().collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .enumerate()
        {
            cache_names.push(cf.get("name").unwrap_or("").to_string());
            let group = Group::parse(cf, i).unwrap_or_else(|r| {
                refuse(r);
                None
            });
            let in_records = cf.get("databaseField") != Some("0");
            // A field outside the records is either a group of another field or a formula.
            if cf.get("formula").is_some() || (!in_records && group.is_none()) {
                refuse(Refusal::new("calc_field", "trường tính toán"));
            }
            if in_records {
                if db_fields < i {
                    refuse(Refusal::new("layout", "bố cục chưa hỗ trợ"));
                }
                db_fields = i + 1;
            }
            groups.push(group);
        }
        // A group reads a field kept in the records; an item group's base is not grouped.
        for g in groups.iter().flatten() {
            let ok = g.base < db_fields
                && match g.rule {
                    Rule::Discrete(_) => groups[g.base].is_none(),
                    Rule::Range(_) => true,
                };
            if !ok {
                refuse(Refusal::new("item_grouping", "nhóm mục"));
            }
        }
        let cs = cache.child("cacheSource");
        let source = match cs.map(|c| (c.get("type").unwrap_or("worksheet"), c)) {
            Some(("worksheet", c)) => c.child("worksheetSource").and_then(|w| {
                if w.get("r:id").is_some() || w.attrs.iter().any(|(k, _)| k.ends_with(":id")) {
                    return None;
                }
                match (w.get("name"), w.get("sheet"), w.get("ref")) {
                    (Some(n), _, _) => Some(Source::Name(n.to_string())),
                    (None, Some(s), Some(r)) => Some(Source::Range {
                        sheet: s.to_string(),
                        range: r.to_string(),
                    }),
                    _ => None,
                }
            }),
            Some(("consolidation", _)) => {
                refuse(Refusal::new("consolidation", "nhiều vùng hợp nhất"));
                None
            }
            _ => None,
        };
        if source.is_none() {
            refuse(Refusal::new("external_source", "dữ liệu từ nguồn ngoài"));
        }
        if data.is_empty() {
            refuse(Refusal::new("no_data_field", "không có trường giá trị"));
        }
        let rows = field_list(pt, "rowFields");
        let cols = field_list(pt, "colFields");
        for axis in [&rows, &cols] {
            if axis
                .iter()
                .position(|&f| f == -2)
                .is_some_and(|p| p + 1 != axis.len())
            {
                refuse(Refusal::new(
                    "values_position",
                    "Giá trị không ở vị trí cuối",
                ));
            }
        }
        let used = rows
            .iter()
            .chain(&cols)
            .filter(|&&f| f >= 0)
            .map(|&f| f as usize);
        if used
            .chain(pages.iter().map(|p: &(usize, Option<usize>)| p.0))
            .chain(data.iter().map(|d| d.fld))
            .any(|f| f >= fields.len() || f >= cache_names.len())
        {
            return Err("pivot field index out of range".into());
        }
        let sorts_ok = fields
            .iter()
            .filter_map(|f| f.value_sort.as_ref())
            .all(|s| {
                s.data < data.len()
                    && s.filters
                        .iter()
                        .all(|&(f, x)| fields.get(f).is_some_and(|f| x < f.items.len()))
            });
        if !sorts_ok {
            refuse(Refusal::new("value_sort", "sắp xếp theo giá trị"));
        }
        if fields.len() != cache_names.len() {
            refuse(Refusal::new("layout", "bố cục chưa hỗ trợ"));
        }
        Ok(Self {
            name: pt.get("name").unwrap_or("").to_string(),
            loc: (a.row, a.col, b.row, b.col),
            first_header_row: num(loc_el, "firstHeaderRow"),
            first_data_row: num(loc_el, "firstDataRow"),
            first_data_col: num(loc_el, "firstDataCol"),
            fields,
            rows,
            cols,
            pages,
            data,
            row_grand: flag(pt, "rowGrandTotals", true),
            col_grand: flag(pt, "colGrandTotals", true),
            cache_names,
            groups,
            db_fields,
            source,
            refusal,
        })
    }

    fn field_name(&self, f: i32) -> String {
        if f == -2 {
            "Values".into()
        } else {
            self.cache_names
                .get(f as usize)
                .cloned()
                .unwrap_or_default()
        }
    }

    /// Agent-facing description (`spreadsheet_inspect`).
    pub fn describe(&self, sheet: &str, location: &str) -> Value {
        let names = |v: &[i32]| v.iter().map(|&f| self.field_name(f)).collect::<Vec<_>>();
        let layout = |f: &Field| match (f.compact && f.outline, f.outline) {
            (true, _) => "compact",
            (false, true) => "outline",
            _ => "tabular",
        };
        let axis_fields: Vec<&Field> = self
            .rows
            .iter()
            .filter(|&&f| f >= 0)
            .map(|&f| &self.fields[f as usize])
            .collect();
        let source = match &self.source {
            Some(Source::Range { sheet, range }) => json!({ "sheet": sheet, "range": range }),
            Some(Source::Name(n)) => json!({ "name": n }),
            None => Value::Null,
        };
        json!({
            "sheet": sheet,
            "name": self.name,
            "location": location,
            "source": source,
            "rows": names(&self.rows),
            "columns": names(&self.cols),
            "pages": self.pages.iter().map(|(f, i)| json!({
                "field": self.field_name(*f as i32),
                "selected": i.is_some(),
            })).collect::<Vec<_>>(),
            "values": self.data.iter().map(|d| json!({
                "name": d.name,
                "field": self.field_name(d.fld as i32),
                "function": format!("{:?}", d.agg).to_lowercase(),
            })).collect::<Vec<_>>(),
            "layout": axis_fields.first().map(|f| layout(f)).unwrap_or("compact"),
            "subtotals": axis_fields.iter().any(|f| f.default_subtotal),
            "grand_totals": { "rows": self.row_grand, "columns": self.col_grand },
            "refreshable": self.refusal.is_none(),
            "refresh_blocked_by": self.refusal.as_ref().map(|r| r.code),
        })
    }
}
