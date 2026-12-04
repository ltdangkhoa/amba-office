//! Inserting a new footnote or endnote at the caret from the Word page view (F-w-note-insert).
//!
//! The body paragraph gets a run holding `w:footnoteReference` (`w:endnoteReference`) at the
//! caret: character style `FootnoteReference` (`EndnoteReference`) when the file defines it,
//! else superscript. The note goes at the end of `word/footnotes.xml` (`endnotes.xml`) with
//! the next free id: one paragraph of the `FootnoteText` (`EndnoteText`) style when defined,
//! holding the note's own mark (`w:footnoteRef` in a run of the reference style) and a space,
//! as Word writes it. No number is written: the page numbers the reference by the document's
//! note settings. A file without the notes part gets one, with Word's separator and
//! continuation separator notes (ids -1 and 0), the main part's relationship and the
//! content-type override, all declared in the edit's scope so the gate accepts exactly that.
//!
//! The caret is a grapheme boundary of the viewer's text (note labels included) and is cut as
//! Enter cuts a paragraph (`para_split::cut_index`): fields are refused, a link is
//! split around the reference. Only body paragraphs (a table cell's too) take a note; headers,
//! footers, text boxes and notes are refused (Word does the same).

use crate::verifier::xml::{El, Node};

use super::para_edit::{boundaries, inspect, paragraph_path, LayoutText, ParaError, ParaRefusal};
use super::para_split::{at_mut, cut_index, done};
use super::text::text_run;
use super::{attr, target, Document, NS_W};
use crate::edit_docx::DocEdited;
use crate::opc::{relative_target, NS_REL};

pub const CT_FOOTNOTES: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml";
pub const CT_ENDNOTES: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.endnotes+xml";

/// A note inserted at the caret.
pub struct NoteInserted {
    pub edited: DocEdited,
    /// The notes part (`word/footnotes.xml`).
    pub part: String,
    /// The new note's `w:id`.
    pub id: String,
    /// Whether the notes part was created by this edit.
    pub created_part: bool,
}

/// Names of one kind of note.
struct Kind {
    /// `footnote` / `endnote`.
    note: &'static str,
    /// `Footnote` / `Endnote` (style ids).
    title: &'static str,
    ct: &'static str,
}

fn kind_of(kind: &str) -> Result<Kind, ParaError> {
    match kind {
        "footnote" => Ok(Kind {
            note: "footnote",
            title: "Footnote",
            ct: CT_FOOTNOTES,
        }),
        "endnote" => Ok(Kind {
            note: "endnote",
            title: "Endnote",
            ct: CT_ENDNOTES,
        }),
        _ => Err(ParaError::Failed("kind must be footnote or endnote".into())),
    }
}

/// Inserts a new `kind` (`footnote` | `endnote`) at character `at` (a grapheme boundary of the
/// viewer's text) of body paragraph `index`, which the viewer read as `expected`.
pub fn insert_note(
    input: &[u8],
    index: u32,
    expected: &str,
    at: usize,
    kind: &str,
) -> Result<NoteInserted, ParaError> {
    let k = kind_of(kind)?;
    if !boundaries(expected).contains(&at) {
        return Err(ParaRefusal::BadText.into());
    }
    let mut doc = Document::open(input.to_vec())?;
    if !matches!(doc.scope, target::ParaScope::Body) {
        return Err(ParaRefusal::Unsupported("note-outside-body").into());
    }
    let blocks_before = doc.report_blocks()?;
    let ref_rpr = mark_rpr(&mut doc, &k)?;
    let note_style = para_style(&mut doc, &k)?;

    // The reference at the caret.
    let path = paragraph_path(&mut doc, index)?;
    let (part, created_part) = notes_part(&mut doc, &k)?;
    let id = next_id(&doc.doc(&part)?.root).to_string();
    {
        let block = doc.block_mut(path[0])?;
        let p = at_mut(block, &path[1..])?;
        inspect(p, expected)?;
        let fit = super::para_notes::fit_para(p, expected)?;
        let inner = super::para_notes::inner_at(&fit, at)?;
        let lt = LayoutText::of(p);
        let before = lt
            .text
            .chars()
            .filter(|&c| c == super::para_notes::NOTE_CH)
            .count();
        let mut ci = cut_index(p, lt.at(inner), lt.run_len)?;
        // Never before the paragraph's properties.
        if let Some(pp) = p
            .children
            .iter()
            .position(|n| matches!(n, Node::El(e) if e.local() == "pPr"))
        {
            ci = ci.max(pp + 1);
        }
        let reference = El::new(&format!("w:{}Reference", k.note)).with_attr("w:id", &id);
        let mut run = El::new("w:r");
        run.children.push(Node::El(ref_rpr.clone()));
        run.children.push(Node::El(reference));
        p.children.insert(ci, Node::El(run));
        // The paragraph now reads one more reference, where the caret was.
        let lt = LayoutText::of(p);
        let chars: Vec<char> = lt.text.chars().collect();
        let refs = chars
            .iter()
            .filter(|&&c| c == super::para_notes::NOTE_CH)
            .count();
        if refs != before + 1 || chars.get(inner) != Some(&super::para_notes::NOTE_CH) {
            return Err(ParaRefusal::Unsupported("note-insert-misplaced").into());
        }
    }

    // The note itself.
    let mut np = El::new("w:p");
    if let Some(s) = note_style {
        np = np.with_child(El::new("w:pPr").with_child(El::new("w:pStyle").with_attr("w:val", &s)));
    }
    let mut mark = El::new("w:r");
    mark.children.push(Node::El(ref_rpr));
    mark.children
        .push(Node::El(El::new(&format!("w:{}Ref", k.note))));
    np.children.push(Node::El(mark));
    np.children.push(Node::El(text_run(None, " ")));
    let note = El::new(&format!("w:{}", k.note))
        .with_attr("w:id", &id)
        .with_child(np);
    let d = doc.doc(&part)?;
    d.root.children.push(Node::El(note));
    doc.touch(&part);

    let mut edited = done(
        &mut doc,
        blocks_before,
        format!(
            "inserted {} {id} at character {at} of paragraph {}",
            k.note,
            index + 1
        ),
    )?;
    if created_part {
        edited.scope.new_parts.insert(part.clone());
    } else {
        edited.scope.stories.insert(part.clone());
    }
    edited.bytes = doc.save()?;
    Ok(NoteInserted {
        edited,
        part,
        id,
        created_part,
    })
}

