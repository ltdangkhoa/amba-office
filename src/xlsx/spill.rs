//! Dynamic-array spills in the file (F-spill). Excel stores a spill as an anchor cell
//! `<c cm="1"><f t="array" ref="A1:A3">_xlfn.SEQUENCE(3)</f><v>1</v></c>` followed by plain
//! cells holding the values; `cm` points into `xl/metadata.xml` (the `XLDAPR` type), which
//! is what tells Excel the array is dynamic. This module writes what the evaluator spilled
//! (see [`crate::evaluator`]), clears what a shrunk or blocked spill leaves behind, and
//! makes sure the metadata part exists.

use std::collections::HashSet;

use crate::verifier::xml::{El, Node};

use super::cells::{cell_mut, sort_cell_attrs};
use super::{cell_name, fmt_num, parse_range, EResult, Workbook, NS_MAIN, WORKBOOK};
use crate::evaluator::{CellEntry, SheetGrid};

const META: &str = "xl/metadata.xml";
const META_CT: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml";
const XDA: &str = "http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray";
const XDA_URI: &str = "{bdbb8cdc-fa1e-496e-a857-3c3f30c029c3}";

/// A rectangle, 0-based `(first row, first col, last row, last col)`.
pub(super) type Span = (u32, u32, u32, u32);

/// The range of a dynamic-array anchor (`<f t="array" ref>` on a cell with `cm`).
pub(super) fn dynamic_range(c: &El) -> Option<Span> {
    let f = c.child("f")?;
    if f.get("t") != Some("array") || c.get("cm").is_none() {
        return None;
    }
    let (a, b) = parse_range(f.get("ref")?).ok()?;
    Some((a.row, a.col, b.row, b.col))
}

fn inside(s: Span, r: u32, c: u32) -> bool {
    (s.0..=s.2).contains(&r) && (s.1..=s.3).contains(&c)
}

/// What the evaluation decided for one anchor.
pub(super) struct Plan {
    pub anchor: (u32, u32),
    /// The spill range as `(rows, cols)`; `None` when the result is one value.
    pub range: Option<(usize, usize)>,
    /// The spill is blocked: the anchor shows `#SPILL!`.
    pub blocked: bool,
    /// The range the file had for this anchor (spilled before).
    pub old: Option<Span>,
    /// The formula is not calculated here: it is marked and gets no value, and no error either.
    pub open: bool,
}

/// The `cm` index that marks a cell as a dynamic array, creating `xl/metadata.xml` (or its
/// `XLDAPR` entries) when missing.
pub(super) fn dynamic_cm(wb: &mut Workbook) -> EResult<String> {
    if !wb.has_part(META) {
        let mut root = El::new("metadata")
            .with_attr("xmlns", NS_MAIN)
            .with_attr("xmlns:xda", XDA);
        root.children.push(Node::El(
            El::new("metadataTypes")
                .with_attr("count", "1")
                .with_child(xldapr_type()),
        ));
        root.children.push(Node::El(future_metadata()));
        root.children.push(Node::El(cell_metadata(1, 0)));
        wb.put_new(META, root);
        wb.add_rel(WORKBOOK, "sheetMetadata", "metadata.xml")?;
        wb.add_content_type(META, META_CT)?;
        return Ok("1".into());
    }
    let d = wb.doc(META)?;
    let root = &mut d.root;
    if root.get("xmlns:xda").is_none() {
        root.set("xmlns:xda", XDA);
    }
    let type_idx = {
        let types = root.child("metadataTypes");
        types.and_then(|t| t.els().position(|e| e.get("name") == Some("XLDAPR")))
    };
    let mut changed = false;
    let type_idx = match type_idx {
        Some(i) => i + 1,
        None => {
            changed = true;
            if root.child("metadataTypes").is_none() {
                crate::opc::insert_ordered(
                    root,
                    El::new("metadataTypes").with_attr("count", "0"),
                    &["futureMetadata", "cellMetadata", "valueMetadata"],
                );
            }
            let t = root.child_mut("metadataTypes").expect("metadataTypes");
            t.children.push(Node::El(xldapr_type()));
            let n = t.els().count();
            t.set("count", &n.to_string());
            n
        }
    };
    if !root
        .els()
        .any(|e| e.local() == "futureMetadata" && e.get("name") == Some("XLDAPR"))
    {
        changed = true;
        crate::opc::insert_ordered(root, future_metadata(), &["cellMetadata", "valueMetadata"]);
    }
    let found = root.child("cellMetadata").and_then(|cm| {
        cm.els().position(|bk| {
            bk.els()
                .next()
                .is_some_and(|rc| rc.get("t") == Some(type_idx.to_string().as_str()))
        })
    });
    let cm = match found {
        Some(i) => i + 1,
        None => {
            changed = true;
            if root.child("cellMetadata").is_none() {
                crate::opc::insert_ordered(
                    root,
                    El::new("cellMetadata").with_attr("count", "0"),
                    &["valueMetadata"],
                );
            }
            let m = root.child_mut("cellMetadata").expect("cellMetadata");
            m.children.push(Node::El(
                El::new("bk").with_child(
                    El::new("rc")
                        .with_attr("t", &type_idx.to_string())
                        .with_attr("v", "0"),
                ),
            ));
            let n = m.els().count();
            m.set("count", &n.to_string());
            n
        }
    };
    if changed {
        wb.touch(META);
    }
    Ok(cm.to_string())
}

