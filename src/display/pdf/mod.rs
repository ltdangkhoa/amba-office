//! PDF output: one page per [`DisplayList`], with real, selectable and copyable text.
//!
//! [`render_pdf`] draws the same lists as the raster ([`super::render_png`]) and the canvas
//! (`AMBD`), with the same semantics:
//!
//! * **Geometry.** Rectangles and paths (move, line, quadratic, cubic, close; non-zero or
//!   even-odd fill) become PDF path operators; quadratic curves are raised to cubics. Strokes
//!   keep width, cap, join, miter limit and dash pattern. A page content stream starts with
//!   a flip (`1 0 0 -1 0 h cm`), so display list coordinates (points, y down) are used as is.
//! * **State.** Every [`Item::PushClip`] and [`Item::PushTransform`] opens `q` with a clip
//!   (`W n` / `W* n`) or a `cm`, and the matching [`Item::Pop`] closes it with `Q`.
//!   An [`Item::PushOpacity`] group becomes a transparency-group form XObject painted through
//!   an `ExtGState` alpha, so overlapping items in the group composite like the raster's
//!   offscreen layer. Colour alpha uses `ExtGState` `ca`/`CA` too.
//! * **Shadows.** An [`Item::Shadow`] is four stacked translucent copies of its path, each a
//!   fill plus a round stroke narrower than the last, so its edge fades over the blur
//!   distance (PDF has no blur; the raster and the canvas blur for real).
//! * **Images.** PNG images become Flate-compressed RGB image XObjects with an alpha soft
//!   mask; JPEG images with one or three components are embedded unchanged (`DCTDecode`, never
//!   re-encoded), CMYK JPEGs as decoded RGB. Each is stored once per document and cropped by a
//!   clip to the destination rectangle. Other types are skipped, as in the raster.
//! * **Text.** Glyph runs are real PDF text in embedded fonts:
//!   - each face (and `wght` of a variable face) is one Type 0 font, `Identity-H` with
//!     `CIDFontType2`, whose TrueType program is a **subset** of the glyphs the document uses
//!     (made with `allsorts`; a variable face such as the bundled Noto Sans is first instanced
//!     at the run's `wght`, so bold is the real bold design);
//!   - every glyph sits at the run's exact position (letter spacing and justification
//!     included): a text matrix starts each run, and `TJ` adjustments correct each advance;
//!   - a **ToUnicode** CMap maps every glyph back to the run's source text. Runs carry no
//!     cluster map, so the text is aligned with the glyphs through the font's cmap in
//!     canonical decomposition: precomposed Vietnamese letters, base letters with mark glyphs,
//!     and stacked-mark glyphs that no character maps to all map back to their characters.
//!     A glyph gets one CID per text it stands for (a `CIDToGIDMap` maps CIDs to the
//!     subset's glyphs), so one glyph never needs two texts. Where the font draws a mark as
//!     its own glyph (`ị` as `i` plus a dot below), the base glyph's CID copies as the
//!     composed letter and the mark is drawn as a filled outline next to the text, so copying
//!     gives `ị`, never `i` and a loose mark, and no extractor inserts a space at the mark's
//!     offset. A run the ToUnicode map still cannot reproduce exactly (characters no glyph
//!     accounts for) is also wrapped in a `/Span` with `/ActualText`;
//!   - synthetic bold is fill-and-stroke text (render mode 2) with the raster's stroke width,
//!     synthetic italic is the raster's 12° slant in the text matrix.
//!
//!   Faces with CID-keyed CFF outlines (the macOS CJK faces) are real text too, as
//!   `CIDFontType0` with a CFF subset (`FontFile3`, `CIDFontType0C`); a face inside a
//!   collection (`.ttc`) is subset on its own. Other faces whose outlines are not TrueType
//!   (CFF2, name-keyed CFF) are drawn as filled outlines, like the raster, inside an
//!   `/ActualText` span so that copy still works in viewers that honour it.
//! * **Missing fonts.** A glyph run that shows `.notdef` (glyph 0) for characters no loaded
//!   face has is still written (copy keeps the text), and the scripts of those characters are
//!   logged once per document; [`collect_missing_scripts`] hands them to the caller, so that
//!   an export can tell the user which fonts are missing.
//! * **Links and outline.** [`DisplayList::links`] become `/Link` annotations (`/URI` for
//!   `http:`, `https:` and `mailto:` addresses, `/Dest` for links to an
//!   [`Anchor`](super::Anchor)); [`DisplayList::outline`] entries become the document outline
//!   (bookmarks), nested by level, and the viewer opens with it shown. See `nav`.
//! * **Not drawn.** Hit regions draw nothing here either, and they are not turned into links.
//! * **Compression.** Every content stream, form, font program and decoded image is
//!   Flate-compressed.
//!
//! Output is deterministic: the same lists, fonts and options give the same bytes. No date is
//! written unless [`PdfOptions::creation_date`] is set, and no document id is written. The
//! document information holds only the title, producer, creator and dates of the options:
//! never an author or a file path.
//!
//! # Example
//!
//! ```
//! use amba_office::color::Rgba;
//! use amba_office::display::{pdf, DisplayListBuilder, Rect};
//! use amba_office::text::{layout_paragraph, FontLibrary, Paragraph, RunStyle};
//!
//! let fonts = FontLibrary::bundled();
//! let laid = layout_paragraph(&fonts, &Paragraph::plain("Xin chào thế giới", RunStyle::new("Noto Sans", 14.0)), 180.0)?;
//! let mut b = DisplayListBuilder::new(200.0, 100.0);
//! b.fill_rect(Rect::new(0.0, 0.0, 200.0, 100.0), Rgba::rgb(255, 255, 240));
//! b.paragraph(&laid, 10.0, 10.0);
//! let page = b.finish();
//!
//! let options = pdf::PdfOptions::default().with_title("Greeting");
//! let bytes = pdf::render_pdf(&[&page, &page], &fonts, &options)?;
//! assert!(bytes.starts_with(b"%PDF-1.7"));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

