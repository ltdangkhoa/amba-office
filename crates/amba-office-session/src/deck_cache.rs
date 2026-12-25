//! Drawn decks of the slide views: a small LRU keyed by path, [`Version`] and language, so that
//! moving between slides only encodes them.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use amba_office::display::encode;
use amba_office::edit_pptx::ext;
use amba_office::numfmt::NumberLocale;
use amba_office::pptx_layout::{layout_pptx, SlideDeck, SlideOptions};

use crate::deck::package_of;
use crate::deck_lines::slide_lines;
use crate::error::read_error;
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
    lines: OnceLock<Vec<String>>,
}

impl DrawnDeck {
    /// The text lines of each slide with their links, made when an editor first asks.
    pub(crate) fn lines(&self) -> &[String] {
        let make = || self.deck.slides.iter().map(slide_lines).collect();
        self.lines.get_or_init(make)
    }
}

fn digest(bytes: &[u8]) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// The drawn decks of a session, the one used last first.
pub struct DeckCache {
    entries: Mutex<Vec<(PathBuf, Arc<DrawnDeck>)>>,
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
    let size = std::fs::metadata(path).map_err(read_error)?.len();
    if size > max {
        return Err(SessionError::invalid(
            "too_large",
            format!(
                "This file is {:.1} MB; the slide view opens decks up to {} MB",
                size as f64 / 1024.0 / 1024.0,
                max / 1024 / 1024
            ),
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
            ports,
            limits,
        }
    }

    fn entries(&self) -> MutexGuard<'_, Vec<(PathBuf, Arc<DrawnDeck>)>> {
        self.entries.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn cached(&self, path: &Path, version: &Version, l: DeckLocale<'_>) -> Option<Arc<DrawnDeck>> {
        let mut entries = self.entries();
        let i = entries.iter().position(|(p, d)| {
            p == path && d.version == *version && d.locale == l.language && d.numbers == l.numbers
        })?;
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
        let bytes = read_package(path)?;
        let options = SlideOptions {
            locale: l.language.to_string(),
            numbers: l.numbers,
            lines: true,
            ..SlideOptions::default()
        };
        let started = Instant::now();
        let deck = layout_pptx(&bytes, self.ports.fonts.fonts(), &options)
            .map_err(|e| OpenError::Unreadable(e.to_string()))?;
        let took = started.elapsed();
        let started = Instant::now();
        let slides = deck.slides.iter();
        let digests = slides.map(|s| digest(&encode(&s.list))).collect();
        let digested = started.elapsed();
        let fallbacks = deck.fallbacks.clone();
        let drawn = Arc::new(DrawnDeck {
            version: version.clone(),
            locale: l.language.to_string(),
            numbers: l.numbers,
            deck,
            digests,
            lines: OnceLock::new(),
        });
        {
            let mut entries = self.entries();
            entries.retain(|(p, _)| p != path);
            entries.insert(0, (path.to_path_buf(), drawn.clone()));
            entries.truncate(self.limits.open_decks.max(1));
        }
        if let Some(sink) = &self.ports.events {
            sink.emit(SessionEvent::DeckDrawn {
                path: path.to_path_buf(),
                version: version.clone(),
                took,
                digested,
                bytes: bytes.len(),
                fallbacks,
            });
        }
        Ok(drawn)
    }

    /// Drops the drawn deck of `path`.
    pub fn invalidate(&self, path: &Path) {
        self.entries().retain(|(p, _)| p != path);
    }

    /// How many drawn decks are kept.
    pub fn len(&self) -> usize {
        self.entries().len()
    }

    /// Whether no drawn deck is kept.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
