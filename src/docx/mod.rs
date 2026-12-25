//! docx part-level patch engine (engine A). [`Document`] owns the package through
//! the shared OPC part store ([`Parts`]); only the parts an operation changes are
//! re-serialised, every other part is copied raw.
//!
//! Every element child of `w:body` keeps its origin (index in the original body, or new),
//! so the verification gate can check that blocks the batch did not declare are unchanged.
//!
//! Submodules: `styles` (style and numbering lookup), `text` (paragraph text over runs,
//! replace keeping run properties, run building), `revise` (tracked changes), `build` (new
//! paragraphs, lists, fields, tables), `select` (paragraph selectors), `table` (cells, rows),
//! `hf` (sections, headers/footers), `media` (pictures and hyperlinks), `ops` / `apply` (the
//! op batch and its declared scope), `page` (page size and margins of a section), `format`
//! (paragraph and run formatting of existing content, page breaks), `inspect`, `neutral`
//! (the bundled template).

pub mod apply;
pub mod build;
pub mod builtin_styles;
pub mod comments;
pub mod format;
pub mod hf;
pub mod inspect;
pub mod list_kinds;
pub mod media;
pub mod neutral;
pub mod new_lists;
pub mod ops;
pub mod owner_comment;
pub mod owner_field;
pub mod owner_format;
pub mod owner_hf;
pub mod owner_image;
pub mod owner_indent;
pub mod owner_list;
pub mod owner_note;
pub mod owner_note_delete;
pub mod owner_page;
pub mod owner_paste;
pub mod owner_table;
pub mod owner_table_fill;
pub mod page;
mod para_atoms;
mod para_content;
pub mod para_delete;
pub mod para_edit;
mod para_notes;
mod para_pictures;
pub mod para_places;
pub mod para_replace;
pub mod para_split;
mod para_text;
pub mod para_texts;
mod para_tracked;
pub(crate) mod para_typed;
pub mod replace;
pub mod review;
pub mod revise;
pub mod select;
pub mod step_diff;
pub mod step_undo;
pub mod styles;
pub mod table;
pub mod table_edit;
pub mod target;
pub mod templates;
pub mod text;
pub mod toc;

use std::collections::BTreeSet;
use std::ops::{Deref, DerefMut};

use crate::verifier::xml::{El, Node};
use crate::zip_limits::Limits;

use super::opc::{el_index, EResult, Parts, CONTENT_TYPES};
use revise::Rev;

pub const NS_W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
pub const CT_DOC_MAIN: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
pub const CT_TEMPLATE_MAIN: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.template.main+xml";
pub const CT_HEADER: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml";
pub const CT_FOOTER: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml";

pub struct Document {
    parts: Parts,
    /// The main document part (normally `word/document.xml`).
    pub main: String,
    /// Origin of every element child of `w:body`: its index in the original body, or None
    /// for a block this batch created.
    pub(crate) origin: Vec<Option<usize>>,
    /// Original body blocks this batch changed or removed.
    pub(crate) changed: BTreeSet<usize>,
    /// Tracked-changes context (`document_edit { track_changes: true }`).
    pub(crate) rev: Option<Rev>,
    /// The batch is one of tracked changes, or its twin without them ("accept all").
    pub(crate) tracked_batch: bool,
    pub(crate) styles: Option<styles::Styles>,
    /// Image files new content may use (path as given, bytes).
    pub(crate) media: std::sync::Arc<Vec<(String, Vec<u8>)>>,
    /// Where paragraph indexes count from (`target`): the body unless a header or footer
    /// part or a text box was asked for.
    pub(crate) scope: target::ParaScope,
    /// Origin of the blocks of the focused header or footer part (`ParaScope::Part`).
    focus_origin: Vec<Option<usize>>,
}

impl Deref for Document {
    type Target = Parts;
    fn deref(&self) -> &Parts {
        &self.parts
    }
}

impl DerefMut for Document {
    fn deref_mut(&mut self) -> &mut Parts {
        &mut self.parts
    }
}

/// Element children of `e` (whitespace text nodes skipped).
pub(crate) fn el_count(e: &El) -> usize {
    e.els().count()
}

pub(crate) fn nth_el(e: &El, n: usize) -> Option<&El> {
    e.els().nth(n)
}

pub(crate) fn nth_el_mut(e: &mut El, n: usize) -> Option<&mut El> {
    e.els_mut().nth(n)
}

