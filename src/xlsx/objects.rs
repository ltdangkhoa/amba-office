//! Sheet objects: conditional formats, data validation, merged cells, defined names,
//! Excel table ranges (+ pivot cache sources that follow them) and charts.

use crate::verifier::refs;
use crate::verifier::xml::{El, Node};

use super::{insert_ordered, parse_range, EResult, Workbook, WORKBOOK};

/// Worksheet children that come after `conditionalFormatting` in schema order.
pub(super) const AFTER_CF: &[&str] = &[
    "dataValidations",
    "hyperlinks",
    "printOptions",
    "pageMargins",
    "pageSetup",
    "headerFooter",
    "rowBreaks",
    "colBreaks",
    "customProperties",
    "cellWatches",
    "ignoredErrors",
    "smartTags",
    "drawing",
    "legacyDrawing",
    "legacyDrawingHF",
    "picture",
    "oleObjects",
    "controls",
    "webPublishItems",
    "tableParts",
    "extLst",
];
const AFTER_MERGES: &[&str] = &["phoneticPr", "conditionalFormatting"];
const CF_OPERATORS: &[&str] = &[
    "lessThan",
    "lessThanOrEqual",
    "equal",
    "notEqual",
    "greaterThanOrEqual",
    "greaterThan",
    "between",
    "notBetween",
];

/// One conditional-format rule to add. Colours are hex `RRGGBB` / `#RRGGBB` / `AARRGGBB`;
/// the highlight of `CellIs` / `Expression` is stored as a new differential format (dxf).
#[derive(Clone, Debug)]
pub enum CfRule {
    /// Highlights cells whose value compares true against one or two values.
    CellIs {
        /// `lessThan`, `lessThanOrEqual`, `equal`, `notEqual`, `greaterThanOrEqual`,
        /// `greaterThan`, `between` or `notBetween`.
        operator: String,
        /// Operand formulas (literal text as Excel writes it); two for `between` /
        /// `notBetween`, otherwise one.
        values: Vec<String>,
        /// Highlight fill colour; `None` for no fill.
        fill: Option<String>,
        /// Highlight font colour; `None` keeps the font colour.
        font_color: Option<String>,
        /// Highlight with bold text.
        bold: bool,
    },
    /// Highlights cells where a formula (relative to the range's top-left cell) is true.
    Expression {
        /// The formula; a leading `=` is dropped.
        formula: String,
        /// Highlight fill colour; `None` for no fill.
        fill: Option<String>,
        /// Highlight font colour; `None` keeps the font colour.
        font_color: Option<String>,
        /// Highlight with bold text.
        bold: bool,
    },
    /// A 2- or 3-colour scale (min/max, or min/50th percentile/max).
    ColorScale {
        /// 2 or 3 colours, low to high.
        colors: Vec<String>,
    },
    /// Data bars scaled from the range's min to max.
    DataBar {
        /// Bar colour.
        color: String,
    },
}

/// One data-validation rule to add, close to the OOXML `<dataValidation>` element.
#[derive(Clone, Debug, Default)]
pub struct Validation {
    /// list | whole | decimal | date | textLength | custom
    pub kind: String,
    /// Comparison operator (same names as [`CfRule::CellIs`]); `None` for `list` and
    /// `custom`, where Excel ignores it.
    pub operator: Option<String>,
    /// First formula: the list (`"a,b"` quoted, or a range), the custom formula, or the
    /// lower bound. A leading `=` is dropped.
    pub formula1: String,
    /// Upper bound for `between` / `notBetween`; `None` otherwise.
    pub formula2: Option<String>,
    /// Accept empty cells.
    pub allow_blank: bool,
    /// Input message shown when the cell is selected; `None` for none.
    pub prompt: Option<String>,
    /// Error message for an invalid entry; `None` for Excel's default message.
    pub error: Option<String>,
}

fn check_sqref(sqref: &str) -> EResult<()> {
    if sqref.split_whitespace().count() == 0 {
        return Err("empty range".into());
    }
    for a in sqref.split_whitespace() {
        parse_range(a)?;
    }
    Ok(())
}

fn overlaps(a: &str, b: &str) -> bool {
    match (parse_range(a), parse_range(b)) {
        (Ok((a0, a1)), Ok((b0, b1))) => {
            a0.row <= b1.row && b0.row <= a1.row && a0.col <= b1.col && b0.col <= a1.col
        }
        _ => false,
    }
}