fn xldapr_type() -> El {
    let mut t = El::new("metadataType").with_attr("name", "XLDAPR");
    t.set("minSupportedVersion", "120000");
    for a in [
        "copy",
        "pasteAll",
        "pasteValues",
        "merge",
        "splitFirst",
        "rowColShift",
        "clearFormats",
        "clearComments",
        "assign",
        "coerce",
        "cellMeta",
    ] {
        t.set(a, "1");
    }
    t
}

fn future_metadata() -> El {
    El::new("futureMetadata")
        .with_attr("name", "XLDAPR")
        .with_attr("count", "1")
        .with_child(
            El::new("bk").with_child(
                El::new("extLst").with_child(
                    El::new("ext").with_attr("uri", XDA_URI).with_child(
                        El::new("xda:dynamicArrayProperties")
                            .with_attr("fDynamic", "1")
                            .with_attr("fCollapsed", "0"),
                    ),
                ),
            ),
        )
}

fn cell_metadata(t: usize, v: usize) -> El {
    El::new("cellMetadata").with_attr("count", "1").with_child(
        El::new("bk").with_child(
            El::new("rc")
                .with_attr("t", &t.to_string())
                .with_attr("v", &v.to_string()),
        ),
    )
}

/// Empties an existing cell (its format stays).
pub(super) fn clear_cell(root: &mut El, r: u32, c: u32) -> bool {
    let Some(sd) = root.child_mut("sheetData") else {
        return false;
    };
    let rnum = (r + 1).to_string();
    let name = cell_name(r, c);
    let Some(cell) = sd
        .els_mut()
        .find(|x| x.get("r") == Some(rnum.as_str()))
        .and_then(|row| row.els_mut().find(|x| x.get("r") == Some(name.as_str())))
    else {
        return false;
    };
    if cell.children.is_empty() && cell.get("t").is_none() {
        return false;
    }
    cell.children.clear();
    cell.remove("t");
    true
}

/// Sets a spilled cell's cached value (an error element is `t="e"`); `true` when the file
/// changed.
fn set_value(root: &mut El, r: u32, c: u32, grid: &SheetGrid) -> EResult<bool> {
    let (r1, c1) = (r as usize + 1, c as usize + 1);
    let (t, text) = match (grid.formula_error(r1, c1), grid.get(r1, c1)) {
        (Some(e), _) => (Some("e"), e.to_string()),
        (None, Some(CellEntry::Number(n))) => (None, fmt_num(*n)),
        (None, Some(CellEntry::Text(s))) => (Some("str"), s.clone()),
        (None, Some(CellEntry::Bool(b))) => (Some("b"), u8::from(*b).to_string()),
        _ => (None, "0".to_string()),
    };
    let cell = cell_mut(root, r, c, |_| None)?;
    let same = cell.get("t") == t
        && cell.child("f").is_none()
        && cell.child("v").map(|v| v.text()).as_deref() == Some(text.as_str());
    if same {
        return Ok(false);
    }
    cell.children.clear();
    match t {
        Some(k) => cell.set("t", k),
        None => cell.remove("t"),
    }
    cell.remove("cm");
    cell.remove("vm");
    cell.children.push(Node::El(El::new("v").with_text(&text)));
    sort_cell_attrs(cell);
    Ok(true)
}

