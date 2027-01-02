//! Drawn decks of the slide views: a small LRU keyed by path, [`Version`] and language, so that
//! moving between slides only encodes them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use amba_office::display::encode;
use amba_office::edit_pptx::ext;
use amba_office::gauge;
use amba_office::numfmt::NumberLocale;
use amba_office::pptx_layout::{layout_pptx, layout_pptx_first, SlideDeck, SlideOptions};

use crate::deck::package_of;
use crate::deck_lines::slide_lines;
use crate::error::read_error;
use crate::held::there;
use crate::reads::go_on;
use crate::seen;
use crate::{Limits, OpenError, Ports, SessionError, SessionEvent, Version};

/// How the labels of a drawn deck read: their language, such as `en` or `vi`, and the signs of the
/// numbers in charts. A language alone (`"vi".into()`) has its own signs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeckLocale<'a> {
    /// The language of the labels of what is drawn as a stand-in.
    pub language: &'a str,
    /// The signs of numbers and dates in charts; `None`: those of the language.
    pub numbers: Option<NumberLocale>,
}

impl<'a> From<&'a str> for DeckLocale<'a> {
    fn from(language: &'a str) -> Self {
        DeckLocale {
            language,
            numbers: None,
        }
    }
}

impl<'a> From<&'a String> for DeckLocale<'a> {
    fn from(language: &'a String) -> Self {
        language.as_str().into()
    }
}

/// A drawn deck, from [`Session::drawn_deck`](crate::Session::drawn_deck).
#[non_exhaustive]
pub struct DrawnDeck {
    /// The version of the file that was read.
    pub version: Version,
    /// The language of the labels.
    pub locale: String,
    /// The signs of numbers in charts; `None`: those of the language.
    pub numbers: Option<NumberLocale>,
    /// The slides.
    pub deck: SlideDeck,
    /// For each slide a digest of what it shows: a viewer keeps a slide whose digest is the same
    /// in the next version.
    pub digests: Vec<String>,
    /// Set when only the first slides are drawn: how many the whole deck is likely to have.
    pub first: Option<u32>,
    lines: OnceLock<Vec<String>>,
}

impl DrawnDeck {
    fn new(version: &Version, l: DeckLocale<'_>, deck: SlideDeck, first: Option<u32>) -> Self {
        let slides = deck.slides.iter();
        DrawnDeck {
            version: version.clone(),
            locale: l.language.to_string(),
            numbers: l.numbers,
            digests: slides.map(|s| digest(&encode(&s.list))).collect(),
            deck,
            first,
            lines: OnceLock::new(),
        }
    }

    fn is(&self, version: &Version, l: DeckLocale<'_>) -> bool {
        self.version == *version && self.locale == l.language && self.numbers == l.numbers
    }

    /// The text lines of each slide with their links, made when an editor first asks.
    pub(crate) fn lines(&self) -> &[String] {
        let make = || self.deck.slides.iter().map(slide_lines).collect();
        self.lines.get_or_init(make)
    }
}

fn options(l: DeckLocale<'_>) -> SlideOptions {
    SlideOptions {
        locale: l.language.to_string(),
        numbers: l.numbers,
        lines: true,
        ..SlideOptions::default()
    }
}

fn digest(bytes: &[u8]) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    format!("{:016x}", h.finish())
}

type Kept = Vec<(PathBuf, Arc<DrawnDeck>)>;

