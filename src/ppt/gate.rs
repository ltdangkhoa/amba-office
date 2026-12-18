//! The binary save gate for `.ppt` (`gate_bin`, BIN7): checks a file written by
//! [`super::save`] before it replaces the original. The pptx gate has already checked the edit
//! on the twin; this gate checks the binary that carries it:
//!
//! 1. **Container**: [`crate::cfb::validate`] finds no error, the set of streams is the same,
//!    and every stream other than `PowerPoint Document` and `Current User` is byte-identical.
//! 2. **Persist directory**: the file needs no repair (a damaged original is saved from its
//!    repaired stream, and the ledger compares with that); `Current User` points at the one
//!    `UserEditAtom`, which ends the chain; every directory offset holds a whole record; the document reference is a
//!    `DocumentContainer`; every slide list entry resolves to a slide, master or notes
//!    (entries the original already leaves dangling excepted); a new notes page is linked
//!    to its slide both ways and a new notes master reference resolves.
//! 3. **Ledger**: every persist object of the original that the edit scope does not name (the
//!    edited slides with their notes, deleted slides, the document) is present and
//!    byte-identical.
//! 4. **Round trip**: the output converted again shows the edited twin's slide order, and per
//!    slide and notes page the same text with its stated formatting, the same boxes and
//!    rotations (within a master unit of rounding), and on slides the same kind, flips and
//!    other properties (fill, line, geometry: the shape's XML without its box and text).

use std::collections::BTreeSet;

use super::persist::{rt, Persist};
use super::twin::{self, Para, Sh};
use super::Converted;
use crate::gate_bin::BinReport;
use crate::odraw::records::Record;
use crate::odraw::{u32_at, Limits};
use crate::pptx::ops::{DeckScope, SlideStep};

/// Two master units of rounding, in EMU.
const ROUNDING: i64 = 3_200;

/// Checks `out`, the `.ppt` saved from `original` (converted as `base`) with the edit
/// `edited_pptx`/`scope`.
pub fn verify_save(
    original: &[u8],
    base: &Converted,
    edited_pptx: &[u8],
    out: &[u8],
    scope: &DeckScope,
) -> BinReport {
    let mut r = BinReport::default();
    let limits = crate::cfb::Limits::default();
    let report = crate::cfb::validate(out);
    if !report.ok() {
        r.fail(format!("container: {:?}", report.issues));
    }
    let (Ok(a), Ok(b)) = (
        crate::cfb::Compound::open(original, &limits),
        crate::cfb::Compound::open(out, &limits),
    ) else {
        r.fail("container: cannot open");
        return r.done();
    };
    let paths = |c: &crate::cfb::Compound<'_>| -> BTreeSet<String> {
        c.entries().map(|e| e.path.clone()).collect()
    };
    // A save writes a Current User the original lost.
    let mut want = paths(&a);
    want.extend(
        paths(&b)
            .into_iter()
            .filter(|p| p.trim_start_matches('/') == "Current User"),
    );
    if want != paths(&b) {
        r.fail("container: the set of streams and storages changed");
    }
    for e in a.entries().filter(|e| e.kind == crate::cfb::Kind::Stream) {
        let name = e.path.trim_start_matches('/');
        if name != "PowerPoint Document"
            && name != "Current User"
            && a.stream(&e.path).ok() != b.stream(&e.path).ok()
        {
            r.fail(format!("container: stream {} changed", e.path));
        }
    }
    let streams = |c: &crate::cfb::Compound<'_>| {
        (
            c.stream("PowerPoint Document").unwrap_or_default(),
            c.stream("Current User").unwrap_or_default(),
        )
    };
    let ((sa, ua), (sb, ub)) = (streams(&a), streams(&b));
    // A damaged original is saved from its repaired stream, so the ledger compares with that.
    let sa = match super::persist::repair(&sa, &ua) {
        Ok((fixed, _)) => fixed.into_owned(),
        Err(_) => sa,
    };
    match (Persist::read(&sa, &ua), Persist::read(&sb, &ub)) {
        (Ok(pa), Ok(pb)) => {
            clean(&pb, &ub, &mut r);
            directory(&pa, &pb, &ub, &mut r);
            ledger(&pa, &pb, base, scope, &mut r);
        }
        (_, Err(e)) | (Err(e), _) => r.fail(format!("persist directory: {e}")),
    }
    round_trip(out, edited_pptx, &mut r);
    r.done()
}

