//! Word's built-in paragraph styles (Title, Heading 1-3, Caption, TOC 1-3), added to a
//! document the first time the owner uses them, as Excel gets its Good/Bad styles on use.
//!
//! The definitions are Word's: `styleId`, `name`, `basedOn`, `next`, `uiPriority`, `qFormat`
//! and the outline level of a heading. A style the file already has is never added again,
//! whatever its `styleId`: a localized id is found by the built-in name (`heading 1`), so the
//! file's own definition is reused. The templates ([`super::templates`]) ship the same XML.

use crate::verifier::xml::{El, Node};

use super::para_edit::ParaError;
use super::Document;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

/// One of Word's built-in paragraph styles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Builtin {
    /// Lowercase key without spaces (`heading1`, `toc2`, `caption`).
    pub key: &'static str,
    /// Word's `styleId`.
    pub id: &'static str,
    /// Word's style name (stored in English, whatever the UI language).
    pub name: &'static str,
}

const fn b(key: &'static str, id: &'static str, name: &'static str) -> Builtin {
    Builtin { key, id, name }
}

/// The styles the picker offers although the file lacks them.
pub const PICKER: [Builtin; 5] = [
    b("title", "Title", "Title"),
    b("heading1", "Heading1", "heading 1"),
    b("heading2", "Heading2", "heading 2"),
    b("heading3", "Heading3", "heading 3"),
    b("caption", "Caption", "caption"),
];

const TOC: [Builtin; 3] = [
    b("toc1", "TOC1", "toc 1"),
    b("toc2", "TOC2", "toc 2"),
    b("toc3", "TOC3", "toc 3"),
];

/// A style name or id compared loosely: no spaces, `-`, `_`, any case.
pub fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && *c != '-' && *c != '_')
        .flat_map(char::to_lowercase)
        .collect()
}

/// The built-in style a name or id stands for.
pub fn find(want: &str) -> Option<Builtin> {
    let k = norm(want);
    PICKER
        .iter()
        .chain(TOC.iter())
        .copied()
        .find(|s| s.key == k)
}

/// The TOC style of `level` (1-3).
pub fn toc(level: u32) -> Option<Builtin> {
    TOC.get(level.checked_sub(1)? as usize).copied()
}

/// Heading `n` (1-3) as a `w:style` element string (14 pt, then 13 pt; level 3 italic).
pub(crate) fn heading_xml(n: u32) -> String {
    let size = if n == 1 { 28 } else { 26 };
    let extra = if n == 3 { "<w:i/><w:iCs/>" } else { "" };
    format!(
        "<w:style w:type=\"paragraph\" w:styleId=\"Heading{n}\"><w:name w:val=\"heading {n}\"/>\
         <w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:uiPriority w:val=\"9\"/><w:qFormat/>\
         <w:pPr><w:keepNext/><w:keepLines/><w:spacing w:before=\"240\" w:after=\"120\"/><w:outlineLvl w:val=\"{}\"/></w:pPr>\
         <w:rPr><w:b/><w:bCs/>{extra}<w:sz w:val=\"{size}\"/><w:szCs w:val=\"{size}\"/></w:rPr></w:style>",
        n - 1
    )
}

pub(crate) const TITLE_XML: &str = "<w:style w:type=\"paragraph\" w:styleId=\"Title\"><w:name w:val=\"Title\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:uiPriority w:val=\"10\"/><w:qFormat/>\
     <w:pPr><w:keepNext/><w:spacing w:before=\"240\" w:after=\"120\"/><w:jc w:val=\"center\"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val=\"32\"/><w:szCs w:val=\"32\"/></w:rPr></w:style>";

pub(crate) const CAPTION_XML: &str = "<w:style w:type=\"paragraph\" w:styleId=\"Caption\"><w:name w:val=\"caption\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:uiPriority w:val=\"35\"/><w:qFormat/>\
     <w:pPr><w:keepNext/><w:spacing w:before=\"120\" w:after=\"80\"/></w:pPr><w:rPr><w:i/><w:iCs/><w:sz w:val=\"24\"/><w:szCs w:val=\"24\"/></w:rPr></w:style>";

