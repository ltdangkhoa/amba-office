//! Laid-out documents of the page views: a small LRU keyed by path, [`Version`] and view, so
//! that scrolling encodes pages and never lays the document out again.
//!
//! A document is laid out by one caller at a time: a viewer's layout, its pages and the
//! preparation after a write often ask for the same new version together, and then share one
//! layout. No lock of the cache is held while a document is read and laid out, only the build
//! lock of that document, so other documents are not held up. Laid-out paragraphs are kept
//! between the versions of a document, so a typed key lays out one paragraph again, not all.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use amba_office::docx::target::{within, ParaScope};
use amba_office::docx::toc::{layout_fresh, TocView};
use amba_office::docx_layout::{
    layout_docx_first, CacheStats, LayoutCache, LayoutOptions, PagedDocument,
};
use amba_office::gauge;

use crate::document::twin;
use crate::document_links::{Generations, KeptLinks};
use crate::document_typed::{KeptTyped, TypedViews};
use crate::error::read_error;
use crate::held::there;
use crate::kept_lines::KeptLines;
use crate::reads::go_on;
use crate::seen;
use crate::session::version_of;
use crate::{unlock, Limits, OpenError, Ports, SessionError, SessionEvent, ShownLayout, Version};

/// Versions of one view of a document that are remembered as held by its viewer.
pub const SHOWN_VERSIONS: usize = 3;

/// How often a file that is written while it is read is read again.
const MAX_READS: usize = 5;

/// Files whose last view is remembered.
const KEPT_VIEWS: usize = 64;

/// A document laid out as pages, from [`Session::laid_document`](crate::Session::laid_document).
#[non_exhaustive]
pub struct LaidDocument {
    /// The version of the file that was read.
    pub version: Version,
    /// The tables of contents of the file, and whether the layout shows them brought up to date.
    pub toc: TocView,
    /// Tracked changes are shown.
    pub markup: bool,
    /// The pages, the text and where it stands. Its text lines are not in it: they come with
    /// [`Session::document_page_with_lines`](crate::Session::document_page_with_lines).
    pub doc: PagedDocument,
    /// The text lines of the pages, when an editor asked for them.
    pub(crate) lines: KeptLines,
    /// Set when only the first pages are laid out: the page count the whole document is likely
    /// to have.
    pub first: Option<u32>,
    /// The number of the layout ([`PageLayout::generation`](crate::page_layout::PageLayout)).
    pub generation: u32,
    /// The links of the pages somebody asked for.
    pub(crate) links: KeptLinks,
}

/// A file and its view (with tracked changes shown or not).
type ViewKey = (PathBuf, bool);
type Laid = Vec<(ViewKey, Arc<LaidDocument>)>;

