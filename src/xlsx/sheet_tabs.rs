//! The sheet tab bar's own edits (TASK-873): move a sheet to another position, hide or
//! unhide it, and set or clear its tab colour. Everything that addresses sheets by position
//! follows a move: sheet-local defined names (`localSheetId`: print titles and areas, filter
//! ranges), the workbook view's `activeTab` and `firstSheet`, and the sheet titles of
//! `docProps/app.xml`. Formulas, charts and pivot caches address sheets by name and need no
//! change. A sheet is only ever hidden as `hidden`, never `veryHidden`.

use crate::verifier::xml::{El, Node};

use super::{EResult, Workbook, WORKBOOK};

const APP_XML: &str = "docProps/app.xml";

/// How many formulas, defined names and chart series of the other sheets deleting sheet
/// `name` of the workbook `bytes` would turn into `#REF!` (the delete's confirm names it).
/// Errors with the engine's reason when the delete would be refused.
pub fn ref_errors_if_deleted(bytes: Vec<u8>, name: &str) -> EResult<usize> {
    let mut wb = Workbook::open(bytes)?;
    let info = wb.sheet(name)?;
    let before = wb.ref_error_count()?;
    let own = if info.part.is_empty() || !wb.has_part(&info.part) {
        0
    } else {
        super::shared::expanded_formulas(&wb.doc(&info.part)?.root)
            .values()
            .filter(|f| f.contains(crate::verifier::refs::REF_ERR))
            .count()
    };
    wb.delete_sheet(&info.name, true)?;
    Ok(wb
        .ref_error_count()?
        .saturating_sub(before.saturating_sub(own)))
}

/// Checks a tab colour `RRGGBB` (or `#RRGGBB`) and returns it as Excel's `FFRRGGBB`.
pub fn tab_color_argb(rgb: &str) -> EResult<String> {
    let hex = rgb.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("tab colour '{rgb}' must be RRGGBB"));
    }
    Ok(format!("FF{}", hex.to_ascii_uppercase()))
}

impl Workbook {
    /// The `<sheet>` entries of the workbook in tab order.
    fn sheet_entries(&mut self) -> EResult<&mut El> {
        self.doc(WORKBOOK)?
            .root
            .child_mut("sheets")
            .ok_or_else(|| "workbook has no <sheets>".to_string())
    }

    /// Moves sheet `name` to 0-based position `to` (clamped to the last position).
    pub fn move_sheet(&mut self, name: &str, to: usize) -> EResult<()> {
        let all = self.sheets()?;
        let name = self.sheet(name)?.name;
        let from = all
            .iter()
            .position(|s| s.name == name)
            .ok_or("no such sheet")?;
        let to = to.min(all.len() - 1);
        if from == to {
            return Ok(());
        }
        // new_of[old index] = new index.
        let mut order: Vec<usize> = (0..all.len()).collect();
        let moved = order.remove(from);
        order.insert(to, moved);
        let mut new_of = vec![0; all.len()];
        for (new, &old) in order.iter().enumerate() {
            new_of[old] = new;
        }
        let entries = self.sheet_entries()?;
        let mut els: Vec<El> = entries
            .children
            .drain(..)
            .filter_map(|n| match n {
                Node::El(e) => Some(e),
                _ => None,
            })
            .collect();
        let e = els.remove(from);
        els.insert(to, e);
        entries.children = els.into_iter().map(Node::El).collect();
        let remap = |v: Option<&str>| {
            v.and_then(|v| v.parse::<usize>().ok())
                .and_then(|i| new_of.get(i).copied())
        };
        let d = self.doc(WORKBOOK)?;
        if let Some(dn) = d.root.child_mut("definedNames") {
            for e in dn.els_mut() {
                if let Some(i) = remap(e.get("localSheetId")) {
                    e.set("localSheetId", &i.to_string());
                }
            }
        }
        d.root.walk_mut(&mut |e| {
            if e.local() == "workbookView" {
                for a in ["activeTab", "firstSheet"] {
                    if let Some(i) = remap(e.get(a)) {
                        e.set(a, &i.to_string());
                    }
                }
            }
        });
        self.touch(WORKBOOK);
        let names: Vec<String> = all.iter().map(|s| s.name.clone()).collect();
        let reordered: Vec<String> = order.iter().map(|&i| names[i].clone()).collect();
        self.app_xml_reorder_titles(&names, &reordered)
    }

