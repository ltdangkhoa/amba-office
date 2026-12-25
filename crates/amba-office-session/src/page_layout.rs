//! What a page viewer needs to know about a laid-out document before it asks for its pages:
//! page sizes, headings, the place of every paragraph and the text there. All of it serializes
//! to JSON in camel case.
//!
//! Paragraphs are counted from 0 in document order, table cells included. The paragraphs of
//! headers, footers, text boxes and notes ("stories") have numbers of their own, from
//! [`PageLayout::story_base`] on. Offsets count the characters (Unicode scalar values) of the
//! composed (NFC) text as the page shows it: capitals and the numbers in fields as drawn. A layout
//! with text lines ([`LayoutAsk::with_lines`](crate::LayoutAsk::with_lines)) has a second number
//! beside each (`text_range`, `text_breaks` and so on), which counts the characters of the file as
//! the lines do and as an edit names them. Lengths and places are points, from the top left corner of the page.

use std::borrow::Cow;

use amba_office::docx_layout::{
    FragmentMark, FragmentObject, FragmentTabs, LayoutComment, Page, PagedDocument, Revision,
    StoryKind, StoryTableMap, TableMap, STORY_BASE,
};
use amba_office::text::{Align, TabKind};
use serde::Serialize;
use unicode_normalization::{is_nfc_quick, IsNormalized, UnicodeNormalization};

use crate::LaidDocument;

/// A rectangle on a page.
#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
pub struct PtRect {
    /// The left edge.
    pub x: f32,
    /// The top edge.
    pub y: f32,
    /// The width.
    pub w: f32,
    /// The height.
    pub h: f32,
}

impl From<amba_office::display::Rect> for PtRect {
    fn from(r: amba_office::display::Rect) -> PtRect {
        PtRect {
            x: r.x,
            y: r.y,
            w: r.w,
            h: r.h,
        }
    }
}

/// One page.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct PageInfo {
    /// The width.
    pub width: f32,
    /// The height.
    pub height: f32,
    /// The page number as a `PAGE` field shows it.
    pub label: String,
    /// The section, from 0.
    pub section: u32,
    /// The set of headers and footers used: 0 default, 1 first page, 2 even pages.
    pub hf_slot: u8,
    /// The section has a different first page.
    pub title_page: bool,
    /// Where the body's text ends, above the footer and the footnotes.
    pub body_bottom: f32,
}

impl PageInfo {
    fn of(p: &Page) -> PageInfo {
        PageInfo {
            width: p.list.width,
            height: p.list.height,
            label: p.number.clone(),
            section: p.section,
            hf_slot: p.hf_slot,
            title_page: p.title_page,
            body_bottom: p.body_bottom,
        }
    }
}

/// The part of a paragraph that stands on one page.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct FragmentInfo {
    /// The paragraph.
    pub paragraph: u32,
    /// The page, from 0.
    pub page: u32,
    /// Its place on the page.
    pub rect: PtRect,
    /// The offset of its first character.
    pub start: u32,
    /// The offset after its last character.
    pub end: u32,
    /// Those characters.
    pub text: String,
    /// The same as the text lines count; absent without lines.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_range: Option<(u32, u32)>,
    /// The characters of `text_range`, when they are not `text`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub own_text: Option<String>,
    /// `center`, `right`, `justify` or `distributed`; absent for left-aligned paragraphs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<&'static str>,
    /// In a table cell: the cell's box inside its border lines. Typed text stays within it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cell: Option<PtRect>,
    /// The first part of a list item: where its text starts after the label.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_x: Option<f32>,
    /// Tab stops, when they are not only the default ones.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tabs: Option<TabsInfo>,
    /// The mark of an empty paragraph: its font and baseline.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark: Option<FragmentMark>,
    /// The space between the paragraph and one that Enter splits off it; absent when 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub split_gap: Option<f32>,
    /// All lines of the paragraph stay on one page; absent when they need not.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub keep_lines: bool,
    /// The paragraph stays on the page of the next one; absent when it need not.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub keep_next: bool,
    /// A line of the paragraph may stand alone on a page (no widow control); absent when none may.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub lone_lines: bool,
    /// Pictures in the text: each is one character (U+FFFC) of `text`. Absent when there are
    /// none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub objects: Vec<FragmentObject>,
}

/// The tab stops of a paragraph.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct TabsInfo {
    /// Custom stops: the place, and `left`, `center`, `right` or `decimal`.
    pub stops: Vec<(f32, &'static str)>,
    /// The distance of the default stops.
    pub interval: f32,
    /// The stop a hanging indent makes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hang: Option<f32>,
}