/// Run properties of a note reference and of the note's own mark.
fn mark_rpr(doc: &mut Document, k: &Kind) -> Result<El, ParaError> {
    let rpr = El::new("w:rPr");
    Ok(
        match doc
            .styles()?
            .resolve(&format!("{}Reference", k.title), "character")
        {
            Ok(id) => rpr.with_child(El::new("w:rStyle").with_attr("w:val", &id)),
            Err(_) => rpr.with_child(El::new("w:vertAlign").with_attr("w:val", "superscript")),
        },
    )
}

/// The note paragraph's style when the file defines it.
fn para_style(doc: &mut Document, k: &Kind) -> Result<Option<String>, ParaError> {
    Ok(doc
        .styles()?
        .resolve(&format!("{}Text", k.title), "paragraph")
        .ok())
}

/// The notes part of the main document, created (with its separators, relationship and
/// content type) when the file has none.
fn notes_part(doc: &mut Document, k: &Kind) -> Result<(String, bool), ParaError> {
    let main = doc.main.clone();
    let rel_kind = format!("{}s", k.note);
    let existing = doc
        .rels_of(&main)?
        .into_iter()
        .find(|r| r.kind == rel_kind && !r.external)
        .map(|r| r.target);
    if let Some(part) = existing {
        if !doc.has_part(&part) {
            return Err(ParaRefusal::Unsupported("notes-part-missing").into());
        }
        if doc.doc(&part)?.root.local() != rel_kind {
            return Err(ParaRefusal::Unsupported("notes-part-root").into());
        }
        return Ok((part, false));
    }
    let base = format!("word/{rel_kind}.xml");
    let part = if doc.has_part(&base) {
        doc.next_part(&format!("word/{rel_kind}"), ".xml").1
    } else {
        base
    };
    let mut root = El::new(&format!("w:{rel_kind}"))
        .with_attr("xmlns:w", NS_W)
        .with_attr("xmlns:r", NS_REL);
    for (ty, id, child) in [
        ("separator", "-1", "separator"),
        ("continuationSeparator", "0", "continuationSeparator"),
    ] {
        let p = El::new("w:p")
            .with_child(
                El::new("w:pPr").with_child(
                    El::new("w:spacing")
                        .with_attr("w:after", "0")
                        .with_attr("w:line", "240")
                        .with_attr("w:lineRule", "auto"),
                ),
            )
            .with_child(El::new("w:r").with_child(El::new(&format!("w:{child}"))));
        root.children.push(Node::El(
            El::new(&format!("w:{}", k.note))
                .with_attr("w:type", ty)
                .with_attr("w:id", id)
                .with_child(p),
        ));
    }
    doc.put_new(&part, root);
    doc.add_content_type(&part, k.ct)?;
    doc.add_rel(&main, &rel_kind, &relative_target(&main, &part))?;
    Ok((part, true))
}

/// One more than the largest note id of the part (at least 1).
fn next_id(root: &El) -> i64 {
    root.els()
        .filter(|e| matches!(e.local(), "footnote" | "endnote"))
        .filter_map(|e| attr(e, "id").and_then(|v| v.trim().parse::<i64>().ok()))
        .max()
        .map_or(1, |m| (m + 1).max(1))
}

#[cfg(test)]
#[path = "owner_note_tests.rs"]
mod tests;
