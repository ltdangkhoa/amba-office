//! Add, rename, delete and copy worksheets (formula fix-up through `structure`).

use std::collections::{BTreeMap, BTreeSet};

use crate::verifier::package::rels_path;
use crate::verifier::refs::{referenced_sheets, RefEdit};
use crate::verifier::xml::{self, El, Node};

use super::{sheet_key, EResult, Workbook, NS_MAIN, NS_REL, WORKBOOK};

const CT_WORKSHEET: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
const APP_XML: &str = "docProps/app.xml";

/// `name` without the characters a file cannot hold (control characters; U+000B and U+000C become a
/// space). A new name is cleaned before anything uses it, so that every part that names the sheet
/// says the same; the operations do it themselves.
pub fn clean_sheet_name(name: &str) -> String {
    crate::xml_chars::clean(name).into_owned()
}

/// Checks Excel's sheet-name rules: 1–31 characters, none of `[ ] : * ? / \`, no leading
/// or trailing `'`, and not `History`. It checks the name as [`clean_sheet_name`] makes it.
pub fn validate_sheet_name(name: &str) -> EResult<()> {
    let name = &clean_sheet_name(name);
    if name.trim().is_empty() || name.chars().count() > 31 {
        return Err(format!("sheet name '{name}' must be 1–31 characters"));
    }
    if let Some(c) = name
        .chars()
        .find(|c| matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\'))
    {
        return Err(format!(
            "sheet name '{name}' contains '{c}' (not allowed: [ ] : * ? / \\)"
        ));
    }
    if name.starts_with('\'') || name.ends_with('\'') || name.eq_ignore_ascii_case("history") {
        return Err(format!("sheet name '{name}' is not allowed"));
    }
    Ok(())
}

/// Same directory, new file name (`../drawings/drawing1.xml` → `../drawings/drawing4.xml`).
fn retarget(target_rel: &str, new_part: &str) -> String {
    let file = new_part.rsplit('/').next().unwrap_or(new_part);
    match target_rel.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/{file}"),
        None => file.to_string(),
    }
}

impl Workbook {
    fn ensure_new_name(&mut self, name: &str) -> EResult<()> {
        validate_sheet_name(name)?;
        let low = name.to_lowercase();
        if self.sheets()?.iter().any(|s| s.name.to_lowercase() == low) {
            return Err(format!("a sheet named '{name}' already exists"));
        }
        Ok(())
    }

    fn append_sheet_entry(&mut self, name: &str, rid: &str) -> EResult<()> {
        let rprefix = self.r_prefix(WORKBOOK)?;
        let d = self.doc(WORKBOOK)?;
        let sheets = d
            .root
            .child_mut("sheets")
            .ok_or("workbook has no <sheets>")?;
        let next_id = sheets
            .els()
            .filter_map(|s| s.get("sheetId").and_then(|v| v.parse::<u32>().ok()))
            .max()
            .unwrap_or(0)
            + 1;
        sheets.children.push(Node::El(
            El::new("sheet")
                .with_attr("name", name)
                .with_attr("sheetId", &next_id.to_string())
                .with_attr(&format!("{rprefix}:id"), rid),
        ));
        self.touch(WORKBOOK);
        Ok(())
    }

    /// Appends an empty worksheet; returns its part name.
    pub fn add_sheet(&mut self, name: &str) -> EResult<String> {
        let name = &clean_sheet_name(name);
        self.ensure_new_name(name)?;
        let (i, part) = self.next_part("xl/worksheets/sheet", ".xml");
        let ws = El::new("worksheet")
            .with_attr("xmlns", NS_MAIN)
            .with_attr("xmlns:r", NS_REL)
            .with_child(El::new("dimension").with_attr("ref", "A1"))
            .with_child(
                El::new("sheetViews")
                    .with_child(El::new("sheetView").with_attr("workbookViewId", "0")),
            )
            .with_child(El::new("sheetFormatPr").with_attr("defaultRowHeight", "15"))
            .with_child(El::new("sheetData"))
            .with_child(
                El::new("pageMargins")
                    .with_attr("left", "0.7")
                    .with_attr("right", "0.7")
                    .with_attr("top", "0.75")
                    .with_attr("bottom", "0.75")
                    .with_attr("header", "0.3")
                    .with_attr("footer", "0.3"),
            );
        self.put_new(&part, ws);
        let rid = self.add_rel(WORKBOOK, "worksheet", &format!("worksheets/sheet{i}.xml"))?;
        self.add_content_type(&part, CT_WORKSHEET)?;
        self.append_sheet_entry(name, &rid)?;
        Ok(part)
    }