/// The saved file needs no repair of its own: its edit chain is whole and no record runs past
/// its container, whatever the original needed.
fn clean(p: &Persist<'_>, user: &[u8], r: &mut BinReport) {
    let mut repairs = p.repairs.clone();
    if let Ok((_, more)) = super::persist::repair(p.stream, user) {
        repairs.extend(more);
    }
    repairs.dedup();
    if !repairs.is_empty() {
        r.fail(format!(
            "persist directory: the saved file is damaged: {repairs:?}"
        ));
    }
}

fn directory(original: &Persist<'_>, p: &Persist<'_>, user: &[u8], r: &mut BinReport) {
    let s = p.stream;
    let Some(edit) = p.edit else {
        return r.fail("persist directory: no user edit");
    };
    if u32_at(user, 16) as usize != edit {
        r.fail("persist directory: Current User does not point at the user edit");
    }
    if u32_at(s, edit + 8 + 8) != 0 {
        r.fail("persist directory: the user edit chain does not end");
    }
    let limits = Limits::default();
    for (id, at) in &p.offsets {
        if s.get(*at..)
            .map(|b| super::persist::record_at(b, *at, &limits))
            .is_none_or(|x| x.is_err())
        {
            r.fail(format!(
                "persist directory: object {id} at {at} is not a whole record"
            ));
        }
    }
    let Ok(doc) = p.object(p.document, &limits) else {
        return r.fail("persist directory: no document");
    };
    if doc.rec_type != rt::DOCUMENT {
        r.fail("persist directory: the document reference is not a DocumentContainer");
    }
    // Entries the original already leaves dangling (damaged or lenient files) are not
    // the save's doing; every other entry must resolve.
    let dangling = unresolved(original);
    for id in unresolved(p).difference(&dangling) {
        r.fail(format!(
            "persist directory: slide list entry {id} does not resolve"
        ));
    }
    notes_links(original, p, &doc, r);
}

/// Slide list entries whose persist object is missing or of the wrong kind.
fn unresolved(p: &Persist<'_>) -> BTreeSet<u32> {
    let limits = Limits::default();
    let Ok(doc) = p.object(p.document, &limits) else {
        return BTreeSet::new();
    };
    let mut out = BTreeSet::new();
    for l in doc.children_of(rt::SLIDE_LIST_WITH_TEXT) {
        let want: &[u16] = match l.instance {
            0 => &[rt::SLIDE],
            1 => &[rt::MAIN_MASTER, rt::SLIDE],
            _ => &[rt::NOTES],
        };
        for e in l.children_of(rt::SLIDE_PERSIST_ATOM) {
            let id = u32_at(e.body(), 0);
            if !p
                .object(id, &limits)
                .is_ok_and(|o| want.contains(&o.rec_type))
            {
                out.insert(id);
            }
        }
    }
    out
}

