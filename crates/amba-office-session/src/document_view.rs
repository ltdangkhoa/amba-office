//! Text documents as pages: [`Session::document_layout`], [`Session::document_page`],
//! [`Session::document_update`] and what goes with them.

use std::sync::Arc;

use amba_office::docx_layout::{join_page, LineBytes};

use crate::document_cache::check_layable;
use crate::page_layout::PageLayout;
use crate::pdf::{self, pages_pdf, PdfOptions};
use crate::reads::go_on;
use crate::session::version_of;
use crate::text_page::text_page;
use crate::{LaidDocument, PageUpdate, Session, SessionError, Target, Version};

/// The most pages laid out ahead of the rest.
const MAX_FIRST_PAGES: u32 = 20;

/// A question to [`Session::document_layout`].
#[derive(Debug, Clone, Copy, Default)]
#[non_exhaustive]
pub struct LayoutAsk {
    /// Show tracked changes: deleted text struck through, insertions underlined. Otherwise the
    /// document is laid out as if all of them were accepted.
    pub markup: bool,
    /// Keep the answer as the base of a later [`Session::document_update`].
    pub updates: bool,
    /// Lay out with the text lines of the pages, for an editor that reads them with
    /// [`Session::document_page_with_lines`].
    pub lines: bool,
    /// Answer with this many pages (1 to 20) when the document is not laid out yet.
    pub first_pages: Option<u32>,
}

impl LayoutAsk {
    /// The whole document, with tracked changes shown when `markup`.
    pub fn new(markup: bool) -> LayoutAsk {
        LayoutAsk {
            markup,
            ..LayoutAsk::default()
        }
    }

    /// For a viewer that goes on with [`Session::document_update`].
    pub fn with_updates(mut self) -> Self {
        self.updates = true;
        self
    }

    /// For an editor: the layout has text lines, and beside each offset the one the lines count.
    /// So have the updates and layouts of this file that follow, until
    /// [`close`](Session::close).
    pub fn with_lines(mut self) -> Self {
        self.lines = true;
        self
    }

    /// The first `pages` pages at once; the rest comes with [`Session::document_update`].
    pub fn first(mut self, pages: u32) -> Self {
        self.updates = true;
        self.first_pages = Some(pages);
        self
    }
}

/// The layout a viewer holds: which version of the file, and which view of it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ShownLayout {
    /// The version ([`PageLayout::file_version`]).
    pub version: Version,
    /// Tracked changes are shown.
    pub markup: bool,
    /// Only the first pages are laid out ([`PageLayout::partial`]).
    pub partial: bool,
    /// The layout's number ([`PageLayout::generation`]), for what is answered from its lines.
    pub generation: Option<u32>,
    /// It has text lines ([`LayoutAsk::with_lines`]), and so have its updates.
    pub lines: bool,
}

impl ShownLayout {
    /// The whole layout of `version`, with tracked changes shown when `markup`. `version` can also
    /// be [`PageLayout::seen`]: that layout and no other.
    pub fn new(version: impl Into<Version>, markup: bool) -> ShownLayout {
        let seen = version.into();
        ShownLayout {
            version: seen.file(),
            markup,
            partial: false,
            generation: seen.split().1,
            lines: false,
        }
    }

    /// How a viewer names it: its version, or [`PageLayout::seen`] when the number is known.
    fn asked(&self) -> String {
        let version = &self.version;
        let seen = self.generation.map(|g| version.seen_in(g));
        seen.as_ref().unwrap_or(version).to_string()
    }

    /// With text lines, for an editor.
    pub fn with_lines(mut self) -> Self {
        self.lines = true;
        self
    }

    /// With only the first pages laid out when `partial`.
    pub fn partial(mut self, partial: bool) -> Self {
        self.partial = partial;
        self
    }

    /// The layout with this number and no other.
    pub fn with_generation(mut self, generation: u32) -> Self {
        self.generation = Some(generation);
        self
    }
}

