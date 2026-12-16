//! Word page layout: a `.docx` file laid out into pages, each page a
//! [`DisplayList`] that a canvas, the PNG rasteriser or the PDF
//! writer draws.
//!
//! This is the print view of a Word document: text is shaped and broken into lines by the
//! crate's own text engine ([`crate::text`]) with the fonts of a
//! [`FontLibrary`], so page breaks and line positions are the same on
//! every machine and do not depend on a browser or an installed office suite.
//!
//! # Units and coordinates
//!
//! Every length is in **points** (1/72 inch), y grows downward, and each page's display list
//! is the page size in points with (0, 0) at the page's top-left corner. Word stores lengths
//! in twips (1/20 pt), half-points (font sizes), eighths of a point (borders) and EMUs
//! (pictures, 12 700 per point); they are converted on reading.
//!
//! # Data model
//!
//! [`layout_docx`] returns a [`PagedDocument`]:
//!
//! * [`PagedDocument::pages`]: one [`Page`] per page, with its display list, its section and
//!   the page number as a `PAGE` field would show it.
//! * [`PagedDocument::fragments`]: where each body paragraph went. A paragraph is identified
//!   by its index in document order, counting every body paragraph including those inside
//!   table cells, nested tables included (headers, footers, footnotes, endnotes and text
//!   boxes are not counted); a paragraph split over two pages or columns has two fragments.
//!   A fragment's box is its column (or cell) width; lines shortened beside a floating object
//!   stay in the same fragment. Character offsets count Unicode scalar values of the paragraph's text
//!   after NFC normalisation, without its list label. The same places are also hit regions
//!   on the display lists ([`crate::location::Location::TextSpan`]), unless
//!   [`LayoutOptions::hit_regions`] is off.
//! * [`PagedDocument::headings`]: the document map (paragraphs with an outline level or a
//!   "heading N" style), with the page and y of each heading.
//! * [`PagedDocument::texts`]: the text of every body paragraph, for search.
//!
//! # What is laid out
//!
//! * **Styles:** document defaults, then table, paragraph and character styles along their
//!   `basedOn` chains, then direct formatting; theme fonts (`minorHAnsi`, `majorHAnsi`) and
//!   theme colours with tint and shade from the document's theme; table style conditional
//!   formatting for the header row, last row, first and last column and row banding.
//! * **Paragraphs:** fonts, sizes, bold, italic, underline, strike-through, colour,
//!   highlight and shading, superscript and subscript, caps, character spacing; space
//!   before and after (contextual spacing too; between two paragraphs the larger of the
//!   first one's space after and the second one's space before, as Word lays out), single,
//!   multiple, exact and at-least line spacing (a line's height comes from its runs' own
//!   fonts, not from a fallback face that supplies a few letters), left, right, first-line
//!   and hanging indents, left, centre, right, justified and distributed alignment (in a
//!   Word 2013+ document, `compatibilityMode` 15, a justified line may shrink its spaces by
//!   up to 20 % to hold one more word), tab stops with dot, hyphen and underscore leaders;
//!   paragraph shading and borders.
//! * **Lists:** `numbering.xml` definitions with nine levels, level text such as `%1.%2.`,
//!   legal-style numbering, start values and start overrides, restarts after higher levels,
//!   decimal, zero-padded decimal, letters, roman numerals and bullets (symbol-font bullets
//!   are mapped to Unicode).
//! * **Page flow:** sections with their page size, orientation and margins, next-page,
//!   continuous, odd-page and even-page section starts, page number restarts and formats,
//!   page breaks (also inside a paragraph), page-break-before, keep with next, keep lines
//!   together, widow and orphan control. Word's spacing rule at a page top is followed: space
//!   before is dropped after an automatic page break and kept after a manual one. A page
//!   break followed only by its paragraph mark keeps the mark on the old page (Word 2013+),
//!   and the next paragraph starts the new page without its space before. An empty
//!   paragraph that only carries a section break takes no list number.
//! * **Text columns:** `w:cols` with equal columns and the space between them, or explicit
//!   widths and spaces (scaled to the text width when they do not add up to it), the line
//!   between columns, column breaks (a column break in the last column starts a new page),
//!   and columns balanced to equal height at the end of a section followed by a continuous
//!   section on the same page. A continuous section starts a new column region below the
//!   previous one (the space after the paragraph above the break goes above all columns).
//! * **Footnotes and endnotes:** `footnotes.xml` and `endnotes.xml`; the reference mark shows
//!   the note's number in the format, start value and restart rule of the settings and the
//!   section (`decimal`, letters, roman, `chicago` symbols; a custom mark shows no number).
//!   Footnotes go at the bottom of the page of their reference below a 2-inch separator line;
//!   a note that does not fit continues on the next page below a full-width continuation
//!   separator, and a line whose note cannot start on the page moves to the next page.
//!   Endnotes follow the last paragraph of the document (or of each section with
//!   `w:pos="sectEnd"`) after a separator line.
//! * **Fields:** `PAGE`, `NUMPAGES` and `SECTIONPAGES` show the real values in headers,
//!   footers and the body (a body with `NUMPAGES` or `SECTIONPAGES` is laid out twice).
//! * **Headers and footers:** default, first-page and even-page variants, inherited from
//!   earlier sections; a tall header pushes the body down as in Word.
//! * **Tables:** grid columns, fixed layout, widths in points or percent, scaling to the
//!   text width for automatic layout, indent and alignment, horizontal (`gridSpan`) and
//!   vertical (`vMerge`) merges, cell margins, vertical alignment, cell and table borders
//!   (single, double, dotted, dashed) and shading, row heights (at least and exact; a row
//!   grows by the width of the border line above it, and the last row by its bottom line),
//!   header rows repeated on each page, rows that break across pages (line by line) unless
//!   marked "can't split", and rows whose paragraphs are all "keep with next" kept on one
//!   page with the row after them (and with a keep-with-next paragraph before the table).
//!   Nested tables are laid out at the width of their cell; the outer row can
//!   break between the rows of a nested table.
//! * **Pictures:** inline pictures sit on the baseline inside the line of text (the line
//!   grows to hold them). Floating pictures and text boxes (`wp:anchor`, also inside
//!   `mc:AlternateContent`) are placed relative to the page, the margins, the column or the
//!   anchor paragraph, by offset or alignment; with square (also tight and through) wrapping
//!   the lines beside them are shortened on the wider side, with top-and-bottom wrapping the
//!   text continues below them, and without wrapping they are drawn in front of the text or
//!   behind it. A text box's content is laid out inside it with its insets; its paragraphs
//!   are not body paragraphs. Headers and footers show their floating objects too. JPEG
//!   pictures stay JPEG (scaled down and encoded again only above 200 dpi at the size shown).
//!
//! # Not yet (planned)
//!
//! Text on both sides of a floating object (lines use the wider side), objects that wrap
//! text above their anchor paragraph, wrapping inside table cells, group shapes and VML
//! pictures, footnotes laid out per column (they span the page width), tables inside notes,
//! restarting note numbers on each page (they restart per section), tracked-change marks
//! (insertions are shown, deletions are hidden), right-to-left text, hyphenation, East Asian
//! line breaking rules, and fields other than page numbers (their cached results are shown).
//!
//! # Example
//!
//! ```
//! use amba_office::docx_layout::{layout_docx, LayoutOptions};
//! use amba_office::text::FontLibrary;
//!
//! let docx = amba_office::docx::neutral::template_bytes().unwrap();
//! let fonts = FontLibrary::bundled();
//! let doc = layout_docx(&docx, &fonts, &LayoutOptions::default()).unwrap();
//! assert!(!doc.pages.is_empty());
//! let page = &doc.pages[0];
//! assert!(page.list.width > 500.0 && page.list.height > 700.0); // A4 or Letter, in points
//! let png = amba_office::display::render_png(&page.list, &fonts, 0.5).unwrap();
//! assert!(png.starts_with(b"\x89PNG"));
//! ```

