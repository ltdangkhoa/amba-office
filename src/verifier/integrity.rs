//! Reference integrity and leftover template text (TASK-460; reused by the TASK-418
//! deliverable guard): checks that hold for any docx/pptx, independent of the task.
//!
//! - docx: every paragraph / character / table style id used exists in `styles.xml` with
//!   the right type; every `w:numId` used exists in `numbering.xml` and every `w:num` points
//!   at an existing `w:abstractNum`;
//! - pptx: every listed slide has exactly one layout, every layout one master, the master is
//!   listed in `presentation.xml` and lists the layout; slide ids are unique and ≥ 256;
//! - leftover prompt text ("Click to add title", "[Company Name]", Common Paper blanks …),
//!   from a default list plus task-specific extras.
//!
//! The verifier reports only issues the output introduced (like package issues).

use std::collections::{BTreeMap, BTreeSet};

use crate::verifier::package::{rels_path, resolve_target};
use crate::verifier::xml::{self, El};

type Parts = BTreeMap<String, Vec<u8>>;

/// Prompt text that must never reach a deliverable. Matched case-insensitively after
/// collapsing whitespace and the space after an opening bracket ("[ Fill in" = "[fill in").
pub const DEFAULT_PROMPTS: [&str; 18] = [
    "Click to add title",
    "Click to add text",
    "Click to add subtitle",
    "Click to add notes",
    "Click icon to add",
    "Click to edit Master",
    "Edit Master text styles",
    "[Company Name]",
    "[Company Address]",
    "[Fill in",
    "[enter ",
    "[choose 1:",
    "[official company name]",
    "[Insert ",
    "(insert ",
    "[Drafting note",
    "Lorem ipsum",
    "[Date]",
];

pub fn norm_prompt(s: &str) -> String {
    let mut out = String::new();
    let mut last_space = false;
    for c in s.chars() {
        let c = if c.is_whitespace() { ' ' } else { c };
        if c == ' ' && (last_space || out.ends_with('[') || out.ends_with('(')) {
            continue;
        }
        last_space = c == ' ';
        out.extend(c.to_lowercase());
    }
    out
}

/// Leftover prompts found in `texts`: (prompt, text excerpt).
pub fn leftover_prompts(texts: &[String], extra: &[String], ignore: &[String]) -> Vec<String> {
    let prompts: Vec<String> = DEFAULT_PROMPTS
        .iter()
        .map(|s| s.to_string())
        .chain(extra.iter().cloned())
        .map(|p| norm_prompt(&p))
        .collect();
    let ignore: Vec<String> = ignore.iter().map(|p| norm_prompt(p)).collect();
    let mut out = vec![];
    for t in texts {
        let mut n = norm_prompt(t);
        for i in &ignore {
            n = n.replace(i.as_str(), "");
        }
        for p in &prompts {
            let p = p.trim_end();
            if !p.is_empty() && n.contains(p) {
                out.push(format!(
                    "{p:?} in {:?}",
                    t.chars().take(80).collect::<String>()
                ));
            }
        }
    }
    out
}

fn val<'a>(e: &'a El, name: &str) -> Option<&'a str> {
    e.attrs
        .iter()
        .find(|(k, _)| xml::local(k) == name)
        .map(|(_, v)| v.as_str())
}

fn rels(parts: &Parts, part: &str) -> Vec<(String, String, String)> {
    let Some(d) = parts.get(&rels_path(part)).and_then(|b| xml::parse(b).ok()) else {
        return vec![];
    };
    d.root
        .els()
        .filter(|r| r.get("TargetMode") != Some("External"))
        .map(|r| {
            (
                r.get("Id").unwrap_or("").to_string(),
                r.get("Type")
                    .unwrap_or("")
                    .rsplit('/')
                    .next()
                    .unwrap_or("")
                    .to_string(),
                resolve_target(part, r.get("Target").unwrap_or("")),
            )
        })
        .collect()
}

pub fn docx_issues(parts: &Parts) -> Vec<String> {
    docx_issues_parsed(parts, None)
}