pub mod audit;
mod fonts;
mod images;
mod missing;
mod nav;
mod painter;

pub use missing::collect_missing_scripts;

pub(crate) use super::jpeg::jpeg_frame;

use std::collections::{BTreeSet, HashMap};
use std::io::Write as _;

use lopdf::{dictionary, Dictionary, Document, Object, Stream, StringFormat};
use unicode_normalization::UnicodeNormalization;

use self::fonts::{align, outline, CopyOut, FontRes, Kind};
use super::model::{
    Affine, Clip, DisplayList, FillRule, GlyphRun, Item, LineCap, LineJoin, OutlineEntry, Path,
    PathCmd, Rect, Stroke,
};
use super::raster::{SYNTHETIC_BOLD, SYNTHETIC_SLANT};
use super::DisplayError;
use crate::color::Rgba;
use crate::text::{FaceId, FontLibrary};

/// Document-level settings of [`render_pdf`].
///
/// ```
/// use amba_office::display::pdf::PdfOptions;
/// let o = PdfOptions::default().with_title("Báo cáo").with_lang("vi");
/// assert_eq!(o.producer, "AMBA Office");
/// assert!(o.creation_date.is_none());
/// ```
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct PdfOptions {
    /// Document title (`/Title`; viewers show it instead of the file name). `None` writes none.
    pub title: Option<String>,
    /// Producing software (`/Producer`), `"AMBA Office"` by default.
    pub producer: String,
    /// The application that made the content (`/Creator`), if any.
    pub creator: Option<String>,
    /// Natural language of the text as a BCP 47 tag (`/Lang`, for example `"vi"`), if any.
    pub lang: Option<String>,
    /// Creation and modification date (`/CreationDate`, `/ModDate`). `None` (the default)
    /// writes no date, so the same input always gives the same bytes.
    pub creation_date: Option<chrono::DateTime<chrono::Utc>>,
    /// Outline entries added to those of the pages' own lists ([`DisplayList::outline`]):
    /// (page index, 0-based; entry). On each page they follow the list's own entries.
    pub outline: Vec<(usize, OutlineEntry)>,
}

impl Default for PdfOptions {
    fn default() -> PdfOptions {
        PdfOptions {
            title: None,
            producer: "AMBA Office".into(),
            creator: None,
            lang: None,
            creation_date: None,
            outline: Vec::new(),
        }
    }
}

impl PdfOptions {
    /// Sets the title.
    pub fn with_title(mut self, title: impl Into<String>) -> PdfOptions {
        self.title = Some(title.into());
        self
    }

    /// Sets the producer.
    pub fn with_producer(mut self, producer: impl Into<String>) -> PdfOptions {
        self.producer = producer.into();
        self
    }

