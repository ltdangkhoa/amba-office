//! Another name for a defined name ([`super::ops::Op::RenameDefinedName`]): every formula that uses it follows,
//! as in Excel's name manager. Values stay as they are.

use std::collections::BTreeSet;

use super::names::{name_key, Renamed};
use super::scope::{EditScope, Obj};
use super::{sheet_key, EResult, Workbook, WORKBOOK};
use crate::verifier::refs;
use crate::verifier::xml::El;

/// Attributes of shapes and form controls that hold a formula.
const LINKED: [&str; 7] = [
    "textlink",
    "fmlaLink",
    "fmlaRange",
    "fmlaTxbx",
    "fmlaGroup",
    "linkedCell",
    "listFillRange",
];

impl Workbook {
    /// The `rename_defined_name` op.
    pub(super) fn rename_defined_name(
        &mut self,
        name: &str,
        to: &str,
        scope_sheet: Option<&str>,
        scope: &mut EditScope,
    ) -> EResult<()> {
        super::objects::validate_name(to)?;
        let own = |n: &str| n.to_ascii_lowercase().starts_with("_xlnm.");
        if own(name) || own(to) {
            return Err(format!("'{name}' is a name of the format itself"));
        }
        let sheets = self.sheets()?;
        let local = match scope_sheet {
            Some(s) => Some(self.sheet(s)?.name),
            None => None,
        };
        let is_on = |e: &El| -> Option<Option<String>> {
            match e.get("localSheetId") {
                None => Some(None),
                Some(i) => Some(Some(sheets.get(i.parse::<usize>().ok()?)?.name.clone())),
            }
        };
        let (from_key, to_key) = (name_key(name), name_key(to));
        let other_case = from_key == to_key;
        let doc = self.doc(WORKBOOK)?;
        let missing = || format!("no defined name '{name}'");
        let list = doc.root.child_mut("definedNames").ok_or_else(missing)?;
        let key_of = |e: &El| e.get("name").map(name_key);
        // On whichever sheet: a formula there would read the other one.
        if !other_case && list.els().any(|e| key_of(e).as_ref() == Some(&to_key)) {
            return Err(format!("the name '{to}' is taken"));
        }
        let hidden_on: BTreeSet<String> = match local {
            Some(_) => BTreeSet::new(),
            None => list
                .els()
                .filter(|e| key_of(e).as_ref() == Some(&from_key))
                .filter_map(|e| Some(sheet_key(&is_on(e)??)))
                .collect(),
        };
        let this = list
            .els_mut()
            .find(|e| key_of(e).as_ref() == Some(&from_key) && is_on(e) == Some(local.clone()))
            .ok_or_else(missing)?;
        let old = this.get("name").unwrap_or(name).to_string();
        let text = this.text().trim_start_matches('=').to_ascii_uppercase();
        let edit = Renamed {
            from: &old,
            to,
            local: local.as_deref(),
            hidden_on,
            called: text.trim_start_matches("_XLFN.").starts_with("LAMBDA("),
        };
        this.set("name", to);
        let full = |n: &str, on: Option<&str>| match on {
            Some(s) => format!("{s}!{n}"),
            None => n.to_string(),
        };
        scope.names.insert(full(&old, local.as_deref()));
        scope.names.insert(full(to, local.as_deref()));
        for e in list.els_mut() {
            let Some(on) = is_on(e) else { continue };
            if let Some(n) = edit.in_formula(&e.text(), on.as_deref()) {
                e.set_text(&n);
                let called = e.get("name").unwrap_or("").to_string();
                scope.names.insert(full(&called, on.as_deref()));
            }
        }
        self.touch(WORKBOOK);
        if !other_case && self.find_table(to).is_ok() {
            return Err(format!("the name '{to}' is taken by a table"));
        }
        for s in &sheets {
            if !s.part.is_empty() && self.has_part(&s.part) {
                self.rename_on_sheet(&s.name, &s.part, &edit, scope)?;
            }
        }
        for rel in self.rels_of(WORKBOOK)? {
            if rel.kind != "pivotCacheDefinition" || !self.has_part(&rel.target) {
                continue;
            }
            let mut changed = false;
            self.doc(&rel.target)?.root.walk_mut(&mut |e| {
                if e.local() == "worksheetSource" {
                    let on = e.get("sheet").map(String::from);
                    let source = e.get("name").map(String::from);
                    let new = source.and_then(|n| edit.in_formula(&n, on.as_deref()));
                    if let Some(n) = new {
                        e.set("name", &n);
                        changed = true;
                    }
                }
            });
            if changed {
                self.touch(&rel.target);
                scope.pivot_caches = true;
            }
        }
        Ok(())
    }

