//! Creating a header or footer from the Word page view (W3 of M122): a file that has none gets
//! one when the owner double-clicks the top or bottom margin of a page or picks "Add header /
//! footer". The same core the agent's header op uses ([`super::hf::write`]) writes
//! `word/headerN.xml` (or `footerN.xml`) with one empty paragraph of the `Header` / `Footer`
//! style when the file defines it, the relationship, the content-type override and the
//! `w:headerReference w:type="default"` (`w:footerReference`) in the section's `w:sectPr`.
//! The new part is declared in the edit's scope, so the gate accepts exactly that change.
//!
//! A section that already has a header or footer of the kind and type is refused as "no change"
//! (nothing is written): the viewer enters the existing one instead.
//!
//! First page (F-w-hdr2): `type` `first` adds the first-page header or footer (and turns
//! `w:titlePg` on), `even` the even-page one (only when the settings have
//! `w:evenAndOddHeaders`; else refused with the detail `even-pages-off`).
//! [`set_title_page`] is the "different first page" switch: on, it turns `w:titlePg` on and
//! gives the section an empty first header and footer for each kind it already has; off, it
//! only removes `w:titlePg` (the first parts stay in the file, unused).

use crate::verifier::xml::El;

use super::para_edit::{ParaError, ParaRefusal};
use super::para_split::done;
use super::{hf, Document};
use crate::edit_docx::DocEdited;

/// A created header or footer.
pub struct HfCreated {
    pub edited: DocEdited,
    /// The new part (`word/header1.xml`).
    pub part: String,
}

/// Adds a default header (`kind` `header`) or footer (`footer`) to `section` (1-based, the
/// last section when `None`) of the document `input`.
pub fn create_header_footer(
    input: &[u8],
    kind: &str,
    section: Option<usize>,
) -> Result<HfCreated, ParaError> {
    create_header_footer_of(input, kind, section, "default")
}

/// [`create_header_footer`] for the header/footer of type `ty` (`default`, `first`, `even`).
pub fn create_header_footer_of(
    input: &[u8],
    kind: &str,
    section: Option<usize>,
    ty: &str,
) -> Result<HfCreated, ParaError> {
    if !matches!(kind, "header" | "footer") {
        return Err(ParaError::Failed("kind must be header or footer".into()));
    }
    if !matches!(ty, "default" | "first" | "even") {
        return Err(ParaError::Failed(
            "type must be default, first or even".into(),
        ));
    }
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.report_blocks()?;
    let secs = hf::sections(&mut doc)?;
    let sec = match section {
        Some(n) => secs.get(n.wrapping_sub(1)),
        None => secs.last(),
    }
    .ok_or_else(|| ParaError::Failed("that section does not exist".into()))?
    .clone();
    let has = sec
        .refs
        .iter()
        .any(|r| r.kind == kind && r.ty == ty && !r.part.is_empty() && doc.has_part(&r.part));
    if has {
        return Err(ParaRefusal::NoChange.into());
    }
    if ty == "even" && !even_on(&mut doc)? {
        return Err(ParaRefusal::Unsupported("even-pages-off").into());
    }
    let p = empty_para(&mut doc, kind)?;
    let w = hf::write(&mut doc, kind, ty, Some(sec.number), vec![p], None)?;
    let mut edited = done(
        &mut doc,
        blocks_before,
        format!(
            "added a {kind} ({ty}, {}) to section {}",
            w.part, sec.number
        ),
    )?;
    edited.scope.new_parts.insert(w.part.clone());
    edited.scope.title_page |= w.title_page;
    edited.bytes = doc.save()?;
    Ok(HfCreated {
        edited,
        part: w.part,
    })
}

/// An empty paragraph of the `Header` / `Footer` style when the file defines it.
fn empty_para(doc: &mut Document, kind: &str) -> Result<El, ParaError> {
    let style = if kind == "header" { "Header" } else { "Footer" };
    let mut p = El::new("w:p");
    if let Ok(id) = doc.styles()?.resolve(style, "paragraph") {
        p = p.with_child(El::new("w:pPr").with_child(El::new("w:pStyle").with_attr("w:val", &id)));
    }
    Ok(p)
}

/// Whether the settings have `w:evenAndOddHeaders`.
fn even_on(doc: &mut Document) -> Result<bool, ParaError> {
    let main = doc.main.clone();
    let settings = doc
        .rels_of(&main)?
        .into_iter()
        .find(|r| r.kind == "settings")
        .map(|r| r.target);
    Ok(match settings.filter(|s| doc.has_part(s)) {
        Some(s) => doc.doc(&s)?.root.child("evenAndOddHeaders").is_some(),
        None => false,
    })
}

/// The "different first page" switch changed.
pub struct TitlePageSet {
    pub edited: DocEdited,
    /// First header/footer parts the switch created.
    pub parts: Vec<String>,
}

/// Turns the section's different-first-page switch (`w:titlePg`) on or off; see the module
/// docs. A section already in that state is refused as "no change".
pub fn set_title_page(
    input: &[u8],
    section: Option<usize>,
    on: bool,
) -> Result<TitlePageSet, ParaError> {
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.report_blocks()?;
    let secs = hf::sections(&mut doc)?;
    let sec = match section {
        Some(n) => secs.get(n.wrapping_sub(1)),
        None => secs.last(),
    }
    .ok_or_else(|| ParaError::Failed("that section does not exist".into()))?
    .clone();
    if sec.title_page == on {
        return Err(ParaRefusal::NoChange.into());
    }
    let mut parts = Vec::new();
    if on {
        for kind in ["header", "footer"] {
            let has = |ty: Option<&str>| {
                sec.refs
                    .iter()
                    .any(|r| r.kind == kind && ty.is_none_or(|t| r.ty == t) && !r.part.is_empty())
            };
            if has(None) && !has(Some("first")) {
                let p = empty_para(&mut doc, kind)?;
                let w = hf::write(&mut doc, kind, "first", Some(sec.number), vec![p], None)?;
                parts.push(w.part);
            }
        }
    }
    hf::set_title_pg(&mut doc, sec.block, on)?;
    let word = if on { "turned on" } else { "turned off" };
    let mut edited = done(
        &mut doc,
        blocks_before,
        format!("{word} a different first page in section {}", sec.number),
    )?;
    edited.scope.new_parts.extend(parts.iter().cloned());
    edited.scope.title_page = true;
    edited.bytes = doc.save()?;
    Ok(TitlePageSet { edited, parts })
}

#[cfg(test)]
#[path = "owner_hf_tests.rs"]
mod tests;
