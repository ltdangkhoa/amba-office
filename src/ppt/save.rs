//! Saving edits back into the original `.ppt` (BIN7, phase B4 of the binary track).
//!
//! The edit runs on the converted pptx twin with the usual ops and gate. This module then
//! compares the converted original with the edited twin, slide by slide and shape by shape
//! ([`super::twin`]), and writes what differs back into the binary:
//!
//! - **Text** of placeholders, text boxes and notes, with the formatting the slide format bar
//!   sets (bold, italic, underline, size, colour, alignment, bullets, levels): the text atoms
//!   of the shape's `ClientTextbox`, or of its outline entry in the `SlideListWithText`
//!   ([`super::encode`]).
//! - **Move, resize and rotate** of top-level shapes: the `ClientAnchor` and the `FOPT`
//!   rotation; only the containers on the path to them are re-encoded
//!   ([`crate::odraw::write`]).
//! - **Slides added, deleted and reordered**: the `SlideListWithText` entries, the persist
//!   directory, slide ids and notes pages. A new slide gets its layout's text placeholders;
//!   a new slide whose shapes have a fill, line, geometry, rotation or flips (a duplicated
//!   slide) is refused, as those are not written.
//! - **Speaker notes added** to a slide that has none, with a notes master when the deck has
//!   none ([`notes`]).
//!
//! The file is then written as a **compacting full save**: every live persist object once,
//! re-encoded when the edit touched it and otherwise copied byte for byte (persist objects
//! refer to each other by persist id, never by offset, so moving them is safe), followed by a
//! fresh `PersistDirectoryAtom`, one `UserEditAtom` and an updated `Current User` stream. The
//! garbage of earlier incremental saves (old edits, replaced objects, retyped text) is dropped.
//! Every other compound-file stream (Pictures, VBA, embedded OLE storages, summary
//! information) is copied unchanged.
//!
//! Refused with a stable code, leaving the file untouched: new, deleted or reordered shapes,
//! pictures, tables and charts, other shape properties (fill, line, geometry), flips and moves
//! inside a group → `ppt_shape_unsupported`; a notes page with more than the notes text, or
//! removed → `ppt_notes_unsupported`; retyping text with hyperlinks → `ppt_text_unsupported`; a file
//! whose slides did not all convert → `ppt_edit_unsupported`. The owner can always save a
//! `.pptx` copy instead.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::encode::{
    anchor, fopt_rotation, rewrite_block, text_atoms, text_shape, TEXT_BLOCK_MISSING,
};
use super::persist::{rt, Persist};
use super::twin::{self, Sh, Slide};
use super::{text, Converted, PartIndex, PptError};
use crate::odraw::records::{types, Record};
use crate::odraw::write::{record, rewrite, Patch, Patches};
use crate::odraw::{u32_at, Limits};

mod notes;

/// Why an edit cannot be saved as `.ppt`. `code` is a stable key for localized messages.
#[derive(Debug, Clone, PartialEq)]
pub struct SaveError {
    /// `ppt_shape_unsupported`, `ppt_notes_unsupported`, `gate_bin_rejected`, ...
    pub code: &'static str,
    /// What was refused, in English, for logs and the agent.
    pub reason: String,
}

impl SaveError {
    pub(crate) fn new(code: &'static str, reason: impl Into<String>) -> Self {
        Self {
            code,
            reason: reason.into(),
        }
    }
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.reason)
    }
}

impl std::error::Error for SaveError {}

impl From<PptError> for SaveError {
    fn from(e: PptError) -> Self {
        SaveError::new(e.code(), e.to_string())
    }
}

/// What a save re-encoded.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SaveReport {
    /// Text blocks re-encoded.
    pub texts: usize,
    /// Shapes moved, resized or rotated.
    pub shapes_moved: usize,
    /// Slides added.
    pub slides_added: usize,
    /// Slides deleted (with their notes).
    pub slides_deleted: usize,
    /// Notes pages added to slides that had none.
    pub notes_added: usize,
    /// Persist objects copied byte for byte.
    pub objects_copied: usize,
    /// Bytes of earlier incremental saves dropped by the compaction.
    pub garbage_dropped: usize,
}