impl TabsInfo {
    fn of(t: &FragmentTabs) -> TabsInfo {
        let kind = |k: TabKind| match k {
            TabKind::Left => "left",
            TabKind::Center => "center",
            TabKind::Right => "right",
            TabKind::Decimal => "decimal",
        };
        TabsInfo {
            stops: t.stops.iter().map(|&(x, k)| (x, kind(k))).collect(),
            interval: t.interval,
            hang: t.hang,
        }
    }
}

fn align_code(a: Align) -> Option<&'static str> {
    match a {
        Align::Left => None,
        Align::Center => Some("center"),
        Align::Right => Some("right"),
        Align::Justify => Some("justify"),
        Align::Distributed => Some("distributed"),
    }
}

/// A paragraph of a header, footer, text box or note, and how an edit names it.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct StoryInfo {
    /// `header`, `footer`, `textBox`, `footnote` or `endnote`.
    pub kind: &'static str,
    /// Header, footer and note: the name of the part.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    /// Footnote and endnote: the id of the note.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Text box: the body paragraph that holds it.
    pub host: u32,
    /// Text box: its place among the boxes of that paragraph.
    pub ordinal: u32,
    /// The paragraph's place in the part or the text box.
    pub index: u32,
}

/// A heading.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct HeadingInfo {
    /// The paragraph.
    pub paragraph: u32,
    /// The level, from 1.
    pub level: u32,
    /// The number or bullet before it.
    pub label: Option<String>,
    /// The text.
    pub text: String,
    /// The page, from 0.
    pub page: u32,
    /// The top of its first line on the page.
    pub y: f32,
}

/// Only the first pages of a document are laid out yet.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct PartialLayout {
    /// The page count the whole document is likely to have.
    pub estimate: u32,
}

/// The layout of a document without the drawing of its pages.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct PageLayout {
    /// The [`Version`](crate::Version) of the file that was laid out, as text. Pages, updates
    /// and edits are asked for with it.
    pub file_version: String,
    /// The number of this layout, over 0. Another version, another view and the first pages alone
    /// have another number; the same layout made again has the same. It says nothing of which layout
    /// is newer.
    pub generation: u32,
    /// The version and the number in one, as text. An edit whose place comes from this layout is
    /// made on it in place of `file_version`, and is refused when another layout was handed out
    /// since.
    pub seen: String,
    /// How many pages.
    pub page_count: u32,
    /// The pages.
    pub pages: Vec<PageInfo>,
    /// The headings.
    pub headings: Vec<HeadingInfo>,
    /// Where the paragraphs stand: the body's, then those of the stories.
    pub fragments: Vec<FragmentInfo>,
    /// Paragraphs of the body.
    pub paragraph_count: u32,
    /// Paragraphs of headers, footers, text boxes and notes: the one at place `i` has the
    /// number `story_base + i`.
    pub stories: Vec<StoryInfo>,
    /// The number of the first story paragraph.
    pub story_base: u32,
    /// Page and column breaks: the paragraph and the offset in it.
    pub breaks: Vec<[u32; 2]>,
    /// The same as the text lines count; absent without lines.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub text_breaks: Vec<[u32; 2]>,
    /// Paragraphs of the body that end a section. They cannot be joined with the next one.
    pub section_ends: Vec<u32>,
    /// The tables of the body and the paragraphs of their cells.
    pub tables: Vec<TableMap>,
    /// The tables of headers and footers.
    pub story_tables: Vec<StoryTableMap>,
    /// The document has more pages than are laid out.
    pub truncated: bool,
    /// Tracked changes are shown.
    pub markup: bool,
    /// The tracked changes of the body, placed in the text as this layout shows it.
    pub revisions: Vec<Revision>,
    /// The comments and their ranges.
    pub comments: Vec<LayoutComment>,
    /// How many tables of contents the file has.
    pub toc_count: u32,
    /// The tables of contents are shown brought up to date, not as the file has them.
    pub toc_fresh: bool,
    /// Set while only the first pages are laid out. The rest comes with
    /// [`document_update`](crate::Session::document_update).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partial: Option<PartialLayout>,
}

/// The characters `start..end` of `text`.
#[doc(hidden)]
pub fn chars(text: &str, start: u32, end: u32) -> String {
    text.chars()
        .skip(start as usize)
        .take(end.saturating_sub(start) as usize)
        .collect()
}

/// `s` composed (NFC). Nearly every text is already, and is given back as it is: a layout asks
/// for each fragment of a document.
pub(crate) fn nfc(s: &str) -> Cow<'_, str> {
    match is_nfc_quick(s.chars()) {
        IsNormalized::Yes => Cow::Borrowed(s),
        _ => Cow::Owned(s.nfc().collect()),
    }
}