/// The laid-out documents of a session, the one used last first.
pub struct DocumentCache {
    entries: Mutex<Vec<(PathBuf, Arc<LaidDocument>)>>,
    building: Mutex<HashMap<ViewKey, Arc<Mutex<()>>>>,
    /// The view each file was last shown in (kept across `invalidate`): what `warm` lays out.
    views: Mutex<HashMap<PathBuf, bool>>,
    /// The files an editor asked the text lines of (kept across `invalidate`).
    with_lines: Mutex<HashSet<PathBuf>>,
    /// Laid-out paragraphs of each view, shared by the layouts of its versions.
    layouts: Mutex<HashMap<ViewKey, LayoutCache>>,
    /// First pages of a version that is not laid out whole yet.
    firsts: Mutex<Laid>,
    /// The layouts the viewer of each view holds: what an update is a difference from.
    shown: Mutex<Laid>,
    /// The paragraphs someone types in, for each view.
    typed: Mutex<TypedViews>,
    generations: Generations,
    verify: AtomicBool,
    ports: Ports,
    limits: Limits,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Whether the page view lays out files with the extension of `path`.
pub(crate) fn is_layable(path: &Path) -> bool {
    let ext = extension(path);
    matches!(ext.as_str(), "docx" | "docm" | "dotx" | "dotm" | "doc")
}

pub(crate) fn extension(path: &Path) -> String {
    let ext = path.extension().and_then(|e| e.to_str());
    ext.unwrap_or("").to_lowercase()
}

/// Refuses a file the page view does not lay out, by its type and its size in bytes.
pub fn check_layable(path: &Path, max: u64) -> Result<(), SessionError> {
    if !is_layable(path) {
        return Err(SessionError::invalid(
            "unsupported_format",
            format!(
                "Page view is only available for docx files, not .{}",
                extension(path)
            ),
        ));
    }
    let size = there(|| std::fs::metadata(path)).map_err(read_error)?.len();
    if size > max {
        return Err(SessionError::over(
            "too_large",
            format!(
                "This file is {:.1} MB; the page view opens documents up to {} MB",
                size as f64 / 1024.0 / 1024.0,
                max / 1024 / 1024
            ),
            max,
            Some(size),
        ));
    }
    Ok(())
}

/// The document at `path` as a `.docx` package; a `.doc` is converted in memory.
pub fn read_package(path: &Path) -> Result<Vec<u8>, SessionError> {
    let bytes = seen::read(path).map_err(read_error)?;
    if extension(path) == "doc" {
        twin(&bytes)
    } else {
        Ok(unlock::package(bytes)?)
    }
}

/// The package at `path` and the version it has. The version is asked for before and after the
/// file is read: a file written in between is read again, so the answer never has the content of
/// one version under the name of another.
pub(crate) fn read_version(path: &Path) -> Result<(Vec<u8>, Version), SessionError> {
    let mut version = version_of(path)?;
    for _ in 0..MAX_READS {
        let bytes = read_package(path)?;
        let now = version_of(path)?;
        if now == version {
            return Ok((bytes, version));
        }
        version = now;
    }
    let reason = "the file was written each time it was read";
    Err(SessionError::conflict(Some(version), reason))
}

fn unreadable(e: impl std::fmt::Display) -> SessionError {
    OpenError::Unreadable(e.to_string()).into()
}

impl DocumentCache {
    pub(crate) fn new(ports: Ports, limits: Limits) -> Self {
        Self {
            entries: Mutex::default(),
            building: Mutex::default(),
            views: Mutex::default(),
            with_lines: Mutex::default(),
            layouts: Mutex::default(),
            firsts: Mutex::default(),
            shown: Mutex::default(),
            typed: Mutex::default(),
            generations: Generations::default(),
            verify: AtomicBool::new(false),
            ports,
            limits,
        }
    }

    /// For test runs: compares every layout that reused paragraphs with one that did not, and
    /// every update with the layout it stands for. A difference is a panic.
    pub fn verify_layouts(&self, on: bool) {
        self.verify.store(on, Ordering::Relaxed);
    }

    pub(crate) fn verifies(&self) -> bool {
        self.verify.load(Ordering::Relaxed)
    }

    fn capacity(&self) -> usize {
        self.limits.open_documents.max(1)
    }

    /// The whole layout of `path` at `version`, when it is kept.
    pub fn cached(
        &self,
        path: &Path,
        version: &Version,
        markup: bool,
    ) -> Option<Arc<LaidDocument>> {
        let mut entries = lock(&self.entries);
        let i = entries
            .iter()
            .position(|(p, l)| p == path && l.version == *version && l.markup == markup)?;
        let hit = entries.remove(i);
        let laid = hit.1.clone();
        entries.insert(0, hit);
        Some(laid)
    }

    /// The document at `path` laid out at `version`: reused, or read and laid out now. Callers
    /// that ask for it meanwhile wait and reuse it. A file that was written since `version` was
    /// asked for is answered as it is now: [`LaidDocument::version`] says which one it is.
    pub fn get(
        &self,
        path: &Path,
        version: &Version,
        markup: bool,
    ) -> Result<Arc<LaidDocument>, SessionError> {
        self.get_read(path, version, markup, None)
    }