/// `R`, `C`, `R2`, `RC`, `R1C1`: a reference in the other way to write one.
fn is_r1c1(name: &str) -> bool {
    let up = name.to_ascii_uppercase();
    let digits = |t: &str| t.bytes().all(|d| d.is_ascii_digit());
    match up.strip_prefix('R') {
        Some(rest) => match rest.split_once('C') {
            Some((row, col)) => digits(row) && digits(col),
            None => digits(rest),
        },
        None => up.strip_prefix('C').is_some_and(digits),
    }
}

/// Checks Excel's rules for a defined or table name: starts with a letter, `_` or `\`;
/// then letters, digits, `_`, `.` or `\`; at most 255 bytes; not a cell address, nor one like `R1C1`.
pub fn validate_name(name: &str) -> EResult<()> {
    let first_ok = name
        .chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_' || c == '\\');
    let rest_ok = name
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '\\'));
    let is_ref = refs::parse_cell(&name.to_ascii_uppercase()).is_some() || is_r1c1(name);
    if name.len() > 255 || !first_ok || !rest_ok || is_ref {
        return Err(format!("'{name}' is not a valid defined name"));
    }
    Ok(())
}

impl Workbook {
    pub(super) fn max_cf_priority(root: &El) -> u32 {
        let mut m = 0;
        root.walk(&mut |e| {
            if e.local() == "cfRule" {
                m = m.max(
                    e.get("priority")
                        .and_then(|p| p.parse::<u32>().ok())
                        .unwrap_or(0),
                );
            }
        });
        m
    }

    /// Adds `rule` as a new `<conditionalFormatting>` on worksheet part `part` over `sqref`
    /// (space-separated A1 ranges), with the next free priority. Errors on a bad range,
    /// operator, operand count or colour.
    pub fn add_conditional_format(
        &mut self,
        part: &str,
        sqref: &str,
        rule: &CfRule,
    ) -> EResult<()> {
        check_sqref(sqref)?;
        let mut el = El::new("cfRule");
        match rule {
            CfRule::CellIs {
                operator,
                values,
                fill,
                font_color,
                bold,
            } => {
                if !CF_OPERATORS.contains(&operator.as_str()) {
                    return Err(format!(
                        "unknown operator '{operator}' (use one of {})",
                        CF_OPERATORS.join(", ")
                    ));
                }
                let need = if operator.contains("etween") { 2 } else { 1 };
                if values.len() != need {
                    return Err(format!("operator '{operator}' needs {need} value(s)"));
                }
                let dxf = self.add_dxf(fill.as_deref(), font_color.as_deref(), *bold)?;
                el = el
                    .with_attr("type", "cellIs")
                    .with_attr("dxfId", &dxf.to_string());
                el.set("operator", operator);
                for v in values {
                    el.children.push(Node::El(
                        El::new("formula").with_text(v.trim_start_matches('=')),
                    ));
                }
            }
            CfRule::Expression {
                formula,
                fill,
                font_color,
                bold,
            } => {
                let dxf = self.add_dxf(fill.as_deref(), font_color.as_deref(), *bold)?;
                el = el
                    .with_attr("type", "expression")
                    .with_attr("dxfId", &dxf.to_string());
                el.children.push(Node::El(
                    El::new("formula").with_text(formula.trim_start_matches('=')),
                ));
            }
            CfRule::ColorScale { colors } => {
                if !(2..=3).contains(&colors.len()) {
                    return Err("a color scale needs 2 or 3 colours".into());
                }
                let mut cs = El::new("colorScale");
                let kinds: &[&str] = if colors.len() == 2 {
                    &["min", "max"]
                } else {
                    &["min", "percentile", "max"]
                };
                for k in kinds {
                    let mut c = El::new("cfvo").with_attr("type", k);
                    if *k == "percentile" {
                        c.set("val", "50");
                    }
                    cs.children.push(Node::El(c));
                }
                for c in colors {
                    cs.children.push(Node::El(
                        El::new("color").with_attr("rgb", &super::cells::argb(c)?),
                    ));
                }
                el = el.with_attr("type", "colorScale").with_child(cs);
            }
            CfRule::DataBar { color } => {
                let db = El::new("dataBar")
                    .with_child(El::new("cfvo").with_attr("type", "min"))
                    .with_child(El::new("cfvo").with_attr("type", "max"))
                    .with_child(El::new("color").with_attr("rgb", &super::cells::argb(color)?));
                el = el.with_attr("type", "dataBar").with_child(db);
            }
        }
        let d = self.doc(part)?;
        let prio = Self::max_cf_priority(&d.root) + 1;
        el.set("priority", &prio.to_string());
        // attribute order: type, dxfId, priority, operator
        el.attrs.sort_by_key(|(k, _)| {
            ["type", "dxfId", "priority", "operator"]
                .iter()
                .position(|x| x == k)
                .unwrap_or(9)
        });
        let cf = El::new("conditionalFormatting")
            .with_attr("sqref", sqref)
            .with_child(el);
        insert_ordered(&mut d.root, cf, AFTER_CF);
        self.touch(part);
        Ok(())
    }

