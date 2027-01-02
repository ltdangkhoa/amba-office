//! For an editor of the page view: the pages with the links between their lines
//! ([`Session::document_page_with_links`]), the questions the links do not answer
//! ([`Session::document_hit`], [`Session::document_step`]), and which layout was handed out last: an
//! edit with a place of another one is refused.

use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use amba_office::display;
use amba_office::docx_layout::{ParagraphFragment, StoryKind, TurnedText, STORY_BASE};
use amba_office_view::{Area, Dir, NoAnswer, Page, PageLinks, Place, Range, Side, TextModel};
use serde::Serialize;

use crate::error::read_error;
use crate::held::there;
use crate::text_page::text_page;
use crate::write::{check_base, same_version};
use crate::{DocumentPage, LaidDocument, Session, SessionError, ShownLayout, Target, Version};

/// Layouts whose number is remembered, and viewers.
const KEPT_NUMBERS: usize = 256;

type View = (PathBuf, bool);

/// The last number given to a layout. No two sessions of a process give the same one.
static LAST: AtomicU32 = AtomicU32::new(0);

/// One list for the process, as with the locks of the files: a part of an app can show a file in one
/// session and write it in another.
static CURRENT: Mutex<ShownList> = Mutex::new(ShownList(Vec::new()));

/// The layouts the viewers of a file were last answered with, the newest first, at most
/// [`KEPT_NUMBERS`]. One that is not here is not current: an edit with a place of it is refused.
struct ShownList(Vec<Shown>);

impl ShownList {
    fn add(&mut self, new: Shown) {
        let known = |s: &Shown| s.by == new.by && s.path == new.path && s.markup == new.markup;
        self.0.retain(|s| !known(s));
        self.0.insert(0, new);
        self.0.truncate(KEPT_NUMBERS);
    }

    fn has(&self, file: &Path, generation: u32) -> bool {
        let mut own = self.0.iter().filter(|s| s.file == file);
        own.any(|s| s.generation == generation)
    }
}

struct Shown {
    /// The session that showed it, and the path it knows the file by.
    by: u32,
    path: PathBuf,
    /// The canonical path.
    file: PathBuf,
    markup: bool,
    generation: u32,
}

fn next_number() -> u32 {
    let last = LAST.fetch_add(1, Ordering::Relaxed);
    last.wrapping_add(1).max(1)
}

fn current() -> MutexGuard<'static, ShownList> {
    CURRENT.lock().unwrap_or_else(|p| p.into_inner())
}

fn canonical(path: &Path) -> PathBuf {
    there(|| path.canonicalize()).unwrap_or_else(|_| path.to_path_buf())
}

/// Whether the layout `generation` is the last one a viewer of `path` was answered with.
pub(crate) fn is_current(path: &Path, generation: u32) -> bool {
    let file = canonical(path);
    current().has(&file, generation)
}

/// A layout with its number. `bool`: its first pages alone.
type Known = (View, Version, bool, u32);

/// The numbers of the layouts of a session.
pub(crate) struct Generations {
    own: u32,
    /// The newest first.
    known: Mutex<Vec<Known>>,
}

impl Default for Generations {
    fn default() -> Generations {
        Generations {
            own: next_number(),
            known: Mutex::default(),
        }
    }
}

impl Generations {
    fn known(&self) -> MutexGuard<'_, Vec<Known>> {
        self.known.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub(crate) fn number(&self, view: View, version: &Version, first: bool) -> u32 {
        let mut known = self.known();
        let same = |k: &&Known| k.0 == view && k.1 == *version && k.2 == first;
        if let Some(k) = known.iter().find(same) {
            return k.3;
        }
        let number = next_number();
        known.insert(0, (view, version.clone(), first, number));
        known.truncate(KEPT_NUMBERS);
        number
    }

    /// Notes that a viewer of `path` is answered with this layout: places are taken from it now, and
    /// from no older one of this view.
    pub(crate) fn hand_out(&self, path: &Path, markup: bool, generation: u32) {
        let shown = Shown {
            by: self.own,
            path: path.to_path_buf(),
            file: canonical(path),
            markup,
            generation,
        };
        current().add(shown);
    }

    /// Nobody of this session views `path` any more. The file itself can be gone by now.
    pub(crate) fn release(&self, path: &Path) {
        self.known().retain(|k| k.0 .0 != path);
        current().0.retain(|s| s.by != self.own || s.path != path);
    }
}

