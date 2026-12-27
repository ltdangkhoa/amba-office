//! Text layout engine shared by Word pages, slide text and wrapped spreadsheet cells.
//!
//! The engine turns styled paragraphs into lines of positioned glyphs. It decides every line
//! break and every glyph position itself, from the font files in a [`FontLibrary`], so the
//! same input gives the same layout on every operating system; a viewer (a canvas in a
//! WebView, a PNG rasteriser, a PDF writer) only draws what it is given.
//!
//! # Units and coordinates
//!
//! * Every length is in **points** (1/72 inch) as `f32`: font sizes, indents, tab stops,
//!   spacing and all output positions.
//! * Output coordinates are relative to the paragraph's layout box: x = 0 is the box's left
//!   edge (indents are inside the box), y = 0 is the top of the paragraph's `space_before`,
//!   and **y grows downward**.
//! * Every text position is a **byte offset** into [`LaidParagraph::text`], the paragraph's
//!   text after NFC normalisation (so NFC and NFD input give identical output).
//!
//! # Model
//!
//! * Input: a [`Paragraph`] is a list of [`Run`]s (text plus a [`RunStyle`]: family, size,
//!   bold, italic, underline, strike, colour, letter spacing, super/subscript, highlight)
//!   and [`ParagraphProps`] (alignment, indents, first-line or hanging indent, line spacing,
//!   space before/after, tab stops with leaders, default tab interval).
//! * Output: a [`LaidParagraph`] has [`Line`]s; each line has its box (`y_top`, `height`,
//!   `baseline`), its [`GlyphSpan`]s and its caret stops. A span is one font, size and
//!   colour; it carries both glyph ids with positions (for raster and PDF output) and its
//!   text with a CSS font string (for a canvas `fillText`). See [`GlyphSpan`] for the rule
//!   that keeps canvas positions exact.
//!
//! # Pipeline
//!
//! 1. Text is NFC-normalised. Each grapheme gets a face: the run's resolved face if it has
//!    glyphs for the whole grapheme, else the first face of the fallback chain that does
//!    (per-character fallback), else, for Japanese, Chinese, Korean and Thai, the first
//!    installed face of the script's list that does ([`FallbackScript`]). Family names
//!    resolve through the library's alias table (Calibri → Carlito, Arial → Liberation
//!    Sans, ...) and fallback families.
//! 2. Runs are shaped with `rustybuzz` (HarfBuzz's algorithm in Rust), which positions
//!    combining marks, so Vietnamese stacked diacritics render correctly even when they do
//!    not compose to one code point. Pair kerning is off unless [`RunStyle::kerning`]
//!    is set, as in Word; a canvas drawing the spans should set `ctx.fontKerning = "none"`.
//! 3. Lines break greedily at Unicode line-break opportunities (UAX #14, the
//!    `unicode-linebreak` crate `cosmic-text` uses). There is no hyphenation; a word wider than
//!    the line breaks between graphemes. Trailing spaces do not count toward the line width.
//! 4. Tabs, alignment, justification and line heights are applied; spans, decorations and
//!    caret stops are produced.
//!
//! For editing, [`hit_test`] maps a point to a text offset and [`caret_rect`] maps an offset
//! back to a caret, by grapheme cluster. [`render_png`] draws laid-out paragraphs with
//! `tiny-skia` for visual checks.
//!
//! # Example
//!
//! ```
//! use amba_office::text::{layout_paragraph, Align, FontLibrary, Paragraph, ParagraphProps, RunStyle};
//!
//! let fonts = FontLibrary::bundled();
//! let para = Paragraph::plain(
//!     "Báo cáo tài chính hợp nhất cho năm tài chính kết thúc ngày 31 tháng 12 năm 2025.",
//!     RunStyle::new("Calibri", 11.0), // resolves to its metric twin Carlito (bundled)
//! )
//! .with_props(ParagraphProps::default().with_align(Align::Justify));
//!
//! // Without the default `bundled-fonts` feature Calibri falls back to Noto Sans.
//! let family = if cfg!(feature = "bundled-fonts") { "\"Carlito\"" } else { "\"Noto Sans\"" };
//! let laid = layout_paragraph(&fonts, &para, 200.0).unwrap();
//! assert!(laid.lines.len() > 1);
//! for line in &laid.lines {
//!     assert!(line.width_used <= 200.0);
//!     for span in &line.spans {
//!         // A canvas would draw: ctx.font = span.css_font(); ctx.fillText(&span.text, span.x, line.baseline)
//!         assert!(span.css_font().ends_with(family));
//!     }
//! }
//! ```
//!
//! # Fonts and licensing
//!
//! [`FontLibrary::bundled`] holds the faces shipped in the crate: Noto Sans (variable, so
//! bold is its `wght` 700 instance; covers Latin with Vietnamese, Greek and Cyrillic) and
//! Fira Mono Medium (`fonts/NotoSans-OFL.txt`, `fonts/FiraMono-OFL.txt`), and with the
//! default feature `bundled-fonts` the metric-compatible stand-ins for Office's common
//! fonts: Carlito for Calibri, Caladea for Cambria, and Liberation Sans, Serif and Mono for
//! Arial (and Helvetica), Times New Roman (and Times) and Courier New (and Courier), four
//! faces each (crate `fonts/`, with their licence texts and a README). All are under the SIL
//! Open Font License 1.1, which allows bundling and redistribution with software as long as
//! the fonts are not sold on their own and the licence travels with them; they are shipped
//! unmodified (Carlito and Liberation have Reserved Font Names, so a subset could not keep
//! its name). Carlito and the three Liberation families cover every precomposed Vietnamese
//! letter; Caladea covers only those in Latin-1 and Latin Extended-A, so "ơ", "ư" and the
//! letters with a dot below or hook above come from Noto Sans (per-grapheme fallback).
//!
//! A family resolves in this order: its metric twin ([`DEFAULT_ALIASES`]; Calibri is always
//! Carlito, even when a system Calibri is loaded, so those families lay out the same on every
//! machine), the family itself (bundled faces before system ones), its class alias
//! ([`CLASS_ALIASES`] and [`class_substitute`]: Georgia or .VnTime to Liberation Serif,
//! Tahoma to Liberation Sans, Consolas to Liberation Mono), then Noto Sans. System fonts
//! ([`FontLibrary::load_system_fonts`], which makes layout machine-dependent) serve runs that
//! ask for their family, and per-character fallback for scripts no bundled face covers
//! through the ordered per-script lists of [`FallbackScript`]: Japanese (Hiragino Sans, Yu
//! Gothic, Meiryo, …), Simplified and Traditional Chinese (PingFang, Microsoft YaHei, …),
//! Korean (Apple SD Gothic Neo, Malgun Gothic, …) and Thai (Thonburi, Leelawadee UI, …). Han
//! characters take the variant of the paragraph (kana: Japanese, Hangul: Korean), else of the
//! run's [`RunStyle::east_asian_lang`], else Japanese then Simplified Chinese. Only loaded
//! faces whose licence allows embedding count ([`FontLibrary::embeddable`]), each list is
//! resolved once per library and each grapheme probed once, so a document never reads more
//! than the listed files. A character no loaded face covers (CJK on a machine without CJK
//! fonts, Arabic, Hebrew or Devanagari, which have no list) still renders as `.notdef`
//! (glyph 0); [`crate::display::pdf::collect_missing_scripts`] reports those scripts.
//!
//! # Not yet
//!
//! Right-to-left paragraphs ([`ParagraphProps::rtl`] is only recorded): a line starts at the left,
//! and right-to-left text is turned within its own run only. Hyphenation, vertical text, and OpenType
//! feature control beyond disabling ligatures for letter-spaced runs.