/// `w:val` (or any prefixed `val`) of a child element.
pub(crate) fn child_val(e: &El, child: &str) -> Option<String> {
    e.child(child)
        .and_then(|c| attr(c, "val"))
        .map(String::from)
}

/// Attribute by local name (`w:val`, `w:id`, …).
pub fn attr<'a>(e: &'a El, name: &str) -> Option<&'a str> {
    e.attrs
        .iter()
        .find(|(k, _)| crate::verifier::xml::local(k) == name && !k.starts_with("xmlns"))
        .map(|(_, v)| v.as_str())
}

/// Paragraph style id (None = the default paragraph style).
pub fn p_style(p: &El) -> Option<String> {
    p.child("pPr").and_then(|x| child_val(x, "pStyle"))
}

impl Document {
    /// Opens a `.docx` package from its bytes; errors when it is not a Word document or it
    /// is over the default [`Limits`].
    pub fn open(bytes: Vec<u8>) -> EResult<Self> {
        Self::open_with_limits(bytes, &Limits::default())
    }

    /// [`Document::open`] with caller-chosen package size limits.
    pub fn open_with_limits(bytes: Vec<u8>, limits: &Limits) -> EResult<Self> {
        let mut parts =
            Parts::open_with_limits(bytes, limits)?.with_hot(crate::hot_parts::shared());
        let main = parts
            .rels_of("")?
            .into_iter()
            .find(|r| r.kind == "officeDocument" && !r.external)
            .map(|r| r.target.trim_start_matches('/').to_string())
            .unwrap_or_else(|| "word/document.xml".into());
        if !parts.has_part(&main) {
            return Err("not a Word document (word/document.xml missing)".into());
        }
        let d = parts.doc(&main)?;
        if d.root.local() != "document" {
            return Err(format!("{main} is not a Word document part"));
        }
        if !d.root.name.starts_with("w:") || d.root.get("xmlns:w") != Some(NS_W) {
            return Err("only transitional OOXML documents with the 'w' prefix are supported (save the file from Word as .docx)".into());
        }
        let n = d
            .root
            .child("body")
            .map(el_count)
            .ok_or("the document has no body")?;
        Ok(Self {
            parts,
            main,
            origin: (0..n).map(Some).collect(),
            changed: BTreeSet::new(),
            rev: None,
            tracked_batch: false,
            styles: None,
            media: Default::default(),
            scope: target::ParaScope::Body,
            focus_origin: Vec::new(),
        })
        .and_then(target::apply_ambient)
    }

    /// A document whose body has these blocks and nothing else, for an edit of paragraphs that are
    /// kept in memory. It has no styles of its own and is never saved.
    pub(crate) fn of_blocks(blocks: Vec<El>) -> EResult<Self> {
        static PACKAGE: std::sync::OnceLock<EResult<std::sync::Arc<[u8]>>> =
            std::sync::OnceLock::new();
        let package = PACKAGE.get_or_init(|| Ok(neutral::template_bytes()?.into()));
        let mut parts = Parts::open_shared(package.clone()?, &Limits::default())?;
        let main = "word/document.xml".to_string();
        let n = blocks.len();
        let mut body = El::new("w:body");
        body.children = blocks.into_iter().map(Node::El).collect();
        let root = El::new("w:document").with_child(body);
        parts.put_parsed(&main, crate::verifier::xml::Doc { decl: None, root });
        Ok(Self {
            parts,
            main,
            origin: vec![None; n],
            changed: BTreeSet::new(),
            rev: None,
            tracked_batch: false,
            styles: None,
            media: Default::default(),
            scope: target::ParaScope::Body,
            focus_origin: Vec::new(),
        })
    }

    /// The part whose root holds the blocks edits address: a focused header, footer or notes
    /// part.
    fn focus_part(&self) -> Option<String> {
        match &self.scope {
            target::ParaScope::Part(p) | target::ParaScope::Note { part: p, .. } => Some(p.clone()),
            _ => None,
        }
    }

    /// Element index of the focused note in its part's root.
    fn focus_note_index(&mut self) -> EResult<Option<usize>> {
        let target::ParaScope::Note { part, id } = self.scope.clone() else {
            return Ok(None);
        };
        let root = &self.doc(&part)?.root;
        target::note_index(root, &id)
            .map(Some)
            .ok_or_else(|| format!("note {id} is not in {part}"))
    }