/// What a viewer holds after it was answered with this layout.
impl From<&PageLayout> for ShownLayout {
    fn from(l: &PageLayout) -> ShownLayout {
        ShownLayout::new(l.file_version.as_str(), l.markup)
            .partial(l.partial.is_some())
            .with_generation(l.generation)
    }
}

/// One page, from [`Session::document_page`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DocumentPage {
    /// What to draw, as [`amba_office::display::decode`] reads it.
    pub drawing: Vec<u8>,
    /// Its text lines with every caret place, when they were asked for
    /// ([`Session::document_page_with_lines`]).
    pub lines: Option<LineBytes>,
    /// Where the keys go from each line, as [`amba_office_view::PageLinks::from_bytes`] reads it,
    /// when it was asked for ([`Session::document_page_with_links`]).
    pub links: Option<Vec<u8>>,
}

impl DocumentPage {
    /// The page as one answer: the drawing alone, or both parts put together
    /// ([`amba_office::docx_layout::join_page`]) when it has lines. Links stand before them and say
    /// how long they are.
    pub fn into_bytes(self) -> Vec<u8> {
        let page = match &self.lines {
            Some(lines) => join_page(lines, &self.drawing),
            None => self.drawing,
        };
        match self.links {
            Some(mut out) => {
                out.extend(page);
                out
            }
            None => page,
        }
    }
}

impl Session {
    /// Lays out a `.docx`, `.docm`, `.dotx`, `.dotm` or `.doc` file as pages with the fonts of
    /// [`Ports::fonts`](crate::Ports::fonts), and answers where everything stands. Pages are then
    /// asked for one by one with [`document_page`](Session::document_page).
    ///
    /// The layout is kept, so another call for the same version of the file does no work. After
    /// an edit only the paragraphs that changed are measured again.
    ///
    /// With [`LayoutAsk::first`], a document that is not laid out yet answers with its first
    /// pages ([`PageLayout::partial`] is set) while another thread lays out the rest, which
    /// [`document_update`](Session::document_update) then brings. A document that shows its page
    /// count or a table of contents is always answered whole: its first pages depend on the rest.
    pub fn document_layout(&self, t: &Target, ask: &LayoutAsk) -> Result<PageLayout, SessionError> {
        self.reading(&t.path).run(|| self.lay_out(t, ask))
    }

    fn lay_out(&self, t: &Target, ask: &LayoutAsk) -> Result<PageLayout, SessionError> {
        let version = self.document_version(t)?;
        let docs = self.documents();
        docs.note_view(&t.path, ask.markup);
        if ask.lines {
            docs.note_lines(&t.path);
        }
        let first = match ask.first_pages {
            Some(n) => docs.first(&t.path, &version, ask.markup, n.clamp(1, MAX_FIRST_PAGES))?,
            None => None,
        };
        let laid = match first {
            Some(laid) => laid,
            None => docs.get(&t.path, &version, ask.markup)?,
        };
        if laid.first.is_some() {
            self.lay_out_rest(t, laid.version.clone(), ask.markup);
        }
        if ask.updates {
            docs.remember(&t.path, &laid);
        }
        docs.hand_out(&t.path, &laid);
        Ok(PageLayout::of(&laid))
    }

    /// Lays out the whole document while the viewer paints its first pages. Without a thread to
    /// be had, the viewer's update does it.
    fn lay_out_rest(&self, t: &Target, version: Version, markup: bool) {
        let (session, path, reading) = (self.clone(), t.path.clone(), self.reading(&t.path));
        // Closed before that was noted: this read is given up too.
        if go_on().is_err() {
            return;
        }
        let thread = std::thread::Builder::new().name("document-rest".into());
        let _ = thread.spawn(move || {
            let _ = reading.run(|| session.documents().get(&path, &version, markup));
        });
    }

    /// The layout of the file as it is now, for a viewer that holds the layout `held`: only the
    /// pages that changed when `held` is still known, else the whole layout.
    ///
    /// The last few layouts of a viewer that asks with [`LayoutAsk::updates`] are known until
    /// [`close`](Session::close).
    pub fn document_update(
        &self,
        t: &Target,
        held: &ShownLayout,
    ) -> Result<PageUpdate, SessionError> {
        self.reading(&t.path).run(|| self.update(t, held))
    }

