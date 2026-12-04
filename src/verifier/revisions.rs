//! Word tracked changes (TASK-460, used by the docx oracle and by TASK-417's
//! `document_edit { track_changes: true }`): list revision marks and "accept all".
//!
//! Accept all, as Word does it: insertions (`w:ins`, `w:moveTo`) are unwrapped, deletions
//! (`w:del`, `w:moveFrom`) and their content dropped, property-change records
//! (`w:rPrChange`, `w:pPrChange`, …) dropped, rows whose `w:trPr` carries `w:del` removed,
//! and a paragraph whose mark is deleted (`w:pPr/w:rPr/w:del`) is merged into the next one
//! (the surviving paragraph mark, and so the formatting, is the next paragraph's).

use std::collections::BTreeMap;

use crate::verifier::xml::{self, El, Node};

type Parts = BTreeMap<String, Vec<u8>>;

/// Parts that can carry revisions.
pub fn revision_parts(parts: &Parts) -> Vec<String> {
    parts
        .keys()
        .filter(|k| {
            k.as_str() == "word/document.xml"
                || ((k.starts_with("word/header") || k.starts_with("word/footer"))
                    && k.ends_with(".xml"))
                || matches!(
                    k.as_str(),
                    "word/footnotes.xml" | "word/endnotes.xml" | "word/comments.xml"
                )
        })
        .cloned()
        .collect()
}

const DROP: [&str; 13] = [
    "del",
    "moveFrom",
    "rPrChange",
    "pPrChange",
    "sectPrChange",
    "tblPrChange",
    "tblGridChange",
    "trPrChange",
    "tcPrChange",
    "numberingChange",
    "moveFromRangeStart",
    "moveFromRangeEnd",
    "cellDel",
];
const UNWRAP: [&str; 2] = ["ins", "moveTo"];
const MARKERS: [&str; 4] = ["moveToRangeStart", "moveToRangeEnd", "cellIns", "cellMerge"];

/// One revision mark: (element, author, part).
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub kind: String,
    pub author: String,
    pub part: String,
}

/// Every `w:ins` / `w:del` / `w:moveFrom` / `w:moveTo` / property change in the document.
pub fn marks(parts: &Parts) -> Vec<Mark> {
    let mut out = vec![];
    for name in revision_parts(parts) {
        let Ok(d) = xml::parse(&parts[&name]) else {
            continue;
        };
        d.root.walk(&mut |e| {
            let l = e.local();
            if matches!(l, "ins" | "del" | "moveFrom" | "moveTo") || l.ends_with("PrChange") {
                out.push(Mark {
                    kind: l.to_string(),
                    author: e
                        .attrs
                        .iter()
                        .find(|(k, _)| xml::local(k) == "author")
                        .map(|(_, v)| v.clone())
                        .unwrap_or_default(),
                    part: name.clone(),
                });
            }
        });
    }
    out
}

fn mark_deleted(p: &El) -> bool {
    p.child("pPr")
        .and_then(|x| x.child("rPr"))
        .map(|r| r.child("del").is_some() || r.child("moveFrom").is_some())
        .unwrap_or(false)
}

fn row_deleted(tr: &El) -> bool {
    tr.child("trPr")
        .map(|x| x.child("del").is_some())
        .unwrap_or(false)
}

fn accept_el(e: &mut El) {
    // Merge paragraphs whose mark was deleted into the following paragraph (before the
    // children are processed, which drops the marker). A deleted mark on the last paragraph
    // has nothing to merge with; its marker is simply dropped below.
    let mut i = 0;
    while i < e.children.len() {
        let merge = matches!(&e.children[i], Node::El(p) if p.local() == "p" && mark_deleted(p));
        let next = e.children[i + 1..]
            .iter()
            .position(|n| matches!(n, Node::El(x) if x.local() == "p"))
            .map(|k| i + 1 + k);
        if let (true, Some(j)) = (merge, next) {
            let Node::El(p) = e.children.remove(i) else {
                unreachable!()
            };
            let content: Vec<Node> = p
                .children
                .into_iter()
                .filter(|n| !matches!(n, Node::El(x) if x.local() == "pPr"))
                .collect();
            if let Node::El(q) = &mut e.children[j - 1] {
                let at = q
                    .children
                    .iter()
                    .position(|n| matches!(n, Node::El(x) if x.local() == "pPr"))
                    .map(|k| k + 1)
                    .unwrap_or(0);
                for (k, n) in content.into_iter().enumerate() {
                    q.children.insert(at + k, n);
                }
            }
            continue;
        }
        i += 1;
    }
    let mut kids: Vec<Node> = Vec::with_capacity(e.children.len());
    for n in std::mem::take(&mut e.children) {
        match n {
            Node::El(c) if DROP.contains(&c.local()) || MARKERS.contains(&c.local()) => {}
            Node::El(c) if c.local() == "tr" && row_deleted(&c) => {}
            Node::El(mut c) if UNWRAP.contains(&c.local()) => {
                accept_el(&mut c);
                kids.extend(c.children);
            }
            Node::El(mut c) => {
                accept_el(&mut c);
                kids.push(Node::El(c));
            }
            other => kids.push(other),
        }
    }
    e.children = kids;
}