    /// [`get`](Self::get) for a caller that has read `package`, which is that of `version`: the
    /// answer is this version also when the file was written since.
    pub(crate) fn get_read(
        &self,
        path: &Path,
        version: &Version,
        markup: bool,
        package: Option<&[u8]>,
    ) -> Result<Arc<LaidDocument>, SessionError> {
        let lines = self.wants_lines(path);
        let kept = |version: &Version| {
            let hit = self.cached(path, version, markup)?;
            (!lines || hit.lines.are_here()).then_some(hit)
        };
        if let Some(hit) = kept(version) {
            return Ok(hit);
        }
        let gate = lock(&self.building)
            .entry((path.to_path_buf(), markup))
            .or_default()
            .clone();
        let one = lock(&gate);
        go_on()?;
        if let Some(hit) = kept(version) {
            return Ok(hit);
        }
        let (bytes, read) = match package {
            Some(bytes) => (Cow::Borrowed(bytes), version.clone()),
            None => {
                let (bytes, read) = read_version(path)?;
                (Cow::Owned(bytes), read)
            }
        };
        if read != *version {
            if let Some(hit) = kept(&read) {
                return Ok(hit);
            }
        }
        self.check_xml(&bytes)?;
        let options = self.options(markup, lines);
        let started = Instant::now();
        // The document is laid out as a whole, whatever part of it the caller works in: a layout
        // is kept for everybody.
        let fresh = || layout_fresh(&bytes, self.ports.fonts.fonts(), &options);
        let lay_out = || within(&ParaScope::Body, fresh);
        let (mut doc, toc) = self
            .layout_cache(path, markup)
            .run(lay_out)
            .map_err(unreadable)?;
        go_on()?;
        self.check_pages(&doc)?;
        let took = started.elapsed();
        if self.verifies() {
            assert!(
                lay_out().ok().as_ref() == Some(&(doc.clone(), toc)),
                "the layout with kept paragraphs differs from the full layout of {}",
                path.display()
            );
        }
        let laid = Arc::new(LaidDocument {
            version: read.clone(),
            generation: self.number(path, markup, &read, false),
            links: KeptLinks::of(doc.pages.len()),
            lines: KeptLines::take(&mut doc, lines),
            toc,
            markup,
            doc,
            first: None,
        });
        // A caller with a package may have waited for the layout of a newer version, which stays.
        if package.is_none() || version_of(path).is_ok_and(|now| now == laid.version) {
            self.store(path, laid.clone());
        }
        drop(one);
        self.tell(SessionEvent::DocumentLaidOut {
            path: path.to_path_buf(),
            version: read,
            first_pages: false,
            took,
            bytes: bytes.len(),
        });
        Ok(laid)
    }

    fn options(&self, markup: bool, lines: bool) -> LayoutOptions {
        let mut options = LayoutOptions {
            markup,
            lines,
            ..Default::default()
        };
        if let Some(max) = self.limits.document_pages {
            options.max_pages = options.max_pages.min(max as usize);
        }
        options
    }

    /// Refuses a package whose main part is over the limit, before it is unpacked as a whole.
    fn check_xml(&self, package: &[u8]) -> Result<(), SessionError> {
        let Some(max) = self.limits.document_xml_bytes else {
            return Ok(());
        };
        // What cannot be measured is not read either.
        let size = gauge::document_xml_bytes(package, max).map_err(unreadable)?;
        if size > max {
            return Err(SessionError::over(
                "document_too_large",
                format!("the text of the document is larger than {max} bytes"),
                max,
                // One more is where the count ends.
                (size > max.saturating_add(1)).then_some(size),
            ));
        }
        Ok(())
    }