/// The saved `.ppt` file.
pub struct Saved {
    /// The compound file bytes.
    pub bytes: Vec<u8>,
    /// What was re-encoded.
    pub report: SaveReport,
}

/// The body of a `UserEditAtom` for a file whose edits were lost ([MS-PPT] 2.3.3): major
/// version 3, the document reference and the slide view; the save fills in the rest.
fn new_user_edit(document: u32) -> Vec<u8> {
    let mut e = vec![0u8; 28];
    e[7] = 3;
    e[16..20].copy_from_slice(&document.to_le_bytes());
    e[24] = 1;
    e
}

/// A `CurrentUserAtom` record ([MS-PPT] 2.3.2) without a user name; the save sets
/// `offsetToCurrentEdit` (bytes 16..20).
fn new_current_user() -> Vec<u8> {
    let mut body = Vec::with_capacity(28);
    for v in [0x14u32, 0xE391_C05F, 0] {
        body.extend(v.to_le_bytes());
    }
    // lenUserName 0, docFileVersion 0x03F4, major 3, minor 0, two unused bytes, relVersion 8.
    body.extend([0, 0, 0xF4, 0x03, 3, 0, 0, 0, 8, 0, 0, 0]);
    record(0, 0, rt::CURRENT_USER, &body)
}

fn shape_err(why: impl Into<String>) -> SaveError {
    SaveError::new("ppt_shape_unsupported", why)
}

/// Saves `edited_pptx`, an edit of the converted `original`, back into the `.ppt`.
pub fn save(original: &[u8], edited_pptx: &[u8]) -> Result<Saved, SaveError> {
    let base = super::convert(original)?;
    save_with_base(original, &base, edited_pptx)
}

/// [`save`] with the original already converted (`base`).
pub fn save_with_base(
    original: &[u8],
    base: &Converted,
    edited_pptx: &[u8],
) -> Result<Saved, SaveError> {
    if base.index.incomplete {
        return Err(SaveError::new(
            "ppt_edit_unsupported",
            "some slides of this file could not be read, so it cannot be saved as .ppt",
        ));
    }
    let corrupt = |e: crate::cfb::CfbError| SaveError::new("ppt_corrupt", e.to_string());
    let file =
        crate::cfb::Compound::open(original, &crate::cfb::Limits::default()).map_err(corrupt)?;
    if file.contains(&format!("{}/PowerPoint Document", super::DUAL)) {
        return Err(SaveError::new(
            "ppt_edit_unsupported",
            "this PowerPoint 95 file also keeps a PowerPoint 97 copy; save a .pptx copy to edit it",
        ));
    }
    let stream = file.stream("PowerPoint Document").map_err(corrupt)?;
    let user = file.stream("Current User").unwrap_or_default();
    // A damaged file is saved from its repaired stream, so the output is clean.
    let (stream, _) = super::persist::repair(&stream, &user)?;
    let persist = Persist::read(&stream, &user)?;
    let before = twin::read(&base.pptx).map_err(|e| SaveError::new("ppt_corrupt", e))?;
    let after = twin::read(edited_pptx).map_err(|e| SaveError::new("ppt_edit_failed", e))?;
    let mut plan = Plan::new(&persist)?;
    plan.apply(base, &before, &after)?;
    let (doc_stream, edit_at) = plan.compact()?;
    // A missing or damaged Current User is written anew, so the clean file opens directly.
    let mut cu = match user.get(2..4) {
        Some(t) if user.len() >= 20 && t == rt::CURRENT_USER.to_le_bytes() => user.clone(),
        _ => new_current_user(),
    };
    cu[16..20].copy_from_slice(&(edit_at as u32).to_le_bytes());
    let mut writer = crate::cfb::Writer::copy_of(&file).map_err(corrupt)?;
    writer.replace("PowerPoint Document", doc_stream);
    writer.replace("Current User", cu);
    let bytes = writer.finish().map_err(corrupt)?;
    Ok(Saved {
        bytes,
        report: plan.report,
    })
}