/// A notes page or notes master the save wrote must be linked both ways ([MS-PPT]): the
/// notes master from `DocumentAtom.notesMasterPersistIdRef` (with `slideIdRef` 0), a notes
/// page from a notes list entry whose slide names it in `SlideAtom.notesIdRef`.
fn notes_links(original: &Persist<'_>, p: &Persist<'_>, doc: &Record<'_>, r: &mut BinReport) {
    let limits = Limits::default();
    let notes_of = |id: u32| {
        p.object(id, &limits)
            .ok()
            .filter(|o| o.rec_type == rt::NOTES)
            .and_then(|o| o.child(rt::NOTES_ATOM).map(|a| u32_at(a.body(), 0)))
    };
    let master = doc
        .child(rt::DOCUMENT_ATOM)
        .map_or(0, |a| u32_at(a.body(), 24));
    let original_doc = original.object(original.document, &limits).ok();
    let was = original_doc
        .as_ref()
        .and_then(|d| d.child(rt::DOCUMENT_ATOM).map(|a| u32_at(a.body(), 24)));
    // Notes entries the original lists already (even dangling ones) are not new pages.
    let listed: BTreeSet<u32> = original_doc
        .iter()
        .flat_map(|d| d.children_of(rt::SLIDE_LIST_WITH_TEXT))
        .filter(|l| l.instance == 2)
        .flat_map(|l| l.children_of(rt::SLIDE_PERSIST_ATOM))
        .map(|e| u32_at(e.body(), 0))
        .collect();
    if Some(master) != was && master != 0 && notes_of(master) != Some(0) {
        r.fail("persist directory: the new notes master reference does not resolve");
    }
    let list = |i: u16| {
        doc.children_of(rt::SLIDE_LIST_WITH_TEXT)
            .filter(move |l| l.instance == i)
            .flat_map(|l| l.children_of(rt::SLIDE_PERSIST_ATOM))
            .map(|e| (u32_at(e.body(), 0), u32_at(e.body(), 12)))
    };
    let slide_notes: Vec<(u32, u32)> = list(0)
        .map(|(persist, id)| {
            let notes = p
                .object(persist, &limits)
                .ok()
                .and_then(|s| s.child(rt::SLIDE_ATOM).map(|a| u32_at(a.body(), 16)))
                .unwrap_or(0);
            (id, notes)
        })
        .collect();
    for (persist, notes_id) in list(2).filter(|e| !listed.contains(&e.0)) {
        let linked =
            notes_of(persist).is_some_and(|slide| slide_notes.contains(&(slide, notes_id)));
        if !linked {
            r.fail(format!(
                "persist directory: new notes page {persist} is not linked to its slide"
            ));
        }
    }
}

fn ledger(
    a: &Persist<'_>,
    b: &Persist<'_>,
    base: &Converted,
    scope: &DeckScope,
    r: &mut BinReport,
) {
    let limits = Limits::default();
    let ids: Vec<u32> = twin::read(&base.pptx)
        .map(|v| v.iter().map(|s| s.id).collect())
        .unwrap_or_default();
    let mut free: BTreeSet<u32> = BTreeSet::from([a.document]);
    let deleted: BTreeSet<u32> = scope
        .steps
        .iter()
        .filter_map(|s| match s {
            SlideStep::Delete { id } => Some(*id),
            _ => None,
        })
        .collect();
    for (k, ix) in base.index.slides.iter().enumerate() {
        let Some(&id) = ids.get(k) else { continue };
        if scope.shapes.contains_key(&id) || scope.notes.contains(&id) || deleted.contains(&id) {
            free.insert(ix.persist);
            free.extend(ix.notes.as_ref().map(|n| n.persist));
        }
    }
    for id in a.offsets.keys().filter(|id| !free.contains(id)) {
        // An object the original cannot read itself is left out of a clean save.
        let Ok(x) = a.object(*id, &limits) else {
            continue;
        };
        let Ok(y) = b.object(*id, &limits) else {
            r.fail(format!("ledger: persist object {id} went missing"));
            continue;
        };
        if x.raw != y.raw {
            r.fail(format!(
                "ledger: persist object {id} changed outside the edit"
            ));
        }
    }
    // New objects come only with new slides, or as notes pages (and a notes master) for
    // slides whose notes the edit names.
    let new_ok = |id: &u32| {
        !scope.new_slides.is_empty()
            || (!scope.notes.is_empty()
                && b.object(*id, &limits)
                    .is_ok_and(|o| o.rec_type == rt::NOTES))
    };
    if b.offsets
        .keys()
        .any(|id| !a.offsets.contains_key(id) && !new_ok(id))
    {
        r.fail("ledger: new persist objects outside the edit");
    }
}

/// Per character of a paragraph list: the character and the formatting `p` states.
type Chars = Vec<(
    char,
    Option<bool>,
    Option<bool>,
    Option<bool>,
    Option<u16>,
    Option<[u8; 3]>,
)>;

fn chars(ps: &[Para]) -> Chars {
    let mut out = Chars::new();
    for (k, p) in ps.iter().enumerate() {
        if k > 0 {
            out.push(('\r', None, None, None, None, None));
        }
        for run in &p.runs {
            for c in run.text.chars() {
                out.push((c, run.bold, run.italic, run.underline, run.size, run.color));
            }
        }
    }
    out
}

