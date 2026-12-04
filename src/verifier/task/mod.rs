//! Task-level verification: original + engine output + declarative task spec -> result.
//!
//! Status semantics (shared by every adapter):
//! - **PASS**  request done, nothing outside the requested scope changed, package valid;
//! - **LOSSY** request done, but something outside the scope changed or was dropped;
//! - **FAIL**  request not done / wrong, or the package is broken (ill-formed XML part,
//!   missing content type, dangling relationship, unreadable by an independent reader);
//! - **ERROR** the adapter produced no file (unsupported operation, crash);
//! - **N/A**   the adapter does not attempt this task.

mod docx;
mod docx_edits;
mod pptx;
mod pptx_deck;
mod xlsx;
mod xlsx_assert;
mod xlsx_cf;

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;

use crate::verifier::checks;
use crate::verifier::package::read_all;
use crate::verifier::xml;

#[derive(Serialize, Default, Clone, Debug)]
pub struct PartStats {
    pub total: usize,
    pub byte_identical: usize,
    pub semantic_equal: usize,
    pub changed: Vec<String>,
    pub removed: Vec<String>,
    pub added: Vec<String>,
}

#[derive(Serialize, Default, Clone, Debug)]
pub struct TaskResult {
    pub task: String,
    pub adapter: String,
    pub format: String,
    pub status: String,
    /// The request was not fulfilled (or the file is broken).
    pub expectation_failures: Vec<String>,
    /// Semantic changes outside the requested scope (cells, styles, objects, ...).
    pub fidelity_diffs: Vec<String>,
    /// Parts changed/removed/added that the task's `scope.parts` does not allow.
    pub out_of_scope_parts: Vec<String>,
    pub notes: Vec<String>,
    pub parts: PartStats,
    pub ms: Option<f64>,
    pub out_bytes: usize,
}

impl TaskResult {
    pub fn score(&self) -> f64 {
        status_score(&self.status)
    }
}

/// PASS = 1, LOSSY = 0.5 (request done but collateral damage), everything else 0.
pub fn status_score(status: &str) -> f64 {
    match status {
        "PASS" => 1.0,
        "LOSSY" => 0.5,
        _ => 0.0,
    }
}

pub fn part_stats(orig: &BTreeMap<String, Vec<u8>>, out: &BTreeMap<String, Vec<u8>>) -> PartStats {
    let mut s = PartStats {
        total: orig.len(),
        ..Default::default()
    };
    for (k, v) in orig {
        match out.get(k) {
            None => s.removed.push(k.clone()),
            Some(o) if o == v => s.byte_identical += 1,
            Some(o) => {
                let canon = |b: &[u8]| xml::parse(b).ok().map(|d| xml::canonical(&d));
                if crate::verifier::wellformed::is_xml_part(k) {
                    let c = canon(v);
                    if c.is_some() && c == canon(o) {
                        s.semantic_equal += 1;
                        continue;
                    }
                }
                s.changed.push(k.clone());
            }
        }
    }
    for k in out.keys() {
        if !orig.contains_key(k) {
            s.added.push(k.clone());
        }
    }
    s
}

/// `*` matches any run of characters (including `/`).
pub fn glob_match(pat: &str, s: &str) -> bool {
    let parts: Vec<&str> = pat.split('*').collect();
    if parts.len() == 1 {
        return pat == s;
    }
    let mut rest = s;
    for (i, p) in parts.iter().enumerate() {
        if i == 0 {
            let Some(r) = rest.strip_prefix(p) else {
                return false;
            };
            rest = r;
        } else if i == parts.len() - 1 {
            return rest.ends_with(p);
        } else {
            match rest.find(p) {
                Some(pos) => rest = &rest[pos + p.len()..],
                None => return false,
            }
        }
    }
    true
}

