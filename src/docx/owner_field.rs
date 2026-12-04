//! Inserting a page number at the caret of a header or footer (WPG1): "Số trang" writes a
//! `PAGE` field, "Trang X / Y" writes `prefix`, a `PAGE` field, " / " and a `NUMPAGES` field.
//!
//! Each field is a `w:fldSimple` whose saved result is `1` in a run with the properties of
//! the text at the caret, as Word writes it; the page layout shows each page's own number
//! (and the page count) whatever the saved result is. The caret is a grapheme boundary of the
//! viewer's text, cut as Enter cuts a paragraph (`para_split::cut_index`): a caret inside a
//! field is refused, a link is split around the new runs. Only header and footer paragraphs
//! take it ([`super::target::ParaScope::Part`]); the edit changes that part alone.
//!
//! The field is one unit for the text edit afterwards (`para_atoms`): typed text goes beside
//! it, never into its result, and Backspace or Delete over the whole result removes the field.

use crate::verifier::xml::{El, Node};

use super::para_edit::{boundaries, inspect, paragraph_path, LayoutText, ParaError, ParaRefusal};
use super::para_split::{at_mut, cut_index, done};
use super::text::{segments, text_run};
use super::{target, Document};
use crate::edit_docx::DocEdited;

/// What the command inserts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageFieldKind {
    /// The page number alone (`PAGE`).
    Page,
    /// `prefix` + page number + " / " + page count (`PAGE`, `NUMPAGES`).
    PageOfTotal,
}

impl PageFieldKind {
    pub fn parse(s: &str) -> Result<Self, ParaError> {
        match s {
            "page" => Ok(Self::Page),
            "pageOfTotal" => Ok(Self::PageOfTotal),
            _ => Err(ParaError::Failed("kind must be page or pageOfTotal".into())),
        }
    }
}

/// The saved result of a new field.
const RESULT: &str = "1";
/// Between the page number and the page count.
const BETWEEN: &str = " / ";

/// A `w:fldSimple` for `instr` holding one run of `rpr` with the saved result.
fn simple_field(instr: &str, rpr: Option<&El>) -> El {
    let mut f = El::new("w:fldSimple").with_attr("w:instr", &format!(" {instr} "));
    f.children.push(Node::El(text_run(rpr, RESULT)));
    f
}

/// The elements to insert and the text they read as.
fn pieces(kind: PageFieldKind, prefix: &str, rpr: Option<&El>) -> (Vec<El>, String) {
    match kind {
        PageFieldKind::Page => (vec![simple_field("PAGE", rpr)], RESULT.to_string()),
        PageFieldKind::PageOfTotal => {
            let mut out = Vec::new();
            if !prefix.is_empty() {
                out.push(text_run(rpr, prefix));
            }
            out.push(simple_field("PAGE", rpr));
            out.push(text_run(rpr, BETWEEN));
            out.push(simple_field("NUMPAGES", rpr));
            (out, format!("{prefix}{RESULT}{BETWEEN}{RESULT}"))
        }
    }
}

/// Inserts a page number of `kind` at character `at` (a grapheme boundary of the viewer's
/// text) of paragraph `index` of the header or footer in scope, which the viewer read as
/// `expected`. `prefix` is the text before the number in "Page X / Y" (ignored for `Page`).
pub fn insert_page_field(
    input: &[u8],
    index: u32,
    expected: &str,
    at: usize,
    kind: PageFieldKind,
    prefix: &str,
) -> Result<DocEdited, ParaError> {
    if !boundaries(expected).contains(&at) {
        return Err(ParaRefusal::BadText.into());
    }
    if prefix.chars().count() > 40 || prefix.chars().any(|c| c.is_control()) {
        return Err(ParaRefusal::BadText.into());
    }
    let mut doc = Document::open(input.to_vec())?;
    if !matches!(doc.scope, target::ParaScope::Part(_)) {
        return Err(ParaRefusal::Unsupported("page-field-outside-header").into());
    }
    let blocks_before = doc.report_blocks()?;
    let path = paragraph_path(&mut doc, index)?;
    {
        let block = doc.block_mut(path[0])?;
        let p = at_mut(block, &path[1..])?;
        inspect(p, expected)?;
        let fit = super::para_notes::fit_para(p, expected)?;
        let inner = super::para_notes::inner_at(&fit, at)?;
        let lt = LayoutText::of(p);
        let r = lt.at(inner);
        let (_, segs) = segments(p);
        // The text before the caret gives its look; at the start, the paragraph's first run.
        let rpr = r
            .checked_sub(1)
            .and_then(|k| super::para_atoms::rpr_at(p, &segs, k))
            .or_else(|| super::text::base_rpr(p));
        let mut ci = cut_index(p, r, lt.run_len)?;
        if let Some(pp) = p
            .children
            .iter()
            .position(|n| matches!(n, Node::El(e) if e.local() == "pPr"))
        {
            ci = ci.max(pp + 1);
        }
        let (els, text) = pieces(kind, prefix, rpr.as_ref());
        for (k, e) in els.into_iter().enumerate() {
            p.children.insert(ci + k, Node::El(e));
        }
        // The paragraph now reads the new text where the caret was, and nothing else changed.
        let mut want: Vec<char> = lt.text.chars().collect();
        want.splice(inner..inner, text.chars());
        if LayoutText::of(p).text != want.into_iter().collect::<String>() {
            return Err(ParaRefusal::Unsupported("page-field-misplaced").into());
        }
    }
    let what = match kind {
        PageFieldKind::Page => "a page number",
        PageFieldKind::PageOfTotal => "page X of Y",
    };
    let mut edited = done(
        &mut doc,
        blocks_before,
        format!(
            "inserted {what} at character {at} of paragraph {}",
            index + 1
        ),
    )?;
    edited.bytes = doc.save()?;
    Ok(edited)
}

#[cfg(test)]
#[path = "owner_field_tests.rs"]
mod tests;