impl Drop for Generations {
    fn drop(&mut self) {
        current().0.retain(|s| s.by != self.own);
    }
}

/// The links of one page as bytes, without the number of the layout.
struct Linked {
    body: Vec<u8>,
    depends_on: RangeInclusive<u32>,
}

/// The links of the pages that were asked for, each written once.
pub(crate) struct KeptLinks(Vec<OnceLock<Arc<Linked>>>);

impl KeptLinks {
    pub(crate) fn of(pages: usize) -> KeptLinks {
        KeptLinks((0..pages).map(|_| OnceLock::new()).collect())
    }

    /// Takes the links of `old` over for the pages that are not `changed`, and answers for which of
    /// them they are other ones in `new`. `self` is part of `new`.
    pub(crate) fn carry_over(
        &self,
        new: &LaidDocument,
        old: &LaidDocument,
        changed: &[u32],
    ) -> Vec<u32> {
        let mut out = Vec::new();
        for (i, (own, known)) in self.0.iter().zip(&old.links.0).enumerate() {
            let page = i as u32;
            let Some(known) = known
                .get()
                .filter(|_| changed.binary_search(&page).is_err())
            else {
                continue;
            };
            let gone = self.0.len()..old.links.0.len();
            let gone = !gone.is_empty() && *known.depends_on.end() as usize >= gone.start;
            if !gone && !changed.iter().any(|c| known.depends_on.contains(c)) {
                let _ = own.set(known.clone());
            } else if new.linked(page).is_none_or(|l| l.body != known.body) {
                out.push(page);
            }
        }
        out
    }

    /// Takes over what is known of the same layout, made before.
    pub(crate) fn share(&self, same: &KeptLinks) {
        for (own, known) in self.0.iter().zip(&same.0) {
            if let Some(known) = known.get() {
                let _ = own.set(known.clone());
            }
        }
    }

    /// For test runs: whether each is what would be written now.
    pub(crate) fn are_right(&self, laid: &LaidDocument) -> bool {
        let mut kept = self.0.iter().enumerate();
        kept.all(|(i, l)| match l.get().filter(|_| laid.lines.are_here()) {
            Some(l) => (laid.write_links(i as u32)).is_none_or(|new| new.body == l.body),
            None => true,
        })
    }
}

impl LaidDocument {
    /// The text of page `page`; `None` when the lines were dropped.
    fn text(&self, page: u32) -> Option<Arc<Page>> {
        let make = |lines, turned: &[TurnedText]| text_page(&self.doc, page, lines, turned);
        self.lines.text(page as usize, make)
    }

    /// The pages to look for a place on: the one it names, the nearest one with its paragraph, and
    /// the first one, as a header row can be drawn again on the others.
    fn pages_of(&self, from: StepFrom) -> Vec<u32> {
        let all = self.doc.fragments.iter().chain(&self.doc.story_fragments);
        let own = all.filter(|f| f.paragraph == from.paragraph);
        let own: Vec<u32> = own.map(|f| f.page).collect();
        let nearest = own.iter().min_by_key(|p| p.abs_diff(from.page));
        let mut out = vec![from.page];
        out.extend(nearest);
        out.extend(own.iter().min());
        out.dedup();
        out
    }

    fn pages_with_notes(&self) -> impl Iterator<Item = u32> + '_ {
        let of_a_note = |f: &&ParagraphFragment| {
            let story = f.paragraph.checked_sub(STORY_BASE);
            let story = story.and_then(|i| self.doc.stories.get(i as usize));
            story.is_some_and(|s| matches!(s.kind, StoryKind::Footnote | StoryKind::Endnote))
        };
        let fragments = self.doc.story_fragments.iter().filter(of_a_note);
        fragments.map(|f| f.page)
    }

    /// Asks a model of the document that has `pages`, and loads the pages it lacks for the answer.
    /// `None` when the lines were dropped.
    fn ask<T>(
        &self,
        pages: impl Iterator<Item = u32>,
        question: impl Fn(&TextModel) -> Result<T, NoAnswer>,
    ) -> Option<Result<T, NoAnswer>> {
        let count = self.doc.pages.len() as u32;
        let mut model = TextModel::new(count);
        model.set_pages_with_notes(self.pages_with_notes());
        for page in pages.filter(|p| *p < count) {
            model.set_page(page, self.text(page)?);
        }
        loop {
            match question(&model) {
                Err(NoAnswer::Page { page, .. }) if page < count && !model.has_page(page) => {
                    model.set_page(page, self.text(page)?);
                }
                answer => return Some(answer),
            }
        }
    }

    fn write_links(&self, page: u32) -> Option<Linked> {
        let around = page.saturating_sub(1)..=page.saturating_add(1);
        let links = self.ask(around, |m| m.links(page))?.ok()?;
        Some(Linked {
            body: links.body(page),
            depends_on: links.depends_on(page),
        })
    }

    fn linked(&self, page: u32) -> Option<&Arc<Linked>> {
        let kept = self.links.0.get(page as usize)?;
        if kept.get().is_none() {
            let _ = kept.set(Arc::new(self.write_links(page)?));
        }
        kept.get()
    }
}