/// TOC `n` as Word writes it: the entry paragraphs carry their own tab stop, the style the
/// indent and the space after.
fn toc_xml(n: u32) -> String {
    let ind = if n > 1 {
        format!("<w:ind w:left=\"{}\"/>", (n - 1) * 220)
    } else {
        String::new()
    };
    format!(
        "<w:style w:type=\"paragraph\" w:styleId=\"TOC{n}\"><w:name w:val=\"toc {n}\"/><w:basedOn w:val=\"Normal\"/>\
         <w:next w:val=\"Normal\"/><w:uiPriority w:val=\"39\"/><w:unhideWhenUsed/>\
         <w:pPr><w:spacing w:after=\"100\"/>{ind}</w:pPr></w:style>"
    )
}

fn xml_of(s: Builtin) -> String {
    match s.key {
        "title" => TITLE_XML.to_string(),
        "caption" => CAPTION_XML.to_string(),
        "heading1" => heading_xml(1),
        "heading2" => heading_xml(2),
        "heading3" => heading_xml(3),
        "toc1" => toc_xml(1),
        "toc2" => toc_xml(2),
        _ => toc_xml(3),
    }
}

/// The definition of `s` as an element, `basedOn` / `next` pointing at `normal` (the file's
/// default paragraph style id; none when it has none).
fn element(s: Builtin, normal: Option<&str>) -> Result<El, ParaError> {
    let xml = format!("<w:styles xmlns:w=\"{W}\">{}</w:styles>", xml_of(s));
    let doc = crate::verifier::xml::parse(xml.as_bytes()).map_err(ParaError::Failed)?;
    let mut el = doc
        .root
        .els()
        .next()
        .cloned()
        .ok_or_else(|| ParaError::Failed("built-in style".into()))?;
    el.children.retain(|n| match n {
        Node::El(c) if matches!(c.local(), "basedOn" | "next") => normal.is_some(),
        _ => true,
    });
    if let Some(id) = normal {
        for c in el.children.iter_mut() {
            if let Node::El(c) = c {
                if matches!(c.local(), "basedOn" | "next") {
                    c.set("w:val", id);
                }
            }
        }
    }
    Ok(el)
}

/// A built-in style the document has, or has just got.
pub struct Ensured {
    /// The style's `styleId` in this document.
    pub id: String,
    /// The styles part, when this call added the definition to it (it is then part of the
    /// edit's declared scope).
    pub added_to: Option<String>,
}

/// The `styleId` of built-in style `s` in `doc`, adding Word's definition when the file has
/// none; `None` when the document has no styles part.
pub fn ensure(doc: &mut Document, s: Builtin) -> Result<Option<Ensured>, ParaError> {
    let main = doc.main.clone();
    let part = doc
        .rels_of(&main)?
        .into_iter()
        .find(|r| r.kind == "styles" && !r.external && doc.has_part(&r.target))
        .map(|r| r.target);
    let Some(part) = part else { return Ok(None) };
    let styles = doc.styles()?;
    let hit = styles
        .list
        .iter()
        .find(|x| x.kind == "paragraph" && (x.id == s.id || norm(&x.name) == s.key))
        .map(|x| x.id.clone());
    if let Some(id) = hit {
        return Ok(Some(Ensured { id, added_to: None }));
    }
    let normal = styles.default_of("paragraph").map(|d| d.id.clone());
    let el = element(s, normal.as_deref())?;
    doc.doc(&part)?.root.children.push(Node::El(el));
    doc.touch(&part);
    doc.styles = None;
    Ok(Some(Ensured {
        id: s.id.to_string(),
        added_to: Some(part),
    }))
}

#[cfg(test)]
#[path = "builtin_styles_tests.rs"]
mod tests;