/// One `SlideListWithText` entry: its `SlidePersistAtom` and the text records after it.
struct Entry<'a> {
    atom: &'a Record<'a>,
    texts: Vec<Record<'a>>,
}

fn entries<'a>(doc: &'a Record<'a>, instance: u16) -> Vec<Entry<'a>> {
    let mut out: Vec<Entry<'a>> = Vec::new();
    if let Some(l) = list_of(doc, instance) {
        for c in &l.children {
            if c.rec_type == rt::SLIDE_PERSIST_ATOM {
                out.push(Entry {
                    atom: c,
                    texts: Vec::new(),
                });
            } else if let Some(e) = out.last_mut() {
                e.texts.push(c.clone());
            }
        }
    }
    out
}

fn list_of<'a>(doc: &'a Record<'a>, instance: u16) -> Option<&'a Record<'a>> {
    doc.children
        .iter()
        .find(|c| c.rec_type == rt::SLIDE_LIST_WITH_TEXT && c.instance == instance)
}

/// The record at stream offset `at` inside `rec`.
fn at_offset<'r, 'a>(rec: &'r Record<'a>, at: usize) -> Option<&'r Record<'a>> {
    if rec.offset == at {
        return Some(rec);
    }
    rec.children
        .iter()
        .filter(|c| c.offset <= at && at < c.offset + c.raw.len())
        .find_map(|c| at_offset(c, at))
}

/// What the save writes.
struct Plan<'a> {
    persist: &'a Persist<'a>,
    limits: Limits,
    doc: Record<'a>,
    /// Re-encoded or new persist objects.
    objects: BTreeMap<u32, Vec<u8>>,
    deleted: BTreeSet<u32>,
    /// Outline text rewrites: slide persist id → (block, new atoms, characters changed).
    outline: HashMap<u32, Vec<(usize, Vec<u8>, bool)>>,
    /// The slide list in the new order: existing persist ids, or new entries' atoms.
    order: Vec<Result<u32, Vec<u8>>>,
    structure: bool,
    /// New drawings (id, shapes) for the drawing group's cluster table.
    drawings: Vec<(u32, u32)>,
    /// New notes list entries, slide objects whose `notesIdRef` must name a new notes page,
    /// and a new notes master.
    new_notes: Vec<Vec<u8>>,
    notes_links: Vec<(u32, u32)>,
    notes_master: Option<u32>,
    seed: u32,
    report: SaveReport,
}

impl<'a> Plan<'a> {
    fn new(persist: &'a Persist<'a>) -> Result<Self, SaveError> {
        let limits = Limits::default();
        let doc = persist.object(persist.document, &limits)?;
        let stream = persist.stream;
        let seed = persist
            .edit
            .map_or(0, |at| u32_at(stream, at + 8 + 20))
            .max(persist.offsets.keys().max().map_or(1, |m| m + 1));
        Ok(Plan {
            persist,
            limits,
            doc,
            objects: BTreeMap::new(),
            deleted: BTreeSet::new(),
            outline: HashMap::new(),
            order: Vec::new(),
            structure: false,
            drawings: Vec::new(),
            new_notes: Vec::new(),
            notes_links: Vec::new(),
            notes_master: None,
            seed,
            report: SaveReport::default(),
        })
    }