    /// Moves a conditional format from range `from` to `to` (also in x14 extensions).
    pub fn set_cf_range(&mut self, part: &str, from: &str, to: &str) -> EResult<()> {
        check_sqref(to)?;
        let d = self.doc(part)?;
        let mut found = false;
        d.root.walk_mut(&mut |e| {
            if e.local() == "conditionalFormatting" && e.get("sqref") == Some(from) {
                e.set("sqref", to);
                found = true;
            }
            if e.local() == "sqref" && e.text() == from {
                e.set_text(to);
                found = true;
            }
        });
        if !found {
            return Err(format!("no conditional format on {from}"));
        }
        self.touch(part);
        Ok(())
    }

    /// Adds validation `v` on worksheet part `part` over `sqref` (space-separated A1
    /// ranges). Errors on a bad range, type or operator.
    pub fn add_data_validation(&mut self, part: &str, sqref: &str, v: &Validation) -> EResult<()> {
        check_sqref(sqref)?;
        if !["list", "whole", "decimal", "date", "textLength", "custom"].contains(&v.kind.as_str())
        {
            return Err(format!("unknown validation type '{}'", v.kind));
        }
        let mut dv = El::new("dataValidation").with_attr("type", &v.kind);
        if let Some(op) = &v.operator {
            if !CF_OPERATORS.contains(&op.as_str()) {
                return Err(format!("unknown operator '{op}'"));
            }
            dv.set("operator", op);
        }
        if v.allow_blank {
            dv.set("allowBlank", "1");
        }
        if v.kind == "list" {
            dv.set("showDropDown", "0");
        }
        dv.set(
            "showInputMessage",
            if v.prompt.is_some() { "1" } else { "0" },
        );
        dv.set("showErrorMessage", "1");
        if let Some(e) = &v.error {
            dv.set("error", e);
        }
        if let Some(p) = &v.prompt {
            dv.set("prompt", p);
        }
        dv.set("sqref", sqref);
        dv.children.push(Node::El(
            El::new("formula1").with_text(v.formula1.trim_start_matches('=')),
        ));
        if let Some(f2) = &v.formula2 {
            dv.children.push(Node::El(
                El::new("formula2").with_text(f2.trim_start_matches('=')),
            ));
        }
        let d = self.doc(part)?;
        if d.root.child("dataValidations").is_none() {
            insert_ordered(
                &mut d.root,
                El::new("dataValidations").with_attr("count", "0"),
                &AFTER_CF[1..],
            );
        }
        let dvs = d
            .root
            .child_mut("dataValidations")
            .expect("dataValidations");
        dvs.children.push(Node::El(dv));
        let n = dvs.els().count();
        dvs.set("count", &n.to_string());
        self.touch(part);
        Ok(())
    }

    /// Merges A1 `range` on worksheet part `part`. Errors when it is a single cell or
    /// overlaps an existing merge.
    pub fn merge_cells(&mut self, part: &str, range: &str) -> EResult<()> {
        let (a, b) = parse_range(range)?;
        if a == b {
            return Err("a merge needs at least two cells".into());
        }
        let r = format!(
            "{}:{}",
            super::cell_name(a.row, a.col),
            super::cell_name(b.row, b.col)
        );
        let d = self.doc(part)?;
        if let Some(existing) = d.root.child("mergeCells").and_then(|m| {
            m.els()
                .find(|e| e.get("ref").is_some_and(|x| overlaps(x, &r)))
        }) {
            return Err(format!(
                "{r} overlaps the merged range {}",
                existing.get("ref").unwrap_or("")
            ));
        }
        if d.root.child("mergeCells").is_none() {
            let mut before = AFTER_MERGES.to_vec();
            before.extend_from_slice(AFTER_CF);
            insert_ordered(
                &mut d.root,
                El::new("mergeCells").with_attr("count", "0"),
                &before,
            );
        }
        let m = d.root.child_mut("mergeCells").expect("mergeCells");
        m.children
            .push(Node::El(El::new("mergeCell").with_attr("ref", &r)));
        let n = m.els().count();
        m.set("count", &n.to_string());
        self.touch(part);
        Ok(())
    }

