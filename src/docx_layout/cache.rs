//! Incremental layout: laid-out paragraphs kept across layouts of one document's versions.
//!
//! Every paragraph the layout measures (body, table cells, headers, footers, notes, text
//! boxes, the pieces of lines beside a floating object) goes through one call of the text
//! engine, [`crate::text::layout_paragraph`], with the paragraph's runs and properties fully
//! resolved: styles, direct formatting, theme fonts and colours, the list label with its
//! number at that place, field results (a `PAGE` field's text on that page), the indents and
//! the box width that the section, column or cell gives. That call is a pure function of its
//! input and the font library, and it is ~85 % of a layout's time.
//!
//! A [`LayoutCache`] keeps its results keyed by a SHA-256 digest of exactly that input (the
//! runs and properties as their `Debug` text, every field and float in it, plus the width's
//! bits) and the font library's [`crate::text::FontLibrary::revision`]. A layout with the cache
//! therefore gives the same pages, byte for byte, as one without it: a changed paragraph, a
//! renumbered list item, a moved paragraph at another width, a page number that changed, a
//! changed style or theme all change the digest and are laid out again; anything else is
//! the identical computation's result. After an edit only the changed paragraphs are laid
//! out by the text engine; reading the package and placing blocks on pages run again (they
//! are cheap) so page breaks, keep-with-next, widows, sections, footnotes, floats, headers
//! and footers with `PAGE` / `NUMPAGES` and a refreshed TOC follow the full algorithm.
//!
//! Entries not used by the last two [`LayoutCache::run`] calls are dropped, so the cache holds about one
//! document's paragraphs.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use sha2::{Digest, Sha256};

use crate::text::{layout_paragraph, FontLibrary, LaidParagraph, Paragraph, TextError};

/// Most entries kept, whatever the generations say (a bound for hostile files).
const MAX_ENTRIES: usize = 200_000;

/// Counters of a [`LayoutCache`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheStats {
    /// Paragraphs found in the cache, since the cache was made.
    pub hits: u64,
    /// Paragraphs laid out by the text engine (and stored).
    pub misses: u64,
    /// Entries held now.
    pub entries: usize,
}

#[derive(Default)]
struct Inner {
    generation: u64,
    map: HashMap<[u8; 32], (u64, Arc<LaidParagraph>)>,
    hits: u64,
    misses: u64,
}

/// Laid-out paragraphs of one document, shared by the layouts of its versions (see the
/// notes of `docx_layout/cache.rs`). Cloning gives another handle to the same cache.
#[derive(Clone, Default)]
pub struct LayoutCache(Arc<Mutex<Inner>>);

impl std::fmt::Debug for LayoutCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("LayoutCache").field(&self.stats()).finish()
    }
}

impl LayoutCache {
    /// An empty cache.
    pub fn new() -> LayoutCache {
        LayoutCache::default()
    }

    /// Hits, misses and size.
    pub fn stats(&self) -> CacheStats {
        let g = self.lock();
        CacheStats {
            hits: g.hits,
            misses: g.misses,
            entries: g.map.len(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Runs `f` with this cache active on this thread: every Word layout `f` runs
    /// ([`super::layout_docx`], [`super::layout_document`], a TOC refresh's layouts) lays its
    /// paragraphs out through it. One call is one generation: entries unused by the last two
    /// calls are dropped.
    pub fn run<R>(&self, f: impl FnOnce() -> R) -> R {
        let _active = Active::new(self);
        f()
    }

    /// Starts a layout.
    fn begin(&self) {
        let mut g = self.lock();
        g.generation += 1;
    }

    /// Ends a layout: entries the last two layouts did not use go.
    fn end(&self) {
        let mut g = self.lock();
        let keep = g.generation.saturating_sub(1);
        g.map.retain(|_, (gen, _)| *gen >= keep);
        if g.map.len() > MAX_ENTRIES {
            g.map.clear();
        }
    }
}

thread_local! {
    /// The cache of the layout running on this thread.
    static ACTIVE: RefCell<Option<LayoutCache>> = const { RefCell::new(None) };
}

/// Makes `cache` the one paragraphs are laid out with on this thread until dropped.
struct Active {
    prev: Option<LayoutCache>,
    cache: LayoutCache,
}

impl Active {
    fn new(cache: &LayoutCache) -> Active {
        cache.begin();
        let prev = ACTIVE.with(|a| a.replace(Some(cache.clone())));
        Active {
            prev,
            cache: cache.clone(),
        }
    }
}

impl Drop for Active {
    fn drop(&mut self) {
        self.cache.end();
        let prev = self.prev.take();
        ACTIVE.with(|a| *a.borrow_mut() = prev);
    }
}

/// Feeds formatted text into a digest without building the string.
struct DigestWriter<'a>(&'a mut Sha256);

impl std::fmt::Write for DigestWriter<'_> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.0.update(s.as_bytes());
        Ok(())
    }
}

/// The digest of everything [`layout_paragraph`] reads.
fn digest(fonts: &FontLibrary, para: &Paragraph, width: f32) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(fonts.revision().to_le_bytes());
    h.update(width.to_bits().to_le_bytes());
    // `Debug` of the input is complete (derived on every type in it) and exact for floats
    // (the shortest text that reads back as the same value, `-0.0` included).
    let _ = write!(DigestWriter(&mut h), "{:?}", para);
    h.finalize().into()
}

/// [`layout_paragraph`] through the active cache, if any.
pub(crate) fn laid(
    fonts: &FontLibrary,
    para: &Paragraph,
    width: f32,
) -> Result<Arc<LaidParagraph>, TextError> {
    let Some(cache) = ACTIVE.with(|a| a.borrow().clone()) else {
        return layout_paragraph(fonts, para, width).map(Arc::new);
    };
    let key = digest(fonts, para, width);
    {
        let mut g = cache.lock();
        let generation = g.generation;
        if let Some((gen, hit)) = g.map.get_mut(&key) {
            *gen = generation;
            let hit = hit.clone();
            g.hits += 1;
            return Ok(hit);
        }
    }
    let laid = Arc::new(layout_paragraph(fonts, para, width)?);
    let mut g = cache.lock();
    let generation = g.generation;
    g.misses += 1;
    g.map.insert(key, (generation, laid.clone()));
    Ok(laid)
}
