//! Slide rendering: a `.pptx` deck drawn slide by slide, each slide a
//! [`DisplayList`] that a canvas, the PNG rasteriser or the PDF writer draws.
//!
//! Text is shaped and broken into lines by the crate's own text engine ([`crate::text`]) with
//! the fonts of a [`FontLibrary`], so a slide looks the same on every machine and does not
//! depend on a browser or an installed office suite.
//!
//! # Units and coordinates
//!
//! Every length is in **points** (1/72 inch), y grows downward, and each slide's display list
//! is the slide size in points with (0, 0) at its top-left corner. PresentationML stores
//! lengths in EMUs (12 700 per point), font sizes in hundredths of a point and percentages in
//! thousandths of a percent; they are converted on reading.
//!
//! # Data model
//!
//! [`layout_pptx`] returns a [`SlideDeck`]: the slide size and one [`Slide`] per slide in
//! presentation order, each with its display list, its title (the title placeholder's text),
//! its speaker notes, whether it is hidden, and [`SlideText`] lines: every laid-out line of
//! text with its page rectangle and caret positions, for find, copy and highlights. Each
//! top-level shape is also a hit region ([`crate::location::Location::Slide`] with the shape's
//! id), unless [`SlideOptions::hit_regions`] is off, and is listed as a [`SlideShape`] (id,
//! name and box) so a viewer can name and outline it.
//!
//! # What is drawn
//!
//! * **Inheritance:** the master's shapes, then the layout's, then the slide's (unless
//!   `showMasterSp="0"`); a slide placeholder takes its position, size, fill, outline, text
//!   body properties and text styles from the layout and master placeholders it matches (by
//!   index, then type); text styles also come from the master's title, body and other styles
//!   and the presentation's default text style.
//! * **Theme:** colour scheme, colour map and its overrides, colour transforms (`lumMod`,
//!   `lumOff`, `tint`, `shade`, `alpha`, saturation and hue), major and minor fonts for Latin
//!   and East Asian text, and the format scheme's fill, line and background styles for shape
//!   style references (`p:style`) and `p:bgRef`.
//! * **Backgrounds:** solid, gradient and picture, from the slide, its layout or its master.
//! * **Shapes:** rectangles, rounded rectangles, ellipses, lines and connectors (straight,
//!   elbow, curved), triangles, block arrows, chevrons, pentagons, diamonds, parallelograms,
//!   trapezoids, hexagons, octagons, plus signs and the flowchart shapes among them, and custom
//!   geometry; solid, gradient, picture,
//!   pattern and group fills; outlines with width, colour, dashes, caps, joins and arrowheads;
//!   rotation and flips; groups with their child coordinate space.
//! * **Pictures:** with `a:srcRect` crop, transparency and a clip to their geometry.
//! * **Text:** runs (size, bold, italic, underline, strike-through, colour, highlight, theme
//!   and explicit fonts, spacing, super- and subscript, caps), fields (`slidenum`), paragraphs
//!   (alignment, margins and indents, line spacing, space before and after), bullets (symbol
//!   font characters mapped to Unicode) and auto-numbering, insets, anchoring, wrapping,
//!   vertical text, and `normAutofit` (the stored scale, or a computed shrink when the file has
//!   none and the text overflows).
//! * **Tables:** the grid, row heights grown to their text, merged cells, cell margins,
//!   anchoring, fills and borders, and table styles (`ppt/tableStyles.xml`, plus PowerPoint's
//!   default "Medium Style 2 – Accent 1" when the deck does not store it).
//! * **Charts:** drawn natively by [`crate::chart`] from the part's cached values with the
//!   slide's theme when the part parses and its type is supported (preferred over a stored
//!   picture). Otherwise a chart's stored picture of itself (`mc:AlternateContent`) and an
//!   embedded object's (`p:oleObj/p:pic`) are drawn. SmartArt draws from its stored drawing
//!   (`dsp:drawing`; its text is not editable). A chart without either, SmartArt without a drawing and
//!   other embedded objects draw as a stand-in at their frame
//!   (also inside groups and placeholders): a light box with a chart glyph, "Chart: \<title\>"
//!   (the chart's `c:title`, rich text or cached cell text, else the frame's name) and "Open in
//!   PowerPoint to view", in the language of [`SlideOptions::locale`]. The counts of these and
//!   of presets drawn as their box are in [`SlideDeck::fallbacks`].
//!
//! # PDF
//!
//! [`pdf::deck_pdf`] writes a deck as a PDF through [`crate::display::pdf`]: one page per slide
//! at the slide's size (hidden slides skipped unless asked), or A4 notes pages with the slide
//! above its speaker notes.
//!
//! # Not yet (planned)
//!
//! Surface charts, SmartArt layout (only its stored drawing is drawn), glow, soft edges, inner shadows, reflections
//! and 3D effects, text shadows, the remaining preset shapes (action buttons, math signs,
//! gears, …), gradient text, columns in text boxes, tab stops in text bodies, and
//! right-to-left text. Outer shadows of shapes and pictures are drawn (`effects`).
//!
//! # Example
//!
//! ```
//! use amba_office::pptx_layout::{layout_pptx, SlideOptions};
//! use amba_office::text::FontLibrary;
//!
//! let deck = amba_office::pptx::neutral::template_bytes().unwrap();
//! let fonts = FontLibrary::bundled();
//! let slides = layout_pptx(&deck, &fonts, &SlideOptions::default()).unwrap();
//! assert!((slides.width - 960.0).abs() < 0.5 && (slides.height - 540.0).abs() < 0.5); // 16:9
//! for s in &slides.slides {
//!     let png = amba_office::display::render_png(&s.list, &fonts, 0.25).unwrap();
//!     assert!(png.starts_with(b"\x89PNG"));
//! }
//! ```