#![warn(missing_docs)]

mod cache;
mod comments;
mod cut;
mod doc_fonts;
mod drawing;
mod first;
mod floats;
mod flow;
mod footnotes;
mod frames;
mod images;
mod links;
mod measure;
mod notes;
mod number_formats;
mod numbering;
mod pages;
mod paint;
mod place;
pub(crate) mod props;
mod read;
pub use read::OBJECT_CH;
mod read_table;
mod revisions;
mod section;
mod stack;
pub(crate) mod styles;
mod table;
mod vml;

#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};

use crate::color::Rgba;
#[cfg(feature = "pdf")]
use crate::display::pdf::{render_pdf, PdfOptions};
#[cfg(feature = "pdf")]
use crate::display::DisplayError;
use crate::display::{DisplayList, Rect};
use crate::location::Location;
use crate::opc::Parts;
use crate::text::{Align, FontLibrary, TextError};
pub use cache::{CacheStats, LayoutCache};
pub use comments::LayoutComment;
pub use first::{layout_docx_first, FirstPages};
pub(crate) use numbering::bullet_char;
pub use revisions::{Revision, RevisionKind, AUTHOR_COLORS};

/// Options of [`layout_docx`].
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutOptions {
    /// Most pages laid out; the rest of the document is dropped and
    /// [`PagedDocument::truncated`] is set. Bounds the work a hostile file can cause.
    pub max_pages: usize,
    /// Fill drawn under each page first; `None` leaves the page transparent.
    pub page_color: Option<Rgba>,
    /// Tag every paragraph fragment as a hit region ([`DisplayList::hit`]).
    pub hit_regions: bool,
    /// Tracked changes as Word's "All markup": deleted text laid out struck through,
    /// inserted text underlined, both in the author's colour, and change bars. Off ("Final"):
    /// insertions read as normal text and deletions are not laid out (see `revisions`).
    pub markup: bool,
}

