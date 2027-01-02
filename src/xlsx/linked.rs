//! Shapes and form controls that show or write a cell: their link (`textlink` of a shape, `fmlaLink` and its
//! like of a control) is a formula as in a cell, and follows the cells it names.

use super::{EResult, Workbook};
use crate::verifier::refs::{self, RefEdit};
use crate::verifier::xml::El;

/// Attributes of shapes and form controls that hold a formula.
pub(super) const ATTRS: [&str; 7] = [
    "textlink",
    "fmlaLink",
    "fmlaRange",
    "fmlaTxbx",
    "fmlaGroup",
    "linkedCell",
    "listFillRange",
];

/// The same in the older drawing that a control has too, as texts of elements.
pub(super) const TEXTS: [&str; 5] = ["FmlaLink", "FmlaRange", "FmlaTxbx", "FmlaGroup", "FmlaPict"];

/// Whether the part has a link that is not empty.
fn has_links(raw: &[u8]) -> bool {
    let text = String::from_utf8_lossy(raw);
    let filled = |word: &str| {
        let mut at = text.match_indices(word).map(|(i, w)| i + w.len());
        at.any(|i| !text[i..].starts_with(['"', '\'']))
    };
    let attr = |a: &str| filled(&format!("{a}=\"")) || filled(&format!("{a}='"));
    ATTRS.iter().any(|a| attr(a)) || text.contains("Fmla")
}

/// Puts `new` in place of every link in and under `e`; whether one changed.
pub(super) fn rewrite(e: &mut El, new: &dyn Fn(&str) -> String) -> bool {
    let mut changed = false;
    e.walk_mut(&mut |x| {
        for a in ATTRS {
            let Some(old) = x.get(a).filter(|t| !t.is_empty()) else {
                continue;
            };
            let to = new(old);
            if to != old {
                x.set(a, &to);
                changed = true;
            }
        }
        if TEXTS.contains(&x.local()) {
            let old = x.text();
            let to = new(&old);
            if to != old {
                x.set_text(&to);
                changed = true;
            }
        }
    });
    changed
}

impl Workbook {
    /// The parts beside the sheet `part` with links in them.
    pub(super) fn linked_parts(&mut self, part: &str) -> EResult<Vec<String>> {
        let mut out = Vec::new();
        for rel in self.rels_of(part)? {
            let kind = matches!(rel.kind.as_str(), "drawing" | "vmlDrawing" | "ctrlProp");
            if kind && self.has_part(&rel.target) && has_links(&self.read_raw(&rel.target)?) {
                out.push(rel.target);
            }
        }
        Ok(out)
    }

    /// The links on every sheet follow the edit.
    pub(super) fn move_links(&mut self, edit: &RefEdit) -> EResult<()> {
        for s in self.sheets()? {
            if s.part.is_empty() || !self.has_part(&s.part) {
                continue;
            }
            for part in self.linked_parts(&s.part)? {
                let follow = |t: &str| refs::edit_formula(t, edit, Some(&s.name));
                if rewrite(&mut self.doc(&part)?.root, &follow) {
                    self.touch(&part);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "linked_tests.rs"]
mod tests;