/// [`docx_issues`] with `word/document.xml` already parsed as `document` (saves a second
/// parse of the largest part when the caller holds it).
pub fn docx_issues_parsed(parts: &Parts, document: Option<&xml::Doc>) -> Vec<String> {
    let mut issues = BTreeSet::new();
    let mut styles: BTreeMap<String, String> = BTreeMap::new();
    if let Some(d) = parts
        .get("word/styles.xml")
        .and_then(|b| xml::parse(b).ok())
    {
        for s in d.root.els().filter(|e| e.local() == "style") {
            styles.insert(
                val(s, "styleId").unwrap_or("").to_string(),
                val(s, "type").unwrap_or("paragraph").to_string(),
            );
        }
    }
    let mut nums = BTreeSet::new();
    if let Some(d) = parts
        .get("word/numbering.xml")
        .and_then(|b| xml::parse(b).ok())
    {
        let abs: BTreeSet<String> = d
            .root
            .els()
            .filter(|e| e.local() == "abstractNum")
            .filter_map(|e| val(e, "abstractNumId").map(String::from))
            .collect();
        for n in d.root.els().filter(|e| e.local() == "num") {
            let id = val(n, "numId").unwrap_or("").to_string();
            match n.child("abstractNumId").and_then(|a| val(a, "val")) {
                Some(a) if abs.contains(a) => {}
                a => {
                    issues.insert(format!(
                        "numbering: num {id} points at missing abstractNum {}",
                        a.unwrap_or("?")
                    ));
                }
            }
            nums.insert(id);
        }
    }
    let mut targets: Vec<String> = parts
        .keys()
        .filter(|k| {
            k.as_str() == "word/document.xml"
                || ((k.starts_with("word/header") || k.starts_with("word/footer"))
                    && k.ends_with(".xml"))
                || matches!(
                    k.as_str(),
                    "word/footnotes.xml"
                        | "word/endnotes.xml"
                        | "word/comments.xml"
                        | "word/styles.xml"
                )
        })
        .cloned()
        .collect();
    targets.sort();
    for part in targets {
        let parsed;
        let d = match document {
            Some(d) if part == "word/document.xml" => d,
            _ => match parts.get(&part).and_then(|b| xml::parse(b).ok()) {
                Some(d) => {
                    parsed = d;
                    &parsed
                }
                None => continue,
            },
        };
        d.root.walk(&mut |e| {
            let want = match e.local() {
                "pStyle" => "paragraph",
                "rStyle" => "character",
                "tblStyle" => "table",
                "numId" => {
                    if let Some(v) = val(e, "val").filter(|v| *v != "0") {
                        if !nums.contains(v) {
                            issues.insert(format!(
                                "{part}: numbering id {v} not defined in numbering.xml"
                            ));
                        }
                    }
                    return;
                }
                _ => return,
            };
            if part == "word/styles.xml" {
                return; // style definitions reference other styles by basedOn/link, not by pStyle
            }
            let Some(id) = val(e, "val") else { return };
            match styles.get(id) {
                Some(t) if t == want => {}
                Some(t) => {
                    issues.insert(format!("{part}: {want} style {id:?} is a {t} style"));
                }
                None => {
                    issues.insert(format!(
                        "{part}: {want} style {id:?} not defined in styles.xml"
                    ));
                }
            }
        });
    }
    issues.into_iter().collect()
}

pub fn pptx_issues(parts: &Parts) -> Vec<String> {
    let mut issues = vec![];
    let Some(pres) = parts
        .get("ppt/presentation.xml")
        .and_then(|b| xml::parse(b).ok())
    else {
        return vec!["presentation.xml missing or unreadable".into()];
    };
    let prels: BTreeMap<String, String> = rels(parts, "ppt/presentation.xml")
        .into_iter()
        .map(|(id, _, t)| (id, t))
        .collect();
    let rid = |e: &El| {
        e.attrs
            .iter()
            .find(|(k, _)| k.contains(':') && xml::local(k) == "id")
            .map(|(_, v)| v.clone())
    };
    let masters: BTreeSet<String> = pres
        .root
        .child("sldMasterIdLst")
        .map(|l| {
            l.els()
                .filter_map(|e| rid(e).and_then(|r| prels.get(&r).cloned()))
                .collect()
        })
        .unwrap_or_default();
    let mut seen = BTreeSet::new();
    for s in pres
        .root
        .child("sldIdLst")
        .map(|l| l.els().cloned().collect::<Vec<_>>())
        .unwrap_or_default()
    {
        let id = s.get("id").unwrap_or("");
        if id.parse::<u64>().map(|n| n < 256).unwrap_or(true) || !seen.insert(id.to_string()) {
            issues.push(format!("slide id {id:?} invalid or duplicated"));
        }
        let Some(part) = rid(&s).and_then(|r| prels.get(&r).cloned()) else {
            issues.push(format!("slide id {id} has no relationship"));
            continue;
        };
        let layouts: Vec<String> = rels(parts, &part)
            .into_iter()
            .filter(|(_, t, _)| t == "slideLayout")
            .map(|(_, _, p)| p)
            .collect();
        if layouts.len() != 1 {
            issues.push(format!(
                "{part}: {} slide layout relationships (expected 1)",
                layouts.len()
            ));
        }
        for l in layouts {
            let ms: Vec<String> = rels(parts, &l)
                .into_iter()
                .filter(|(_, t, _)| t == "slideMaster")
                .map(|(_, _, p)| p)
                .collect();
            match ms.as_slice() {
                [m] if masters.contains(m) => {
                    let listed = parts.get(m).and_then(|b| xml::parse(b).ok()).map(|d| {
                        let mrels: BTreeMap<String, String> = rels(parts, m)
                            .into_iter()
                            .map(|(id, _, t)| (id, t))
                            .collect();
                        d.root
                            .child("sldLayoutIdLst")
                            .map(|x| {
                                x.els()
                                    .any(|e| rid(e).and_then(|r| mrels.get(&r)) == Some(&l))
                            })
                            .unwrap_or(false)
                    });
                    if listed != Some(true) {
                        issues.push(format!("{l}: layout not listed in its master {m}"));
                    }
                }
                [m] => issues.push(format!("{l}: master {m} not listed in presentation.xml")),
                _ => issues.push(format!(
                    "{l}: {} slide master relationships (expected 1)",
                    ms.len()
                )),
            }
        }
    }
    issues.sort();
    issues.dedup();
    issues
}

