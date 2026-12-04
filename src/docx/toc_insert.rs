//! Insert a table of contents at the caret (the owner's "Chèn mục lục"): a `TOC \o "1-3" \h \z
//! \u` field as Word writes it (complex field: `fldChar` begin, `instrText`, separate, cached
//! result, end), whose result is built from the headings of the current layout like an update
//! ([`super::update_toc`]): TOC 1-3 paragraphs (Word's definitions are added when the file
//! lacks them, [`crate::docx::builtin_styles`]), a dot-leader tab to the page number and a
//! link to a `_Toc` bookmark on each heading. One edit: the field, the styles and the
//! bookmarks together.
//!
//! The caret splits its paragraph as a page break does: at the start the field goes before the
//! paragraph, elsewhere between the two halves. A caret in a table cell, and a document that
//! already has a table of contents, are refused with nothing changed
//! ([`ParaRefusal::Unsupported`]).

use std::collections::BTreeSet;

use super::*;
use crate::docx::builtin_styles;
use crate::docx::para_edit::{boundaries, inspect, paragraph_path};
use crate::docx::para_split::split_in;

/// The field of `TOC \o "1-3" \h \z \u` with an empty result, in one paragraph.
fn field_paragraph() -> El {
    let fld = |kind: &str| {
        El::new("w:r").with_child(El::new("w:fldChar").with_attr("w:fldCharType", kind))
    };
    let mut instr = El::new("w:instrText").with_text(" TOC \\o \"1-3\" \\h \\z \\u ");
    instr.set("xml:space", "preserve");
    El::new("w:p")
        .with_child(fld("begin"))
        .with_child(El::new("w:r").with_child(instr))
        .with_child(fld("separate"))
        .with_child(fld("end"))
}

/// Inserts a table of contents at character `at` of body paragraph `index` (read as
/// `expected`); see the module docs.
pub fn insert_toc(
    input: &[u8],
    fonts: &FontLibrary,
    opts: &LayoutOptions,
    index: u32,
    expected: &str,
    at: usize,
) -> Result<DocEdited, ParaError> {
    if !boundaries(expected).contains(&at) {
        return refuse(ParaRefusal::BadText);
    }
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.content_blocks()?;
    match find(&mut doc) {
        Ok(t) if t.is_empty() => {}
        Ok(_) => return refuse(ParaRefusal::Unsupported("toc-exists")),
        Err(r) => return refuse(r),
    }
    let path = paragraph_path(&mut doc, index)?;
    if path.len() != 1 {
        return refuse(ParaRefusal::Unsupported("toc-in-cell"));
    }
    let at_block = if at == 0 {
        inspect(doc.block(path[0])?, expected)?;
        path[0]
    } else {
        split_in(&mut doc, index, expected, at)?;
        path[0] + 1
    };
    doc.insert_block(at_block, field_paragraph())?;
    let mut parts = BTreeSet::new();
    for level in 1..=3 {
        if let Some(s) = builtin_styles::toc(level) {
            if let Some(e) = builtin_styles::ensure(&mut doc, s)? {
                parts.extend(e.added_to);
            }
        }
    }
    refresh(
        &mut doc,
        fonts,
        &LayoutOptions {
            markup: false,
            ..opts.clone()
        },
    )?;
    let mut edited = done(
        &mut doc,
        blocks_before,
        format!("inserted a table of contents at paragraph {}", index + 1),
    )?;
    edited.scope.stories.extend(parts);
    edited.bytes = doc.save()?;
    Ok(edited)
}

#[cfg(test)]
#[path = "toc_insert_tests.rs"]
mod tests;