#![warn(missing_docs)]

mod charts;
mod effects;
mod empty_ph;
mod fill;
mod geom;
mod lines;
mod package;
#[cfg(feature = "pdf")]
pub mod pdf;
mod presets;
mod shape_text;
pub(crate) mod sheet_objects;
mod smartart;
pub(crate) mod stand_in;
mod style;
mod table;
mod text;
mod theme;
mod walk;
mod xform;

/// The relationship id of a `cNvPr`'s `a:hlinkClick` (sheet drawings read it too).
pub(crate) use text::hlink_rid;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use serde::{Deserialize, Serialize};

use crate::color::Rgba;
use crate::display::repeats::{self, Repeats};
use crate::display::{DisplayList, DisplayListBuilder, Path, Rect};
use crate::numfmt::NumberLocale;
use crate::opc::Parts;
use crate::pptx::shapes::placeholder;
use crate::text::{FontLibrary, TextError};
use crate::verifier::xml::El;
use fill::{fill_el, paint_fill, read_fill, style_fill, Fill};
use lines::LineCollector;
pub use lines::SlideLines;
use package::Package;
use style::Levels;
use table::TableStyles;
use text::body_text;
use theme::{Colors, Theme};
use walk::{Layer, SlideSources, Walker};

/// Options of [`layout_pptx`].
#[derive(Clone, Debug, PartialEq)]
pub struct SlideOptions {
    /// Most slides drawn; the rest are dropped and [`SlideDeck::truncated`] is set.
    pub max_slides: usize,
    /// Tag every top-level shape as a hit region ([`DisplayList::hit`]).
    pub hit_regions: bool,
    /// UI language of the stand-in labels (`en`, `vi`, `ja`, `ko`; others read English).
    pub locale: String,
    /// The signs of numbers and dates in charts; `None` (the default): those of `locale`.
    pub numbers: Option<NumberLocale>,
    /// Record the text lines for an editor ([`Slide::lines`]).
    pub lines: bool,
}

impl Default for SlideOptions {
    /// 2 000 slides at most, hit regions on, English labels, no text lines.
    fn default() -> SlideOptions {
        SlideOptions {
            max_slides: 2000,
            hit_regions: true,
            locale: "en".to_string(),
            numbers: None,
            lines: false,
        }
    }
}

