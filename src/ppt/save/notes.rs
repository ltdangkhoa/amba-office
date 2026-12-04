//! Speaker notes added to a slide that has none (BIN27).
//!
//! A new notes page is a `NotesContainer` ([MS-PPT] 2.5.6): a `NotesAtom` naming the slide,
//! a drawing with the slide image and notes body placeholders, and the colour scheme of the
//! first main master. It gets a new persist id, an entry in the notes `SlideListWithText`
//! (created when the deck has none) and the slide's `SlideAtom.notesIdRef` points at it.
//! A deck without a notes master (`DocumentAtom.notesMasterPersistIdRef` 0, common in files
//! from other writers) first gets a minimal one with the same two placeholders.

use super::super::encode::{notes_shape, EMU_PER_MASTER};
use super::super::persist::rt;
use super::super::twin::Sh;
use super::{entries, list_of, Plan, SaveError};
use crate::odraw::records::{parse_one, types};
use crate::odraw::u32_at;
use crate::odraw::write::{record, Patch, Patches};

/// `placementId` of the slide image and notes body on a notes page, and on the notes master.
const SLIDE_IMAGE: u8 = 0x0B;
const NOTES_BODY: u8 = 0x0C;
const MASTER_SLIDE_IMAGE: u8 = 0x05;
const MASTER_NOTES_BODY: u8 = 0x06;

/// `NotesAtom.slideFlags` of a notes page: master objects, scheme and background.
const FOLLOW_MASTER: u16 = 0x0007;

/// A portrait page (7.5 × 10 in) when the document states no notes size.
const DEFAULT_NOTES_SIZE: (i64, i64) = (4320, 5760);

fn notes_err(why: &str) -> SaveError {
    SaveError::new("ppt_notes_unsupported", why)
}

fn notes_atom(slide_id: u32, flags: u16) -> Vec<u8> {
    let mut b = slide_id.to_le_bytes().to_vec();
    b.extend(flags.to_le_bytes());
    b.extend([0, 0]);
    record(1, 0, rt::NOTES_ATOM, &b)
}

/// The usual box of a notes placeholder on a `w` × `h` page (master units), in EMU.
fn default_rect(kind: u8, (w, h): (i64, i64)) -> [i64; 4] {
    let r = if matches!(kind, SLIDE_IMAGE | MASTER_SLIDE_IMAGE) {
        [
            w * 125 / 1000,
            h * 75 / 1000,
            w * 750 / 1000,
            h * 375 / 1000,
        ]
    } else {
        [w / 10, h * 475 / 1000, w * 800 / 1000, h * 450 / 1000]
    };
    r.map(|v| (v as f64 * EMU_PER_MASTER).round() as i64)
}