/// The text of a paragraph of the body or of a story, as the layout has it: not composed.
pub(crate) fn text_of(doc: &PagedDocument, paragraph: u32) -> &str {
    let text = match paragraph.checked_sub(STORY_BASE) {
        Some(i) => doc.stories.get(i as usize).map(|s| &s.text),
        None => doc.texts.get(paragraph as usize),
    };
    text.map_or("", String::as_str)
}

impl PageLayout {
    pub(crate) fn of(laid: &LaidDocument) -> PageLayout {
        let doc = &laid.doc;
        PageLayout {
            toc_count: laid.toc.count as u32,
            toc_fresh: laid.toc.applied,
            partial: laid.first.map(|estimate| PartialLayout { estimate }),
            file_version: laid.version.to_string(),
            generation: laid.generation,
            seen: laid.version.seen_in(laid.generation).to_string(),
            page_count: doc.pages.len() as u32,
            pages: doc.pages.iter().map(PageInfo::of).collect(),
            headings: doc
                .headings
                .iter()
                .map(|h| HeadingInfo {
                    paragraph: h.paragraph,
                    level: h.level,
                    label: h.label.clone(),
                    text: h.text.clone(),
                    page: h.page,
                    y: h.y,
                })
                .collect(),
            fragments: doc
                .fragments
                .iter()
                .chain(&doc.story_fragments)
                .map(|f| {
                    // Offsets count the composed text: the layout normalises. A decomposed
                    // paragraph would otherwise be cut at the wrong characters.
                    let whole = nfc(text_of(doc, f.paragraph));
                    let text = chars(&whole, f.start, f.end);
                    // For most fragments both count the same characters.
                    let other = f.text_range.filter(|r| *r != (f.start, f.end));
                    let own = other.map(|(start, end)| chars(&whole, start, end));
                    FragmentInfo {
                        paragraph: f.paragraph,
                        page: f.page,
                        rect: f.rect.into(),
                        start: f.start,
                        end: f.end,
                        text_range: f.text_range,
                        own_text: own.filter(|own| *own != text),
                        text,
                        align: align_code(f.align),
                        cell: f.cell.map(PtRect::from),
                        text_x: f.text_x,
                        tabs: f.tabs.as_ref().map(TabsInfo::of),
                        mark: f.mark.clone(),
                        split_gap: (f.split_gap > 0.0).then_some(f.split_gap),
                        keep_lines: f.keep_lines,
                        keep_next: f.keep_next,
                        lone_lines: f.lone_lines,
                        objects: f.objects.clone(),
                    }
                })
                .collect(),
            paragraph_count: doc.texts.len() as u32,
            stories: doc
                .stories
                .iter()
                .map(|s| StoryInfo {
                    kind: match s.kind {
                        StoryKind::Header => "header",
                        StoryKind::Footer => "footer",
                        StoryKind::TextBox => "textBox",
                        StoryKind::Footnote => "footnote",
                        StoryKind::Endnote => "endnote",
                    },
                    part: s.part.clone(),
                    note: s.note.clone(),
                    host: s.host,
                    ordinal: s.ordinal,
                    index: s.index,
                })
                .collect(),
            story_base: STORY_BASE,
            breaks: doc.breaks.iter().map(|&(p, at)| [p, at]).collect(),
            text_breaks: doc.text_breaks.iter().map(|&(p, at)| [p, at]).collect(),
            section_ends: doc.section_ends.clone(),
            tables: doc.tables.clone(),
            story_tables: doc.story_tables.clone(),
            truncated: doc.truncated,
            markup: laid.markup,
            revisions: doc.revisions.clone(),
            comments: doc.comments.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fragment_text_is_cut_from_the_nfc_text_its_offsets_count() {
        // Two words, decomposed: 16 scalar values, 10 in NFC (the layout's offsets).
        let nfd = "Tie\u{302}\u{301}ng Vie\u{323}\u{302}t";
        assert_eq!(chars(&nfc(nfd), 6, 10), "Việt");
    }

    #[test]
    fn only_text_that_is_not_composed_is_written_anew() {
        // The second has its marks in the wrong order, the third a sign that is never kept (Å).
        for (text, composed) in [
            ("Vie\u{323}\u{302}t", "Vi\u{1ec7}t"),
            ("Vie\u{302}\u{323}t", "Vi\u{1ec7}t"),
            ("5 \u{212b}", "5 \u{c5}"),
        ] {
            assert_eq!(nfc(text), composed);
        }
        // Marks that no letter takes in may stand there: looked at closely, and unchanged.
        assert_eq!(nfc("x\u{302}"), "x\u{302}");
        for text in ["", "plain", "Ti\u{1ebf}ng Vi\u{1ec7}t"] {
            assert!(matches!(nfc(text), Cow::Borrowed(t) if t == text));
        }
    }
}