/// Errors of [`layout_pptx`].
#[derive(Debug, Clone, PartialEq)]
pub enum SlideError {
    /// The file is not a readable PowerPoint package (the message says why).
    Package(String),
    /// The text engine failed (for example, the font library is empty).
    Text(TextError),
}

impl std::fmt::Display for SlideError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SlideError::Package(e) => write!(f, "cannot read the presentation: {e}"),
            SlideError::Text(e) => write!(f, "text layout failed: {e}"),
        }
    }
}

impl std::error::Error for SlideError {}

impl From<TextError> for SlideError {
    fn from(e: TextError) -> SlideError {
        SlideError::Text(e)
    }
}

/// How text on a slide looks: what an editor draws typed text with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SlideTextLook {
    /// The CSS font, as the display list names it.
    pub font: String,
    /// The font size as drawn, points (after autofit; smaller for raised and lowered text).
    pub size: f32,
    /// How far the text stands below the line's baseline (negative: raised), points.
    pub shift: f32,
    /// The colour.
    pub color: Rgba,
    /// Underlined.
    pub underline: bool,
    /// Struck through.
    pub strike: bool,
    /// Drawn in capitals, whatever letters the text has.
    #[serde(default)]
    pub capitals: bool,
}

/// Characters of a [`SlideText`] line that look alike.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SlideTextRun {
    /// The offset of the first one, as [`SlideText::start`] counts.
    pub start: u32,
    /// The offset after the last one.
    pub end: u32,
    /// Their look.
    pub look: SlideTextLook,
}

/// One line of text on a slide, for find, copy, highlights and typing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SlideText {
    /// Id (`p:cNvPr/@id`) of the top-level shape that holds the text (a group's id for text
    /// inside a group).
    pub shape: String,
    /// Paragraph index on the slide, in drawing order (master and layout text included,
    /// table cells counted one body after another).
    pub paragraph: u32,
    /// Index of the paragraph among the `a:p` of its own text body: what the owner's text edit
    /// addresses (`pptx_edit_text`). `None` where it cannot edit: text of the layout or the
    /// master, of a chart or SmartArt.
    #[serde(default)]
    pub shape_para: Option<u32>,
    /// Id of the shape whose text body holds the line, when it is not `shape`: a group's child
    /// shape, or a table's graphic frame (with `cell`).
    #[serde(default)]
    pub edit_shape: Option<String>,
    /// The table cell `(row, column)` holding the line (0-based `a:tr` / `a:tc` index).
    #[serde(default)]
    pub cell: Option<(u32, u32)>,
    /// First character of the line in its paragraph (Unicode scalar values, bullet label
    /// excluded).
    pub start: u32,
    /// The line's text (without the line break), in the letters of the file: those of a run with
    /// [`SlideTextLook::capitals`] are drawn in capitals.
    pub text: String,
    /// The line's box on the slide, points (for rotated text, the box around it).
    pub rect: Rect,
    /// Character offsets in the paragraph with the caret's x on the slide, for highlighting
    /// part of a line; empty for rotated text.
    pub carets: Vec<(u32, f32)>,
    /// The looks of the line's characters, in order.
    #[serde(default)]
    pub runs: Vec<SlideTextRun>,
}

/// A top-level shape of a slide that draws something (the slide's own shapes, not the master's
/// or the layout's), in drawing order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SlideShape {
    /// `p:cNvPr/@id` (empty when the shape has none).
    pub id: String,
    /// `p:cNvPr/@name` (empty when the shape has none).
    pub name: String,
    /// `picture` for a `p:pic`, else `shape` (text boxes, charts, tables, groups, …).
    #[serde(default)]
    pub kind: String,
    /// What the shape is, as [`crate::pptx::shapes::kind`] names it: `picture`, `table`, `chart`,
    /// `group`, `connector`, `title`, `subtitle`, `placeholder`, `text`, `shape`, `smartart`,
    /// `object` or `ink` (empty in a layout cached before this field).
    #[serde(default)]
    pub element: String,
    /// The shape's bounding box on the slide, points (for a rotated shape, around the rotated box).
    pub rect: Rect,
    /// The unrotated box (what `a:xfrm` says), points; the owner's move and resize edit it.
    #[serde(default)]
    pub frame: Option<Rect>,
    /// Rotation, degrees clockwise (0 when none).
    #[serde(default)]
    pub rot: f32,
}