/// The place a step starts from, as the lines name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepFrom {
    /// The paragraph.
    pub paragraph: u32,
    /// The offset in it.
    pub offset: u32,
    /// The end of the upper line, where the offset has two places.
    pub side: Side,
    /// The page it is on. When the paragraph is on others only, the nearest of them is meant.
    pub page: u32,
}

/// What a step passes.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum StepBy {
    /// A character.
    Char,
    /// A word.
    Word,
    /// A line, to the place nearest to `goal_x`.
    Line {
        /// The caret's x before the first of several steps.
        goal_x: f32,
    },
    /// A height, points.
    Page {
        /// The caret's x before the first of several steps.
        goal_x: f32,
        /// The height of the view.
        distance: f32,
    },
    /// To the end of the line.
    LineEdge,
    /// To the end of the text: the document's, the note's, the header's.
    StoryEdge,
    /// To the end of the document.
    DocumentEdge,
    /// The word there with the space after it, as a double click takes it.
    WordAt,
    /// The paragraph there.
    ParagraphAt,
    /// Nothing: the answer is the place itself. For a place on a page the viewer has not loaded, and
    /// for an offset inside text whose places are not known; there it is the nearer end of that text.
    Place,
}

/// A question to [`Session::document_step`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DocumentStep {
    /// Where the caret is.
    pub from: StepFrom,
    /// What it passes.
    pub by: StepBy,
    /// Which way. It says nothing for [`StepBy::WordAt`], [`StepBy::ParagraphAt`] and
    /// [`StepBy::Place`].
    pub dir: Dir,
    /// Which text is edited.
    pub area: Area,
}

/// A caret place, with what it is drawn with. Serializes to JSON in camel case.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct DocumentPlace {
    /// The page.
    pub page: u32,
    /// The piece of the page.
    pub piece: u32,
    /// The line of the piece.
    pub line: u32,
    /// The place on the line, by offset; those inside right-to-left text count.
    pub index: u32,
    /// The paragraph.
    pub paragraph: u32,
    /// The offset in it.
    pub offset: u32,
    /// `before` at the end of a line that goes on in the next one, else `after`.
    pub side: &'static str,
    /// Its x on the page.
    pub x: f32,
}

/// The answer to a question: a place, or a range. Serializes to JSON in camel case.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct DocumentPlaces {
    /// The number of the layout.
    pub generation: u32,
    /// The place, or the range's start.
    pub from: DocumentPlace,
    /// The same place, or the range's end.
    pub to: DocumentPlace,
    /// Whether the x are exact. They are estimates inside text drawn from right to left. Where the
    /// layout knows no offset inside such text either, the answer is an end of it.
    pub exact: bool,
}

/// What a model answers, ready to be sent.
fn places(
    m: &TextModel,
    range: Range,
    exact: bool,
    generation: u32,
) -> Result<DocumentPlaces, NoAnswer> {
    let mut exact = exact;
    let mut place = |p: Place| {
        let spot = m.spot(p)?;
        exact &= !spot.estimated;
        Ok(DocumentPlace {
            page: p.page,
            piece: p.piece,
            line: p.line,
            index: spot.index,
            paragraph: p.paragraph,
            offset: p.offset,
            side: match p.side {
                Side::Before => "before",
                Side::After => "after",
            },
            x: spot.x,
        })
    };
    let (from, to) = (place(range.from)?, place(range.to)?);
    Ok(DocumentPlaces {
        generation,
        from,
        to,
        exact,
    })
}