/// Writes the plans of one sheet into its part: the anchors' array markup, the spilled
/// values, the cleaning of what a range no longer covers. `written` cells (typed by the
/// owner in this batch) are never cleared. Returns the cells whose value changed.
pub(super) fn apply(
    wb: &mut Workbook,
    part: &str,
    plans: &[Plan],
    grid: &SheetGrid,
    written: &HashSet<(u32, u32)>,
) -> EResult<Vec<(u32, u32)>> {
    if plans.is_empty() {
        return Ok(vec![]);
    }
    let cm = if plans.iter().any(|p| p.range.is_some() || p.blocked) {
        Some(dynamic_cm(wb)?)
    } else {
        None
    };
    let d = wb.doc(part)?;
    let mut changed: Vec<(u32, u32)> = vec![];
    for p in plans {
        let (ar, ac) = p.anchor;
        let new: Option<Span> = p
            .range
            .map(|(rows, cols)| (ar, ac, ar + rows as u32 - 1, ac + cols as u32 - 1));
        if let Some(old) = p.old {
            for r in old.0..=old.2 {
                for c in old.1..=old.3 {
                    if (r, c) == p.anchor
                        || written.contains(&(r, c))
                        || new.is_some_and(|n| inside(n, r, c))
                    {
                        continue;
                    }
                    if clear_cell(&mut d.root, r, c) {
                        changed.push((r, c));
                    }
                }
            }
        }
        let span = new.unwrap_or((ar, ac, ar, ac));
        if let Some(n) = new {
            for r in n.0..=n.2 {
                for c in n.1..=n.3 {
                    if (r, c) == p.anchor {
                        continue;
                    }
                    if set_value(&mut d.root, r, c, grid)? {
                        changed.push((r, c));
                    }
                }
            }
        }
        let cell = cell_mut(&mut d.root, ar, ac, |_| None)?;
        let Some(f) = cell.child_mut("f") else {
            continue;
        };
        let range = if span.0 == span.2 && span.1 == span.3 {
            cell_name(ar, ac)
        } else {
            format!(
                "{}:{}",
                cell_name(span.0, span.1),
                cell_name(span.2, span.3)
            )
        };
        let markup_changed = f.get("t") != Some("array") || f.get("ref") != Some(range.as_str());
        f.set("t", "array");
        f.set("ref", &range);
        if cell.get("cm").is_none() {
            if let Some(cm) = &cm {
                cell.set("cm", cm);
            }
        }
        if markup_changed && !p.blocked {
            changed.push((ar, ac));
        }
        // A blocked spill shows #SPILL!; an anchor whose own element is an error shows it.
        let error = if p.blocked {
            Some("#SPILL!")
        } else if p.open {
            None
        } else {
            grid.formula_error(ar as usize + 1, ac as usize + 1)
        };
        if let Some(e) = error {
            let same = cell.get("t") == Some("e")
                && cell.child("v").map(|v| v.text()).as_deref() == Some(e);
            if !same || p.blocked {
                cell.children
                    .retain(|n| !matches!(n, Node::El(e) if e.local() == "v"));
                cell.set("t", "e");
                cell.children.push(Node::El(El::new("v").with_text(e)));
                changed.push((ar, ac));
            }
        }
        sort_cell_attrs(cell);
    }
    if !changed.is_empty() {
        wb.touch(part);
    }
    Ok(changed)
}

/// The spill range cells of the anchors with a known range, to leave out of the
/// evaluation grid (they are results, not inputs).
pub(super) fn ghosts(
    ranges: &[((u32, u32), Span)],
    written: &HashSet<(u32, u32)>,
) -> HashSet<(u32, u32)> {
    let mut out = HashSet::new();
    for (anchor, s) in ranges {
        for r in s.0..=s.2 {
            for c in s.1..=s.3 {
                if (r, c) != *anchor && !written.contains(&(r, c)) {
                    out.insert((r, c));
                }
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "spill_tests.rs"]
mod tests;