    /// Whether the focused footnote or endnote has more than one reference in the main part
    /// (F-w-edit WE3): the page draws it at each, so its paragraphs are not edited.
    pub(crate) fn note_shared(&mut self) -> EResult<bool> {
        let target::ParaScope::Note { part, id } = self.scope.clone() else {
            return Ok(false);
        };
        let kind = match self.doc(&part)?.root.local() {
            "endnotes" => "endnoteReference",
            _ => "footnoteReference",
        };
        fn count(e: &El, kind: &str, id: &str, depth: usize) -> usize {
            if depth > 64 {
                return 0;
            }
            let own = usize::from(e.local() == kind && attr(e, "id") == Some(id));
            own + e
                .els()
                .map(|c| count(c, kind, id, depth + 1))
                .sum::<usize>()
        }
        let main = self.main.clone();
        Ok(count(&self.doc(&main)?.root, kind, &id, 0) > 1)
    }

    /// Focuses footnote or endnote `id` of the notes part `part` (F-w-edit WE2): block
    /// indexes then count the note's paragraphs and tables, and the declared scope names the
    /// part.
    pub(crate) fn focus_note(&mut self, part: &str, id: &str) -> EResult<()> {
        let known = self
            .story_parts()?
            .into_iter()
            .any(|(k, t)| matches!(k.as_str(), "footnotes" | "endnotes") && t == part);
        if !known || !self.has_part(part) {
            return Err(format!("{part} is not a notes part of this document"));
        }
        let root = &self.doc(part)?.root;
        if !matches!(root.local(), "footnotes" | "endnotes") {
            return Err(format!("{part} is not a notes part"));
        }
        let at =
            target::note_index(root, id).ok_or_else(|| format!("note {id} is not in {part}"))?;
        let note = nth_el(root, at).ok_or("note")?;
        self.focus_origin = (0..el_count(note)).map(Some).collect();
        self.scope = target::ParaScope::Note {
            part: part.to_string(),
            id: id.to_string(),
        };
        Ok(())
    }

    /// Focuses a header or footer part: block indexes, `block_mut`, `insert_block` and
    /// `remove_block` then work on its root, and the declared scope names it.
    pub(crate) fn focus(&mut self, part: &str) -> EResult<()> {
        let known = self
            .story_parts()?
            .into_iter()
            .any(|(k, t)| matches!(k.as_str(), "header" | "footer") && t == part);
        if !known || !self.has_part(part) {
            return Err(format!("{part} is not a header or footer of this document"));
        }
        let root = &self.doc(part)?.root;
        if !matches!(root.local(), "hdr" | "ftr") {
            return Err(format!("{part} is not a header or footer part"));
        }
        self.focus_origin = (0..el_count(root)).map(Some).collect();
        self.scope = target::ParaScope::Part(part.to_string());
        Ok(())
    }

    /// What an edit declares to the gate: the body's origins and changed blocks, and the
    /// focused part when a header or footer was edited.
    pub(crate) fn declared_scope(&self) -> ops::DocScope {
        ops::DocScope {
            body_map: self.origin.clone(),
            changed: self.changed.clone(),
            stories: self.focus_part().into_iter().collect(),
            ..Default::default()
        }
    }

    /// Body content blocks (what `DocEdited` reports), whichever part is focused.
    pub(crate) fn report_blocks(&mut self) -> EResult<usize> {
        let main = self.main.clone();
        let body = self
            .doc(&main)?
            .root
            .child("body")
            .ok_or_else(|| "no body".to_string())?;
        let n = el_count(body);
        Ok(
            if body.els().last().is_some_and(|e| e.local() == "sectPr") {
                n - 1
            } else {
                n
            },
        )
    }

    pub fn body(&mut self) -> EResult<&El> {
        if let Some(n) = self.focus_note_index()? {
            let p = self.focus_part().unwrap_or_default();
            return nth_el(&self.doc(&p)?.root, n).ok_or_else(|| "no note".to_string());
        }
        let main = match self.focus_part() {
            Some(p) => return Ok(&self.doc(&p)?.root),
            None => self.main.clone(),
        };
        self.doc(&main)?
            .root
            .child("body")
            .ok_or_else(|| "no body".to_string())
    }