fn step(m: &TextModel, ask: &DocumentStep) -> Result<(Range, bool), NoAnswer> {
    let one = |p: Place| Range::new(p, p);
    if ask.by == StepBy::DocumentEdge {
        return Ok((one(m.document_edge(ask.dir)?), true));
    }
    let f = ask.from;
    let (from, known) = match m.place(f.paragraph, f.offset, f.side, f.page) {
        Ok(from) => (from, true),
        Err(NoAnswer::RightToLeft { before, after }) => match (ask.by, ask.dir) {
            (StepBy::WordAt, _) => return Ok((Range::new(before, after), false)),
            (StepBy::Place, _) => {
                let to_end = after.offset.saturating_sub(f.offset);
                let first = f.offset.saturating_sub(before.offset) <= to_end;
                return Ok((one(if first { before } else { after }), false));
            }
            (_, Dir::Forward) => (before, false),
            (_, Dir::Back) => (after, false),
        },
        Err(e) => return Err(e),
    };
    let to = match ask.by {
        StepBy::Place => one(from),
        StepBy::Char => one(m.step_char(from, ask.dir)?),
        StepBy::Word => one(m.step_word(from, ask.dir)?),
        StepBy::Line { goal_x } => one(m.step_line(from, ask.dir, goal_x, ask.area)?),
        StepBy::Page { goal_x, distance } => {
            one(m.step_page(from, ask.dir, goal_x, distance, ask.area)?)
        }
        StepBy::LineEdge => one(m.line_edge(from, ask.dir)?),
        StepBy::StoryEdge => one(m.story_edge(from, ask.dir)?),
        StepBy::DocumentEdge => one(m.document_edge(ask.dir)?),
        StepBy::ParagraphAt => m.paragraph(from)?,
        StepBy::WordAt => match m.word_and_space(from) {
            Err(NoAnswer::RightToLeft { before, after }) => {
                return Ok((Range::new(before, after), false));
            }
            word => word?,
        },
    };
    Ok((to, known))
}

impl Session {
    /// [`document_page_with_lines`](Session::document_page_with_lines) with the links of the page's
    /// lines: where the arrow keys go from each, where words start and end, and the places inside
    /// text drawn from right to left. An editor that has them looks up and follows; it works no place
    /// out.
    ///
    /// They are of the layout `held` with its number; when that is not kept any more, this is a
    /// [`Conflict`](SessionError::Conflict).
    pub fn document_page_with_links(
        &self,
        t: &Target,
        page: u32,
        held: &ShownLayout,
    ) -> Result<DocumentPage, SessionError> {
        let laid = self.laid_with_lines(t, held)?;
        let pages = laid.doc.pages.len();
        let Some(drawn) = laid.doc.pages.get(page as usize) else {
            return Err(SessionError::invalid(
                "no_page",
                format!("No page {page}: the document has {pages} pages"),
            ));
        };
        let both = laid.lines.page(page as usize).zip(laid.linked(page));
        let (lines, linked) = both.ok_or_else(|| self.dropped(t))?;
        // Asked after the links are noted. An update hands its layout out before it compares the
        // links, so either it knows these, or this page is refused here.
        if held.generation.is_some_and(|g| !is_current(&t.path, g)) {
            return Err(other_layout(laid.version.clone()));
        }
        let version = laid.version.as_str();
        Ok(DocumentPage {
            drawing: display::encode(&drawn.list),
            lines: Some(lines),
            links: Some(PageLinks::with_head(
                &linked.body,
                page,
                laid.generation,
                version,
            )),
        })
    }

    /// The place nearest to a point of page `page` in the layout `held`, for a click the lines do
    /// not answer. `None` where there is no text. A layout that is not the last one handed out is a
    /// [`Conflict`](SessionError::Conflict), as for an edit.
    pub fn document_hit(
        &self,
        t: &Target,
        held: &ShownLayout,
        (page, x, y): (u32, f32, f32),
        area: Area,
    ) -> Result<Option<DocumentPlaces>, SessionError> {
        let laid = self.laid_to_ask(t, held)?;
        self.answer(t, &laid, vec![page], |m| {
            let (place, known) = match m.hit(page, x, y, area) {
                Err(NoAnswer::RightToLeft { before, after }) => {
                    let far = |p: Place| Ok::<f32, NoAnswer>((m.spot(p)?.x - x).abs());
                    match far(before)? <= far(after)? {
                        true => (before, false),
                        false => (after, false),
                    }
                }
                place => (place?, true),
            };
            Ok((Range::new(place, place), known))
        })
    }

