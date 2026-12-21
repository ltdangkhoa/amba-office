//! Cell ranges of embedded charts moved with row, column and sheet edits: the series,
//! categories, labels, plot area and error ranges inside each chart object
//! (`Object N/content.xml`) and the ranges a `draw:object` asks to be told about in
//! `content.xml`. They move as the xlsx path moves chart references; a range deleted whole
//! becomes `#REF!` in its place in the list.

use std::collections::BTreeMap;

use super::super::xtree::{self, XEl};
use super::of;
use super::pack::Package;
use super::{fail, SaveError};
use crate::verifier::refs::RefEdit;
use crate::xlsx::scope::{EditScope, Step};

/// Attributes of a chart object holding cell range addresses.
pub(in crate::ods) const CHART_ATTRS: [&str; 5] = [
    "table:cell-range-address",
    "chart:values-cell-range-address",
    "chart:label-cell-address",
    "chart:error-lower-range",
    "chart:error-upper-range",
];

/// The attribute of `draw:object` naming the ranges the chart shows.
pub(in crate::ods) const NOTIFY_ATTR: &str = "draw:notify-on-update-of-ranges";

/// Whether `name` is the content of an embedded object (`Object 1/content.xml`).
pub(in crate::ods) fn is_object_content(name: &str) -> bool {
    name.strip_suffix("/content.xml")
        .is_some_and(|dir| !dir.is_empty() && !dir.contains('/'))
}

/// `list` (space-separated ODF addresses) moved by `edit`; an address deleted whole becomes
/// `#REF!`, one already `#REF!` stays.
pub(in crate::ods) fn shift_list(list: &str, edit: &RefEdit) -> Result<String, String> {
    let parts = of::split_addresses(list);
    let mut out = Vec::with_capacity(parts.len());
    for a in parts {
        if a.contains("#REF!") {
            out.push(a);
            continue;
        }
        let moved = of::shift_addresses(&a, edit, None)?;
        out.push(if moved.is_empty() {
            "#REF!".to_string()
        } else {
            moved
        });
    }
    Ok(out.join(" "))
}

fn edits(scope: &EditScope) -> impl Iterator<Item = &RefEdit> {
    scope.steps.iter().filter_map(|s| match s {
        Step::Edit(e) => Some(e),
        _ => None,
    })
}

/// Moves the ranges of the attributes `attrs` of `e` and its descendants by every edit.
fn shift_tree(
    e: &mut XEl,
    attrs: &[&str],
    scope: &EditScope,
    changed: &mut bool,
) -> Result<(), SaveError> {
    for i in 0..e.attrs.len() {
        let k = e.attrs[i].0.clone();
        if !attrs.contains(&k.as_str()) {
            continue;
        }
        let v = e.attr(&k).unwrap_or_default();
        let mut moved = v.clone();
        for edit in edits(scope) {
            moved = shift_list(&moved, edit).map_err(|r| {
                fail(
                    "ods_structure_unsupported",
                    format!("a chart range cannot be moved: {r}"),
                )
            })?;
        }
        if moved != v {
            *changed = true;
            e.attrs[i].1 = xtree::esc(&moved);
        }
    }
    for c in e.elements_mut() {
        shift_tree(c, attrs, scope, changed)?;
    }
    Ok(())
}

/// The chart objects of `pkg` whose ranges the batch's steps move, rewritten.
pub(super) fn shift_objects(
    pkg: &Package<'_>,
    scope: &EditScope,
) -> Result<BTreeMap<String, Vec<u8>>, SaveError> {
    let mut out = BTreeMap::new();
    if edits(scope).next().is_none() {
        return Ok(out);
    }
    for name in pkg.names().iter().filter(|n| is_object_content(n)) {
        let Some(bytes) = pkg.part(name)? else {
            continue;
        };
        if !xtree::contains(&bytes, b"<chart:chart") {
            continue;
        }
        let mut doc =
            xtree::parse(bytes, false).map_err(|e| fail("ods_corrupt", format!("{name}: {e}")))?;
        let mut changed = false;
        shift_tree(&mut doc.root, &CHART_ATTRS, scope, &mut changed)?;
        if changed {
            out.insert(name.clone(), doc.to_bytes());
        }
    }
    Ok(out)
}