    fn body_mut_raw(&mut self) -> EResult<&mut El> {
        if let Some(n) = self.focus_note_index()? {
            let p = self.focus_part().unwrap_or_default();
            self.touch(&p);
            return nth_el_mut(&mut self.doc(&p)?.root, n).ok_or_else(|| "no note".to_string());
        }
        if let Some(p) = self.focus_part() {
            self.touch(&p);
            return Ok(&mut self.doc(&p)?.root);
        }
        let main = self.main.clone();
        self.touch(&main);
        self.doc(&main)?
            .root
            .child_mut("body")
            .ok_or_else(|| "no body".to_string())
    }

    /// Number of body blocks including the final `w:sectPr`.
    pub fn block_count(&mut self) -> EResult<usize> {
        Ok(el_count(self.body()?))
    }

    /// Index of the final section properties (`w:sectPr` as last body child), if any.
    pub(crate) fn final_sect(&mut self) -> EResult<Option<usize>> {
        let b = self.body()?;
        let n = el_count(b);
        Ok(b.els()
            .last()
            .filter(|e| e.local() == "sectPr")
            .map(|_| n - 1))
    }

    /// The final section properties of the main part's body, whichever part is focused (the
    /// text width a picture in a header is sized by).
    pub(crate) fn main_final_sect(&mut self) -> EResult<Option<El>> {
        let main = self.main.clone();
        let body = self
            .doc(&main)?
            .root
            .child("body")
            .ok_or_else(|| "no body".to_string())?;
        Ok(body.els().last().filter(|e| e.local() == "sectPr").cloned())
    }

    /// Blocks that hold content (everything before the final `w:sectPr`).
    pub fn content_blocks(&mut self) -> EResult<usize> {
        let n = self.block_count()?;
        Ok(if self.final_sect()?.is_some() {
            n - 1
        } else {
            n
        })
    }

    pub(crate) fn block(&mut self, i: usize) -> EResult<&El> {
        nth_el(self.body()?, i).ok_or_else(|| format!("block {} does not exist", i + 1))
    }

    /// A body block for editing; the block is declared changed.
    pub(crate) fn block_mut(&mut self, i: usize) -> EResult<&mut El> {
        if self.focus_part().is_none() {
            if let Some(Some(o)) = self.origin.get(i) {
                self.changed.insert(*o);
            }
        }
        nth_el_mut(self.body_mut_raw()?, i).ok_or_else(|| format!("block {} does not exist", i + 1))
    }

    /// A body block for editing without declaring it changed: the caller declares the
    /// narrower change itself (`set_page` → `DocScope::page_setup`).
    pub(crate) fn block_raw_mut(&mut self, i: usize) -> EResult<&mut El> {
        nth_el_mut(self.body_mut_raw()?, i).ok_or_else(|| format!("block {} does not exist", i + 1))
    }

    /// Inserts a new block before element index `at` (never after the final sectPr).
    pub(crate) fn insert_block(&mut self, at: usize, el: El) -> EResult<()> {
        let limit = self.content_blocks()?;
        let at = at.min(limit);
        let body = self.body_mut_raw()?;
        let ci = el_index(body, at).unwrap_or(body.children.len());
        body.children.insert(ci, Node::El(el));
        if self.focus_part().is_some() {
            self.focus_origin.insert(at, None);
        } else {
            self.origin.insert(at, None);
        }
        Ok(())
    }

    pub(crate) fn remove_block(&mut self, at: usize) -> EResult<El> {
        let body = self.body_mut_raw()?;
        let ci = el_index(body, at).ok_or_else(|| format!("block {} does not exist", at + 1))?;
        let Node::El(e) = body.children.remove(ci) else {
            unreachable!("element index")
        };
        if self.focus_part().is_some() {
            self.focus_origin.remove(at);
        } else if let Some(o) = self.origin.remove(at) {
            self.changed.insert(o);
        }
        Ok(e)
    }

    pub fn styles(&mut self) -> EResult<&styles::Styles> {
        if self.styles.is_none() {
            let s = styles::Styles::load(&mut self.parts, &self.main.clone())?;
            self.styles = Some(s);
        }
        Ok(self.styles.as_ref().expect("styles"))
    }