    /// Refuses a layout that was cut at the most pages the host shows.
    fn check_pages(&self, doc: &PagedDocument) -> Result<(), SessionError> {
        match self.limits.document_pages {
            Some(max) if doc.truncated && doc.pages.len() >= max as usize => {
                Err(SessionError::over(
                    "document_too_long",
                    format!("the document has more than {max} pages"),
                    max.into(),
                    None,
                ))
            }
            _ => Ok(()),
        }
    }

    fn tell(&self, event: SessionEvent) {
        if let Some(sink) = &self.ports.events {
            sink.emit(event);
        }
    }

    /// The kept paragraphs of a view.
    fn layout_cache(&self, path: &Path, markup: bool) -> LayoutCache {
        lock(&self.layouts)
            .entry((path.to_path_buf(), markup))
            .or_default()
            .clone()
    }

    /// Keeps a whole layout of `path` (older versions of the same view go).
    fn store(&self, path: &Path, laid: Arc<LaidDocument>) {
        let (version, markup) = (laid.version.clone(), laid.markup);
        let mut entries = lock(&self.entries);
        // The other view of the same version stays; older versions go.
        entries.retain(|(p, l)| p != path || (l.markup != markup && l.version == version));
        entries.insert(0, (path.to_path_buf(), laid));
        entries.truncate(self.capacity());
        let kept = |p: &Path| entries.iter().any(|(e, _)| e == p);
        // Pages of older versions are asked for no more, and those of a document pushed out come
        // from its next layout: what is left of both is the base of an update.
        for laid in [&self.shown, &self.firsts] {
            for ((p, _), old) in lock(laid).iter() {
                if !kept(p) || (p == path && old.version != version) {
                    old.lines.forget();
                }
            }
        }
        // Build locks, paragraphs and first pages of files no longer kept (and not being laid
        // out) are dropped.
        lock(&self.building).retain(|(p, _), g| Arc::strong_count(g) > 1 || kept(p));
        lock(&self.layouts).retain(|(p, _), _| kept(p));
        lock(&self.typed).retain(|((p, _), _)| kept(p));
        lock(&self.firsts)
            .retain(|((p, m), l)| (p != path || *m != markup || l.version != version) && kept(p));
    }

    /// The first `pages` pages of `path` at `version`, laid out ahead of the rest: the whole
    /// layout when it is kept (or the document is that short), `None` when its first pages
    /// depend on the whole layout (a page count field, a table of contents). Of a file written
    /// since, as [`get`](Self::get) answers it.
    pub fn first(
        &self,
        path: &Path,
        version: &Version,
        markup: bool,
        pages: u32,
    ) -> Result<Option<Arc<LaidDocument>>, SessionError> {
        if self.cached(path, version, markup).is_some() {
            return self.get(path, version, markup).map(Some);
        }
        let lines = self.wants_lines(path);
        let kept = self.cached_first(path, version, markup);
        if let Some(hit) = kept.filter(|l| !lines || l.lines.are_here()) {
            return Ok(Some(hit));
        }
        let (bytes, version) = read_version(path)?;
        self.check_xml(&bytes)?;
        let options = self.options(markup, lines);
        let started = Instant::now();
        let first = self
            .layout_cache(path, markup)
            .run(|| layout_docx_first(&bytes, self.ports.fonts.fonts(), &options, pages as usize))
            .map_err(unreadable)?;
        go_on()?;
        if let Some(first) = &first {
            self.check_pages(&first.doc)?;
        }
        self.tell(SessionEvent::DocumentLaidOut {
            path: path.to_path_buf(),
            version: version.clone(),
            first_pages: true,
            took: started.elapsed(),
            bytes: bytes.len(),
        });
        let Some(mut first) = first else {
            return Ok(None);
        };
        let laid = Arc::new(LaidDocument {
            generation: self.number(path, markup, &version, !first.complete),
            links: KeptLinks::of(first.doc.pages.len()),
            version,
            lines: KeptLines::take(&mut first.doc, lines),
            toc: TocView::default(),
            markup,
            first: (!first.complete).then_some(first.estimate),
            doc: first.doc,
        });
        if laid.first.is_none() {
            self.store(path, laid.clone());
        } else {
            let mut firsts = lock(&self.firsts);
            firsts.retain(|((p, m), _)| p != path || *m != markup);
            firsts.insert(0, ((path.to_path_buf(), markup), laid.clone()));
            firsts.truncate(self.capacity());
        }
        Ok(Some(laid))
    }

