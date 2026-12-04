//! A worksheet's frozen pane (F-x-freeze-zoom): `<sheetView><pane xSplit ySplit topLeftCell
//! activePane state="frozen"/>` written the way Excel does, so the file opens frozen in
//! Excel too. `rows` and `cols` count the frozen rows above and columns left of the split;
//! `0, 0` removes the freeze. A split pane (`state="split"`, not frozen) is not a freeze:
//! unfreezing leaves it alone, freezing replaces it.

use crate::verifier::refs::col_to_letters;
use crate::verifier::xml::{El, Node};

use super::{insert_ordered, EResult, Workbook};

/// Children of a worksheet that come after `sheetViews` (schema order).
const AFTER_VIEWS: &[&str] = &["sheetFormatPr", "cols", "sheetData"];

fn is_frozen(p: &El) -> bool {
    matches!(p.get("state"), Some("frozen") | Some("frozenSplit"))
}

fn first_view(root: &mut El) -> Option<&mut El> {
    root.child_mut("sheetViews")?.child_mut("sheetView")
}

impl Workbook {
    /// Freezes the first `rows` rows and `cols` columns of worksheet `part` (`0, 0`: removes
    /// the freeze). Only the first `sheetView` is touched.
    pub fn set_freeze(&mut self, part: &str, rows: u32, cols: u32) -> EResult<()> {
        if rows > 1_048_575 || cols > 16_383 {
            return Err("freeze refused: the split is outside the sheet".into());
        }
        let d = self.doc(part)?;
        if rows == 0 && cols == 0 {
            let Some(sv) = first_view(&mut d.root) else {
                return Ok(());
            };
            if !sv.els().any(|p| p.local() == "pane" && is_frozen(p)) {
                return Ok(());
            }
            // The selections of the removed panes go with them.
            sv.children.retain(|n| match n {
                Node::El(e) => {
                    e.local() != "pane" && !(e.local() == "selection" && e.get("pane").is_some())
                }
                _ => true,
            });
            self.touch(part);
            return Ok(());
        }
        if d.root.child("sheetViews").is_none() {
            insert_ordered(&mut d.root, El::new("sheetViews"), AFTER_VIEWS);
        }
        let views = d.root.child_mut("sheetViews").expect("sheetViews");
        if views.child("sheetView").is_none() {
            views.children.push(Node::El(
                El::new("sheetView").with_attr("workbookViewId", "0"),
            ));
        }
        let sv = views.child_mut("sheetView").expect("sheetView");
        sv.children.retain(
            |n| !matches!(n, Node::El(e) if e.local() == "pane" || e.local() == "selection"),
        );
        // Once frozen the scrolling pane starts at the split.
        sv.remove("topLeftCell");
        let both = rows > 0 && cols > 0;
        let active = if both {
            "bottomRight"
        } else if rows > 0 {
            "bottomLeft"
        } else {
            "topRight"
        };
        let corner = format!("{}{}", col_to_letters(cols), rows + 1);
        let mut pane = El::new("pane");
        if cols > 0 {
            pane.set("xSplit", &cols.to_string());
        }
        if rows > 0 {
            pane.set("ySplit", &rows.to_string());
        }
        pane.set("topLeftCell", &corner);
        pane.set("activePane", active);
        pane.set("state", "frozen");
        let mut at = sv
            .children
            .iter()
            .position(|n| matches!(n, Node::El(e) if e.local() == "pivotSelection"))
            .unwrap_or(sv.children.len());
        sv.children.insert(at, Node::El(pane));
        at += 1;
        let panes: &[&str] = if both {
            &["topRight", "bottomLeft", "bottomRight"]
        } else {
            &[active]
        };
        for p in panes {
            let mut sel = El::new("selection").with_attr("pane", p);
            if *p == active {
                sel.set("activeCell", &corner);
                sel.set("sqref", &corner);
            }
            sv.children.insert(at, Node::El(sel));
            at += 1;
        }
        self.touch(part);
        Ok(())
    }
}

#[cfg(test)]
#[path = "freeze_tests.rs"]
mod tests;