/// Verify one adapter output against the original and the task spec.
pub fn verify_task(spec: &Value, orig_bytes: &[u8], out_bytes: &[u8]) -> TaskResult {
    let mut r = TaskResult {
        task: spec["id"].as_str().unwrap_or("?").to_string(),
        format: spec["format"].as_str().unwrap_or("?").to_string(),
        out_bytes: out_bytes.len(),
        ..Default::default()
    };
    let orig = match read_all(orig_bytes) {
        Ok(p) => p,
        Err(e) => {
            r.status = "FAIL".into();
            r.expectation_failures
                .push(format!("original is not a zip package: {e}"));
            return r;
        }
    };
    let out = match read_all(out_bytes) {
        Ok(p) => p,
        Err(e) => {
            r.status = "FAIL".into();
            r.expectation_failures
                .push(format!("output is not a zip package: {e}"));
            return r;
        }
    };
    r.parts = part_stats(&orig, &out);

    // Package validity: only issues the output introduced fail the task.
    let before = checks::package_issues(&orig);
    for issue in checks::package_issues(&out) {
        if before.contains(&issue) {
            r.notes.push(format!("pre-existing: {issue}"));
        } else {
            r.expectation_failures.push(format!("package: {issue}"));
        }
    }

    // Reference integrity (styles, numbering, layouts/masters): only new issues fail.
    let fmt = r.format.clone();
    let integrity = |p: &BTreeMap<String, Vec<u8>>| match fmt.as_str() {
        "docx" => crate::verifier::integrity::docx_issues(p),
        "pptx" => crate::verifier::integrity::pptx_issues(p),
        _ => vec![],
    };
    let before = integrity(&orig);
    for issue in integrity(&out) {
        if before.contains(&issue) {
            r.notes.push(format!("pre-existing: {issue}"));
        } else {
            r.expectation_failures.push(format!("integrity: {issue}"));
        }
    }
    if spec["expect"]["no_orphan_parts"].as_bool() == Some(true) {
        let before = crate::verifier::integrity::orphan_parts(&orig);
        for p in crate::verifier::integrity::orphan_parts(&out)
            .into_iter()
            .filter(|p| !before.contains(p))
        {
            r.expectation_failures
                .push(format!("orphan part left in the package: {p}"));
        }
    }
    // A template (.potx/.dotx) filled into a deck/document must become one.
    if let Some(kind) = spec["expect"]["content_type"].as_str() {
        let (part, want) = match r.format.as_str() {
            "pptx" => ("ppt/presentation.xml", format!("application/vnd.openxmlformats-officedocument.presentationml.{kind}.main+xml")),
            "docx" => ("word/document.xml", format!("application/vnd.openxmlformats-officedocument.wordprocessingml.{kind}.main+xml")),
            _ => ("", String::new()),
        };
        let got = crate::verifier::integrity::main_content_type(&out, part);
        if got.as_deref() != Some(want.as_str()) {
            r.expectation_failures
                .push(format!("main part content type {got:?}, expected {want}"));
        }
    }

    // Byte-level scope: which parts may change at all.
    if let Some(allowed) = spec["scope"]["parts"].as_array() {
        let allowed: Vec<&str> = allowed.iter().filter_map(|v| v.as_str()).collect();
        let touched = r
            .parts
            .changed
            .iter()
            .map(|p| ("changed", p))
            .chain(r.parts.removed.iter().map(|p| ("removed", p)))
            .chain(r.parts.added.iter().map(|p| ("added", p)));
        let mut oos = vec![];
        for (what, p) in touched {
            if !allowed.iter().any(|a| glob_match(a, p)) {
                oos.push(format!("{p} ({what})"));
            }
        }
        r.out_of_scope_parts = oos;
    }

    match r.format.as_str() {
        "xlsx" => xlsx::verify_xlsx(&orig, &out, out_bytes, spec, &mut r),
        "docx" => docx::verify_docx(&orig, &out, spec, &mut r),
        "pptx" => pptx::verify_pptx(&orig, &out, spec, &mut r),
        other => r
            .expectation_failures
            .push(format!("unknown format {other}")),
    }
    r.status = if !r.expectation_failures.is_empty() {
        "FAIL".into()
    } else if !r.fidelity_diffs.is_empty() {
        "LOSSY".into()
    } else {
        "PASS".into()
    };
    r
}

#[cfg(test)]
mod tests {
    use super::glob_match;

    #[test]
    fn globs() {
        assert!(glob_match(
            "xl/worksheets/sheet1.xml",
            "xl/worksheets/sheet1.xml"
        ));
        assert!(glob_match("xl/charts/*", "xl/charts/chart3.xml"));
        assert!(glob_match(
            "xl/*/_rels/*.rels",
            "xl/worksheets/_rels/sheet2.xml.rels"
        ));
        assert!(!glob_match("xl/charts/*", "xl/drawings/drawing1.xml"));
        assert!(glob_match("*", "anything"));
    }

    use super::verify_task;
    use serde_json::json;
    use std::io::Write;