    /// Where a key takes the caret in the layout `held`, for a step the links do not answer: they
    /// have none for a page, for example, and lead to pages the viewer has not loaded. `None` where
    /// there is no such text. A layout that is not the last one handed out is a
    /// [`Conflict`](SessionError::Conflict), as for an edit.
    pub fn document_step(
        &self,
        t: &Target,
        held: &ShownLayout,
        ask: &DocumentStep,
    ) -> Result<Option<DocumentPlaces>, SessionError> {
        let laid = self.laid_to_ask(t, held)?;
        let pages = laid.pages_of(ask.from);
        self.answer(t, &laid, pages, |m| step(m, ask))
    }

    fn answer(
        &self,
        t: &Target,
        laid: &LaidDocument,
        pages: Vec<u32>,
        question: impl Fn(&TextModel) -> Result<(Range, bool), NoAnswer>,
    ) -> Result<Option<DocumentPlaces>, SessionError> {
        let answer = laid.ask(pages.into_iter(), |m| {
            let (range, known) = question(m)?;
            places(m, range, known, laid.generation)
        });
        Ok(answer.ok_or_else(|| self.dropped(t))?.ok())
    }

    /// The lines went while they were read: a newer version came.
    fn dropped(&self, t: &Target) -> SessionError {
        let now = Version::of_file(&t.path).ok();
        SessionError::conflict(now, "the document changed while the page was read")
    }

    /// Whether an edit made on `base` would be refused because the file is at another version, or
    /// because `base` names a layout ([`PageLayout::seen`](crate::page_layout::PageLayout::seen))
    /// that is not the last one handed out. For a host that writes a file in its own way.
    pub fn check_version(&self, t: &Target, base: &Version) -> Result<(), SessionError> {
        check_base(
            &t.path,
            &Version::of_file(&t.path).map_err(read_error)?,
            base,
        )
    }

    /// The layout `held`, for a question about a place in it.
    fn laid_to_ask(
        &self,
        t: &Target,
        held: &ShownLayout,
    ) -> Result<Arc<LaidDocument>, SessionError> {
        let laid = self.laid_with_lines(t, held)?;
        match held.generation {
            Some(g) if !is_current(&t.path, g) => Err(other_layout(laid.version.clone())),
            _ => Ok(laid),
        }
    }

    /// The layout `held` with its lines, and no other one.
    fn laid_with_lines(
        &self,
        t: &Target,
        held: &ShownLayout,
    ) -> Result<Arc<LaidDocument>, SessionError> {
        let now = self.document_version(t)?;
        same_version(&now, &held.version)?;
        let docs = self.documents();
        docs.note_lines(&t.path);
        let is_it = |l: &Arc<LaidDocument>| {
            l.lines.are_here() && held.generation.is_none_or(|g| g == l.generation)
        };
        // The very one the viewer was answered with: an update compares with its links.
        let shown = docs.shown_as(&t.path, held);
        let may_be_first = held.partial || held.generation.is_some();
        let before = shown.clone();
        let first = || docs.cached_first(&t.path, &now, held.markup);
        let kept = shown.filter(is_it);
        let kept = kept.or_else(|| first().filter(|l| may_be_first && is_it(l)));
        let laid = match kept {
            Some(laid) => laid,
            None => {
                let read = || docs.get(&t.path, &now, held.markup);
                self.reading(&t.path).run(read)?
            }
        };
        same_version(&laid.version, &held.version)?;
        if !is_it(&laid) {
            return Err(other_layout(now));
        }
        // Its lines were dropped meanwhile and it was laid out again.
        let same =
            |b: &Arc<LaidDocument>| b.generation == laid.generation && !Arc::ptr_eq(b, &laid);
        if let Some(before) = before.filter(same) {
            laid.links.share(&before.links);
            docs.remember(&t.path, &laid);
        }
        Ok(laid)
    }
}

pub(crate) fn other_layout(now: Version) -> SessionError {
    SessionError::conflict(
        Some(now),
        "the place is from another layout of the document",
    )
}

#[cfg(test)]
#[path = "document_links_tests.rs"]
mod tests;
