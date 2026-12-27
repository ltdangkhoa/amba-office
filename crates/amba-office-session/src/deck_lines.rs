//! For an editor of the slide view: the text lines of the slides with the links between them, in
//! the bytes a page of a document has ([`Session::deck_layout_with_lines`]).
//!
//! A slide is a page of its own. The text of a shape and that of a table cell are texts of their
//! own on it, so a step stays in the shape or the cell. Text that is turned has no lines here; the
//! layout has its boxes.

use std::collections::HashMap;

use amba_office::docx_layout::join_page;
use amba_office::pptx_layout::Slide;
use amba_office_view::{PageLinks, Piece, Story, TextModel};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;

use crate::deck_cache::{DeckLocale, DrawnDeck};
use crate::deck_view::{DeckLayout, SlideTextInfo};
use crate::text_page::{piece_of, turn_letters};
use crate::{Session, SessionError, Target};

/// The caret model's page of `slide`; `None` when it has no lines.
pub(crate) fn text_slide(slide: &Slide) -> Option<amba_office_view::Page> {
    let own = slide.lines.as_ref()?;
    let lines = own.lines.decode().ok()?;
    let named = own.bodies.iter().zip(&own.texts);
    let pieces = lines.pieces.into_iter().zip(named);
    let pieces = pieces.map(|(p, (body, text))| {
        let mut to = Piece::default();
        to.story = Story::TextBox(*body);
        piece_of(p, text, &mut to);
        to
    });
    let mut out = amba_office_view::Page::default();
    out.pieces.extend(pieces);
    turn_letters(&mut out, &own.turned);
    out.height = slide.list.height;
    Some(out)
}

/// The links and the lines of `slide` as base64; empty when it has no level text.
///
/// The block names no version and no layout number: it is of the layout it comes with, and a slide
/// that did not change has the same string in the next version.
pub(crate) fn slide_lines(slide: &Slide) -> String {
    let Some(page) = text_slide(slide).filter(|p| !p.pieces.is_empty()) else {
        return String::new();
    };
    let mut model = TextModel::new(1);
    model.set_page(0, page);
    let (Ok(links), Some(own)) = (model.links(0), &slide.lines) else {
        return String::new();
    };
    let mut out = PageLinks::with_head(&links.body(0), 0, 0, "");
    out.extend(join_page(&own.lines, &[]));
    STANDARD.encode(out)
}

/// The layout of `drawn` for an editor.
pub(crate) fn with_lines(drawn: &DrawnDeck) -> DeckLayout {
    let mut out = DeckLayout::of(drawn);
    out.lines = Some(drawn.lines().to_vec());
    for s in &drawn.deck.slides {
        let blank = s.lines.iter().flat_map(|l| &l.blank);
        let blank = blank.map(|t| SlideTextInfo::of(s.index, t));
        out.texts.extend(blank);
    }
    let boxes = drawn.deck.slides.iter().flat_map(|s| {
        let own = s.lines.iter().flat_map(|l| &l.turned_cells);
        own.map(|(paragraph, r)| ((s.index, *paragraph), *r))
    });
    let boxes: HashMap<_, _> = boxes.collect();
    out.texts.sort_by_key(|t| (t.slide, t.paragraph, t.start));
    for t in &mut out.texts {
        t.carets.clear();
        t.cell_box = boxes.get(&(t.slide, t.paragraph)).map(|r| (*r).into());
        t.runs.retain(|r| r.look.capitals);
    }
    out
}

impl Session {
    /// [`deck_layout`](Session::deck_layout) for an editor: with [`DeckLayout::lines`]. The places
    /// and the looks of the characters are in them, so the texts have no
    /// [`carets`](crate::deck_view::SlideTextInfo::carets), and of their
    /// [`runs`](crate::deck_view::SlideTextInfo::runs) only those drawn in capitals. An empty paragraph
    /// or a line of blanks in a text that can be edited is one of the texts, unless all of a shape
    /// is empty.
    pub fn deck_layout_with_lines<'a>(
        &self,
        t: &Target,
        locale: impl Into<DeckLocale<'a>>,
    ) -> Result<DeckLayout, SessionError> {
        let drawn = self.drawn_deck(t, locale)?;
        Ok(with_lines(&drawn))
    }
}

#[cfg(test)]
#[path = "deck_lines_tests.rs"]
mod tests;
