//! The first pages of a document before the rest (a viewer paints page 1 while the whole
//! document is laid out).
//!
//! Placement is sequential: page `k` is finished (its columns closed, its footnotes drawn) when
//! page `k + 1` is opened, and nothing placed later changes it. A layout stopped by
//! [`LayoutOptions::max_pages`] at `n + 1` pages therefore has its first `n` pages, their
//! paragraph fragments and headings exactly as the full layout has them, with two exceptions
//! that depend on the page count: `NUMPAGES` / `SECTIONPAGES` fields (body, headers, footers,
//! notes, text boxes) and a table of contents (refreshed from the full layout's page numbers).
//! [`layout_docx_first`] declines those documents. Tested against full layouts in
//! `tests/incremental.rs`.

use super::drawing::FloatContent;
use super::read::{Block, FieldKind, Inline};
use super::{layout_model, read, LayoutError, LayoutOptions, PagedDocument};
use crate::text::{FontLibrary, TextError};

/// The first pages of a document ([`layout_docx_first`]).
#[derive(Clone, Debug, PartialEq)]
pub struct FirstPages {
    /// The first pages with their fragments, story fragments and headings (everything else,
    /// such as `texts`, `tables` and `revisions`, is the whole document's). With `complete`, the
    /// whole layout.
    pub doc: PagedDocument,
    /// The document has no more pages: `doc` is its full layout.
    pub complete: bool,
    /// The page count the whole document is likely to have (from the share of body paragraphs
    /// on the first pages); `doc.pages.len()` when complete.
    pub estimate: u32,
}

/// Whether `blocks` show a page-count field.
fn totals_in(blocks: &[Block]) -> bool {
    blocks.iter().any(|b| match b {
        Block::Para(p) => p.inlines.iter().any(|i| match i {
            Inline::Field(k, ..) => *k != FieldKind::Page,
            Inline::Float(f) => match &f.content {
                FloatContent::TextBox(blocks, _) => totals_in(blocks),
                _ => false,
            },
            _ => false,
        }),
        Block::Table(t) => t
            .rows
            .iter()
            .any(|r| r.cells.iter().any(|c| totals_in(&c.blocks))),
    })
}

/// Lays out the first `pages` pages of a `.docx` file; `None` when the document shows a page
/// count or has a table of contents (its first pages then depend on the whole layout).
pub fn layout_docx_first(
    bytes: &[u8],
    fonts: &FontLibrary,
    options: &LayoutOptions,
    pages: usize,
) -> Result<Option<FirstPages>, LayoutError> {
    if fonts.is_empty() {
        return Err(LayoutError::Text(TextError::NoFonts));
    }
    let pages = pages.max(1);
    let (mut parts, main) = super::open_package(bytes, &crate::zip_limits::Limits::default())?;
    // Conservative: any "TOC" in the main part (a field code or not) declines.
    let raw = parts
        .pkg
        .read_uncached(&main)
        .map_err(LayoutError::Package)?;
    if raw.windows(3).any(|w| w == b"TOC") {
        return Ok(None);
    }
    drop(raw);
    let mut model =
        read::read_once(&mut parts, &main, options.markup, fonts).map_err(LayoutError::Package)?;
    super::images::play_metafiles(&mut model.images, fonts);
    if model.total_fields
        || totals_in(&model.body)
        || model.stories.values().any(|b| totals_in(b))
        || model.notes.iter().any(|n| totals_in(&n.blocks))
    {
        return Ok(None);
    }
    if options.lines {
        super::lines::map_texts(&mut model);
    }
    let limit = LayoutOptions {
        max_pages: (pages + 1).min(options.max_pages),
        ..options.clone()
    };
    let mut doc = layout_model(&model, fonts, &limit)?;
    if !doc.truncated || limit.max_pages == options.max_pages {
        // The whole document fit (or the caller's own limit cut it at the same page).
        let n = doc.pages.len() as u32;
        return Ok(Some(FirstPages {
            doc,
            complete: true,
            estimate: n,
        }));
    }
    let n = pages as u32;
    doc.pages.truncate(pages);
    doc.lines.truncate(pages);
    doc.fragments.retain(|f| f.page < n);
    doc.story_fragments.retain(|f| f.page < n);
    doc.headings.retain(|h| h.page < n);
    doc.truncated = false;
    let seen = doc
        .fragments
        .iter()
        .map(|f| f.paragraph + 1)
        .max()
        .unwrap_or(1)
        .max(1);
    let total = doc.texts.len().max(1) as f64;
    let estimate = ((n as f64) * total / f64::from(seen)).round() as u32;
    Ok(Some(FirstPages {
        doc,
        complete: false,
        estimate: estimate.clamp(n + 1, options.max_pages as u32),
    }))
}