/// An empty text placeholder of a slide (F-p3-placeholders): the slide's own `p:sp` with no
/// text, or a layout placeholder the slide has no shape for. The view draws a prompt in it and
/// the owner types into it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct SlidePlaceholder {
    /// `p:cNvPr/@id` of the slide's shape; `None` when the slide has no shape for the layout
    /// placeholder yet (the first keystroke creates it).
    pub shape: Option<String>,
    /// The layout placeholder's `p:ph/@type` (empty when it has none) and `idx`: what creates
    /// the shape.
    pub ph_type: String,
    /// The layout placeholder's `idx`.
    pub idx: u32,
    /// `title`, `subtitle` or `body`: which prompt the view shows.
    pub role: String,
    /// The placeholder's box on the slide, points.
    pub rect: Rect,
    /// The layout's own prompt text (`custPrompt`), when it has one.
    #[serde(default)]
    pub prompt: Option<String>,
    /// Font size of the first level, points, when the styles give one.
    #[serde(default)]
    pub size: Option<f32>,
    /// The look of text typed on the first level, as the layout and the master give it.
    #[serde(default)]
    pub look: Option<SlideTextLook>,
}

/// One drawn slide.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Slide {
    /// Slide index in presentation order, 0-based.
    pub index: u32,
    /// The slide is hidden in a slide show (`show="0"`); it is drawn all the same.
    pub hidden: bool,
    /// The file has no part for the slide, or one that cannot be read: an empty slide stands for it, so
    /// that the others keep their place.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unreadable: bool,
    /// The title placeholder's text (empty when the slide has none).
    pub title: String,
    /// The speaker notes (paragraphs joined by line breaks).
    pub notes: String,
    /// What the slide shows; its size is the slide size in points.
    pub list: DisplayList,
    /// Every line of text on the slide, in drawing order.
    pub texts: Vec<SlideText>,
    /// The same lines for an editor, when [`SlideOptions::lines`] asks for them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<SlideLines>,
    /// The slide's top-level shapes, in drawing order.
    pub shapes: Vec<SlideShape>,
    /// The slide's empty text placeholders (see [`SlidePlaceholder`]).
    #[serde(default)]
    pub placeholders: Vec<SlidePlaceholder>,
}

/// A drawn deck. See the [module docs](self).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SlideDeck {
    /// Slide width, points.
    pub width: f32,
    /// Slide height, points.
    pub height: f32,
    /// The slides, in presentation order.
    pub slides: Vec<Slide>,
    /// The slide limit was reached and the deck was cut.
    pub truncated: bool,
    /// What was drawn as a stand-in, with counts: preset shape names drawn as their box,
    /// `chart` and `graphicFrame` for content drawn as a labelled box.
    pub fallbacks: BTreeMap<String, u32>,
}

impl SlideDeck {
    /// The display lists of all slides, for [`crate::display::pdf::render_pdf`].
    pub fn lists(&self) -> Vec<&DisplayList> {
        self.slides.iter().map(|s| &s.list).collect()
    }
}

/// Lays out a `.pptx` (or `.pptm`, `.potx`) deck into slides.
///
/// The result is deterministic: the same bytes and fonts give the same slides, byte for byte.
pub fn layout_pptx(
    bytes: &[u8],
    fonts: &FontLibrary,
    options: &SlideOptions,
) -> Result<SlideDeck, SlideError> {
    layout_pptx_limited(bytes, fonts, options, &crate::zip_limits::Limits::default())
}