    /// Removes the merge whose range is exactly `range`; errors when there is none.
    pub fn unmerge_cells(&mut self, part: &str, range: &str) -> EResult<()> {
        let (a, b) = parse_range(range)?;
        let r = format!(
            "{}:{}",
            super::cell_name(a.row, a.col),
            super::cell_name(b.row, b.col)
        );
        let d = self.doc(part)?;
        let m = d
            .root
            .child_mut("mergeCells")
            .ok_or_else(|| format!("{r} is not merged"))?;
        let before = m.els().count();
        m.children
            .retain(|n| !matches!(n, Node::El(e) if e.get("ref") == Some(r.as_str())));
        let n = m.els().count();
        if n == before {
            return Err(format!("{r} is not merged"));
        }
        m.set("count", &n.to_string());
        d.root.children.retain(
            |n| !matches!(n, Node::El(e) if e.local() == "mergeCells" && e.els().next().is_none()),
        );
        self.touch(part);
        Ok(())
    }

    /// Creates or replaces a defined name (`scope_sheet` = sheet-local name).
    pub fn set_defined_name(
        &mut self,
        name: &str,
        refers_to: &str,
        scope_sheet: Option<&str>,
    ) -> EResult<()> {
        validate_name(name)?;
        let local = match scope_sheet {
            Some(s) => {
                let s = self.sheet(s)?.name;
                Some(
                    self.sheets()?
                        .iter()
                        .position(|x| x.name == s)
                        .unwrap_or(0)
                        .to_string(),
                )
            }
            None => None,
        };
        let d = self.doc(WORKBOOK)?;
        if d.root.child("definedNames").is_none() {
            insert_ordered(
                &mut d.root,
                El::new("definedNames"),
                &[
                    "calcPr",
                    "oleSize",
                    "customWorkbookViews",
                    "pivotCaches",
                    "smartTagPr",
                    "smartTagTypes",
                    "webPublishing",
                    "fileRecoveryPr",
                    "webPublishObjects",
                    "extLst",
                ],
            );
        }
        let dn = d.root.child_mut("definedNames").expect("definedNames");
        let text = refers_to.trim().trim_start_matches('=').to_string();
        let same = |e: &El| {
            e.get("name").is_some_and(|n| n.eq_ignore_ascii_case(name))
                && e.get("localSheetId").map(String::from) == local
        };
        if dn.els().any(&same) {
            if let Some(e) = dn.els_mut().find(|e| same(e)) {
                e.set_text(&text);
            }
        } else {
            let mut e = El::new("definedName").with_attr("name", name);
            if let Some(l) = &local {
                e.set("localSheetId", l);
            }
            e.children.push(Node::Text(text));
            dn.children.push(Node::El(e));
        }
        self.touch(WORKBOOK);
        self.name_changed(name);
        Ok(())
    }

    /// Deletes defined name `name` (case-insensitive), sheet-local to `scope_sheet` or
    /// workbook-wide when `None`; errors when it does not exist.
    pub fn delete_defined_name(&mut self, name: &str, scope_sheet: Option<&str>) -> EResult<()> {
        let local = match scope_sheet {
            Some(s) => {
                let s = self.sheet(s)?.name;
                Some(
                    self.sheets()?
                        .iter()
                        .position(|x| x.name == s)
                        .unwrap_or(0)
                        .to_string(),
                )
            }
            None => None,
        };
        let d = self.doc(WORKBOOK)?;
        let dn = d
            .root
            .child_mut("definedNames")
            .ok_or_else(|| format!("no defined name '{name}'"))?;
        let before = dn.els().count();
        dn.children.retain(|n| !matches!(n, Node::El(e) if e.get("name").is_some_and(|x| x.eq_ignore_ascii_case(name)) && e.get("localSheetId").map(String::from) == local));
        if dn.els().count() == before {
            return Err(format!("no defined name '{name}'"));
        }
        d.root.children.retain(|n| !matches!(n, Node::El(e) if e.local() == "definedNames" && e.els().next().is_none()));
        self.touch(WORKBOOK);
        self.name_changed(name);
        Ok(())
    }