/// Puts `drawn` first and drops what was kept of the file, and what is more than `most`.
fn keep(kept: &Mutex<Kept>, path: &Path, drawn: &Arc<DrawnDeck>, most: usize) {
    let mut kept = lock(kept);
    kept.retain(|(p, _)| p != path);
    kept.insert(0, (path.to_path_buf(), drawn.clone()));
    kept.truncate(most.max(1));
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn unreadable(e: impl std::fmt::Display) -> SessionError {
    OpenError::Unreadable(e.to_string()).into()
}

/// The drawn decks of a session, the one used last first.
pub struct DeckCache {
    entries: Mutex<Kept>,
    /// The first slides of a version that is not drawn whole yet.
    firsts: Mutex<Kept>,
    /// One caller draws a deck; the others wait and share it.
    building: Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>,
    ports: Ports,
    limits: Limits,
}

/// Whether the slide view draws files with the extension of `path`.
pub(crate) fn is_drawable(path: &Path) -> bool {
    let ext = ext(path);
    matches!(ext.as_str(), "pptx" | "pptm" | "potx" | "potm" | "ppt")
}

/// Refuses a file the slide view does not draw, by its type and its size in bytes.
pub fn check_drawable(path: &Path, max: u64) -> Result<(), SessionError> {
    if !is_drawable(path) {
        return Err(SessionError::invalid(
            "unsupported_format",
            format!(
                "Slide view is only available for pptx files, not .{}",
                ext(path)
            ),
        ));
    }
    let size = there(|| std::fs::metadata(path)).map_err(read_error)?.len();
    if size > max {
        return Err(SessionError::over(
            "too_large",
            format!(
                "This file is {:.1} MB; the slide view opens decks up to {} MB",
                size as f64 / 1024.0 / 1024.0,
                max / 1024 / 1024
            ),
            max,
            Some(size),
        ));
    }
    Ok(())
}

/// The deck at `path` as a `.pptx` package; a `.ppt` is converted in memory.
pub fn read_package(path: &Path) -> Result<Vec<u8>, SessionError> {
    package_of(path, seen::read(path).map_err(read_error)?)
}

impl DeckCache {
    pub(crate) fn new(ports: Ports, limits: Limits) -> DeckCache {
        DeckCache {
            entries: Mutex::default(),
            firsts: Mutex::default(),
            building: Mutex::default(),
            ports,
            limits,
        }
    }

    fn cached(&self, path: &Path, version: &Version, l: DeckLocale<'_>) -> Option<Arc<DrawnDeck>> {
        let mut entries = lock(&self.entries);
        let i = entries
            .iter()
            .position(|(p, d)| p == path && d.is(version, l))?;
        let hit = entries.remove(i);
        let deck = hit.1.clone();
        entries.insert(0, hit);
        Some(deck)
    }

    /// The deck at `path` drawn at `version` with labels in `locale`: reused, or read and drawn
    /// now. Another version or language of the same file goes.
    pub fn get<'a>(
        &self,
        path: &Path,
        version: &Version,
        locale: impl Into<DeckLocale<'a>>,
    ) -> Result<Arc<DrawnDeck>, SessionError> {
        let l = locale.into();
        if let Some(hit) = self.cached(path, version, l) {
            return Ok(hit);
        }
        let gate = lock(&self.building)
            .entry(path.to_path_buf())
            .or_default()
            .clone();
        let one = lock(&gate);
        go_on()?;
        if let Some(hit) = self.cached(path, version, l) {
            return Ok(hit);
        }
        let bytes = self.checked_package(path)?;
        let started = Instant::now();
        let deck = layout_pptx(&bytes, self.ports.fonts.fonts(), &options(l));
        let took = started.elapsed();
        go_on()?;
        let started = Instant::now();
        let drawn = Arc::new(DrawnDeck::new(version, l, deck.map_err(unreadable)?, None));
        let digested = started.elapsed();
        go_on()?;
        self.store(path, &drawn);
        drop(one);
        if let Some(sink) = &self.ports.events {
            sink.emit(SessionEvent::DeckDrawn {
                path: path.to_path_buf(),
                version: version.clone(),
                took,
                digested,
                bytes: bytes.len(),
                fallbacks: drawn.deck.fallbacks.clone(),
            });
        }
        Ok(drawn)
    }

    /// The first `slides` slides of the deck at `path`, drawn ahead of the rest
    /// ([`DrawnDeck::first`] is set): the whole deck when it is kept or has no more.
    pub fn first<'a>(
        &self,
        path: &Path,
        version: &Version,
        locale: impl Into<DeckLocale<'a>>,
        slides: u32,
    ) -> Result<Arc<DrawnDeck>, SessionError> {
        let l = locale.into();
        if let Some(hit) = self.kept(path, version, l) {
            return Ok(hit);
        }
        let bytes = self.checked_package(path)?;
        let first = layout_pptx_first(
            &bytes,
            self.ports.fonts.fonts(),
            &options(l),
            slides as usize,
        );
        go_on()?;
        let first = first.map_err(unreadable)?;
        let more = (!first.complete).then_some(first.count);
        let drawn = Arc::new(DrawnDeck::new(version, l, first.deck, more));
        go_on()?;
        match more {
            Some(_) => keep(&self.firsts, path, &drawn, self.limits.open_decks),
            None => self.store(path, &drawn),
        }
        Ok(drawn)
    }

    /// What is kept of the deck at `path`: all slides, or the first ones.
    pub(crate) fn kept(
        &self,
        path: &Path,
        version: &Version,
        l: DeckLocale<'_>,
    ) -> Option<Arc<DrawnDeck>> {
        self.cached(path, version, l).or_else(|| {
            let firsts = lock(&self.firsts);
            let hit = firsts.iter().find(|(p, d)| p == path && d.is(version, l));
            hit.map(|(_, d)| d.clone())
        })
    }

    fn store(&self, path: &Path, drawn: &Arc<DrawnDeck>) {
        keep(&self.entries, path, drawn, self.limits.open_decks);
        lock(&self.firsts).retain(|(p, _)| p != path);
        lock(&self.building).retain(|_, gate| Arc::strong_count(gate) > 1);
    }

    /// The package at `path`, refused when it lists more slides than the host shows.
    fn checked_package(&self, path: &Path) -> Result<Vec<u8>, SessionError> {
        let bytes = read_package(path)?;
        if let Some(max) = self.limits.deck_slides.map(u64::from) {
            // What cannot be counted is not drawn either.
            let slides = gauge::deck_slides(&bytes).map_err(unreadable)?;
            if slides > max {
                return Err(SessionError::over(
                    "deck_too_long",
                    format!("the deck has {slides} slides, more than {max}"),
                    max,
                    Some(slides),
                ));
            }
        }
        Ok(bytes)
    }

    /// Drops the drawn deck of `path`.
    pub fn invalidate(&self, path: &Path) {
        lock(&self.entries).retain(|(p, _)| p != path);
        lock(&self.firsts).retain(|(p, _)| p != path);
    }

    /// How many drawn decks are kept.
    pub fn len(&self) -> usize {
        lock(&self.entries).len()
    }

    /// Whether no drawn deck is kept.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
