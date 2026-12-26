//! What a document draws again and again: headers, footers and heading rows on every page, the
//! master and the layout on every slide, one picture in many places.
//!
//! Every page and every slide is a [`super::DisplayList`] of its own, with its text and its
//! pictures. This work grows with its size times the number of pages, so a small file could
//! ask for gigabytes. A layout counts it here and stops when there is too much, as it stops
//! at its largest number of pages: what is drawn so far stays, and the result is truncated.

use std::collections::HashSet;

use super::builder::DisplayListBuilder;
use super::model::{Clip, Item};

/// Most text drawn again in one document, in characters; everything else is counted in
/// characters too. A header of 1,000 characters reaches it after 8,000 pages. The unit tests
/// have a tenth of it.
const MAX: u64 = if cfg!(test) { 800_000 } else { 8_000_000 };
/// An object, a border or an empty paragraph, in characters.
pub(crate) const OBJECT: u64 = 16;
/// Bytes of a picture that count as one character: pictures drawn again take 2 GiB at most.
const PICTURE_BYTES: u64 = (2 << 30) / 8_000_000;

/// What a picture of `bytes` bytes counts.
pub(crate) fn picture(bytes: usize) -> u64 {
    OBJECT + bytes as u64 / PICTURE_BYTES
}

/// The count of one document.
#[derive(Default)]
pub(crate) struct Repeats {
    total: u64,
    pictures: HashSet<[u8; 32]>,
}

impl Repeats {
    /// Counts something drawn again.
    pub(crate) fn add(&mut self, cost: u64) {
        self.total = self.total.saturating_add(cost);
    }

    /// Counts the pictures of a finished page that an earlier page has too.
    pub(crate) fn add_pictures(&mut self, page: &DisplayListBuilder) {
        for (digest, bytes) in page.pictures() {
            if !self.pictures.insert(digest) {
                self.add(picture(bytes));
            }
        }
    }

    /// There was too much of it.
    pub(crate) fn full(&self) -> bool {
        self.total > MAX
    }
}

/// What the text and the shapes drawn so far count, without their pictures.
pub(crate) fn drawn(items: &[Item]) -> u64 {
    let item = |i: &Item| match i {
        Item::Glyphs(g) => g.glyphs.len().max(g.text.len()) as u64,
        Item::FillPath { path, .. }
        | Item::StrokePath { path, .. }
        | Item::PushClip(Clip::Path(path, _))
        | Item::Shadow { path, .. } => path.cmds.len() as u64,
        _ => 0,
    };
    items.iter().map(|i| OBJECT + item(i)).sum()
}