    fn apply(
        &mut self,
        base: &Converted,
        before: &[Slide],
        after: &[Slide],
    ) -> Result<(), SaveError> {
        let by_id: HashMap<u32, usize> =
            before.iter().enumerate().map(|(k, s)| (s.id, k)).collect();
        let kept: BTreeSet<u32> = after.iter().map(|s| s.id).collect();
        for (k, s) in before.iter().enumerate() {
            if !kept.contains(&s.id) {
                let ix = &base.index.slides[k];
                self.deleted.insert(ix.persist);
                if let Some(n) = &ix.notes {
                    self.deleted.insert(n.persist);
                }
                self.structure = true;
                self.report.slides_deleted += 1;
            }
        }
        let mut last_master: Option<Vec<u8>> = None;
        for s in after {
            match by_id.get(&s.id) {
                Some(&k) => {
                    let ix = &base.index.slides[k];
                    self.order.push(Ok(ix.persist));
                    let slide = self.persist.object(ix.persist, &self.limits)?;
                    last_master = slide.child(rt::SLIDE_ATOM).map(|a| a.raw.to_vec());
                    self.part(&ix.slide, &before[k].shapes, &s.shapes, Some(ix.persist))?;
                    match (&ix.notes, &before[k].notes, &s.notes) {
                        (Some(n), Some(b), Some(a)) => self.part(n, b, a, None)?,
                        (None, None, Some(a)) if has_text(a) => {
                            let id = self.add_notes(ix.slide_id, a)?;
                            self.notes_links.push((ix.persist, id));
                        }
                        (_, Some(_), None) => {
                            return Err(SaveError::new(
                                "ppt_notes_unsupported",
                                "notes pages cannot be removed from a .ppt yet",
                            ))
                        }
                        _ => {}
                    }
                }
                None => {
                    let reference = match &last_master {
                        Some(a) => a.clone(),
                        None => self.first_slide_atom(base)?,
                    };
                    self.new_slide(s, &reference)?;
                }
            }
        }
        let now: Vec<u32> = self
            .order
            .iter()
            .filter_map(|o| o.as_ref().ok().copied())
            .collect();
        let was: Vec<u32> = base
            .index
            .slides
            .iter()
            .map(|s| s.persist)
            .filter(|p| !self.deleted.contains(p))
            .collect();
        self.structure |= now != was;
        Ok(())
    }

    fn first_slide_atom(&self, base: &Converted) -> Result<Vec<u8>, SaveError> {
        let ix = base
            .index
            .slides
            .first()
            .ok_or_else(|| shape_err("a slide can be added only to a deck with slides"))?;
        let slide = self.persist.object(ix.persist, &self.limits)?;
        slide
            .child(rt::SLIDE_ATOM)
            .map(|a| a.raw.to_vec())
            .ok_or_else(|| SaveError::new("ppt_corrupt", "slide without a SlideAtom"))
    }