    /// Renames sheet `from` (resolved like [`Workbook::sheet`]) to `to` and rewrites every
    /// reference to it. Errors when `to` is invalid or already taken.
    pub fn rename_sheet(&mut self, from: &str, to: &str) -> EResult<()> {
        let from = self.sheet(from)?.name;
        let to = clean_sheet_name(to);
        let to = to.as_str();
        if from == to {
            return Ok(());
        }
        if from.to_lowercase() != to.to_lowercase() {
            self.ensure_new_name(to)?;
        } else {
            validate_sheet_name(to)?;
        }
        let d = self.doc(WORKBOOK)?;
        let s = d
            .root
            .child_mut("sheets")
            .ok_or("no sheets")?
            .els_mut()
            .find(|s| s.get("name") == Some(from.as_str()))
            .ok_or("no such sheet")?;
        s.set("name", to);
        self.touch(WORKBOOK);
        self.rewrite_references(&RefEdit::Rename {
            from: from.clone(),
            to: to.into(),
        })?;
        self.formulas_changed = true;
        if self.has_part(APP_XML) {
            let d = self.doc(APP_XML)?;
            let mut changed = false;
            d.root.walk_mut(&mut |e| {
                if e.local() == "lpstr" && e.text() == from {
                    e.set_text(to);
                    changed = true;
                }
            });
            if changed {
                self.touch(APP_XML);
            }
        }
        Ok(())
    }

    fn sheet_objects(&mut self, part: &str) -> EResult<Vec<String>> {
        Ok(self
            .rels_of(part)?
            .into_iter()
            .filter(|r| matches!(r.kind.as_str(), "table" | "pivotTable"))
            .map(|r| r.kind)
            .collect())
    }

    /// Deletes a worksheet and the parts only it uses. References to it become `#REF!`
    /// (refused unless `allow_ref_errors`). Sheets holding Excel tables or pivot tables,
    /// or feeding a pivot cache, are refused.
    pub fn delete_sheet(&mut self, name: &str, allow_ref_errors: bool) -> EResult<()> {
        let info = self.sheet(name)?;
        let all = self.sheets()?;
        if all
            .iter()
            .filter(|s| !s.hidden && s.name != info.name)
            .count()
            == 0
        {
            return Err("cannot delete the only visible sheet".into());
        }
        if let Some(kind) = self.sheet_objects(&info.part)?.first() {
            return Err(format!(
                "sheet '{}' contains a {kind}; deleting it is not supported",
                info.name
            ));
        }
        for rel in self
            .rels_of(WORKBOOK)?
            .into_iter()
            .filter(|r| r.kind == "pivotCacheDefinition")
        {
            let fed = self
                .doc(&rel.target)?
                .root
                .find_all("worksheetSource")
                .iter()
                .any(|w| w.get("sheet") == Some(info.name.as_str()));
            if fed {
                return Err(format!(
                    "sheet '{}' is the source of a pivot table; deleting it is not supported",
                    info.name
                ));
            }
        }
        let index = all.iter().position(|s| s.name == info.name).unwrap_or(0);
        let before = if allow_ref_errors {
            0
        } else {
            self.ref_error_count()?
        };
        // Remove the sheet entry first so the rewrite and the census skip it.
        let d = self.doc(WORKBOOK)?;
        // The defined names that are local to the sheet or stand for cells on it.
        let mut lost = Vec::new();
        if let Some(sh) = d.root.child_mut("sheets") {
            sh.children
                .retain(|n| !matches!(n, Node::El(e) if e.get("name") == Some(info.name.as_str())));
        }
        if let Some(dn) = d.root.child_mut("definedNames") {
            dn.children.retain_mut(|n| {
                let Node::El(e) = n else { return true };
                let local = e.get("localSheetId").and_then(|v| v.parse::<usize>().ok());
                let of_sheet = |s: &String| sheet_key(s) == sheet_key(&info.name);
                if local == Some(index) || referenced_sheets(&e.text()).iter().any(of_sheet) {
                    lost.extend(e.get("name").map(String::from));
                }
                match local {
                    Some(i) if i == index => false,
                    Some(i) if i > index => {
                        e.set("localSheetId", &(i - 1).to_string());
                        true
                    }
                    _ => true,
                }
            });
        }
        d.root.children.retain(|n| !matches!(n, Node::El(e) if e.local() == "definedNames" && e.els().next().is_none()));
        let remaining = all.len() - 1;
        d.root.walk_mut(&mut |e| {
            if e.local() == "workbookView" {
                for a in ["activeTab", "firstSheet"] {
                    if let Some(v) = e.get(a).and_then(|v| v.parse::<usize>().ok()) {
                        let nv = if v > index {
                            v - 1
                        } else {
                            v.min(remaining.saturating_sub(1))
                        };
                        e.set(a, &nv.to_string());
                    }
                }
            }
        });
        self.touch(WORKBOOK);
        for name in lost {
            self.name_changed(&name);
        }
        self.rewrite_references(&RefEdit::DeleteSheet {
            name: info.name.clone(),
        })?;
        self.formulas_changed = true;
        if !allow_ref_errors {
            let after = self.ref_error_count()?;
            if after > before {
                return Err(format!(
                    "deleting '{}' would turn {} formula(s) into #REF! errors; fix the formulas that reference it first, or repeat with allow_ref_errors: true",
                    info.name,
                    after - before
                ));
            }
        }
        self.remove_rel(WORKBOOK, &info.rid)?;
        self.remove_exclusive_parts(&info.part)?;
        self.app_xml_remove_title(&info.name)?;
        Ok(())
    }