    fn rename_on_sheet(
        &mut self,
        sheet: &str,
        part: &str,
        edit: &Renamed<'_>,
        scope: &mut EditScope,
    ) -> EResult<()> {
        let own = Some(sheet);
        let doc = self.doc(part)?;
        let mut changed = false;
        // The groups of a shared formula that changed: each of their cells reads the new name.
        let mut groups = BTreeSet::new();
        if let Some(data) = doc.root.child_mut("sheetData") {
            for f in data.els_mut().flat_map(El::els_mut) {
                let at = f.get("r").and_then(refs::parse_cell);
                let (Some(at), Some(f)) = (at, f.child_mut("f")) else {
                    continue;
                };
                if let Some(n) = edit.in_formula(&f.text(), own) {
                    f.set_text(&n);
                    scope.rewritten_cell(sheet, at.row, at.col);
                    changed = true;
                    if f.get("t") == Some("shared") {
                        groups.extend(f.get("si").map(String::from));
                    }
                }
            }
            for c in data.els().flat_map(El::els).filter(|_| !groups.is_empty()) {
                let of = c.child("f").and_then(|f| f.get("si"));
                let at = c.get("r").and_then(refs::parse_cell);
                if let (Some(at), true) = (at, of.is_some_and(|si| groups.contains(si))) {
                    scope.rewritten_cell(sheet, at.row, at.col);
                }
            }
        }
        for e in doc.root.els_mut().filter(|e| e.local() != "sheetData") {
            if in_elements(e, edit, own) {
                changed = true;
                scope.object(sheet, Obj::CondFormats);
                scope.object(sheet, Obj::Validations);
            }
        }
        if changed {
            self.touch(part);
        }
        for rel in self.rels_of(part)? {
            if !self.has_part(&rel.target) {
                continue;
            }
            match &*rel.kind {
                "table" if in_elements(&mut self.doc(&rel.target)?.root, edit, own) => {
                    self.touch(&rel.target);
                    scope.object(sheet, Obj::Tables);
                }
                "ctrlProp" if in_elements(&mut self.doc(&rel.target)?.root, edit, own) => {
                    self.touch(&rel.target);
                }
                "drawing" => {
                    if in_elements(&mut self.doc(&rel.target)?.root, edit, own) {
                        self.touch(&rel.target);
                    }
                    for chart in self.rels_of(&rel.target)? {
                        if chart.kind.starts_with("chart")
                            && self.has_part(&chart.target)
                            && in_elements(&mut self.doc(&chart.target)?.root, edit, own)
                        {
                            self.touch(&chart.target);
                            scope.object(sheet, Obj::Charts);
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// The formulas in and under `e`, whichever part it is of; whether one changed.
fn in_elements(e: &mut El, edit: &Renamed<'_>, own: Option<&str>) -> bool {
    let mut changed = false;
    e.walk_mut(&mut |x| {
        let is_formula = matches!(
            x.local(),
            "f" | "formula"
                | "formula1"
                | "formula2"
                | "calculatedColumnFormula"
                | "totalsRowFormula"
        );
        if is_formula {
            if let Some(n) = edit.in_formula(&x.text(), own) {
                x.set_text(&n);
                changed = true;
            }
        }
        let place = (x.local() == "hyperlink").then_some("location");
        for attr in LINKED.into_iter().chain(place) {
            let new = x.get(attr).and_then(|t| edit.in_formula(t, own));
            if let Some(n) = new {
                x.set(attr, &n);
                changed = true;
            }
        }
    });
    changed
}

#[cfg(test)]
#[path = "rename_name_tests.rs"]
mod tests;