impl Default for LayoutOptions {
    /// 5 000 pages at most, white pages, hit regions on, the final view (no markup).
    fn default() -> LayoutOptions {
        LayoutOptions {
            max_pages: 5000,
            page_color: Some(Rgba::WHITE),
            hit_regions: true,
            markup: false,
        }
    }
}

/// Errors of [`layout_docx`].
#[derive(Debug, Clone, PartialEq)]
pub enum LayoutError {
    /// The file is not a readable Word package (the message says why).
    Package(String),
    /// The text engine failed (for example, the font library is empty).
    Text(TextError),
}

impl std::fmt::Display for LayoutError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LayoutError::Package(e) => write!(f, "cannot read the document: {e}"),
            LayoutError::Text(e) => write!(f, "text layout failed: {e}"),
        }
    }
}

impl std::error::Error for LayoutError {}

impl From<TextError> for LayoutError {
    fn from(e: TextError) -> LayoutError {
        LayoutError::Text(e)
    }
}

/// One laid-out page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Page {
    /// Page index in the document, 0-based.
    pub index: u32,
    /// The page number as a `PAGE` field shows it (section restarts and formats applied,
    /// e.g. `"iii"`).
    pub number: String,
    /// Section index, 0-based.
    pub section: u32,
    /// Which header/footer set the page uses: 0 default, 1 first page (`w:titlePg`), 2 even
    /// pages (`w:evenAndOddHeaders`).
    #[serde(default)]
    pub hf_slot: u8,
    /// Whether the page's section has `w:titlePg` on.
    #[serde(default)]
    pub title_page: bool,
    /// Where the body's text ends on the page, points: above the footer and the footnotes
    /// (an editor waits for the layout rather than draw typed lines below it).
    #[serde(default)]
    pub body_bottom: f32,
    /// What the page shows; its size is the page size in points.
    pub list: DisplayList,
}