/// [`layout_pptx`] within the zip `limits` (the preview's).
pub(crate) fn layout_pptx_limited(
    bytes: &[u8],
    fonts: &FontLibrary,
    options: &SlideOptions,
    limits: &crate::zip_limits::Limits,
) -> Result<SlideDeck, SlideError> {
    if fonts.is_empty() {
        return Err(SlideError::Text(TextError::NoFonts));
    }
    let parts = Parts::open_with_limits(bytes.to_vec(), limits).map_err(SlideError::Package)?;
    Ok(layout_pptx_parts(parts, fonts, options, None)?.deck)
}

/// The first slides of a deck ([`layout_pptx_first`]).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct FirstSlides {
    /// The first slides, as the whole deck has them. With `complete`, the whole deck.
    pub deck: SlideDeck,
    /// There are no more slides to draw.
    pub complete: bool,
    /// How many slides the whole deck is likely to be drawn with: those it lists, up to
    /// [`SlideOptions::max_slides`].
    pub count: u32,
}

/// Lays out the first `slides` slides (at least one) of a deck, for a viewer that shows them
/// while [`layout_pptx`] draws all. Only their own parts are read. [`SlideDeck::truncated`] and
/// [`SlideDeck::fallbacks`] are those of the slides drawn.
pub fn layout_pptx_first(
    bytes: &[u8],
    fonts: &FontLibrary,
    options: &SlideOptions,
    slides: usize,
) -> Result<FirstSlides, SlideError> {
    if fonts.is_empty() {
        return Err(SlideError::Text(TextError::NoFonts));
    }
    let limits = crate::zip_limits::Limits::default();
    let parts = Parts::open_with_limits(bytes.to_vec(), &limits).map_err(SlideError::Package)?;
    layout_pptx_parts(parts, fonts, options, Some(slides.max(1)))
}

/// [`layout_pptx_limited`] over bytes shared with the caller (no copy of the package).
pub(crate) fn layout_pptx_shared(
    bytes: std::sync::Arc<[u8]>,
    fonts: &FontLibrary,
    options: &SlideOptions,
    limits: &crate::zip_limits::Limits,
) -> Result<SlideDeck, SlideError> {
    if fonts.is_empty() {
        return Err(SlideError::Text(TextError::NoFonts));
    }
    let parts = Parts::open_shared(bytes, limits).map_err(SlideError::Package)?;
    Ok(layout_pptx_parts(parts, fonts, options, None)?.deck)
}