    /// Removes `root` and every part reachable from it that no other part references.
    fn remove_exclusive_parts(&mut self, root: &str) -> EResult<()> {
        let mut refs_to: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for p in self
            .part_names()
            .into_iter()
            .filter(|p| !p.ends_with(".rels"))
        {
            for r in self.rels_of(&p)?.into_iter().filter(|r| !r.external) {
                refs_to.entry(r.target).or_default().insert(p.clone());
            }
        }
        let mut gone: BTreeSet<String> = BTreeSet::from([root.to_string()]);
        let mut queue = vec![root.to_string()];
        while let Some(p) = queue.pop() {
            for r in self.rels_of(&p)?.into_iter().filter(|r| !r.external) {
                if gone.contains(&r.target) {
                    continue;
                }
                if refs_to
                    .get(&r.target)
                    .is_some_and(|srcs| srcs.iter().all(|s| gone.contains(s)))
                {
                    gone.insert(r.target.clone());
                    queue.push(r.target);
                }
            }
        }
        for p in gone {
            if self.has_part(&p) {
                self.remove_part(&p)?;
            }
        }
        Ok(())
    }

    fn app_xml_remove_title(&mut self, name: &str) -> EResult<()> {
        if !self.has_part(APP_XML) {
            return Ok(());
        }
        let d = self.doc(APP_XML)?;
        let mut removed = false;
        if let Some(v) = d
            .root
            .child_mut("TitlesOfParts")
            .and_then(|t| t.child_mut("vector"))
        {
            let before = v.els().count();
            v.children
                .retain(|n| !matches!(n, Node::El(e) if e.local() == "lpstr" && e.text() == name));
            let after = v.els().count();
            removed = after < before;
            v.set("size", &after.to_string());
        }
        if removed {
            if let Some(v) = d
                .root
                .child_mut("HeadingPairs")
                .and_then(|t| t.child_mut("vector"))
            {
                let items: Vec<&mut El> = v.els_mut().collect();
                let mut pairs = items.into_iter();
                while let Some(label) = pairs.next() {
                    let is_ws = label.find_all("lpstr").first().map(|t| t.text())
                        == Some("Worksheets".into());
                    if let Some(count) = pairs.next() {
                        if is_ws {
                            count.walk_mut(&mut |e| {
                                if e.local() == "i4" {
                                    let n: i64 = e.text().parse().unwrap_or(1);
                                    e.set_text(&(n - 1).max(0).to_string());
                                }
                            });
                        }
                    }
                }
            }
            self.touch(APP_XML);
        }
        Ok(())
    }