    /// Sets the creator application.
    pub fn with_creator(mut self, creator: impl Into<String>) -> PdfOptions {
        self.creator = Some(creator.into());
        self
    }

    /// Sets the document language.
    pub fn with_lang(mut self, lang: impl Into<String>) -> PdfOptions {
        self.lang = Some(lang.into());
        self
    }

    /// Adds an outline entry `title` at level `level` on page `page` (0-based), at its top.
    pub fn with_outline_entry(
        mut self,
        page: usize,
        level: u32,
        title: impl Into<String>,
    ) -> PdfOptions {
        self.outline.push((
            page,
            OutlineEntry {
                level: level.max(1),
                title: title.into(),
                y: 0.0,
            },
        ));
        self
    }

    /// Sets the creation (and modification) date.
    pub fn with_creation_date(mut self, date: chrono::DateTime<chrono::Utc>) -> PdfOptions {
        self.creation_date = Some(date);
        self
    }
}

/// Renders display lists as a PDF document, one page per list, each page
/// [`DisplayList::width`] × [`DisplayList::height`] points (at least 1 × 1).
///
/// `fonts` must be the library the lists' glyph runs were laid out with (as for
/// [`super::render_png`]); a run whose face is missing is skipped. Every list must pass
/// [`DisplayList::validate`]; an invalid one is refused with [`DisplayError::Invalid`] naming
/// the page, and an empty `pages` is refused too. See the [module docs](self) for how each
/// item is written.
pub fn render_pdf(
    pages: &[&DisplayList],
    fonts: &FontLibrary,
    options: &PdfOptions,
) -> Result<Vec<u8>, DisplayError> {
    if pages.is_empty() {
        return Err(DisplayError::Invalid("no pages".into()));
    }
    for (i, page) in pages.iter().enumerate() {
        page.validate().map_err(|e| match e {
            DisplayError::Invalid(m) => DisplayError::Invalid(format!("page {}: {m}", i + 1)),
            e => e,
        })?;
    }
    let mut res = Resources::new(fonts);
    let contents: Vec<Vec<u8>> = pages
        .iter()
        .map(|list| painter::PagePainter::run(&mut res, list))
        .collect();
    if !res.missing.is_empty() {
        tracing::warn!(
            scripts = ?res.missing,
            "PDF text drawn as empty boxes: no loaded font has these scripts"
        );
        missing::record(&res.missing);
    }
    assemble(res, pages, contents, options)
}

/// Appends `v` rounded to 0.001, without exponent or trailing zeros.
pub(super) fn write_num(out: &mut Vec<u8>, v: f32) {
    let r = ((v as f64) * 1000.0).round() / 1000.0;
    if r == 0.0 || !r.is_finite() {
        out.push(b'0');
    } else if r == r.trunc() && r.abs() < 1e15 {
        let _ = write!(out, "{}", r as i64);
    } else {
        let _ = write!(out, "{r}");
    }
}

fn nums(out: &mut Vec<u8>, vs: &[f32], op: &str) {
    for v in vs {
        write_num(out, *v);
        out.push(b' ');
    }
    out.extend_from_slice(op.as_bytes());
    out.push(b'\n');
}

/// Alpha in 1/10000 (the key of an `ExtGState`).
fn alpha_key(a: f32) -> u32 {
    (a.clamp(0.0, 1.0) * 10_000.0).round() as u32
}

fn color_alpha(c: Rgba) -> u32 {
    (c.a() as u32 * 10_000 + 127) / 255
}

/// Stroke parameters as last written to a content stream.
#[derive(Clone, Debug, PartialEq)]
struct LineState {
    width: f32,
    cap: LineCap,
    join: LineJoin,
    miter: f32,
    dash: Vec<f32>,
    offset: f32,
}

impl LineState {
    fn of(s: &Stroke) -> LineState {
        // As the raster: a pattern with no positive length draws solid, an odd one repeats.
        let mut dash = if s.dash.iter().sum::<f32>() > 0.0 {
            s.dash.clone()
        } else {
            Vec::new()
        };
        if dash.len() % 2 == 1 {
            dash.extend_from_within(..);
        }
        LineState {
            width: s.width,
            cap: s.cap,
            join: s.join,
            miter: s.miter_limit.max(1.0),
            offset: s.dash_offset,
            dash,
        }
    }
}

/// What a content stream's graphics state is known to hold (`None`: unknown).
#[derive(Clone, Debug, Default)]
struct GState {
    fill: Option<[u8; 3]>,
    stroke: Option<[u8; 3]>,
    alpha: Option<u32>,
    line: Option<LineState>,
}