/// Where a piece of a body paragraph is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ParagraphFragment {
    /// Paragraph index in document order (see the [module docs](self)).
    pub paragraph: u32,
    /// Page index, 0-based.
    pub page: u32,
    /// The lines' box on the page: the paragraph's layout box width (cell or text column)
    /// and the lines' top and bottom, in points.
    pub rect: Rect,
    /// First character on this fragment (Unicode scalar values, list label excluded).
    pub start: u32,
    /// One past the last character on this fragment.
    pub end: u32,
    /// The paragraph's alignment.
    #[serde(default)]
    pub align: Align,
    /// Inside a table cell: the cell's box on this page inside its border lines (an editor
    /// draws typed text within it, never over the cell's borders).
    #[serde(default)]
    pub cell: Option<Rect>,
    /// On the piece holding a list item's first line: the x (page points) where its text
    /// starts after the label, the caret's place in an empty item.
    #[serde(default)]
    pub text_x: Option<f32>,
    /// The paragraph's tab stops, when they differ from the default 0.5" ones (an editor
    /// draws a typed tab at its stop before the new layout).
    #[serde(default)]
    pub tabs: Option<FragmentTabs>,
    /// A piece without text: its paragraph mark's font and baseline (an editor draws text
    /// typed into an empty paragraph as the next layout will, before it arrives).
    #[serde(default)]
    pub mark: Option<FragmentMark>,
    /// Space between the paragraph and the one an Enter splits off it (same style), points: an
    /// editor draws the new paragraph there before the file has it. 0 for story paragraphs.
    #[serde(default)]
    pub split_gap: f32,
    /// Inline pictures on this fragment: each is one character of the paragraph text, which
    /// an editor's caret steps over (the page draws it as a picture, not a glyph).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub objects: Vec<FragmentObject>,
}

/// An inline picture on a fragment: its character in the paragraph text and its box on the
/// page (points).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FragmentObject {
    /// Character index in the paragraph text ([`read::OBJECT_CH`]).
    pub at: u32,
    /// Left edge.
    pub x0: f32,
    /// Right edge.
    pub x1: f32,
    /// The picture's top.
    pub top: f32,
    /// The line's baseline, where the picture's bottom sits.
    pub baseline: f32,
}

/// The paragraph mark of an empty paragraph on its page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FragmentMark {
    /// CSS font of the mark's run properties (the display list's font naming).
    pub font: String,
    /// Font size, points.
    pub size: f32,
    /// The caret's page x on the empty line (indents and alignment applied), points.
    pub x: f32,
    /// The baseline's page y, points.
    pub baseline: f32,
}

/// Tab stops of a paragraph in page points (`text::ParagraphProps` resolved on the page).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FragmentTabs {
    /// Custom stops, left to right: page x and alignment.
    pub stops: Vec<(f32, crate::text::TabKind)>,
    /// Default stops every `interval` points from the box's left, after the custom ones.
    pub interval: f32,
    /// A hanging indent's implicit stop at the left indent, on the first line only.
    pub hang: Option<f32>,
}

/// Paragraph ids of header, footer and text-box paragraphs start here: `paragraph` of a
/// fragment is `STORY_BASE + i` for `PagedDocument::stories[i]`, so an editor keyed by
/// paragraph id places the caret there like in the body (W3, typing in headers and boxes).
pub const STORY_BASE: u32 = 1 << 30;

/// What a header, footer or text-box paragraph belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StoryKind {
    /// A paragraph of a header part.
    Header,
    /// A paragraph of a footer part.
    Footer,
    /// A paragraph inside a text box.
    TextBox,
    /// A paragraph of a footnote (F-w-edit WE2).
    Footnote,
    /// A paragraph of an endnote.
    Endnote,
}

/// A header, footer or text-box paragraph and the address an edit names it by
/// (`docx::target::ParaScope`): the part and the index in it, or the host body paragraph, the
/// text box's ordinal there and the index in the box.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoryPara {
    /// Header, footer or text box.
    pub kind: StoryKind,
    /// Header, footer and note: the part name (`word/header1.xml`, `word/footnotes.xml`).
    pub part: Option<String>,
    /// Footnote and endnote: the note's `w:id`.
    #[serde(default)]
    pub note: Option<String>,
    /// Text box: the body paragraph that holds it.
    pub host: u32,
    /// Text box: its ordinal in that paragraph.
    pub ordinal: u32,
    /// Index of the paragraph in the part or the text box.
    pub index: u32,
    /// The paragraph's text (list labels excluded; a note's own mark shows its label).
    pub text: String,
}