    /// Writes the shape changes of one slide or notes page.
    fn part(
        &mut self,
        ix: &PartIndex,
        before: &[Sh],
        after: &[Sh],
        slide_persist: Option<u32>,
    ) -> Result<(), SaveError> {
        if before == after {
            return Ok(());
        }
        let ids = |v: &[Sh]| v.iter().map(|s| s.id).collect::<Vec<_>>();
        if ids(before) != ids(after) {
            return Err(shape_err(
                "adding, deleting or reordering shapes is not saved to .ppt yet",
            ));
        }
        let rec = self.persist.object(ix.persist, &self.limits)?;
        let outline = slide_persist
            .and_then(|p| {
                entries(&self.doc, 0)
                    .into_iter()
                    .find(|e| u32_at(e.atom.body(), 0) == p)
            })
            .map(|e| e.texts)
            .unwrap_or_default();
        let mut patches = Patches::new();
        for (b, a) in before.iter().zip(after) {
            if b == a {
                continue;
            }
            if b.rest != a.rest || b.flips != a.flips || b.kind != a.kind {
                return Err(shape_err(format!(
                    "shape {} changed in a way .ppt saving does not support yet (only text, \
                     formatting, move, resize and rotate)",
                    a.id
                )));
            }
            let at = ix
                .shapes
                .iter()
                .find(|m| m.0 == a.id)
                .map(|m| m.1)
                .ok_or_else(|| {
                    shape_err(format!(
                        "shape {} (a table) cannot be edited in a .ppt yet",
                        a.id
                    ))
                })?;
            let container =
                at_offset(&rec, at).ok_or_else(|| shape_err("shape record not found"))?;
            let sp = if container.rec_type == types::SPGR_CONTAINER {
                container
                    .child(types::SP_CONTAINER)
                    .ok_or_else(|| shape_err("group without its shape record"))?
            } else {
                container
            };
            if (b.rect, b.rot) != (a.rect, a.rot) {
                let (Some(rect), true) = (a.rect, a.top) else {
                    return Err(shape_err(
                        "shapes inside a group cannot be moved in a .ppt yet",
                    ));
                };
                let old = sp
                    .child(types::CLIENT_ANCHOR)
                    .ok_or_else(|| shape_err("shape without an anchor"))?;
                patches.insert(old.offset, Patch::Replace(anchor(old, rect, a.rot)?));
                if b.rot != a.rot {
                    let fopt = fopt_rotation(sp.child(types::FOPT), a.rot);
                    match sp.child(types::FOPT) {
                        Some(f) => patches.insert(f.offset, Patch::Replace(fopt)),
                        None => {
                            return Err(shape_err("shape without properties cannot be rotated"))
                        }
                    };
                }
                self.report.shapes_moved += 1;
            }
            if b.text != a.text {
                let (Some(tb), Some(pb), Some(pa)) =
                    (sp.child(types::CLIENT_TEXTBOX), &b.text, &a.text)
                else {
                    return Err(SaveError::new(
                        "ppt_text_unsupported",
                        "text cannot be added to a .ppt shape that has none yet",
                    ));
                };
                let changed = pb.iter().map(|p| p.text()).ne(pa.iter().map(|p| p.text()));
                self.report.texts += 1;
                if let Some(r) = tb.child(rt::OUTLINE_TEXT_REF) {
                    let i = u32_at(r.body(), 0) as usize;
                    let block = text::blocks(&outline)
                        .into_iter()
                        .nth(i)
                        .ok_or_else(|| shape_err("outline text not found"))?;
                    let header = header_of(&outline, i)?;
                    let bytes = text_bytes(&outline, i);
                    let atoms = text_atoms(&block, &header, pb, pa, bytes);
                    let p =
                        slide_persist.ok_or_else(|| shape_err("outline text outside a slide"))?;
                    self.outline.entry(p).or_default().push((i, atoms, changed));
                } else {
                    let block = text::blocks(&tb.children)
                        .into_iter()
                        .next()
                        .unwrap_or_default();
                    let header = header_of(&tb.children, 0)?;
                    let atoms = text_atoms(&block, &header, pb, pa, text_bytes(&tb.children, 0));
                    let kids = rewrite_block(&tb.children, 0, &atoms, changed)?;
                    patches.insert(
                        tb.offset,
                        Patch::Replace(record(tb.ver, tb.instance, tb.rec_type, &kids)),
                    );
                }
            }
        }
        if !patches.is_empty() {
            self.objects.insert(ix.persist, rewrite(&rec, &patches));
        }
        Ok(())
    }