impl Plan<'_> {
    /// Adds the notes page `shapes` (the twin's new notes slide) to the slide `slide_id`.
    /// Returns the new notes id for the slide's `SlideAtom`.
    pub(super) fn add_notes(&mut self, slide_id: u32, shapes: &[Sh]) -> Result<u32, SaveError> {
        self.ensure_notes_master()?;
        let size = self.notes_size();
        let dg = self.next_drawing();
        let mut out = Vec::new();
        for (k, sh) in shapes.iter().enumerate() {
            let kind = match sh.ph.as_ref().map(|p| p.0.as_str()) {
                Some("sldImg") => SLIDE_IMAGE,
                Some("body") => NOTES_BODY,
                _ => {
                    return Err(notes_err(
                        "a new .ppt notes page can hold only the notes text",
                    ))
                }
            };
            if sh.kind != "sp" || !sh.top {
                return Err(notes_err(
                    "a new .ppt notes page can hold only the notes text",
                ));
            }
            let rect = sh.rect.unwrap_or_else(|| default_rect(kind, size));
            let position = sh.ph.as_ref().and_then(|p| p.1).unwrap_or(0);
            let paras = sh.text.as_deref().unwrap_or(&[]);
            out.push(notes_shape(
                dg * 1024 + 2 + k as u32,
                rect,
                kind,
                position,
                paras,
            ));
        }
        let drawing = self.drawing(dg, out);
        let notes_id = self.next_notes_id();
        let body = [notes_atom(slide_id, FOLLOW_MASTER), drawing, self.scheme()].concat();
        let persist = self.take_persist_id();
        self.objects
            .insert(persist, record(0xF, 0, rt::NOTES, &body));
        let mut spa = Vec::new();
        for v in [persist, 0, 0, notes_id, 0] {
            spa.extend(v.to_le_bytes());
        }
        self.new_notes
            .push(record(0, 0, rt::SLIDE_PERSIST_ATOM, &spa));
        self.report.notes_added += 1;
        Ok(notes_id)
    }

    /// Writes a notes master when the document names none (or names a missing one).
    fn ensure_notes_master(&mut self) -> Result<(), SaveError> {
        if self.notes_master.is_some() {
            return Ok(());
        }
        let id = u32_at(&self.document_atom()?, 24);
        if id != 0
            && self
                .persist
                .object(id, &self.limits)
                .is_ok_and(|o| o.rec_type == rt::NOTES)
        {
            return Ok(());
        }
        let size = self.notes_size();
        let dg = self.next_drawing();
        let shapes = [MASTER_SLIDE_IMAGE, MASTER_NOTES_BODY]
            .iter()
            .enumerate()
            .map(|(k, &kind)| {
                notes_shape(
                    dg * 1024 + 2 + k as u32,
                    default_rect(kind, size),
                    kind,
                    k as u32,
                    &[],
                )
            })
            .collect();
        let drawing = self.drawing(dg, shapes);
        let body = [notes_atom(0, 0), drawing, self.scheme()].concat();
        let persist = self.take_persist_id();
        self.objects
            .insert(persist, record(0xF, 0, rt::NOTES, &body));
        self.notes_master = Some(persist);
        Ok(())
    }

    pub(super) fn take_persist_id(&mut self) -> u32 {
        let id = self.seed;
        self.seed += 1;
        id
    }

    /// The body of the `DocumentAtom`.
    fn document_atom(&self) -> Result<Vec<u8>, SaveError> {
        self.doc
            .child(rt::DOCUMENT_ATOM)
            .filter(|a| a.body().len() >= 28)
            .map(|a| a.body().to_vec())
            .ok_or_else(|| SaveError::new("ppt_corrupt", "the document atom is missing"))
    }

    /// `DocumentAtom.notesSize` in master units.
    fn notes_size(&self) -> (i64, i64) {
        let b = self.document_atom().unwrap_or_default();
        let (w, h) = (u32_at(&b, 8) as i32 as i64, u32_at(&b, 12) as i32 as i64);
        if w > 0 && h > 0 && w <= 0x7FFF && h <= 0x7FFF {
            (w, h)
        } else {
            DEFAULT_NOTES_SIZE
        }
    }

    /// The colour scheme of the first main master, else PowerPoint's default one.
    fn scheme(&self) -> Vec<u8> {
        entries(&self.doc, 1)
            .iter()
            .filter_map(|e| {
                self.persist
                    .object(u32_at(e.atom.body(), 0), &self.limits)
                    .ok()
            })
            .find_map(|m| {
                m.children
                    .iter()
                    .find(|c| c.rec_type == rt::COLOR_SCHEME && c.body().len() == 32)
                    .map(|c| c.raw.to_vec())
            })
            .unwrap_or_else(|| {
                let colors = [
                    0x00FF_FFFFu32,
                    0,
                    0x0080_8080,
                    0,
                    0x0000_CCFF,
                    0x0099_3333,
                    0x0099_9900,
                    0x0099_CC00,
                ];
                let b: Vec<u8> = colors.iter().flat_map(|c| c.to_le_bytes()).collect();
                record(0, 1, rt::COLOR_SCHEME, &b)
            })
    }

    /// A notes id no notes page uses yet (slide ids are left out too, to stay unambiguous).
    fn next_notes_id(&self) -> u32 {
        let listed = [0, 2]
            .into_iter()
            .flat_map(|i| entries(&self.doc, i))
            .map(|e| u32_at(e.atom.body(), 12));
        let new = self.new_notes.iter().map(|b| u32_at(b, 8 + 12));
        let slides = self
            .order
            .iter()
            .filter_map(|o| o.as_ref().err().map(|b| u32_at(b, 8 + 12)));
        listed
            .chain(new)
            .chain(slides)
            .max()
            .unwrap_or(255)
            .max(255)
            + 1
    }

    /// A `PPDrawing` with the patriarch and `shapes`; registers drawing `dg` for the
    /// drawing group's cluster table.
    pub(super) fn drawing(&mut self, dg: u32, shapes: Vec<Vec<u8>>) -> Vec<u8> {
        let n = shapes.len() as u32;
        self.drawings.push((dg, n + 2));
        let mut fsp = (dg * 1024).to_le_bytes().to_vec();
        fsp.extend(5u32.to_le_bytes());
        let mut group = record(
            0xF,
            0,
            types::SP_CONTAINER,
            &[
                record(1, 0, types::FSPGR, &[0; 16]),
                record(2, 0, types::FSP, &fsp),
            ]
            .concat(),
        );
        group.extend(shapes.concat());
        let mut fdg = (n + 1).to_le_bytes().to_vec();
        fdg.extend((dg * 1024 + n + 1).to_le_bytes());
        let dg_body = [
            record(0, dg as u16, types::FDG, &fdg),
            record(0xF, 0, types::SPGR_CONTAINER, &group),
        ]
        .concat();
        record(
            0xF,
            0,
            rt::DRAWING,
            &record(0xF, 0, types::DG_CONTAINER, &dg_body),
        )
    }

    /// Points the `SlideAtom.notesIdRef` of slide object `slide` at `notes_id`.
    pub(super) fn link_notes(&mut self, slide: u32, notes_id: u32) -> Result<(), SaveError> {
        let mut bytes = match self.objects.remove(&slide) {
            Some(b) => b,
            None => self.persist.object(slide, &self.limits)?.raw.to_vec(),
        };
        let at = parse_one(&bytes, 0, &self.limits)
            .ok()
            .and_then(|r| {
                r.child(rt::SLIDE_ATOM)
                    .filter(|a| a.body().len() >= 20)
                    .map(|a| a.offset)
            })
            .ok_or_else(|| SaveError::new("ppt_corrupt", "slide without a SlideAtom"))?;
        bytes[at + 8 + 16..at + 8 + 20].copy_from_slice(&notes_id.to_le_bytes());
        self.objects.insert(slide, bytes);
        Ok(())
    }

    /// Document patches for the notes: the notes list (kept entries plus new ones) and the
    /// notes master reference. A deck without a notes list gets one after the slide list,
    /// returned as bytes for the caller to write next to it.
    pub(super) fn notes_patches(&self, patches: &mut Patches) -> Result<Vec<u8>, SaveError> {
        if let Some(m) = self.notes_master {
            let atom = self
                .doc
                .child(rt::DOCUMENT_ATOM)
                .ok_or_else(|| SaveError::new("ppt_corrupt", "the document atom is missing"))?;
            let mut b = self.document_atom()?;
            b[24..28].copy_from_slice(&m.to_le_bytes());
            patches.insert(
                atom.offset,
                Patch::Replace(record(atom.ver, atom.instance, atom.rec_type, &b)),
            );
        }
        if self.deleted.is_empty() && self.new_notes.is_empty() {
            return Ok(Vec::new());
        }
        let mut kept: Vec<u8> = entries(&self.doc, 2)
            .iter()
            .filter(|e| !self.deleted.contains(&u32_at(e.atom.body(), 0)))
            .flat_map(|e| {
                let mut v = e.atom.raw.to_vec();
                v.extend(e.texts.iter().flat_map(|r| r.raw.to_vec()));
                v
            })
            .collect();
        kept.extend(self.new_notes.concat());
        match list_of(&self.doc, 2) {
            Some(l) => {
                patches.insert(
                    l.offset,
                    Patch::Replace(record(l.ver, l.instance, l.rec_type, &kept)),
                );
                Ok(Vec::new())
            }
            None if self.new_notes.is_empty() => Ok(Vec::new()),
            None => Ok(record(0xF, 2, rt::SLIDE_LIST_WITH_TEXT, &kept)),
        }
    }
}