/// One cell of a body table, by grid position (W3d-B: what the editor addresses a table edit by).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableCellMap {
    /// Row, 0-based, counting every `w:tr`.
    pub row: u32,
    /// First grid column, 0-based (a `gridSpan` cell covers `col_span` of them).
    pub col: u32,
    /// Grid columns the cell covers.
    pub col_span: u32,
    /// 0 plain, 1 `vMerge restart`, 2 `vMerge continue`.
    pub v_merge: u8,
    /// The cell's body paragraphs (nested tables' paragraphs included): `first..=last`.
    pub first: u32,
    /// Last body paragraph of the cell.
    pub last: u32,
}

/// A body table in the order `docx::table::tables` counts them (nested ones are not counted).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableMap {
    /// Every cell in reading order.
    pub cells: Vec<TableCellMap>,
    /// `w:tblGrid` column widths, twips (the width of a column as the file states it).
    #[serde(default)]
    pub grid: Vec<u32>,
    /// Leading rows marked `w:tblHeader` (repeated on every page the table spans).
    #[serde(default)]
    pub header_rows: u32,
}

/// A table of a header or footer part, in the order `docx::table::tables` counts them inside
/// the part; its cells' `first`/`last` are story paragraph ids (`STORY_BASE + index`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoryTableMap {
    /// The part (`word/header1.xml`).
    pub part: String,
    /// Index among the part's tables (nested ones are not counted).
    pub index: u32,
    /// Every cell in reading order.
    pub cells: Vec<TableCellMap>,
    /// `w:tblGrid` column widths, twips.
    #[serde(default)]
    pub grid: Vec<u32>,
    /// Leading rows marked `w:tblHeader`.
    #[serde(default)]
    pub header_rows: u32,
}

/// A heading of the document map.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Heading {
    /// Paragraph index in document order.
    pub paragraph: u32,
    /// Level, 1-based (outline level 0 or "heading 1" is level 1).
    pub level: u32,
    /// The list label in front of the heading, e.g. `"2.1."`.
    pub label: Option<String>,
    /// The heading's text (label excluded).
    pub text: String,
    /// Page index, 0-based.
    pub page: u32,
    /// Top of the heading's first line on the page, in points.
    pub y: f32,
}

/// A laid-out document. See the [module docs](self).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PagedDocument {
    /// The pages, in order.
    pub pages: Vec<Page>,
    /// Every body paragraph fragment, in placement order (page by page, top to bottom within
    /// a column of text).
    pub fragments: Vec<ParagraphFragment>,
    /// Headings in document order.
    pub headings: Vec<Heading>,
    /// Text of every body paragraph, by paragraph index (list labels excluded).
    pub texts: Vec<String>,
    /// Page and column breaks: (paragraph index, characters of its text before the break).
    pub breaks: Vec<(u32, u32)>,
    /// Body paragraphs that end a section (a join across one is refused).
    pub section_ends: Vec<u32>,
    /// The body's tables with their cells' paragraphs (nested tables are not counted).
    #[serde(default)]
    pub tables: Vec<TableMap>,
    /// Header, footer and text-box paragraphs by story index.
    #[serde(default)]
    pub stories: Vec<StoryPara>,
    /// Tables of headers and footers with their cells' story paragraphs.
    #[serde(default)]
    pub story_tables: Vec<StoryTableMap>,
    /// Where they are drawn: one fragment per page a header or footer is drawn on, with
    /// `paragraph` = `STORY_BASE + index` (kept apart from `fragments`, which are body only).
    #[serde(default)]
    pub story_fragments: Vec<ParagraphFragment>,
    /// The page limit was reached and the document was cut.
    pub truncated: bool,
    /// Tracked changes of the body in reading order, placed by paragraph and characters of
    /// this layout's text ([`LayoutOptions::markup`] decides whether deleted text counts).
    #[serde(default)]
    pub revisions: Vec<Revision>,
    /// Comments with their ranges in this layout's text (WCM1).
    #[serde(default)]
    pub comments: Vec<LayoutComment>,
}