fn same_text(got: &[Para], want: &[Para]) -> Result<(), String> {
    let (g, w) = (chars(got), chars(want));
    if g.iter().map(|c| c.0).ne(w.iter().map(|c| c.0)) {
        let t = |v: &Chars| v.iter().map(|c| c.0).collect::<String>();
        return Err(format!("text {:?} ≠ {:?}", t(&g), t(&w)));
    }
    for (i, (x, y)) in g.iter().zip(&w).enumerate() {
        let stated = |a: Option<bool>, b: Option<bool>| b.is_none() || a == b;
        if !(stated(x.1, y.1) && stated(x.2, y.2) && stated(x.3, y.3))
            || (y.4.is_some() && x.4 != y.4)
            || (y.5.is_some() && x.5 != y.5)
        {
            return Err(format!("character {i} ({:?}) formatting differs", y.0));
        }
    }
    for (k, (x, y)) in got.iter().zip(want).enumerate() {
        if x.level != y.level
            || (y.align.is_some() && x.align.unwrap_or(0) != y.align.unwrap_or(0))
            || (y.bullet.is_some() && x.bullet != y.bullet)
        {
            return Err(format!("paragraph {k} level, alignment or bullet differs"));
        }
    }
    Ok(())
}

/// `look`: also the kind, flips and other properties (slides; a notes page is its text).
fn same_shapes(at: &str, got: &[Sh], want: &[Sh], look: bool, r: &mut BinReport) {
    if got.len() != want.len() {
        return r.fail(format!(
            "round trip: {at} has {} shapes, the edit {}",
            got.len(),
            want.len()
        ));
    }
    for (x, y) in got.iter().zip(want) {
        if let (Some(a), Some(b)) = (x.rect, y.rect) {
            if a.iter().zip(&b).any(|(p, q)| (p - q).abs() > ROUNDING)
                || (x.rot - y.rot).abs() > 600
            {
                r.fail(format!("round trip: {at} shape {} box {a:?} ≠ {b:?}", y.id));
            }
        }
        if look && (x.kind != y.kind || x.flips != y.flips || x.rest != y.rest) {
            r.fail(format!(
                "round trip: {at} shape {} lost properties the edit has (fill, line, \
                 geometry or flips)",
                y.id
            ));
        }
        let empty = |t: &Option<Vec<Para>>| {
            t.as_ref()
                .is_none_or(|v| v.iter().all(|p| p.text().is_empty()))
        };
        match (&x.text, &y.text) {
            (Some(a), Some(b)) => {
                if let Err(e) = same_text(a, b) {
                    if !(empty(&x.text) && empty(&y.text)) {
                        r.fail(format!("round trip: {at} shape {}: {e}", y.id));
                    }
                }
            }
            _ if empty(&x.text) && empty(&y.text) => {}
            _ => r.fail(format!(
                "round trip: {at} shape {} text present on one side only",
                y.id
            )),
        }
    }
}

fn round_trip(out: &[u8], edited: &[u8], r: &mut BinReport) {
    let got = match super::convert(out)
        .map_err(|e| e.to_string())
        .and_then(|c| twin::read(&c.pptx))
    {
        Ok(v) => v,
        Err(e) => return r.fail(format!("round trip: {e}")),
    };
    let Ok(want) = twin::read(edited) else {
        return r.fail("round trip: cannot read the edited deck");
    };
    if got.len() != want.len() {
        return r.fail(format!(
            "round trip: {} slides, the edit has {}",
            got.len(),
            want.len()
        ));
    }
    for (k, (g, w)) in got.iter().zip(&want).enumerate() {
        same_shapes(&format!("slide {}", k + 1), &g.shapes, &w.shapes, true, r);
        let notes = |s: &twin::Slide| s.notes.clone().unwrap_or_default();
        let (gn, wn) = (notes(g), notes(w));
        if !(gn.is_empty() && wn.iter().all(|s| s.text.is_none())) {
            same_shapes(&format!("notes {}", k + 1), &gn, &wn, false, r);
        }
    }
}