    fn new_slide(&mut self, s: &Slide, reference: &[u8]) -> Result<(), SaveError> {
        let dg = self.next_drawing();
        let mut shapes = Vec::new();
        for (k, sh) in s.shapes.iter().enumerate() {
            if sh.kind != "sp" || !sh.top {
                return Err(shape_err(
                    "a new .ppt slide can hold only text placeholders and text boxes yet",
                ));
            }
            // The new shape is written plain (`text_shape`); a copied slide's fill, line,
            // geometry, rotation or flips would be lost.
            if sh.rot != 0 || sh.flips != (false, false) || !plain_look(&sh.rest) {
                return Err(shape_err(
                    "a new .ppt slide can hold only plain text shapes yet (no fill, line, \
                     rotation or flips); save a .pptx copy",
                ));
            }
            let rect = sh
                .rect
                .or_else(|| {
                    s.layout
                        .iter()
                        .find(|l| l.ph.as_ref().map(|p| &p.0) == sh.ph.as_ref().map(|p| &p.0))
                        .and_then(|l| l.rect)
                })
                .ok_or_else(|| shape_err("a placeholder of the new slide has no position"))?;
            let paras = sh.text.clone().unwrap_or_default();
            shapes.push(text_shape(
                dg * 1024 + 2 + k as u32,
                rect,
                sh.ph.as_ref(),
                &paras,
            ));
        }
        let drawing = self.drawing(dg, shapes);
        let slide_id = self.next_slide_id();
        let notes = match s.notes.as_deref().filter(|n| has_text(n)) {
            Some(n) => self.add_notes(slide_id, n)?,
            None => 0,
        };
        let mut atom = reference.to_vec();
        if atom.len() >= 8 + 20 {
            atom[8 + 16..8 + 20].copy_from_slice(&notes.to_le_bytes());
        }
        let slide = record(0xF, 0, rt::SLIDE, &[atom, drawing].concat());
        let persist = self.take_persist_id();
        self.objects.insert(persist, slide);
        let mut spa = Vec::new();
        for v in [persist, 0, 0, slide_id, 0] {
            spa.extend(v.to_le_bytes());
        }
        self.order
            .push(Err(record(0, 0, rt::SLIDE_PERSIST_ATOM, &spa)));
        self.structure = true;
        self.report.slides_added += 1;
        Ok(())
    }

    fn next_drawing(&self) -> u32 {
        let fdgg = self.fdgg().map(|r| r.body()).unwrap_or(&[]);
        let n = (u32_at(fdgg, 4) as usize).saturating_sub(1);
        let max = (0..n).map(|i| u32_at(fdgg, 16 + i * 8)).max().unwrap_or(0);
        max.max(self.drawings.iter().map(|d| d.0).max().unwrap_or(0)) + 1
    }

    fn next_slide_id(&self) -> u32 {
        let used = entries(&self.doc, 0)
            .iter()
            .map(|e| u32_at(e.atom.body(), 12))
            .chain(
                self.order
                    .iter()
                    .filter_map(|o| o.as_ref().err().map(|b| u32_at(b, 8 + 12))),
            )
            .max()
            .unwrap_or(255);
        used.max(255) + 1
    }