impl PagedDocument {
    /// The display lists of all pages, for [`render_pdf`].
    pub fn lists(&self) -> Vec<&DisplayList> {
        self.pages.iter().map(|p| &p.list).collect()
    }

    /// The first fragment of paragraph `paragraph`: its page and position.
    pub fn place_of(&self, paragraph: u32) -> Option<&ParagraphFragment> {
        self.fragments.iter().find(|f| f.paragraph == paragraph)
    }

    /// Writes all pages as one PDF (see [`render_pdf`]); `fonts` must be the library the
    /// document was laid out with. Needs the `pdf` feature.
    #[cfg(feature = "pdf")]
    pub fn to_pdf(
        &self,
        fonts: &FontLibrary,
        options: &PdfOptions,
    ) -> Result<Vec<u8>, DisplayError> {
        render_pdf(&self.lists(), fonts, options)
    }
}

/// Lays out a `.docx` (or `.docm`, `.dotx`) file into pages.
///
/// The result is deterministic: the same bytes and fonts give the same pages, byte for byte.
pub fn layout_docx(
    bytes: &[u8],
    fonts: &FontLibrary,
    options: &LayoutOptions,
) -> Result<PagedDocument, LayoutError> {
    layout_docx_limited(bytes, fonts, options, &crate::zip_limits::Limits::default())
}

/// [`layout_docx`] within the zip `limits` (the preview's).
pub(crate) fn layout_docx_limited(
    bytes: &[u8],
    fonts: &FontLibrary,
    options: &LayoutOptions,
    limits: &crate::zip_limits::Limits,
) -> Result<PagedDocument, LayoutError> {
    let (mut parts, main) = open_package(bytes, limits)?;
    layout_parts(&mut parts, &main, fonts, options)
}

/// Body bytes of `word/document.xml` a first-page layout reads ([`layout_docx_shared`]):
/// pages of text take a few kilobytes of XML each, so the first page is well inside.
pub(crate) const FIRST_PAGE_XML_BYTES: usize = 2 << 20;

/// [`layout_docx_limited`] over bytes shared with the caller (no copy of the package).
/// With `first_page`, a main part longer than [`FIRST_PAGE_XML_BYTES`] is laid out from its
/// head ([`cut::head`]); the second value says whether it was, and the layout then holds
/// fewer pages than the document has.
pub(crate) fn layout_docx_shared(
    bytes: std::sync::Arc<[u8]>,
    fonts: &FontLibrary,
    options: &LayoutOptions,
    limits: &crate::zip_limits::Limits,
    first_page: bool,
) -> Result<(PagedDocument, bool), LayoutError> {
    let parts = Parts::open_shared(bytes, limits).map_err(LayoutError::Package)?;
    let (mut parts, main) = package_main(parts)?;
    let mut was_cut = false;
    if first_page {
        let raw = parts
            .pkg
            .read_uncached(&main)
            .map_err(LayoutError::Package)?;
        if let Some(head) = cut::head(&raw, FIRST_PAGE_XML_BYTES) {
            drop(raw);
            let doc = crate::verifier::xml::parse(&head)
                .map_err(|e| LayoutError::Package(format!("{main}: {e}")))?;
            parts.put_parsed(&main, doc);
            was_cut = true;
        }
    }
    let doc = layout_parts(&mut parts, &main, fonts, options)?;
    Ok((doc, was_cut))
}

/// The package of a Word file and its main document part.
fn open_package(
    bytes: &[u8],
    limits: &crate::zip_limits::Limits,
) -> Result<(Parts, String), LayoutError> {
    package_main(Parts::open_with_limits(bytes.to_vec(), limits).map_err(LayoutError::Package)?)
}