/// Lays out the deck in `parts`, or its first `first` slides.
fn layout_pptx_parts(
    mut parts: Parts,
    fonts: &FontLibrary,
    options: &SlideOptions,
    first: Option<usize>,
) -> Result<FirstSlides, SlideError> {
    let main = parts
        .rels_of("")
        .map_err(SlideError::Package)?
        .into_iter()
        .find(|r| r.kind == "officeDocument" && !r.external)
        .map(|r| r.target.trim_start_matches('/').to_string())
        .unwrap_or_else(|| "ppt/presentation.xml".into());
    let mut pkg = Package::new(parts);
    let pres = pkg
        .root(&main)
        .filter(|r| r.local() == "presentation")
        .ok_or_else(|| {
            SlideError::Package("not a PowerPoint deck (ppt/presentation.xml missing)".into())
        })?;
    let size = pres.child("sldSz");
    let dim =
        |k: &str, d: f64| size.and_then(|s| style::num_attr(s, k)).unwrap_or(d) / style::EMU as f64;
    let (width, height) = (
        dim("cx", 12_192_000.0) as f32,
        dim("cy", 6_858_000.0) as f32,
    );
    let mut defaults = Levels::default();
    defaults.merge_el(pres.child("defaultTextStyle"));
    let table_styles = {
        let part = pkg.target_of_kind(&main, "tableStyles");
        let root = part.and_then(|p| pkg.root(&p));
        Rc::new(TableStyles::read(root.as_deref()))
    };

    let rels = pkg.rels(&main);
    // Looked up by id: a deck can have thousands.
    let mut targets: HashMap<&str, &str> = HashMap::new();
    for r in rels.iter().filter(|r| !r.external) {
        targets.entry(&r.id).or_insert(&r.target);
    }
    let slide_parts: Vec<String> = pres
        .child("sldIdLst")
        .map(|l| {
            l.els()
                // One without a part keeps its place too.
                .map(|s| {
                    let rid = s.attrs.iter().find(|(k, _)| k.ends_with(":id"));
                    let part = rid.and_then(|(_, v)| targets.get(v.as_str()));
                    part.map(|t| t.to_string()).unwrap_or_default()
                })
                .collect()
        })
        .unwrap_or_default();
    let mut truncated = slide_parts.len() > options.max_slides;
    let count = slide_parts.len().min(options.max_slides);
    let wanted = first.unwrap_or(count).min(count);
    let mut complete = wanted == count;
    let mut themes: BTreeMap<String, Rc<Theme>> = BTreeMap::new();
    let mut fallbacks = BTreeMap::new();
    let mut slides = Vec::new();
    let mut repeats = Repeats::default();
    for (i, part) in slide_parts.iter().take(wanted).enumerate() {
        // A preview's deadline (`crate::preview`) stops here; the preview discards the deck.
        if crate::preview::guard::expired() {
            break;
        }
        let Some(slide) = pkg.root(part) else {
            let mut b = DisplayListBuilder::new(width, height);
            b.fill_rect(Rect::new(0.0, 0.0, width, height), Rgba::WHITE);
            slides.push(Slide {
                index: i as u32,
                hidden: false,
                unreadable: true,
                title: String::new(),
                notes: String::new(),
                list: b.finish(),
                texts: Vec::new(),
                lines: options.lines.then(|| LineCollector::default().finish()),
                shapes: Vec::new(),
                placeholders: Vec::new(),
            });
            continue;
        };
        let layout_part = pkg.target_of_kind(part, "slideLayout");
        let layout = layout_part.as_deref().and_then(|p| pkg.root(p));
        let master_part = layout_part
            .as_deref()
            .and_then(|l| pkg.target_of_kind(l, "slideMaster"));
        let master = master_part
            .as_deref()
            .and_then(|m| pkg.root(m))
            .unwrap_or_default();
        let master_part = master_part.unwrap_or_default();
        let theme = match themes.get(&master_part) {
            Some(t) => t.clone(),
            None => {
                let t = pkg
                    .target_of_kind(&master_part, "theme")
                    .and_then(|p| pkg.root(&p))
                    .map(|r| Theme::read(&r))
                    .unwrap_or_default();
                let t = Rc::new(t);
                themes.insert(master_part.clone(), t.clone());
                t
            }
        };
        let tx = master.child("txStyles");
        let level = |name: &str| {
            let mut l = Levels::default();
            l.merge_el(tx.and_then(|t| t.child(name)));
            l
        };
        let src = SlideSources {
            master: master.clone(),
            layout: layout.clone(),
            defaults: defaults.clone(),
            tx_styles: [level("titleStyle"), level("bodyStyle"), level("otherStyle")],
            table_styles: table_styles.clone(),
        };
        let mut colors = Colors::new(&theme, master.child("clrMap"));
        colors.override_with(layout.as_deref().and_then(|l| l.child("clrMapOvr")));
        colors.override_with(slide.child("clrMapOvr"));

        let mut b = DisplayListBuilder::new(width, height);
        paint_background(
            &mut b,
            &mut pkg,
            &colors,
            [
                (&*slide, part.as_str()),
                (
                    layout.as_deref().unwrap_or(&master),
                    layout_part.as_deref().unwrap_or(""),
                ),
                (&master, &master_part),
            ],
            width,
            height,
        );

        let show = |e: &crate::verifier::xml::El| e.get("showMasterSp") != Some("0");
        let mut w = Walker::new(
            b,
            &mut pkg,
            fonts,
            colors.clone(),
            &src,
            i as u32,
            &mut fallbacks,
        );
        w.regions = options.hit_regions;
        w.locale = options.locale.clone();
        w.numbers = options.numbers;
        w.lines = options.lines.then(LineCollector::default);
        if show(&slide) {
            if layout.as_deref().is_none_or(show) {
                w.tree(&master, &master_part, Layer::Master)?;
            }
            if let (Some(l), Some(lp)) = (&layout, &layout_part) {
                w.tree(l, lp, Layer::Layout)?;
            }
        }
        if i > 0 {
            repeats.add(repeats::drawn(w.b.items()));
        }
        w.tree(&slide, part, Layer::Slide)?;
        repeats.add_pictures(&w.b);
        let texts = std::mem::take(&mut w.texts);
        let lines = w.lines.take().map(LineCollector::finish);
        let shapes = std::mem::take(&mut w.shapes);
        let placeholders = w.empty_placeholders(&slide);
        let list = w.b.finish();

        let title = slide
            .child("cSld")
            .and_then(|c| c.child("spTree"))
            .and_then(|t| {
                t.els()
                    .find(|e| placeholder(e).is_some_and(|(t, _)| t == "title" || t == "ctrTitle"))
            })
            .and_then(|e| e.child("txBody"))
            .map(|tx| text::body_text(tx).join(" ").trim().to_string())
            .unwrap_or_default();
        let notes = pkg
            .target_of_kind(part, "notesSlide")
            .and_then(|p| pkg.root(&p))
            .map(|r| notes_text(&r))
            .unwrap_or_default();
        slides.push(Slide {
            index: i as u32,
            hidden: slide.get("show") == Some("0"),
            unreadable: false,
            title,
            notes,
            list,
            texts,
            lines,
            shapes,
            placeholders,
        });
        if repeats.full() && slides.len() < slide_parts.len() {
            truncated = true;
            complete = true;
            break;
        }
    }
    if !fallbacks.is_empty() {
        tracing::debug!(?fallbacks, "pptx_layout drew stand-ins");
    }
    let count = if complete { slides.len() } else { count };
    Ok(FirstSlides {
        deck: SlideDeck {
            width,
            height,
            slides,
            truncated,
            fallbacks,
        },
        complete,
        count: count as u32,
    })
}