/// The document as it reads after "Accept all changes". Parts without revisions are returned
/// byte-identical.
pub fn accept_all(parts: &Parts) -> Parts {
    let mut out = parts.clone();
    for name in revision_parts(parts) {
        let Ok(mut d) = xml::parse(&parts[&name]) else {
            continue;
        };
        let mut has = false;
        d.root.walk(&mut |e| {
            let l = e.local();
            if DROP.contains(&l) || UNWRAP.contains(&l) || MARKERS.contains(&l) {
                has = true;
            }
        });
        if has {
            accept_el(&mut d.root);
            out.insert(name, xml::to_bytes(&d));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;

    fn doc(body: &str) -> Parts {
        let mut p = Parts::new();
        p.insert(
            "word/document.xml".into(),
            format!(r#"<w:document {NS}><w:body>{body}</w:body></w:document>"#).into_bytes(),
        );
        p
    }

    fn text(parts: &Parts) -> Vec<String> {
        let d = xml::parse(&parts["word/document.xml"]).unwrap();
        d.root
            .find_all("p")
            .iter()
            .map(|p| p.find_all("t").iter().map(|t| t.text()).collect())
            .collect()
    }

    #[test]
    fn accepts_insertions_and_deletions() {
        let p = doc(concat!(
            r#"<w:p><w:r><w:t>The laws of </w:t></w:r>"#,
            r#"<w:del w:id="1" w:author="AMBA"><w:r><w:delText>[fill in state]</w:delText></w:r></w:del>"#,
            r#"<w:ins w:id="2" w:author="AMBA"><w:r><w:rPr><w:b/><w:rPrChange w:id="3" w:author="AMBA"><w:rPr/></w:rPrChange></w:rPr><w:t>Delaware</w:t></w:r></w:ins>"#,
            r#"<w:r><w:t>.</w:t></w:r></w:p>"#
        ));
        let m = marks(&p);
        assert_eq!(
            m.iter()
                .filter(|x| x.kind == "ins" || x.kind == "del")
                .count(),
            2
        );
        assert!(m.iter().all(|x| x.author == "AMBA"));
        let a = accept_all(&p);
        assert_eq!(text(&a), vec!["The laws of Delaware.".to_string()]);
        assert!(marks(&a).is_empty());
        let s = String::from_utf8(a["word/document.xml"].clone()).unwrap();
        assert!(s.contains("<w:b/>") && !s.contains("rPrChange"), "{s}");
    }

    #[test]
    fn merges_deleted_paragraph_mark_and_drops_deleted_rows() {
        let p = doc(concat!(
            r#"<w:p><w:pPr><w:rPr><w:del w:id="1" w:author="A"/></w:rPr></w:pPr><w:r><w:t>One </w:t></w:r></w:p>"#,
            r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>two</w:t></w:r></w:p>"#,
            r#"<w:tbl><w:tr><w:tc><w:p><w:r><w:t>keep</w:t></w:r></w:p></w:tc></w:tr>"#,
            r#"<w:tr><w:trPr><w:del w:id="2" w:author="A"/></w:trPr><w:tc><w:p><w:r><w:t>gone</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#
        ));
        let a = accept_all(&p);
        assert_eq!(text(&a), vec!["One two".to_string(), "keep".to_string()]);
        let s = String::from_utf8(a["word/document.xml"].clone()).unwrap();
        assert!(s.contains("Heading1"));
    }

    #[test]
    fn untouched_documents_stay_byte_identical() {
        let p = doc(r#"<w:p><w:r><w:t>x</w:t></w:r></w:p>"#);
        assert_eq!(accept_all(&p), p);
    }
}