    /// Copies a worksheet (cells, formats, layout, conditional formats, validation,
    /// drawings with charts and pictures, comments) to a new sheet at the end. Charts of
    /// the copy point at the copy. Sheets with Excel tables or pivot tables are refused.
    pub fn copy_sheet(&mut self, from: &str, new_name: &str) -> EResult<String> {
        let new_name = &clean_sheet_name(new_name);
        let src = self.sheet(from)?;
        let src_part = self.sheet_part(&src.name)?;
        self.ensure_new_name(new_name)?;
        if let Some(kind) = self.sheet_objects(&src_part)?.first() {
            return Err(format!(
                "sheet '{}' contains a {kind}; copying it is not supported",
                src.name
            ));
        }
        let (i, part) = self.next_part("xl/worksheets/sheet", ".xml");
        let mut doc = xml::parse(&self.read_raw(&src_part)?)?;
        doc.root.walk_mut(&mut |e| {
            if e.local() == "sheetView" {
                e.remove("tabSelected");
            }
        });
        self.put_new(&part, doc.root);
        self.add_content_type(&part, CT_WORKSHEET)?;
        let rename = RefEdit::Rename {
            from: src.name.clone(),
            to: new_name.to_string(),
        };
        self.copy_rels(&src_part, &part, &rename)?;
        let rid = self.add_rel(WORKBOOK, "worksheet", &format!("worksheets/sheet{i}.xml"))?;
        self.append_sheet_entry(new_name, &rid)?;
        // Sheet-scoped names (print area, print titles) follow the copy.
        let index = self
            .sheets()?
            .iter()
            .position(|s| s.name == src.name)
            .unwrap_or(0);
        let new_index = self.sheets()?.len() - 1;
        let d = self.doc(WORKBOOK)?;
        if let Some(dn) = d.root.child_mut("definedNames") {
            let copies: Vec<El> = dn
                .els()
                .filter(|e| {
                    e.get("localSheetId").and_then(|v| v.parse::<usize>().ok()) == Some(index)
                })
                .map(|e| {
                    let mut c = e.clone();
                    c.set("localSheetId", &new_index.to_string());
                    c.set_text(&crate::verifier::refs::edit_formula(
                        &e.text(),
                        &rename,
                        None,
                    ));
                    c
                })
                .collect();
            dn.children.extend(copies.into_iter().map(Node::El));
        }
        self.touch(WORKBOOK);
        self.formulas_changed = true;
        Ok(part)
    }

    /// Writes `dst`'s relationships as a copy of `src`'s: drawings, charts, comments, VML
    /// and printer settings are duplicated (charts re-pointed by `rename`), media shared.
    fn copy_rels(&mut self, src: &str, dst: &str, rename: &RefEdit) -> EResult<()> {
        let rp = rels_path(src);
        if !self.has_part(&rp) {
            return Ok(());
        }
        let mut rels = xml::parse(&self.read_raw(&rp)?)?;
        for r in rels.root.els_mut() {
            if r.get("TargetMode") == Some("External") {
                continue;
            }
            let kind = r
                .get("Type")
                .unwrap_or("")
                .rsplit('/')
                .next()
                .unwrap_or("")
                .to_string();
            let target_rel = r.get("Target").unwrap_or("").to_string();
            let target = crate::verifier::package::resolve_target(src, &target_rel);
            if !matches!(
                kind.as_str(),
                "drawing"
                    | "chart"
                    | "comments"
                    | "vmlDrawing"
                    | "printerSettings"
                    | "chartStyle"
                    | "chartColorStyle"
            ) {
                continue;
            }
            let (prefix, suffix) = split_numbered(&target);
            let (_, new_part) = self.next_part(&prefix, &suffix);
            let bytes = self.read_raw(&target)?;
            if kind == "printerSettings" {
                self.put_raw(&new_part, bytes);
            } else {
                let mut d = xml::parse(&bytes)?;
                if kind == "chart" {
                    d.root.walk_mut(&mut |e| {
                        if e.local() == "f" {
                            e.set_text(&crate::verifier::refs::edit_formula(
                                &e.text(),
                                rename,
                                None,
                            ));
                        }
                    });
                }
                if matches!(kind.as_str(), "drawing" | "vmlDrawing") {
                    let own = |t: &str| crate::verifier::refs::edit_formula(t, rename, None);
                    super::linked::rewrite(&mut d.root, &own);
                }
                self.docs.insert(new_part.clone(), d);
                self.touch(&new_part);
            }
            if let Some(ct) = self.content_type_of(&target)? {
                let has_default = {
                    let ext = new_part
                        .rsplit('.')
                        .next()
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    let d = self.doc(super::CONTENT_TYPES)?;
                    d.root.els().any(|e| {
                        e.local() == "Default"
                            && e.get("Extension").map(|x| x.to_ascii_lowercase())
                                == Some(ext.clone())
                            && e.get("ContentType") == Some(ct.as_str())
                    })
                };
                if !has_default {
                    self.add_content_type(&new_part, &ct)?;
                }
            }
            self.copy_rels(&target, &new_part, rename)?;
            r.set("Target", &retarget(&target_rel, &new_part));
        }
        self.docs.insert(rels_path(dst), rels);
        self.touch(&rels_path(dst));
        Ok(())
    }
}

/// `xl/drawings/drawing12.xml` → (`xl/drawings/drawing`, `.xml`).
fn split_numbered(part: &str) -> (String, String) {
    let (stem, ext) = part
        .rsplit_once('.')
        .map(|(a, b)| (a.to_string(), format!(".{b}")))
        .unwrap_or((part.to_string(), String::new()));
    let base = stem
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .to_string();
    (base, ext)
}