    /// The first pages of `path` at `version`, when they are kept.
    pub(crate) fn cached_first(
        &self,
        path: &Path,
        version: &Version,
        markup: bool,
    ) -> Option<Arc<LaidDocument>> {
        lock(&self.firsts)
            .iter()
            .find(|((p, m), l)| p == path && *m == markup && l.version == *version)
            .map(|(_, l)| l.clone())
    }

    /// Notes that the viewer of `path` now holds `laid`, the base of its next update. The last
    /// [`SHOWN_VERSIONS`] versions stay: a slow edit makes a viewer ask twice from the same
    /// base, and the first answer has moved the newest version on. An update remembers its base
    /// again before the new version, so a base still asked from stays.
    pub fn remember(&self, path: &Path, laid: &Arc<LaidDocument>) {
        let mut shown = lock(&self.shown);
        let key = (path.to_path_buf(), laid.markup);
        // The same version again (its first pages are another entry): move it to the front.
        shown.retain(|(k, l)| {
            let other =
                *k != key || l.version != laid.version || l.first.is_some() != laid.first.is_some();
            if !other && l.generation == laid.generation && !Arc::ptr_eq(l, laid) {
                // An update compares with the links that were sent.
                laid.links.share(&l.links);
            }
            other
        });
        shown.insert(0, (key.clone(), laid.clone()));
        let mut kept = 0;
        shown.retain(|(k, _)| {
            if *k != key {
                return true;
            }
            kept += 1;
            kept <= SHOWN_VERSIONS
        });
        shown.truncate(self.capacity() * SHOWN_VERSIONS);
    }

    /// What is kept for typing in this view of `path`, new and empty when there is nothing.
    pub(crate) fn typed(&self, path: &Path, markup: bool) -> Arc<KeptTyped> {
        let mut views = lock(&self.typed);
        let key = (path.to_path_buf(), markup);
        let at = views.iter().position(|(k, _)| *k == key);
        let kept = at.map(|i| views.remove(i).1).unwrap_or_default();
        views.insert(0, (key, kept.clone()));
        views.truncate(self.capacity());
        kept
    }

    /// The same of every view of `path` that has something.
    pub(crate) fn typed_views(&self, path: &Path) -> Vec<Arc<KeptTyped>> {
        let views = lock(&self.typed);
        let of = views.iter().filter(|((p, _), _)| p == path);
        of.map(|(_, kept)| kept.clone()).collect()
    }

    /// The number of a layout, the same each time this version is laid out in this view.
    fn number(&self, path: &Path, markup: bool, version: &Version, first: bool) -> u32 {
        self.generations
            .number((path.to_path_buf(), markup), version, first)
    }

    /// Notes that a viewer of `path` is answered with `laid`: places are taken from it now, and
    /// from no older layout of this view.
    pub(crate) fn hand_out(&self, path: &Path, laid: &LaidDocument) {
        (self.generations).hand_out(path, laid.markup, laid.generation);
    }

    /// The layout the viewer of `path` holds, when it is at `version` (`first`: only its first
    /// pages).
    pub(crate) fn shown_at(
        &self,
        path: &Path,
        markup: bool,
        version: &Version,
        first: bool,
    ) -> Option<Arc<LaidDocument>> {
        lock(&self.shown)
            .iter()
            .find(|((p, m), l)| {
                p == path && *m == markup && l.version == *version && l.first.is_some() == first
            })
            .map(|(_, l)| l.clone())
    }