    fn fdgg(&self) -> Option<&Record<'a>> {
        self.doc
            .child(rt::PP_DRAWING_GROUP)?
            .child(types::DGG_CONTAINER)?
            .child(0xF006)
    }

    /// The document container with its slide lists and drawing group updated.
    fn document(&self) -> Result<Option<Vec<u8>>, SaveError> {
        if !self.structure
            && self.outline.is_empty()
            && self.drawings.is_empty()
            && self.notes_master.is_none()
        {
            return Ok(None);
        }
        let mut patches = Patches::new();
        let slides = entries(&self.doc, 0);
        let list =
            list_of(&self.doc, 0).ok_or_else(|| SaveError::new("ppt_corrupt", "no slide list"))?;
        let mut body = Vec::new();
        for o in &self.order {
            match o {
                Err(atom) => body.extend_from_slice(atom),
                Ok(p) => {
                    let e = slides
                        .iter()
                        .find(|e| u32_at(e.atom.body(), 0) == *p)
                        .ok_or_else(|| {
                            SaveError::new("ppt_corrupt", "slide missing from the slide list")
                        })?;
                    body.extend_from_slice(e.atom.raw);
                    let mut texts: Vec<u8> = e.texts.iter().flat_map(|r| r.raw.to_vec()).collect();
                    for (i, atoms, changed) in self.outline.get(p).into_iter().flatten() {
                        let reparsed = crate::odraw::records::parse(&texts, 0, &self.limits)
                            .map_err(|e| SaveError::new("ppt_corrupt", e.to_string()))?;
                        texts = rewrite_block(&reparsed, *i, atoms, *changed)?;
                    }
                    body.extend(texts);
                }
            }
        }
        let mut lists = record(list.ver, list.instance, list.rec_type, &body);
        lists.extend(self.notes_patches(&mut patches)?);
        patches.insert(list.offset, Patch::Replace(lists));
        if !self.drawings.is_empty() {
            let f = self
                .fdgg()
                .ok_or_else(|| shape_err("this file has no drawing group to add a slide to"))?;
            let mut b = f.body().to_vec();
            if b.len() < 16 {
                return Err(SaveError::new(
                    "ppt_corrupt",
                    "drawing group header too short",
                ));
            }
            let get = |b: &[u8], i: usize| u32_at(b, i);
            let mut spid_max = get(&b, 0);
            let (mut cidcl, mut csp, mut cdg) = (get(&b, 4), get(&b, 8), get(&b, 12));
            for &(dg, n) in &self.drawings {
                b.extend(dg.to_le_bytes());
                b.extend(n.to_le_bytes());
                spid_max = spid_max.max(dg * 1024 + n);
                cidcl += 1;
                csp += n;
                cdg += 1;
            }
            for (i, v) in [spid_max, cidcl, csp, cdg].into_iter().enumerate() {
                b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
            }
            patches.insert(
                f.offset,
                Patch::Replace(record(f.ver, f.instance, f.rec_type, &b)),
            );
        }
        Ok(Some(rewrite(&self.doc, &patches)))
    }

    /// Writes the stream: live objects (copied or re-encoded) in their original order, new
    /// objects, the persist directory and one user edit. Returns the stream and the edit's
    /// offset.
    fn compact(&mut self) -> Result<(Vec<u8>, usize), SaveError> {
        for (slide, id) in std::mem::take(&mut self.notes_links) {
            self.link_notes(slide, id)?;
        }
        if let Some(doc) = self.document()? {
            self.objects.insert(self.persist.document, doc);
        }
        let stream = self.persist.stream;
        let mut live: Vec<(u32, usize)> = self
            .persist
            .offsets
            .iter()
            .filter(|(id, _)| !self.deleted.contains(id))
            .map(|(id, at)| (*id, *at))
            .collect();
        live.sort_by_key(|x| x.1);
        let mut out = Vec::with_capacity(stream.len());
        let mut dir: BTreeMap<u32, u32> = BTreeMap::new();
        let mut kept_bytes = 0usize;
        for (id, at) in live {
            let edited = self.objects.contains_key(&id);
            let Ok(r) =
                super::persist::record_at(stream.get(at..).unwrap_or_default(), at, &self.limits)
            else {
                // A damaged file's directory can point at bytes that hold no record: nothing
                // reads them, so the clean file leaves them out.
                if edited {
                    return Err(SaveError::new(
                        "ppt_corrupt",
                        format!("persist object {id}"),
                    ));
                }
                continue;
            };
            dir.insert(id, out.len() as u32);
            let raw = r.raw;
            kept_bytes += raw.len();
            match self.objects.remove(&id) {
                Some(b) => out.extend(b),
                None => {
                    out.extend_from_slice(raw);
                    self.report.objects_copied += 1;
                }
            }
        }
        for (id, b) in std::mem::take(&mut self.objects) {
            dir.insert(id, out.len() as u32);
            out.extend(b);
        }
        self.report.garbage_dropped = stream.len().saturating_sub(kept_bytes);
        let dir_at = out.len();
        out.extend(record(0, 0, rt::PERSIST_DIRECTORY, &directory(&dir)));
        let edit_at = out.len();
        let mut e = match self.persist.edit {
            Some(at) => {
                // Keep the optional encryptSessionPersistIdRef slot when the old edit has one,
                // so a decrypted deck can be locked again after the save (`offcrypto::relock`).
                let old_len = u32_at(stream, at + 4) as usize;
                let keep = if old_len >= 32 { 32 } else { 28 };
                stream
                    .get(at + 8..at + 8 + keep)
                    .ok_or_else(|| SaveError::new("ppt_corrupt", "user edit too short"))?
                    .to_vec()
            }
            None => new_user_edit(self.persist.document),
        };
        let last_slide = u32_at(&e, 0);
        let slide_ids: Vec<u32> = self.slide_ids();
        if !slide_ids.contains(&last_slide) {
            e[0..4].copy_from_slice(&slide_ids.first().copied().unwrap_or(0).to_le_bytes());
        }
        e[8..12].copy_from_slice(&0u32.to_le_bytes());
        e[12..16].copy_from_slice(&(dir_at as u32).to_le_bytes());
        let seed = self.seed.max(dir.keys().max().map_or(1, |m| m + 1));
        e[20..24].copy_from_slice(&seed.to_le_bytes());
        out.extend(record(0, 0, rt::USER_EDIT, &e));
        Ok((out, edit_at))
    }

    fn slide_ids(&self) -> Vec<u32> {
        let slides = entries(&self.doc, 0);
        self.order
            .iter()
            .map(|o| match o {
                Ok(p) => slides
                    .iter()
                    .find(|e| u32_at(e.atom.body(), 0) == *p)
                    .map_or(0, |e| u32_at(e.atom.body(), 12)),
                Err(atom) => u32_at(atom, 8 + 12),
            })
            .collect()
    }
}