    fn update(&self, t: &Target, held: &ShownLayout) -> Result<PageUpdate, SessionError> {
        let version = self.document_version(t)?;
        let docs = self.documents();
        docs.note_view(&t.path, held.markup);
        if held.lines {
            docs.note_lines(&t.path);
        }
        let laid = docs.get(&t.path, &version, held.markup)?;
        docs.hand_out(&t.path, &laid);
        let Some(base) = docs.shown_as(&t.path, held) else {
            docs.remember(&t.path, &laid);
            return Ok(PageUpdate::Full {
                layout: PageLayout::of(&laid),
            });
        };
        // The base stays next to the new version: while someone types, each new version starts a
        // request that overtakes the one before it, so the viewer goes on asking from this base.
        docs.remember(&t.path, &base);
        docs.remember(&t.path, &laid);
        let update = PageUpdate::between(&base, &laid, held.asked());
        if docs.verifies() {
            assert!(
                update.apply(&PageLayout::of(&base)) == PageLayout::of(&laid),
                "the layout update differs from the full layout of {}",
                t.path.display()
            );
            assert!(
                laid.links.are_right(&laid),
                "links that were kept differ from new ones in {}",
                t.path.display()
            );
        }
        Ok(update)
    }

    /// Page `page` (from 0) of the layout `held`.
    ///
    /// A file that is no longer at that version is a [`Conflict`](SessionError::Conflict), so a
    /// viewer does not mix pages of two versions. A page of [`ShownLayout::partial`] first pages
    /// does not wait for the rest of the document.
    pub fn document_page(
        &self,
        t: &Target,
        page: u32,
        held: &ShownLayout,
    ) -> Result<DocumentPage, SessionError> {
        self.page_of(t, page, held, false)
    }

    /// [`document_page`](Session::document_page) with the page's text lines, for an editor: where
    /// each line stands and every place a caret can take on it. They belong to the version and
    /// view of `held`, like the drawing. An editor asks for the layout with
    /// [`LayoutAsk::with_lines`]; otherwise the first of these calls lays the document out again,
    /// from the paragraphs that are kept.
    pub fn document_page_with_lines(
        &self,
        t: &Target,
        page: u32,
        held: &ShownLayout,
    ) -> Result<DocumentPage, SessionError> {
        self.page_of(t, page, held, true)
    }

    /// The text of page `page` for a [`TextModel`](amba_office_view::TextModel), which knows where
    /// a caret stands and where a key takes it: the lines of
    /// [`document_page_with_lines`](Session::document_page_with_lines) with the characters on them
    /// and the story they belong to.
    ///
    /// Paragraphs and stories have the numbers of the layout `held`. So all pages of one model are
    /// of one version: after an edit that adds or removes a paragraph, take the pages below anew
    /// as well.
    pub fn document_text_page(
        &self,
        t: &Target,
        page: u32,
        held: &ShownLayout,
    ) -> Result<amba_office_view::Page, SessionError> {
        let page_of = || self.laid_page(t, page, held, true);
        let (laid, lines) = self.reading(&t.path).run(page_of)?;
        let lines = lines.as_ref().map(LineBytes::decode).transpose();
        let lines = lines.map_err(|e| SessionError::invalid("text_lines", e.to_string()))?;
        let turned = laid.lines.turned(page as usize);
        Ok(text_page(
            &laid.doc,
            page,
            lines.unwrap_or_default(),
            &turned,
        ))
    }

    fn page_of(
        &self,
        t: &Target,
        page: u32,
        held: &ShownLayout,
        lines: bool,
    ) -> Result<DocumentPage, SessionError> {
        let page_of = || self.laid_page(t, page, held, lines);
        let (laid, lines) = self.reading(&t.path).run(page_of)?;
        Ok(DocumentPage {
            drawing: amba_office::display::encode(&laid.doc.pages[page as usize].list),
            lines,
            links: None,
        })
    }