    /// The layout a viewer of `path` says it holds. A number says by itself whether it is that of
    /// the first pages.
    pub(crate) fn shown_as(&self, path: &Path, held: &ShownLayout) -> Option<Arc<LaidDocument>> {
        let shown = |first| self.shown_at(path, held.markup, &held.version, first);
        match held.generation {
            Some(g) => [false, true]
                .into_iter()
                .find_map(|first| shown(first).filter(|l| l.generation == g)),
            None => shown(held.partial),
        }
    }

    /// Notes that `path` is shown in this view.
    pub(crate) fn note_view(&self, path: &Path, markup: bool) {
        let mut views = lock(&self.views);
        if views.len() >= KEPT_VIEWS && !views.contains_key(path) {
            views.clear();
        }
        views.insert(path.to_path_buf(), markup);
    }

    /// Notes that an editor of `path` reads the text lines: layouts have them from now on, until
    /// the file is released.
    pub(crate) fn note_lines(&self, path: &Path) {
        let mut files = lock(&self.with_lines);
        if files.len() >= KEPT_VIEWS && !files.contains(path) {
            files.clear();
        }
        files.insert(path.to_path_buf());
    }

    fn wants_lines(&self, path: &Path) -> bool {
        lock(&self.with_lines).contains(path)
    }

    /// Lays out `path` at `version` ahead of its viewer, in the view it was last shown in.
    /// Nothing is done for a file that was never shown or is at another version now.
    pub fn warm(&self, path: &Path, version: &Version) {
        let view = lock(&self.views).get(path).copied();
        let Some(markup) = view else { return };
        if Version::of_file(path).is_ok_and(|now| now == *version) {
            let _ = self.get(path, version, markup);
        }
    }

    /// Drops the whole layouts of `path` (after an edit). Its kept paragraphs and the layouts
    /// its viewer holds stay, for the next layout and update.
    pub fn invalidate(&self, path: &Path) {
        lock(&self.entries).retain(|(p, _)| p != path);
    }

    /// Drops everything kept for `path`, once its viewer closed. A layout running now keeps its
    /// build lock. Locks are taken one at a time.
    pub fn release(&self, path: &Path) {
        self.invalidate(path);
        lock(&self.firsts).retain(|((p, _), _)| p != path);
        lock(&self.shown).retain(|((p, _), _)| p != path);
        lock(&self.typed).retain(|((p, _), _)| p != path);
        self.generations.release(path);
        lock(&self.layouts).retain(|(p, _), _| p != path);
        lock(&self.building).retain(|(p, _), g| p != path || Arc::strong_count(g) > 1);
        lock(&self.views).remove(path);
        lock(&self.with_lines).remove(path);
    }

    /// How many whole layouts are kept.
    pub fn len(&self) -> usize {
        lock(&self.entries).len()
    }

    /// Whether no whole layout is kept.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// How many things are kept for `path` (for tests: none for a released file).
    pub fn held_for(&self, path: &Path) -> usize {
        let of = |laid: &Mutex<Laid>| lock(laid).iter().filter(|((p, _), _)| p == path).count();
        lock(&self.entries)
            .iter()
            .filter(|(p, _)| p == path)
            .count()
            + of(&self.firsts)
            + of(&self.shown)
            + self.typed_views(path).len()
            + lock(&self.layouts)
                .keys()
                .filter(|(p, _)| p == path)
                .count()
            + lock(&self.building)
                .keys()
                .filter(|(p, _)| p == path)
                .count()
            + usize::from(lock(&self.views).contains_key(path))
            + usize::from(self.wants_lines(path))
    }

    /// Paragraphs of a view laid out and reused so far (for tests).
    pub fn paragraph_stats(&self, path: &Path, markup: bool) -> CacheStats {
        let layouts = lock(&self.layouts);
        let kept = layouts.get(&(path.to_path_buf(), markup));
        kept.map(LayoutCache::stats).unwrap_or_default()
    }
}
