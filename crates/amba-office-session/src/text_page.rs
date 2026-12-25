//! A page of a laid-out document as a caret model takes it: the lines the layout recorded, with
//! the text and the story of each paragraph, which the lines do not have.

use std::collections::HashMap;

use amba_office::docx_layout::{
    CaretPlace, LineEnding, PageLines, PagedDocument, ParagraphFragment, StoryKind, TextLine,
    TextPiece, TurnedText, STORY_BASE,
};
use amba_office_view as view;

use crate::page_layout::{chars, nfc, text_of};

/// Page `page` (from 0) of `doc`, whose text lines are `lines`, with the places between the letters
/// drawn from right to left. Everything that answers for a page's text takes it from here.
pub(crate) fn text_page(
    doc: &PagedDocument,
    page: u32,
    lines: PageLines,
    turned: &[TurnedText],
) -> view::Page {
    let mut again = DrawnAgain::above(doc, page, &lines);
    let pieces = lines.pieces.into_iter().map(|p| {
        let mut to = view::Piece::default();
        (to.paragraph, to.story) = (p.paragraph, story_of(doc, p.paragraph));
        to.repeated = again.is(&p, to.story);
        // Offsets count the composed text.
        let text = nfc(text_of(doc, p.paragraph));
        piece_of(p, &text, &mut to);
        to
    });
    let mut out = view::Page::default();
    out.pieces.extend(pieces);
    turn_letters(&mut out, turned);
    let sheet = doc.pages.get(page as usize);
    out.height = sheet.map_or(0.0, |p| p.list.height);
    out
}

/// Takes the lines and boxes of `p` over, whose paragraph has the text `text`.
pub(crate) fn piece_of(p: TextPiece, text: &str, to: &mut view::Piece) {
    to.paragraph = p.paragraph;
    if let (Some(first), Some(last)) = (p.lines.first(), p.lines.last()) {
        to.text = chars(text, first.start, last.end);
    }
    (to.rect, to.cell, to.clip) = (rect(p.rect), p.cell.map(rect), p.clip.map(rect));
    to.lines = p.lines.into_iter().map(line).collect();
}

/// Puts the places between the letters drawn from right to left into the lines of `page`.
pub(crate) fn turn_letters(page: &mut view::Page, turned: &[TurnedText]) {
    for t in turned {
        let piece = page.pieces.get_mut(t.piece as usize);
        if let Some(line) = piece.and_then(|p| p.lines.get_mut(t.line as usize)) {
            let letters = t.letters.iter();
            let letters: Vec<_> = letters
                .map(|l| (l.offset, l.width, l.right_to_left))
                .collect();
            line.turn(t.start, t.end, &letters);
        }
    }
}

/// The text a paragraph belongs to. Its number is that of the first story paragraph with the same
/// address, so it holds for this layout only, as the numbers of the paragraphs do.
fn story_of(doc: &PagedDocument, paragraph: u32) -> view::Story {
    let own = paragraph.checked_sub(STORY_BASE);
    let Some(own) = own.and_then(|i| doc.stories.get(i as usize)) else {
        return view::Story::Body;
    };
    let first = doc.stories.iter().position(|s| {
        (s.kind, &s.part, &s.note) == (own.kind, &own.part, &own.note)
            && (s.host, s.ordinal) == (own.host, own.ordinal)
    });
    let id = first.unwrap_or_default() as u32;
    match own.kind {
        StoryKind::Header => view::Story::Header(id),
        StoryKind::Footer => view::Story::Footer(id),
        StoryKind::TextBox => view::Story::TextBox(id),
        StoryKind::Footnote => view::Story::Footnote(id),
        StoryKind::Endnote => view::Story::Endnote(id),
    }
}

/// Tells the header rows of a table that are drawn again from the parts of a paragraph that goes
/// on: a part starts where no other one did, but for one after a page break, which is no
/// character.
struct DrawnAgain {
    /// How often a part of a paragraph in a cell of this page started at an offset: on the pages
    /// above, and so far on this one.
    started: HashMap<(u32, u32), Count>,
}

#[derive(Default)]
struct Count {
    above: usize,
    here: usize,
    breaks: usize,
}

impl DrawnAgain {
    fn above(doc: &PagedDocument, page: u32, lines: &PageLines) -> DrawnAgain {
        let mut started = HashMap::new();
        for p in lines.pieces.iter().filter(|p| p.cell.is_some()) {
            started.entry(start_of(p)).or_insert_with(Count::default);
        }
        // Boxes that stand in such a row come twice on a page with columns.
        for p in lines.pieces.iter().filter(|p| p.clip.is_some()) {
            started.entry(start_of(p)).or_insert_with(Count::default);
        }
        if !started.is_empty() {
            let known = |f: &&ParagraphFragment| f.page < page;
            for f in doc
                .fragments
                .iter()
                .chain(&doc.story_fragments)
                .filter(known)
            {
                let start = f.text_range.map_or(0, |r| r.0);
                if let Some(n) = started.get_mut(&(f.paragraph, start)) {
                    n.above += 1;
                }
            }
            for at in &doc.text_breaks {
                if let Some(n) = started.get_mut(at) {
                    n.breaks += 1;
                }
            }
        }
        DrawnAgain { started }
    }

    /// Whether `p`, the next piece of the page, was drawn before.
    fn is(&mut self, p: &TextPiece, story: view::Story) -> bool {
        let start = start_of(p);
        let Some(n) = self.started.get_mut(&start) else {
            return false;
        };
        let each_page = matches!(
            story,
            view::Story::Header(_) | view::Story::Footer(_) | view::Story::TextBox(_)
        );
        let before = match each_page {
            true => n.here,
            false => n.above + n.here,
        };
        n.here += 1;
        // The start of the paragraph, and what follows a break there.
        let own = match start.1 {
            0 => 1 + n.breaks,
            _ => n.breaks.max(1),
        };
        before >= own
    }
}

fn start_of(p: &TextPiece) -> (u32, u32) {
    (p.paragraph, p.lines.first().map_or(0, |l| l.start))
}

fn line(l: TextLine) -> view::Line {
    let mut to = view::Line::default();
    (to.start, to.end) = (l.start, l.end);
    to.ending = match l.ending {
        LineEnding::Wrap => view::LineEnding::Wrap,
        LineEnding::Break => view::LineEnding::Break,
        LineEnding::PageBreak => view::LineEnding::PageBreak,
        LineEnding::End => view::LineEnding::End,
    };
    (to.top, to.bottom, to.baseline) = (l.top, l.bottom, l.baseline);
    (to.ascent, to.descent, to.gaps) = (l.ascent, l.descent, l.gaps);
    let place = |p: &CaretPlace| view::CaretPlace::new(p.offset, p.x);
    to.places = l.places.iter().map(place).collect();
    to
}

fn rect(r: amba_office::display::Rect) -> view::Rect {
    view::Rect::new(r.x, r.y, r.w, r.h)
}