    /// The layout `held`, which has page `page`, and the lines of that page when they are asked
    /// for.
    fn laid_page(
        &self,
        t: &Target,
        page: u32,
        held: &ShownLayout,
        lines: bool,
    ) -> Result<(Arc<LaidDocument>, Option<LineBytes>), SessionError> {
        let now = self.document_version(t)?;
        if now != held.version {
            return Err(SessionError::conflict(
                Some(now),
                format!("the page was asked for version {}", held.version),
            ));
        }
        let docs = self.documents();
        if lines {
            docs.note_lines(&t.path);
        }
        let first = docs
            .cached_first(&t.path, &now, held.markup)
            .filter(|first| (page as usize) < first.doc.pages.len())
            .filter(|first| !lines || first.lines.are_here());
        // The first pages serve only until the whole layout is there.
        let laid = match first {
            Some(first) if docs.cached(&t.path, &now, held.markup).is_none() => first,
            _ => docs.get(&t.path, &now, held.markup)?,
        };
        // Written after its version was asked for above.
        let written = |now: Option<Version>| {
            SessionError::conflict(now, "the document changed while the page was read")
        };
        if laid.version != held.version {
            return Err(written(Some(laid.version.clone())));
        }
        let pages = laid.doc.pages.len();
        if page as usize >= pages {
            return Err(SessionError::invalid(
                "no_page",
                format!("No page {page}: the document has {pages} pages"),
            ));
        }
        let lines = match lines {
            true => match laid.lines.page(page as usize) {
                Some(lines) => Some(lines),
                // Dropped meanwhile, for a newer version or by other documents: a layout of the
                // same version has the same lines.
                None => {
                    let again = docs.get(&t.path, &now, held.markup)?;
                    let same = again.version == held.version;
                    let lines = again.lines.page(page as usize).filter(|_| same);
                    Some(lines.ok_or_else(|| written(version_of(&t.path).ok()))?)
                }
            },
            false => None,
        };
        Ok((laid, lines))
    }

    /// The laid-out document itself, for a program that reads it or makes a PDF of it. It shares
    /// the layout with the viewers of the same view.
    pub fn laid_document(
        &self,
        t: &Target,
        markup: bool,
    ) -> Result<Arc<LaidDocument>, SessionError> {
        let version = self.document_version(t)?;
        let read = || self.documents().get(&t.path, &version, markup);
        self.reading(&t.path).run(read)
    }

    /// The document as a PDF, page for page as its viewer shows it. `markup`: with tracked changes
    /// shown. A document that a viewer shows in that view is not laid out again.
    pub fn document_pdf(
        &self,
        t: &Target,
        markup: bool,
        o: &PdfOptions,
    ) -> Result<Vec<u8>, SessionError> {
        pdf::needed()?;
        let laid = self.laid_document(t, markup)?;
        pages_pdf(&laid.doc, self.ports().fonts.fonts(), o)
            .map_err(|e| SessionError::invalid("pdf", e.to_string()))
    }

    /// Lays out the document ahead of its viewer, in the view it was last shown in. Call it from
    /// a background thread a moment after a write that gave the file `version`: while someone
    /// types, the next write has then changed the version and nothing is done, as for a document
    /// nobody has shown.
    pub fn prepare_document(&self, t: &Target, version: &Version) {
        if check_layable(&t.path, self.limits().document_bytes).is_ok() {
            let warm = || {
                self.documents().warm(&t.path, version);
                Ok(())
            };
            let _ = self.reading(&t.path).run(warm);
        }
    }

    /// The version of a document the page view lays out.
    pub(crate) fn document_version(&self, t: &Target) -> Result<Version, SessionError> {
        check_layable(&t.path, self.limits().document_bytes)?;
        version_of(&t.path)
    }
}

#[cfg(test)]
#[path = "document_view_tests.rs"]
mod tests;
