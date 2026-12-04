//! Package-level validity checks that do not depend on the document format:
//! XML well-formedness of every XML part, `[Content_Types].xml` coverage and dangling
//! internal relationships. The verifier reports only issues that are new in the output
//! (issues already present in the original are notes, not failures).

use std::collections::{BTreeMap, BTreeSet};

use crate::verifier::package::resolve_target;
use crate::verifier::wellformed;
use crate::verifier::xml;

type Parts = BTreeMap<String, Vec<u8>>;

/// Source part of a relationships part (`xl/_rels/workbook.xml.rels` -> `xl/workbook.xml`,
/// `_rels/.rels` -> package root "").
pub fn rels_source(rels: &str) -> Option<String> {
    let (dir, file) = rels.rsplit_once("_rels/").unwrap_or(("", rels));
    let src = file.strip_suffix(".rels")?;
    Some(format!("{dir}{src}"))
}

pub fn package_issues(parts: &Parts) -> Vec<String> {
    let mut issues = Vec::new();
    for (name, bytes) in parts {
        if wellformed::is_xml_part(name) {
            if let Err(e) = wellformed::check(bytes) {
                issues.push(format!("ill-formed XML in {name}: {e}"));
            }
        }
    }
    issues.extend(structure_issues(parts));
    issues
}

/// Content-type coverage and relationship targets only (no per-part XML check): cheap on
/// large packages when only a few parts changed (the app's verification gate checks the
/// well-formedness of changed parts itself).
pub fn structure_issues(parts: &Parts) -> Vec<String> {
    let mut issues = Vec::new();
    // Content types
    match parts.get("[Content_Types].xml").map(|b| xml::parse(b)) {
        None => issues.push("[Content_Types].xml missing".into()),
        Some(Err(e)) => issues.push(format!("[Content_Types].xml unreadable: {e}")),
        Some(Ok(ct)) => {
            let mut defaults = BTreeSet::new();
            let mut overrides = BTreeSet::new();
            for e in ct.root.els() {
                match e.local() {
                    "Default" => {
                        defaults.insert(e.get("Extension").unwrap_or("").to_ascii_lowercase());
                    }
                    "Override" => {
                        overrides.insert(
                            e.get("PartName")
                                .unwrap_or("")
                                .trim_start_matches('/')
                                .to_string(),
                        );
                    }
                    _ => {}
                }
            }
            for name in parts.keys() {
                if name == "[Content_Types].xml" || name.ends_with('/') {
                    continue;
                }
                let ext = name
                    .rsplit_once('.')
                    .map(|(_, e)| e.to_ascii_lowercase())
                    .unwrap_or_default();
                if !overrides.contains(name) && !defaults.contains(&ext) {
                    issues.push(format!("no content type for part {name}"));
                }
            }
            for o in &overrides {
                if !parts.contains_key(o) {
                    issues.push(format!("content type override for missing part {o}"));
                }
            }
        }
    }
    // Relationships
    for (name, bytes) in parts {
        if !name.ends_with(".rels") {
            continue;
        }
        let Some(src) = rels_source(name) else {
            continue;
        };
        if !src.is_empty() && !parts.contains_key(&src) {
            issues.push(format!(
                "relationships part {name} has no source part {src}"
            ));
        }
        let Ok(d) = xml::parse(bytes) else { continue };
        for r in d.root.els() {
            if r.get("TargetMode") == Some("External") {
                continue;
            }
            let target = r.get("Target").unwrap_or("");
            let target = target.split('#').next().unwrap_or("");
            if target.is_empty() {
                continue;
            }
            let resolved = if src.is_empty() {
                target.trim_start_matches('/').to_string()
            } else {
                resolve_target(&src, target)
            };
            if !parts.contains_key(&resolved) {
                issues.push(format!(
                    "dangling relationship {} in {name} -> {resolved}",
                    r.get("Id").unwrap_or("?")
                ));
            }
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rels_source_paths() {
        assert_eq!(rels_source("_rels/.rels").as_deref(), Some(""));
        assert_eq!(
            rels_source("xl/_rels/workbook.xml.rels").as_deref(),
            Some("xl/workbook.xml")
        );
        assert_eq!(
            rels_source("xl/worksheets/_rels/sheet1.xml.rels").as_deref(),
            Some("xl/worksheets/sheet1.xml")
        );
    }

    #[test]
    fn detects_missing_content_type_and_dangling_rel() {
        let mut p = Parts::new();
        p.insert(
            "[Content_Types].xml".into(),
            br#"<Types xmlns="x"><Default Extension="xml" ContentType="application/xml"/><Default Extension="rels" ContentType="r"/></Types>"#.to_vec(),
        );
        p.insert(
            "_rels/.rels".into(),
            br#"<Relationships><Relationship Id="rId1" Target="xl/workbook.xml"/><Relationship Id="rId2" Target="docProps/app.xml"/></Relationships>"#.to_vec(),
        );
        p.insert("xl/workbook.xml".into(), b"<workbook/>".to_vec());
        p.insert("xl/media/image1.png".into(), vec![0x89]);
        let issues = package_issues(&p);
        assert!(
            issues
                .iter()
                .any(|i| i.contains("no content type for part xl/media/image1.png")),
            "{issues:?}"
        );
        assert!(
            issues
                .iter()
                .any(|i| i.contains("dangling relationship rId2")),
            "{issues:?}"
        );
        assert_eq!(issues.len(), 2, "{issues:?}");
    }
}