#![warn(missing_docs)]

mod font_class;
mod fonts;
mod hit;
mod layout;
mod model;
mod output;
mod render;
pub(crate) mod rtl;
mod script;
mod shape;
pub(crate) mod turn;

#[cfg(test)]
pub(crate) mod tests;

pub use font_class::{class_substitute, table_class, CLASS_ALIASES};
pub use fonts::{FaceId, FaceInfo, FontLibrary, ResolvedFont, DEFAULT_ALIASES, DEFAULT_FALLBACK};
pub use hit::{caret_rect, hit_test};
pub use layout::layout_paragraph;
pub(crate) use layout::layout_paragraph_with;
pub use model::{
    Align, Baseline, LineSpacing, Paragraph, ParagraphProps, Run, RunStyle, TabKind, TabLeader,
    TabStop, SCRIPT_SCALE, SUBSCRIPT_DROP, SUPERSCRIPT_RISE,
};
pub use output::{
    Affinity, CaretStop, Decoration, DecorationKind, Glyph, GlyphSpan, LaidParagraph, Line,
    LineEnd, SpanKind, TextRect,
};
pub use render::{render_pixmap, render_png};
pub use script::{script_name, FallbackScript};
pub(crate) use shape::Faces;
#[cfg(any(test, not(feature = "bundled-fonts")))]
pub(crate) use shape::{is_ignorable, is_newline, is_space};

/// Errors of the text engine.
#[derive(Debug, Clone, PartialEq)]
pub enum TextError {
    /// The [`FontLibrary`] has no face.
    NoFonts,
    /// A face's data could not be read or parsed.
    BadFont(FaceId),
    /// The renderer failed (pixmap size or PNG encoding).
    Render(String),
}

impl std::fmt::Display for TextError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TextError::NoFonts => write!(f, "the font library has no face"),
            TextError::BadFont(id) => write!(f, "font face {} could not be read", id.0),
            TextError::Render(e) => write!(f, "render failed: {e}"),
        }
    }
}

impl std::error::Error for TextError {}

/// Lays out paragraphs one below the other in a box `width` points wide; each paragraph's
/// coordinates stay relative to its own top (add the heights of the paragraphs above it).
pub fn layout_paragraphs(
    lib: &FontLibrary,
    paragraphs: &[Paragraph],
    width: f32,
) -> Result<Vec<LaidParagraph>, TextError> {
    let mut faces = Faces::new(lib);
    paragraphs
        .iter()
        .map(|p| layout_paragraph_with(&mut faces, p, width))
        .collect()
}