/// A `PersistDirectoryAtom` body: runs of consecutive ids (at most 4095 each).
fn directory(dir: &BTreeMap<u32, u32>) -> Vec<u8> {
    let mut out = Vec::new();
    let ids: Vec<(u32, u32)> = dir.iter().map(|(a, b)| (*a, *b)).collect();
    let mut i = 0;
    while i < ids.len() {
        let mut j = i + 1;
        while j < ids.len() && ids[j].0 == ids[j - 1].0 + 1 && j - i < 4095 {
            j += 1;
        }
        out.extend((ids[i].0 | ((j - i) as u32) << 20).to_le_bytes());
        for (_, at) in &ids[i..j] {
            out.extend(at.to_le_bytes());
        }
        i = j;
    }
    out
}

/// Whether `rest` (a shape's canonical XML without its box and text) looks like the plain
/// text shape [`text_shape`] writes: a rectangle with no fill, no line and no theme style.
fn plain_look(rest: &str) -> bool {
    const DRAWN: [&str; 10] = [
        "solidFill",
        "gradFill",
        "blipFill",
        "pattFill",
        "grpFill",
        "custGeom",
        "fillRef",
        "lnRef",
        "effectRef",
        "ln w=",
    ];
    let geometry_ok = rest
        .match_indices("prstGeom prst=\"")
        .all(|(i, m)| rest[i + m.len()..].starts_with("rect\""));
    geometry_ok && !DRAWN.iter().any(|d| rest.contains(d))
}

fn has_text(shapes: &[Sh]) -> bool {
    shapes.iter().any(|s| {
        s.text
            .as_ref()
            .is_some_and(|t| t.iter().any(|p| !p.text().is_empty()))
    })
}

/// The raw `TextHeaderAtom` of block `i` of a record list.
fn header_of(list: &[Record<'_>], i: usize) -> Result<Vec<u8>, SaveError> {
    list.iter()
        .filter(|r| r.rec_type == rt::TEXT_HEADER)
        .nth(i)
        .map(|r| r.raw.to_vec())
        .ok_or_else(|| SaveError::new("ppt_text_unsupported", TEXT_BLOCK_MISSING))
}

/// Whether block `i` stores its characters as Latin-1 bytes.
fn text_bytes(list: &[Record<'_>], i: usize) -> bool {
    let mut at: Option<usize> = None;
    for r in list {
        if r.rec_type == rt::TEXT_HEADER {
            at = Some(at.map_or(0, |a| a + 1));
        } else if at == Some(i) && r.rec_type == rt::TEXT_BYTES {
            return true;
        }
    }
    false
}