/// `parts` (a Word package) and its main document part.
fn package_main(parts: Parts) -> Result<(Parts, String), LayoutError> {
    let mut parts = parts.with_hot(crate::hot_parts::shared());
    let main = parts
        .rels_of("")
        .map_err(LayoutError::Package)?
        .into_iter()
        .find(|r| r.kind == "officeDocument" && !r.external)
        .map(|r| r.target.trim_start_matches('/').to_string())
        .unwrap_or_else(|| "word/document.xml".into());
    if !parts.has_part(&main) {
        return Err(LayoutError::Package(
            "not a Word document (word/document.xml missing)".into(),
        ));
    }
    Ok((parts, main))
}

/// Lays out a document opened with the edit engine ([`crate::docx::Document`]), including
/// edits applied to it and not yet saved.
pub fn layout_document(
    doc: &mut crate::docx::Document,
    fonts: &FontLibrary,
    options: &LayoutOptions,
) -> Result<PagedDocument, LayoutError> {
    let main = doc.main.clone();
    layout_parts(doc, &main, fonts, options)
}

fn layout_parts(
    parts: &mut Parts,
    main: &str,
    fonts: &FontLibrary,
    options: &LayoutOptions,
) -> Result<PagedDocument, LayoutError> {
    if fonts.is_empty() {
        return Err(LayoutError::Text(TextError::NoFonts));
    }
    let mut model = read::read(parts, main, options.markup, fonts).map_err(LayoutError::Package)?;
    images::play_metafiles(&mut model.images, fonts);
    layout_model(&model, fonts, options)
}