/// One content stream being written, with its known state and `q` stack.
struct Out {
    buf: Vec<u8>,
    st: GState,
    saved: Vec<GState>,
}

impl Out {
    fn new(alpha_known: bool) -> Out {
        let st = GState {
            alpha: alpha_known.then_some(10_000),
            ..GState::default()
        };
        Out {
            buf: Vec::new(),
            st,
            saved: Vec::new(),
        }
    }

    fn save(&mut self) {
        self.buf.extend_from_slice(b"q\n");
        self.saved.push(self.st.clone());
    }

    fn restore(&mut self) {
        self.buf.extend_from_slice(b"Q\n");
        if let Some(st) = self.saved.pop() {
            self.st = st;
        }
    }

    fn alpha(&mut self, res: &mut Resources<'_>, key: u32) {
        if self.st.alpha != Some(key) {
            let n = res.gstate(key);
            let _ = writeln!(self.buf, "/GS{n} gs");
            self.st.alpha = Some(key);
        }
    }

    fn fill(&mut self, res: &mut Resources<'_>, c: Rgba) {
        self.alpha(res, color_alpha(c));
        let rgb = [c.r(), c.g(), c.b()];
        if self.st.fill != Some(rgb) {
            nums(&mut self.buf, &rgb.map(|v| v as f32 / 255.0), "rg");
            self.st.fill = Some(rgb);
        }
    }

    fn stroke(&mut self, res: &mut Resources<'_>, c: Rgba, line: LineState) {
        self.alpha(res, color_alpha(c));
        let rgb = [c.r(), c.g(), c.b()];
        if self.st.stroke != Some(rgb) {
            nums(&mut self.buf, &rgb.map(|v| v as f32 / 255.0), "RG");
            self.st.stroke = Some(rgb);
        }
        if self.st.line.as_ref() != Some(&line) {
            let old = self.st.line.take();
            let b = &mut self.buf;
            if old.as_ref().map(|o| o.width) != Some(line.width) {
                nums(b, &[line.width], "w");
            }
            if old.as_ref().map(|o| o.cap) != Some(line.cap) {
                let _ = writeln!(b, "{} J", line.cap as u8);
            }
            if old.as_ref().map(|o| o.join) != Some(line.join) {
                let _ = writeln!(b, "{} j", line.join as u8);
            }
            if old.as_ref().map(|o| o.miter) != Some(line.miter) {
                nums(b, &[line.miter], "M");
            }
            if old.as_ref().map(|o| (&o.dash, o.offset)) != Some((&line.dash, line.offset)) {
                b.push(b'[');
                for (i, d) in line.dash.iter().enumerate() {
                    if i > 0 {
                        b.push(b' ');
                    }
                    write_num(b, *d);
                }
                b.extend_from_slice(b"] ");
                nums(b, &[line.offset], "d");
            }
            self.st.line = Some(line);
        }
    }
}

/// Writes `p` as path construction operators; returns whether it has any segment.
///
/// As in `tiny-skia`, a segment without a current point starts at the last move point (or
/// the origin), and a segment after a close starts at the closed subpath's start.
fn write_path(out: &mut Vec<u8>, p: &Path) -> bool {
    let (mut start, mut cur) = ((0.0f32, 0.0f32), (0.0f32, 0.0f32));
    let mut need_move = true;
    let mut any = false;
    let inject = |out: &mut Vec<u8>, need_move: &mut bool, start: (f32, f32)| {
        if *need_move {
            nums(out, &[start.0, start.1], "m");
            *need_move = false;
        }
    };
    for cmd in &p.cmds {
        match *cmd {
            PathCmd::MoveTo(x, y) => {
                nums(out, &[x, y], "m");
                start = (x, y);
                cur = start;
                need_move = false;
            }
            PathCmd::LineTo(x, y) => {
                inject(out, &mut need_move, start);
                nums(out, &[x, y], "l");
                cur = (x, y);
                any = true;
            }
            PathCmd::QuadTo(x1, y1, x, y) => {
                inject(out, &mut need_move, start);
                let (x0, y0) = cur;
                let c1 = (x0 + 2.0 / 3.0 * (x1 - x0), y0 + 2.0 / 3.0 * (y1 - y0));
                let c2 = (x + 2.0 / 3.0 * (x1 - x), y + 2.0 / 3.0 * (y1 - y));
                nums(out, &[c1.0, c1.1, c2.0, c2.1, x, y], "c");
                cur = (x, y);
                any = true;
            }
            PathCmd::CubicTo(x1, y1, x2, y2, x, y) => {
                inject(out, &mut need_move, start);
                nums(out, &[x1, y1, x2, y2, x, y], "c");
                cur = (x, y);
                any = true;
            }
            PathCmd::Close => {
                if !need_move {
                    out.extend_from_slice(b"h\n");
                    cur = start;
                    need_move = true;
                }
            }
        }
    }
    any
}