    fn docx(body: &str) -> Vec<u8> {
        let mut buf = std::io::Cursor::new(Vec::new());
        let mut z = zip::ZipWriter::new(&mut buf);
        let o = zip::write::SimpleFileOptions::default();
        let files = [
            ("[Content_Types].xml", r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#.to_string()),
            ("_rels/.rels", r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#.to_string()),
            ("word/_rels/document.xml.rels", r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#.to_string()),
            ("word/styles.xml", r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:style w:type="paragraph" w:styleId="Normal"/><w:style w:type="character" w:styleId="Strong"/></w:styles>"#.to_string()),
            ("word/document.xml", format!(r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}<w:sectPr/></w:body></w:document>"#)),
        ];
        for (n, c) in files {
            z.start_file(n, o).unwrap();
            z.write_all(c.as_bytes()).unwrap();
        }
        z.finish().unwrap();
        buf.into_inner()
    }

    const ORIG: &str = r#"<w:p><w:r><w:t xml:space="preserve">The laws of </w:t></w:r><w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr><w:t>[fill in </w:t></w:r><w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr><w:t>state]</w:t></w:r><w:r><w:t>.</w:t></w:r></w:p>"#;

    fn spec(tracked: bool) -> serde_json::Value {
        let mut ex = json!({ "replace_text": [{ "find": "[fill in state]", "replace": "Delaware" }], "no_placeholder_text": true });
        if tracked {
            ex["tracked_changes"] = json!({ "author": "AMBA" });
        }
        json!({ "id": "T", "format": "docx", "scope": { "parts": ["word/document.xml"] }, "expect": ex })
    }

    #[test]
    fn docx_fill_across_split_runs_keeps_formatting() {
        let ok = docx(
            r#"<w:p><w:r><w:t xml:space="preserve">The laws of </w:t></w:r><w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr><w:t>Delaware</w:t></w:r><w:r><w:t>.</w:t></w:r></w:p>"#,
        );
        let r = verify_task(&spec(false), &docx(ORIG), &ok);
        assert_eq!(r.status, "PASS", "{r:?}");
        let control = verify_task(&spec(false), &docx(ORIG), &docx(ORIG));
        assert_eq!(control.status, "FAIL");
        assert!(
            control
                .expectation_failures
                .iter()
                .any(|f| f.contains("leftover template text")),
            "{control:?}"
        );
        let bold = docx(
            r#"<w:p><w:r><w:t xml:space="preserve">The laws of </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>Delaware</w:t></w:r><w:r><w:t>.</w:t></w:r></w:p>"#,
        );
        let r = verify_task(&spec(false), &docx(ORIG), &bold);
        assert!(
            r.expectation_failures
                .iter()
                .any(|f| f.contains("run formatting not kept")),
            "{r:?}"
        );
        let bad_style =
            docx(r#"<w:p><w:pPr><w:pStyle w:val="Nope"/></w:pPr><w:r><w:t>x</w:t></w:r></w:p>"#);
        let r = verify_task(
            &json!({ "id": "T", "format": "docx", "expect": {} }),
            &docx(ORIG),
            &bad_style,
        );
        assert!(
            r.expectation_failures
                .iter()
                .any(|f| f.starts_with("integrity:")),
            "{r:?}"
        );
    }

    #[test]
    fn docx_tracked_fill_is_checked_after_accept_all() {
        let tracked = docx(concat!(
            r#"<w:p><w:r><w:t xml:space="preserve">The laws of </w:t></w:r>"#,
            r#"<w:del w:id="1" w:author="AMBA"><w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr><w:delText>[fill in state]</w:delText></w:r></w:del>"#,
            r#"<w:ins w:id="2" w:author="AMBA"><w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr><w:t>Delaware</w:t></w:r></w:ins>"#,
            r#"<w:r><w:t>.</w:t></w:r></w:p>"#
        ));
        assert_eq!(
            verify_task(&spec(true), &docx(ORIG), &tracked).status,
            "PASS"
        );
        let clean = docx(
            r#"<w:p><w:r><w:t xml:space="preserve">The laws of </w:t></w:r><w:r><w:rPr><w:highlight w:val="yellow"/></w:rPr><w:t>Delaware</w:t></w:r><w:r><w:t>.</w:t></w:r></w:p>"#,
        );
        let r = verify_task(&spec(true), &docx(ORIG), &clean);
        assert!(
            r.expectation_failures
                .iter()
                .any(|f| f.contains("no tracked changes")),
            "{r:?}"
        );
    }
}