/// Lays out a document read into the layout model.
fn layout_model(
    model: &read::DocModel,
    fonts: &FontLibrary,
    options: &LayoutOptions,
) -> Result<PagedDocument, LayoutError> {
    let mut flow = flow::Flow::new(fonts, model, options, None).run()?;
    if model.total_fields {
        // `NUMPAGES` / `SECTIONPAGES` in the body: lay out again with the page counts known.
        let totals = flow.totals();
        flow = flow::Flow::new(fonts, model, options, Some(totals)).run()?;
    }
    let mut pages = Vec::with_capacity(flow.pages.len());
    let mut slots = Vec::with_capacity(flow.pages.len());
    let mut builders = Vec::with_capacity(flow.pages.len());
    for (i, p) in flow.pages.into_iter().enumerate() {
        let sec = &model.sections[p.section.min(model.sections.len() - 1)];
        let number = numbering::format_number(p.number, &sec.page_fmt);
        slots.push((p.slot, sec.title_page, p.body_bottom));
        builders.push((p.b, p.behind));
        pages.push((i as u32, number, p.section as u32));
    }
    let mut fragments = Vec::with_capacity(flow.placed.len());
    let mut headings = Vec::new();
    let mut seen_heading = std::collections::BTreeSet::new();
    for pl in &flow.placed {
        fragments.push(ParagraphFragment {
            paragraph: pl.id,
            page: pl.page,
            rect: pl.rect,
            start: pl.chars.0,
            end: pl.chars.1,
            align: pl.align,
            cell: pl.cell,
            text_x: pl.text_x,
            tabs: pl.tabs.clone(),
            mark: pl.mark.clone(),
            split_gap: pl.split_gap,
            objects: pl.objects.clone(),
        });
        if let Some((level, label)) = &pl.heading {
            if seen_heading.insert(pl.id) {
                headings.push(Heading {
                    paragraph: pl.id,
                    level: *level,
                    label: label.clone().filter(|l| !l.trim().is_empty()),
                    text: model
                        .texts
                        .get(pl.id as usize)
                        .map(|t| t.trim().to_string())
                        .unwrap_or_default(),
                    page: pl.page,
                    y: pl.rect.y,
                });
            }
        }
        if !pl.bars.is_empty() {
            let sec = flow_section(&pages, pl.page, model);
            if let Some((b, _)) = builders.get_mut(pl.page as usize) {
                let x = (sec.left - revisions::BAR_GAP).max(revisions::BAR_W);
                for &(t, bt) in &pl.bars {
                    b.fill_rect(
                        Rect::new(x, t, revisions::BAR_W, (bt - t).max(0.5)),
                        revisions::BAR_COLOR,
                    );
                }
            }
        }
        if options.hit_regions {
            if let Some((b, _)) = builders.get_mut(pl.page as usize) {
                b.region(
                    pl.rect,
                    Location::TextSpan {
                        paragraph: pl.id,
                        start: pl.chars.0,
                        end: pl.chars.1,
                    },
                );
            }
        }
    }
    let mut story_fragments = Vec::new();
    // Grouped by page (headers are drawn after the flow): a layout update can then send the
    // fragments of the changed pages only.
    flow.story_placed.borrow_mut().sort_by_key(|sp| sp.page);
    for sp in flow.story_placed.borrow().iter() {
        let paragraph = STORY_BASE + sp.sid;
        story_fragments.push(ParagraphFragment {
            paragraph,
            page: sp.page,
            rect: sp.rect,
            start: sp.chars.0,
            end: sp.chars.1,
            align: sp.align,
            cell: sp.cell,
            text_x: None,
            tabs: None,
            mark: None,
            split_gap: 0.0,
            objects: sp.objects.clone(),
        });
        if options.hit_regions {
            if let Some((b, _)) = builders.get_mut(sp.page as usize) {
                b.region(
                    sp.rect,
                    Location::TextSpan {
                        paragraph,
                        start: sp.chars.0,
                        end: sp.chars.1,
                    },
                );
            }
        }
    }
    headings.sort_by_key(|h| h.paragraph);
    // The PDF outline (one entry per heading) and the bookmarks internal links jump to.
    for h in headings.iter().filter(|h| !h.text.trim().is_empty()) {
        if let Some((b, _)) = builders.get_mut(h.page as usize) {
            let title = match &h.label {
                Some(l) => format!("{} {}", l.trim(), h.text),
                None => h.text.clone(),
            };
            b.outline(h.level, title, h.y);
        }
    }
    for (name, id) in &model.bookmarks {
        if let Some(f) = fragments.iter().find(|f| f.paragraph == *id) {
            if let Some((b, _)) = builders.get_mut(f.page as usize) {
                b.anchor(name.clone(), f.rect.y);
            }
        }
    }
    let pages = pages
        .into_iter()
        .zip(builders)
        .zip(slots)
        .map(
            |(((index, number, section), (b, behind)), (hf_slot, title_page, body_bottom))| {
                let mut list = b.finish();
                // Objects behind the text go right above the page fill.
                let at = usize::from(options.page_color.is_some());
                floats::send_back(&mut list.items, &behind, at);
                Page {
                    index,
                    number,
                    section,
                    hf_slot,
                    title_page,
                    body_bottom,
                    list,
                }
            },
        )
        .collect();
    Ok(PagedDocument {
        pages,
        fragments,
        headings,
        texts: model.texts.clone(),
        breaks: model.breaks.clone(),
        section_ends: model.section_ends.clone(),
        tables: model.tables.clone(),
        stories: model.story_paras.clone(),
        story_tables: model
            .story_tables
            .iter()
            .cloned()
            .map(|mut t| {
                for c in &mut t.cells {
                    c.first += STORY_BASE;
                    c.last += STORY_BASE;
                }
                t
            })
            .collect(),
        story_fragments,
        truncated: flow.truncated,
        revisions: model.revisions.clone(),
        comments: model.comments.clone(),
    })
}

/// Section properties of page `page` (its index, number and section as collected).
fn flow_section<'m>(
    pages: &[(u32, String, u32)],
    page: u32,
    model: &'m read::DocModel,
) -> &'m read::Section {
    let s = pages.get(page as usize).map(|p| p.2 as usize).unwrap_or(0);
    &model.sections[s.min(model.sections.len() - 1)]
}