/// A transparency group: content and bounding box in its own coordinates.
struct Form {
    content: Vec<u8>,
    bbox: [f32; 4],
}

/// Document-wide resources, shared by every page and form (one `/Resources` dictionary).
struct Resources<'a> {
    library: &'a FontLibrary,
    font_index: HashMap<(FaceId, Option<u32>), Option<usize>>,
    fonts: Vec<FontRes<'a>>,
    image_index: HashMap<(&'a str, &'a [u8]), Option<usize>>,
    images: Vec<images::PdfImage>,
    gstate_index: HashMap<u32, usize>,
    gstates: Vec<u32>,
    forms: Vec<Form>,
    /// Scripts of characters drawn as `.notdef` (no loaded face covers them).
    missing: BTreeSet<&'static str>,
}

impl<'a> Resources<'a> {
    fn new(library: &'a FontLibrary) -> Resources<'a> {
        Resources {
            library,
            font_index: HashMap::new(),
            fonts: Vec::new(),
            image_index: HashMap::new(),
            images: Vec::new(),
            gstate_index: HashMap::new(),
            gstates: Vec::new(),
            forms: Vec::new(),
            missing: BTreeSet::new(),
        }
    }

    /// Records the scripts of the characters of `run` that its face (`face`) has no glyph
    /// for, when the run shows `.notdef`.
    fn note_missing(&mut self, run: &GlyphRun, face: FaceId) {
        if !run.glyphs.iter().any(|g| g.id == 0) {
            return;
        }
        let parsed = self.library.face(face, None);
        for c in run.text.chars() {
            let covered = parsed.as_ref().is_some_and(|f| f.glyph_index(c).is_some());
            if !covered {
                if let Some(name) = crate::text::script_name(c) {
                    self.missing.insert(name);
                }
            }
        }
    }

    fn gstate(&mut self, key: u32) -> usize {
        if let Some(n) = self.gstate_index.get(&key) {
            return *n;
        }
        let n = self.gstates.len();
        self.gstates.push(key);
        self.gstate_index.insert(key, n);
        n
    }

    fn font(&mut self, face: FaceId, wght: Option<f32>) -> Option<usize> {
        let key = (face, wght.map(f32::to_bits));
        if let Some(i) = self.font_index.get(&key) {
            return *i;
        }
        let n = self.fonts.len();
        let loaded = FontRes::load(self.library, face, wght, n);
        let i = loaded.map(|f| {
            self.fonts.push(f);
            n
        });
        self.font_index.insert(key, i);
        i
    }

    fn image(&mut self, list: &'a DisplayList, id: u32) -> Option<usize> {
        let img = list.images.get(id as usize)?;
        let key = (img.mime.as_str(), img.data.as_slice());
        if let Some(i) = self.image_index.get(&key) {
            return *i;
        }
        let i = images::decode_image(key.0, key.1).map(|d| {
            self.images.push(d);
            self.images.len() - 1
        });
        self.image_index.insert(key, i);
        i
    }
}

fn page_size(list: &DisplayList) -> (f32, f32) {
    (list.width.max(1.0), list.height.max(1.0))
}

/// A PDF text string: literal for printable ASCII, UTF-16BE with a byte order mark otherwise.
fn text_string(s: &str) -> Object {
    if s.bytes().all(|b| (0x20..0x7f).contains(&b)) {
        Object::string_literal(s)
    } else {
        let mut bytes = vec![0xFE, 0xFF];
        bytes.extend(s.encode_utf16().flat_map(u16::to_be_bytes));
        Object::String(bytes, StringFormat::Hexadecimal)
    }
}

pub(super) fn reals(vs: &[f32]) -> Vec<Object> {
    vs.iter()
        .map(|v| {
            let r = (v * 1000.0).round() / 1000.0;
            if r == r.trunc() && r.abs() < 1e9 {
                Object::Integer(r as i64)
            } else {
                Object::Real(r)
            }
        })
        .collect()
}

fn compressed(dict: Dictionary, content: Vec<u8>) -> Stream {
    let mut s = Stream::new(dict, content);
    let _ = s.compress();
    s
}

fn assemble(
    res: Resources<'_>,
    pages: &[&DisplayList],
    contents: Vec<Vec<u8>>,
    options: &PdfOptions,
) -> Result<Vec<u8>, DisplayError> {
    let mut doc = Document::with_version("1.7");
    // A classic cross-reference table: read by every viewer and easy to inspect.
    doc.reference_table.cross_reference_type = lopdf::xref::XrefType::CrossReferenceTable;
    let pages_id = doc.new_object_id();
    let res_id = doc.new_object_id();

    let mut font_dict = Dictionary::new();
    for f in &res.fonts {
        if matches!(f.kind, Kind::Embedded { .. }) {
            let id = doc.new_object_id();
            f.write(&mut doc, id)?;
            font_dict.set(format!("F{}", f.n), id);
        }
    }
    let mut xobjects = Dictionary::new();
    for (n, img) in res.images.into_iter().enumerate() {
        let id = images::write_image(&mut doc, img);
        xobjects.set(format!("Im{n}"), id);
    }
    for (n, form) in res.forms.into_iter().enumerate() {
        let dict = dictionary! {
            "Type" => "XObject", "Subtype" => "Form",
            "BBox" => reals(&form.bbox),
            "Group" => dictionary! { "Type" => "Group", "S" => "Transparency" },
            "Resources" => res_id,
        };
        let id = doc.add_object(compressed(dict, form.content));
        xobjects.set(format!("Fm{n}"), id);
    }
    let mut gstates = Dictionary::new();
    for (n, key) in res.gstates.iter().enumerate() {
        let a = Object::Real(*key as f32 / 10_000.0);
        gstates.set(
            format!("GS{n}"),
            dictionary! { "Type" => "ExtGState", "ca" => a.clone(), "CA" => a },
        );
    }
    doc.set_object(
        res_id,
        dictionary! { "Font" => font_dict, "XObject" => xobjects, "ExtGState" => gstates },
    );

    let page_ids: Vec<lopdf::ObjectId> = pages.iter().map(|_| doc.new_object_id()).collect();
    let names = nav::anchors(pages);
    let mut kids = Vec::new();
    for ((list, content), &page) in pages.iter().zip(contents).zip(&page_ids) {
        let (w, h) = page_size(list);
        let content_id = doc.add_object(compressed(Dictionary::new(), content));
        let mut dict = dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => reals(&[0.0, 0.0, w, h]),
            "Contents" => content_id,
            "Resources" => res_id,
        };
        if let Some(annots) = nav::annotations(&mut doc, list, &page_ids, pages, &names) {
            dict.set("Annots", annots);
        }
        doc.objects.insert(page, Object::Dictionary(dict));
        kids.push(Object::Reference(page));
    }
    let count = kids.len() as i64;
    doc.set_object(
        pages_id,
        dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count },
    );

    let mut catalog = dictionary! { "Type" => "Catalog", "Pages" => pages_id };
    if let Some(outlines) = nav::outline(&mut doc, pages, &page_ids, &options.outline) {
        catalog.set("Outlines", outlines);
        catalog.set("PageMode", "UseOutlines");
    }
    if let Some(lang) = &options.lang {
        catalog.set("Lang", text_string(lang));
    }
    let mut info = dictionary! { "Producer" => text_string(&options.producer) };
    if let Some(title) = &options.title {
        info.set("Title", text_string(title));
        catalog.set(
            "ViewerPreferences",
            dictionary! { "DisplayDocTitle" => true },
        );
    }
    if let Some(creator) = &options.creator {
        info.set("Creator", text_string(creator));
    }
    if let Some(date) = &options.creation_date {
        let d = Object::string_literal(date.format("D:%Y%m%d%H%M%SZ").to_string());
        info.set("CreationDate", d.clone());
        info.set("ModDate", d);
    }
    let catalog_id = doc.add_object(catalog);
    let info_id = doc.add_object(info);
    doc.trailer.set("Root", catalog_id);
    doc.trailer.set("Info", info_id);

    let mut bytes = Vec::new();
    doc.save_to(&mut bytes)
        .map_err(|e| DisplayError::Render(e.to_string()))?;
    Ok(bytes)
}