    /// Puts the worksheet titles of `docProps/app.xml` in the new tab order when they are
    /// listed there in the old one; leaves the part alone otherwise.
    fn app_xml_reorder_titles(&mut self, old: &[String], new: &[String]) -> EResult<()> {
        if !self.has_part(APP_XML) {
            return Ok(());
        }
        let d = self.doc(APP_XML)?;
        let Some(v) = d
            .root
            .child_mut("TitlesOfParts")
            .and_then(|t| t.child_mut("vector"))
        else {
            return Ok(());
        };
        let mut items: Vec<&mut El> = v.els_mut().filter(|e| e.local() == "lpstr").collect();
        // The positions of the old titles, in order, each after the previous one.
        let mut at = Vec::with_capacity(old.len());
        let mut next = 0;
        for name in old {
            match (next..items.len()).find(|&i| items[i].text() == *name) {
                Some(i) => {
                    at.push(i);
                    next = i + 1;
                }
                None => return Ok(()),
            }
        }
        for (k, &i) in at.iter().enumerate() {
            items[i].set_text(&new[k]);
        }
        self.touch(APP_XML);
        Ok(())
    }

    /// Hides (`hidden`) or shows sheet `name`. Hiding the last visible sheet is refused; when
    /// the hidden sheet was the active tab, the next visible sheet becomes active. Showing
    /// also shows a `veryHidden` sheet; hiding never writes `veryHidden`.
    pub fn set_sheet_hidden(&mut self, name: &str, hidden: bool) -> EResult<()> {
        let all = self.sheets()?;
        let info = self.sheet(name)?;
        let index = all
            .iter()
            .position(|s| s.name == info.name)
            .ok_or("no such sheet")?;
        if info.hidden == hidden {
            return Ok(());
        }
        let entry = self
            .sheet_entries()?
            .els_mut()
            .nth(index)
            .ok_or("no such sheet")?;
        if !hidden {
            entry.remove("state");
            self.touch(WORKBOOK);
            return Ok(());
        }
        let visible: Vec<usize> = (0..all.len())
            .filter(|&i| i != index && !all[i].hidden)
            .collect();
        if visible.is_empty() {
            return Err("cannot hide the only visible sheet".into());
        }
        entry.set("state", "hidden");
        let next = visible
            .iter()
            .copied()
            .find(|&i| i > index)
            .or_else(|| visible.last().copied())
            .unwrap_or(0);
        let d = self.doc(WORKBOOK)?;
        let mut active_moved = false;
        d.root.walk_mut(&mut |e| {
            if e.local() == "workbookView" {
                let active = e
                    .get("activeTab")
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0);
                if active == index {
                    e.set("activeTab", &next.to_string());
                    active_moved = true;
                }
                let first = e.get("firstSheet").and_then(|v| v.parse::<usize>().ok());
                if first == Some(index) {
                    e.set("firstSheet", &next.min(index).to_string());
                }
            }
        });
        self.touch(WORKBOOK);
        self.set_tab_selected(&info.part, false)?;
        if active_moved {
            self.set_tab_selected(&all[next].part, true)?;
        }
        Ok(())
    }

    /// Sets or clears `tabSelected` on the sheet views of `part` (no-op without the part).
    fn set_tab_selected(&mut self, part: &str, on: bool) -> EResult<()> {
        if part.is_empty() || !self.has_part(part) {
            return Ok(());
        }
        let d = self.doc(part)?;
        let mut changed = false;
        d.root.walk_mut(&mut |e| {
            if e.local() == "sheetView" {
                let is = matches!(e.get("tabSelected"), Some("1") | Some("true"));
                if on && !is {
                    e.set("tabSelected", "1");
                    changed = true;
                } else if !on && e.get("tabSelected").is_some() {
                    e.remove("tabSelected");
                    changed = true;
                }
            }
        });
        if changed {
            self.touch(part);
        }
        Ok(())
    }

    /// Sets the tab colour of sheet `name` (`RRGGBB`), or clears it with `None`.
    pub fn set_tab_color(&mut self, name: &str, rgb: Option<&str>) -> EResult<()> {
        let info = self.sheet(name)?;
        if info.part.is_empty() || !self.has_part(&info.part) {
            return Err(format!("sheet '{}' has no part to colour", info.name));
        }
        let argb = rgb.map(tab_color_argb).transpose()?;
        let d = self.doc(&info.part)?;
        let root = &mut d.root;
        match argb {
            Some(argb) => {
                if root.child("sheetPr").is_none() {
                    root.children.insert(0, Node::El(El::new("sheetPr")));
                }
                let pr = root.child_mut("sheetPr").expect("sheetPr");
                pr.children
                    .retain(|n| !matches!(n, Node::El(e) if e.local() == "tabColor"));
                pr.children
                    .insert(0, Node::El(El::new("tabColor").with_attr("rgb", &argb)));
            }
            None => {
                let Some(pr) = root.child_mut("sheetPr") else {
                    return Ok(());
                };
                let before = pr.children.len();
                pr.children
                    .retain(|n| !matches!(n, Node::El(e) if e.local() == "tabColor"));
                if pr.children.len() == before {
                    return Ok(());
                }
                let empty = pr.els().next().is_none() && pr.attrs.is_empty();
                if empty {
                    root.children
                        .retain(|n| !matches!(n, Node::El(e) if e.local() == "sheetPr"));
                }
            }
        }
        self.touch(&info.part);
        Ok(())
    }
}