    /// Story parts (headers, footers, footnotes, endnotes, comments) of the main document.
    pub(crate) fn story_parts(&mut self) -> EResult<Vec<(String, String)>> {
        let main = self.main.clone();
        Ok(self
            .rels_of(&main)?
            .into_iter()
            .filter(|r| {
                !r.external
                    && matches!(
                        r.kind.as_str(),
                        "header" | "footer" | "footnotes" | "endnotes" | "comments"
                    )
            })
            .map(|r| (r.kind, r.target))
            .collect())
    }

    /// Turns on tracked changes for the rest of the batch: revision ids continue after the
    /// highest `w:id` used in the document's story parts.
    pub fn enable_tracking(&mut self, author: &str, date: &str) -> EResult<()> {
        let mut max = 0u64;
        let mut names = vec![self.main.clone()];
        names.extend(self.story_parts()?.into_iter().map(|(_, p)| p));
        for n in names {
            if !self.has_part(&n) {
                continue;
            }
            self.doc(&n)?.root.walk(&mut |e| {
                if let Some(v) = attr(e, "id").and_then(|v| v.parse::<u64>().ok()) {
                    max = max.max(v);
                }
            });
        }
        self.rev = Some(Rev::new(author, date, max + 1));
        Ok(())
    }

    /// Empties the body of a template for a new document: every content block goes, only
    /// the final section properties (page layout, headers/footers of the last section) stay.
    /// Earlier section breaks go too, so new content is one section in the template's main
    /// page layout. Returns the number of blocks removed.
    pub fn clear_body(&mut self) -> EResult<usize> {
        let n = self.content_blocks()?;
        for i in (0..n).rev() {
            self.remove_block(i)?;
        }
        Ok(n)
    }

    /// Converts a template package (`.dotx`) to a document by switching the main part's
    /// content type; styles, numbering, headers and footers stay as they are.
    pub fn convert_template_to_document(&mut self) -> EResult<bool> {
        let pn = format!("/{}", self.main);
        let d = self.doc(CONTENT_TYPES)?;
        let mut changed = false;
        for e in d.root.els_mut() {
            if e.local() == "Override"
                && e.get("PartName") == Some(pn.as_str())
                && e.get("ContentType") == Some(CT_TEMPLATE_MAIN)
            {
                e.set("ContentType", CT_DOC_MAIN);
                changed = true;
            }
        }
        if changed {
            self.touch(CONTENT_TYPES);
        }
        Ok(changed)
    }

    /// `w:updateFields` in settings: Word refreshes every field (TOC, SEQ, REF) on open.
    pub(crate) fn set_update_fields(&mut self) -> EResult<bool> {
        let main = self.main.clone();
        let Some(settings) = self
            .rels_of(&main)?
            .into_iter()
            .find(|r| r.kind == "settings" && !r.external)
            .map(|r| r.target)
        else {
            return Ok(false);
        };
        if !self.has_part(&settings) {
            return Ok(false);
        }
        let d = self.doc(&settings)?;
        if let Some(u) = d.root.child_mut("updateFields") {
            if attr(u, "val").is_some_and(|v| matches!(v, "true" | "1" | "on")) {
                return Ok(false);
            }
            u.set("w:val", "true");
        } else {
            const AFTER: [&str; 21] = [
                "hdrShapeDefaults",
                "footnotePr",
                "endnotePr",
                "compat",
                "docVars",
                "rsids",
                "mathPr",
                "attachedSchema",
                "themeFontLang",
                "clrSchemeMapping",
                "doNotIncludeSubdocsInStats",
                "doNotAutoCompressPictures",
                "forceUpgrade",
                "captions",
                "readModeInkLockDown",
                "smartTagType",
                "schemaLibrary",
                "shapeDefaults",
                "doNotEmbedSmartTags",
                "decimalSymbol",
                "listSeparator",
            ];
            super::opc::insert_ordered(
                &mut d.root,
                El::new("w:updateFields").with_attr("w:val", "true"),
                &AFTER,
            );
        }
        self.touch(&settings);
        Ok(true)
    }

    pub fn save(mut self) -> EResult<Vec<u8>> {
        self.sync_text_box_fallbacks()?;
        self.parts.finish()
    }
}

#[cfg(test)]
mod list_edit_tests;
#[cfg(test)]
mod owner_hf_first_tests;
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub mod test_support;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_author;
#[cfg(test)]
mod tests_build;
#[cfg(test)]
mod tests_layout_ops;
#[cfg(test)]
mod tests_template;
#[cfg(test)]
mod tests_tracked;