/// Parts no relationship chain from the package root reaches (left behind by a deleted
/// slide, picture or chart — bloat, and content the user believes is gone).
pub fn orphan_parts(parts: &Parts) -> Vec<String> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut todo: Vec<String> = rels(parts, "").into_iter().map(|r| r.2).collect();
    // `rels("")` resolves against the root: `_rels/.rels`
    if todo.is_empty() {
        if let Some(d) = parts.get("_rels/.rels").and_then(|b| xml::parse(b).ok()) {
            todo = d
                .root
                .els()
                .filter(|r| r.get("TargetMode") != Some("External"))
                .map(|r| {
                    r.get("Target")
                        .unwrap_or("")
                        .trim_start_matches('/')
                        .to_string()
                })
                .collect();
        }
    }
    while let Some(p) = todo.pop() {
        if !seen.insert(p.clone()) {
            continue;
        }
        todo.extend(rels(parts, &p).into_iter().map(|r| r.2));
    }
    parts
        .keys()
        .filter(|k| {
            !k.ends_with('/')
                && !k.ends_with(".rels")
                && k.as_str() != "[Content_Types].xml"
                && !seen.contains(*k)
        })
        .cloned()
        .collect()
}

/// Main-part content type of a package ("…presentation.main+xml" vs "…template.main+xml").
pub fn main_content_type(parts: &Parts, main_part: &str) -> Option<String> {
    let ct = xml::parse(parts.get("[Content_Types].xml")?).ok()?;
    let found = ct
        .root
        .els()
        .find(|e| {
            e.local() == "Override"
                && e.get("PartName").map(|p| p.trim_start_matches('/')) == Some(main_part)
        })
        .and_then(|e| e.get("ContentType").map(String::from));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompts_match_loosely() {
        let t = vec![
            "[ Fill in payment terms, e.g., 30 days ]".to_string(),
            "Click to add Title".to_string(),
            "fine".to_string(),
        ];
        let l = leftover_prompts(&t, &[], &[]);
        assert_eq!(l.len(), 2, "{l:?}");
        assert!(leftover_prompts(
            &t,
            &[],
            &[
                "[ Fill in payment terms".into(),
                "click to add title".into()
            ]
        )
        .is_empty());
        assert_eq!(
            leftover_prompts(&["Logo".into()], &["Logo".into()], &[]).len(),
            1
        );
    }

    #[test]
    fn docx_style_and_numbering_refs() {
        let mut p = Parts::new();
        p.insert(
            "word/styles.xml".into(),
            br#"<w:styles xmlns:w="w"><w:style w:type="paragraph" w:styleId="Normal"/><w:style w:type="character" w:styleId="Strong"/></w:styles>"#.to_vec(),
        );
        p.insert(
            "word/numbering.xml".into(),
            br#"<w:numbering xmlns:w="w"><w:abstractNum w:abstractNumId="0"/><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="9"/></w:num></w:numbering>"#.to_vec(),
        );
        p.insert(
            "word/document.xml".into(),
            br#"<w:document xmlns:w="w"><w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/><w:numPr><w:numId w:val="7"/></w:numPr></w:pPr><w:r><w:rPr><w:rStyle w:val="Normal"/></w:rPr></w:r></w:p></w:body></w:document>"#.to_vec(),
        );
        let i = docx_issues(&p);
        assert_eq!(i.len(), 4, "{i:?}");
    }
}