    /// For the recalculation. The names of the format itself (`_xlnm.Print_Area`, the range of a
    /// filter) are in no formula.
    pub(super) fn name_changed(&mut self, name: &str) {
        if !name.to_ascii_lowercase().starts_with("_xlnm.") {
            self.names_changed.insert(super::names::name_key(name));
        }
    }

    /// Table part of `name` on any sheet: (sheet part, table part).
    pub(crate) fn find_table(&mut self, name: &str) -> EResult<(String, String)> {
        for s in self.sheets()? {
            if s.part.is_empty() || !self.has_part(&s.part) {
                continue;
            }
            for rel in self
                .rels_of(&s.part)?
                .into_iter()
                .filter(|r| r.kind == "table")
            {
                let d = self.doc(&rel.target)?;
                let n = d
                    .root
                    .get("displayName")
                    .or(d.root.get("name"))
                    .unwrap_or("");
                if n.eq_ignore_ascii_case(name) {
                    return Ok((s.part, rel.target));
                }
            }
        }
        Err(format!("no Excel table named '{name}'"))
    }

    /// Grows or shrinks a table's rows (header row and columns fixed). Pivot caches built
    /// on the table or its old range follow and refresh on open. Returns (sheet, old, new).
    pub fn resize_table(&mut self, name: &str, new_ref: &str) -> EResult<(String, String, String)> {
        let (sheet_part, tpart) = self.find_table(name)?;
        let (na, nb) = parse_range(new_ref)?;
        let d = self.doc(&tpart)?;
        let old = d.root.get("ref").unwrap_or("").to_string();
        let (oa, ob) = parse_range(&old)?;
        if na.row != oa.row || na.col != oa.col || nb.col != ob.col {
            return Err(format!("table '{name}' is {old}: a new range must keep the header row and columns ({}…{} columns)", refs::col_to_letters(oa.col), refs::col_to_letters(ob.col)));
        }
        let totals: u32 = d
            .root
            .get("totalsRowCount")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if nb.row < na.row + 1 + totals {
            return Err(format!("table '{name}' needs at least one data row"));
        }
        let new = format!(
            "{}:{}",
            super::cell_name(na.row, na.col),
            super::cell_name(nb.row, nb.col)
        );
        d.root.set("ref", &new);
        let filter_end = super::cell_name(nb.row - totals, nb.col);
        if let Some(af) = d.root.child_mut("autoFilter") {
            af.set(
                "ref",
                &format!("{}:{filter_end}", super::cell_name(na.row, na.col)),
            );
        }
        self.touch(&tpart);
        // The formulas over the table read other cells now: its sheet counts as changed.
        if self.over_part_cap(&sheet_part) {
            self.set_full_calc_on_load()?;
        } else {
            self.touch(&sheet_part);
        }
        let sheet_name = self
            .sheets()?
            .into_iter()
            .find(|s| s.part == sheet_part)
            .map(|s| s.name)
            .unwrap_or_default();
        let old_data = format!(
            "{}:{}",
            super::cell_name(oa.row, oa.col),
            super::cell_name(ob.row - totals, ob.col)
        );
        let new_data = format!("{}:{filter_end}", super::cell_name(na.row, na.col));
        for rel in self
            .rels_of(WORKBOOK)?
            .into_iter()
            .filter(|r| r.kind == "pivotCacheDefinition")
        {
            let d = self.doc(&rel.target)?;
            let mut changed = false;
            d.root.walk_mut(&mut |e| {
                if e.local() != "worksheetSource" {
                    return;
                }
                if e.get("name").is_some_and(|n| n.eq_ignore_ascii_case(name)) {
                    changed = true;
                } else if e.get("sheet") == Some(sheet_name.as_str()) {
                    let r = e.get("ref").unwrap_or("").replace('$', "");
                    if r == old || r == old_data {
                        e.set("ref", if r == old { &new } else { &new_data });
                        changed = true;
                    }
                }
            });
            if changed {
                d.root.set("refreshOnLoad", "1");
                self.touch(&rel.target);
            }
        }
        Ok((sheet_name, old, new))
    }
}