/// The first background of the slide, its layout and its master (white when none has one).
fn paint_background(
    b: &mut DisplayListBuilder,
    pkg: &mut Package,
    colors: &Colors<'_>,
    sources: [(&crate::verifier::xml::El, &str); 3],
    width: f32,
    height: f32,
) {
    let page = Rect::new(0.0, 0.0, width, height);
    b.fill_rect(page, Rgba::WHITE);
    for (root, part) in sources {
        let Some(bg) = root.child("cSld").and_then(|c| c.child("bg")) else {
            continue;
        };
        let Some(fill) = background_fill(bg, colors) else {
            continue;
        };
        let img = match &fill {
            Fill::Picture { rid, .. } => pkg.picture(part, rid).map(|p| b.shared_image(&p)),
            _ => None,
        };
        paint_fill(b, &Path::rect(page), page, &fill, img);
        return;
    }
}

/// Notes text of a notes slide part's root: its body placeholder's paragraphs.
fn notes_text(root: &El) -> String {
    let Some(tree) = root.child("cSld").and_then(|c| c.child("spTree")) else {
        return String::new();
    };
    tree.els()
        .filter(|e| placeholder(e).is_some_and(|(t, _)| t == "body"))
        .filter_map(|e| e.child("txBody"))
        .map(|tx| body_text(tx).join("\n"))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

/// The fill of a background (`p:bg`): `p:bgPr` or a theme reference `p:bgRef`.
fn background_fill(bg: &El, colors: &Colors<'_>) -> Option<Fill> {
    if let Some(pr) = bg.child("bgPr") {
        return fill_el(pr).and_then(|f| read_fill(f, colors));
    }
    bg.child("bgRef").and_then(|r| style_fill(r, colors))
}
