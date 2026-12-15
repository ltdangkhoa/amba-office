//! Previews for file browsers: a thumbnail and a PDF of an Office file, from its bytes.
//!
//! [`Document::open`] takes the bytes of a `.docx`, `.pptx` or `.xlsx` (and, with the default
//! `legacy` feature, `.doc`, `.ppt`, `.xls` and `.xlsb`), finds the format from the content
//! ([`sniff`]) and checks the package against [`Limits`] without laying anything out.
//! [`Document::thumbnail`] returns the file's own embedded thumbnail when it is big enough
//! ([`ThumbSource::Embedded`]), otherwise the first page, slide or printed sheet page drawn
//! ([`ThumbSource::Rendered`]). [`Document::to_pdf`] (feature `pdf`) writes pages as a PDF with
//! a text layer.
//!
//! Rules of every call here, for hosts with strict invariants:
//! - Bytes in, pixels out: no path, no file read or write, no network, no process, no thread,
//!   no environment variable. The one exception is a font library the host loaded with
//!   [`FontLibrary::load_system_fonts`]: its faces are read from their files when first used.
//! - No panic on any input. Every failure is an [`Error`].
//! - No allocation sized by an untrusted field without a cap: zip sizes, XML depth, page
//!   counts and output pixels are capped by [`Limits`].
//! - A [`Limits::deadline`] is checked between parts, slides, worksheet rows, XML elements
//!   and Word paragraphs; once it passes the call returns [`Error::Timeout`], never a
//!   partial result. Converting a binary file (`legacy`) is checked only before and after.
//!
//! ```
//! use amba_office::preview::{Document, Format, Limits, ThumbSource};
//!
//! let bytes = amba_office::docx::neutral::template_bytes().unwrap();
//! let mut doc = Document::open(&bytes, Some("letter.docx"), &Limits::default()).unwrap();
//! assert_eq!(doc.format(), Format::Docx);
//! let thumb = doc.thumbnail(256).unwrap();
//! assert!(thumb.width.max(thumb.height) <= 256);
//! assert_eq!(thumb.rgba.len(), (thumb.width * thumb.height * 4) as usize);
//! assert_eq!(thumb.source, ThumbSource::Rendered);
//! ```

pub(crate) mod guard;
mod picture;
mod render;
mod sniff;
// The synthetic files of `examples/preview` (bench and tests share one generator).
#[cfg(test)]
#[path = "../../examples/preview/synth.rs"]
#[allow(dead_code)]
mod synth;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_broken;

use std::fmt;
#[cfg(feature = "pdf")]
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub use crate::text::FontLibrary;
pub use sniff::sniff;

use render::Laid;
use sniff::Found;

/// The formats a preview recognises.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    /// Word document (`.docx`, `.docm`, `.dotx`).
    Docx,
    /// PowerPoint deck (`.pptx`, `.pptm`, `.potx`, `.ppsx`).
    Pptx,
    /// Excel workbook (`.xlsx`, `.xlsm`, `.xltx`).
    Xlsx,
    /// Word 97–2003 (`.doc`).
    Doc,
    /// PowerPoint 97–2003 (`.ppt`).
    Ppt,
    /// Excel 97–2003 (`.xls`).
    Xls,
    /// Excel binary workbook (`.xlsb`).
    Xlsb,
    /// Not one of the above.
    Unknown,
}

/// Which limit a file went over.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Limit {
    /// [`Limits::max_input_bytes`].
    InputBytes,
    /// One of [`Limits::zip`]: entries, inflated bytes of a part or of the package, or the
    /// compression ratio.
    Package,
    /// [`Limits::max_xml_depth`].
    XmlDepth,
    /// [`Limits::max_pages`].
    Pages,
    /// [`Limits::max_pixels`].
    Pixels,
}

/// Why a preview failed.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The file is protected with a password. No password is ever tried.
    Encrypted,
    /// The format is not previewed (or its feature is off, as `legacy` for `.doc`).
    Unsupported(Format),
    /// The file is damaged or not what it claims to be (the message says why).
    Corrupt(String),
    /// The file goes over a limit.
    TooLarge(Limit),
    /// The deadline passed.
    Timeout,
    /// The requested page range holds no page.
    OutOfRange,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Encrypted => f.write_str("the file is protected with a password"),
            Error::Unsupported(k) => write!(f, "no preview for this format ({k:?})"),
            Error::Corrupt(m) => write!(f, "the file cannot be read: {m}"),
            Error::TooLarge(l) => write!(f, "the file is over the {l:?} limit"),
            Error::Timeout => f.write_str("the preview ran past its deadline"),
            Error::OutOfRange => f.write_str("no page in the requested range"),
        }
    }
}

impl std::error::Error for Error {}

/// Caps on the work and memory one preview may take. [`Limits::default`] suits thumbnails
/// (see each field); [`Limits::page`] suits a preview pane. Set a deadline per call with
/// [`Limits::with_deadline`] or [`Limits::with_timeout`].
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub struct Limits {
    /// Largest input, in bytes. Default 128 MB.
    pub max_input_bytes: u64,
    /// Zip package limits (entries, inflated sizes, ratio). Default: 10,000 entries, 64 MB
    /// per part (256 MB for a worksheet, which is streamed), 512 MB in all, ratio 200.
    pub zip: crate::zip_limits::Limits,
    /// Deepest XML element nesting. Default 256 (Office files rarely pass 60).
    pub max_xml_depth: usize,
    /// Most pages, slides or printed sheet pages laid out. Default 1,000.
    pub max_pages: usize,
    /// Most pixels of one output image. Default 16,777,216 (4096 × 4096).
    pub max_pixels: u64,
    /// The time after which a call gives up with [`Error::Timeout`]. Default none.
    pub deadline: Option<Instant>,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            max_input_bytes: 128 << 20,
            zip: crate::zip_limits::Limits::default()
                .with_max_part_bytes(64 << 20)
                .with_max_total_bytes(512 << 20)
                .with_max_worksheet_bytes(Some(256 << 20)),
            max_xml_depth: 256,
            max_pages: 1_000,
            max_pixels: 1 << 24,
            deadline: None,
        }
    }
}

impl Limits {
    /// Limits for a preview pane: 256 MB input, the crate's viewer zip limits, 5,000 pages and
    /// 64 megapixels per image.
    pub fn page() -> Limits {
        Limits {
            max_input_bytes: 256 << 20,
            zip: crate::zip_limits::Limits::VIEW,
            max_pages: 5_000,
            max_pixels: 1 << 26,
            ..Limits::default()
        }
    }

    /// Sets [`Limits::max_input_bytes`].
    pub fn with_max_input_bytes(mut self, n: u64) -> Limits {
        self.max_input_bytes = n;
        self
    }

    /// Sets [`Limits::zip`].
    pub fn with_zip(mut self, zip: crate::zip_limits::Limits) -> Limits {
        self.zip = zip;
        self
    }

    /// Sets [`Limits::max_xml_depth`].
    pub fn with_max_xml_depth(mut self, n: usize) -> Limits {
        self.max_xml_depth = n;
        self
    }

    /// Sets [`Limits::max_pages`].
    pub fn with_max_pages(mut self, n: usize) -> Limits {
        self.max_pages = n;
        self
    }

    /// Sets [`Limits::max_pixels`].
    pub fn with_max_pixels(mut self, n: u64) -> Limits {
        self.max_pixels = n;
        self
    }

    /// Sets [`Limits::deadline`].
    pub fn with_deadline(mut self, deadline: Option<Instant>) -> Limits {
        self.deadline = deadline;
        self
    }

    /// Sets [`Limits::deadline`] to `timeout` from now.
    pub fn with_timeout(self, timeout: Duration) -> Limits {
        self.with_deadline(Instant::now().checked_add(timeout))
    }
}

/// Where a thumbnail's pixels come from.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ThumbSource {
    /// The thumbnail the saving application stored in the file (Office's own rendering).
    Embedded,
    /// Drawn by this crate (a host may label it "simplified preview").
    Rendered,
}

/// An image: straight (not premultiplied) RGBA, row by row, `width * height * 4` bytes. Its
/// long side is at most the requested `max_px`.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thumbnail {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The pixels.
    pub rgba: Vec<u8>,
    /// Embedded or rendered.
    pub source: ThumbSource,
}

impl Thumbnail {
    /// The image as PNG bytes (a convenience; hosts may encode the RGBA themselves).
    pub fn to_png(&self) -> Result<Vec<u8>, Error> {
        picture::png(self.width, self.height, &self.rgba)
    }
}

/// The font library compiled into the crate, shared by every [`Document::open`]: Noto Sans and
/// Fira Mono with `fallback-fonts`, the Office metric twins with `bundled-fonts`, empty with
/// neither. Built once per process.
pub fn bundled_fonts() -> Arc<FontLibrary> {
    render::default_fonts()
}

/// An Office file opened for previews. Open once, then ask for a thumbnail, the page count or a
/// PDF; layouts are kept between calls. Each call applies the [`Limits`] given to `open`.
pub struct Document {
    format: Format,
    /// The OOXML package (a binary file's converted twin).
    package: Vec<u8>,
    converted: bool,
    limits: Limits,
    fonts: Arc<FontLibrary>,
    simplified: bool,
    laid: Laid,
}

impl fmt::Debug for Document {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Document")
            .field("format", &self.format)
            .field("bytes", &self.package.len())
            .field("converted", &self.converted)
            .field("simplified", &self.simplified)
            .finish()
    }
}

/// Runs `f` in a guard scope for `limits` and turns a tripped deadline or depth cap into its
/// error, whatever `f` returned.
fn guarded<T>(limits: &Limits, f: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    let scope = guard::Scope::enter(limits.deadline, limits.max_xml_depth);
    if guard::expired() {
        return Err(Error::Timeout);
    }
    let out = f();
    let tripped = scope.tripped();
    if tripped.timed_out {
        return Err(Error::Timeout);
    }
    if tripped.too_deep {
        return Err(Error::TooLarge(Limit::XmlDepth));
    }
    out
}

impl Document {
    /// Opens `bytes` with the crate's own fonts ([`bundled_fonts`]). `name_hint` is the file
    /// name or extension; the content decides the format and the name is used only when it
    /// cannot (an encrypted package). Cheap: checks the package, lays nothing out. A binary
    /// file (`legacy`) is converted here.
    pub fn open(bytes: &[u8], name_hint: Option<&str>, limits: &Limits) -> Result<Self, Error> {
        Self::open_with_fonts(bytes, name_hint, limits, bundled_fonts())
    }

    /// [`Document::open`] with the host's font library, built once and shared by every
    /// document (for example the bundled faces plus [`FontLibrary::load_system_fonts`], or
    /// faces added with [`FontLibrary::add_font_data`]).
    pub fn open_with_fonts(
        bytes: &[u8],
        name_hint: Option<&str>,
        limits: &Limits,
        fonts: Arc<FontLibrary>,
    ) -> Result<Self, Error> {
        if bytes.len() as u64 > limits.max_input_bytes {
            return Err(Error::TooLarge(Limit::InputBytes));
        }
        let hint = name_hint.map(sniff::from_name).unwrap_or(Format::Unknown);
        let (format, package, converted, simplified) =
            guarded(limits, || load(bytes, hint, limits))?;
        let simplified = simplified || fonts.is_empty() || render::skips_by_name(&package, format);
        Ok(Document {
            format,
            package,
            converted,
            limits: limits.clone(),
            fonts,
            simplified,
            laid: Laid::None,
        })
    }

    /// The file's format.
    pub fn format(&self) -> Format {
        self.format
    }

    /// Pages of a Word document, slides of a deck, or sheets (tabs) of a workbook. A Word
    /// document is laid out in full for this (up to [`Limits::max_pages`], else
    /// [`Error::TooLarge`]); slides and sheets are counted without drawing.
    pub fn page_count(&mut self) -> Result<usize, Error> {
        let (format, limits) = (self.format, self.limits.clone());
        let Document {
            package,
            fonts,
            laid,
            ..
        } = self;
        let out = guarded(&limits, || match kind(format) {
            Kind::Word if fonts.is_empty() => Ok(1),
            Kind::Word => {
                let (doc, complete) = render::word(laid, package, fonts, &limits, usize::MAX)?;
                if complete {
                    Ok(doc.pages.len())
                } else {
                    Err(Error::TooLarge(Limit::Pages))
                }
            }
            Kind::Slides => render::slide_count(package, &limits),
            Kind::Sheet => Ok(render::book(laid, package, &limits)?.sheets().len()),
        });
        forget_partial(laid, &out);
        out
    }

    /// A thumbnail whose long side is at most `max_px`: the embedded one when the package has
    /// one at least `min(max_px, 256)` pixels on its long side, else page 1, slide 1 or the
    /// first printed page of the first visible worksheet, drawn on white.
    pub fn thumbnail(&mut self, max_px: u32) -> Result<Thumbnail, Error> {
        let max_px = max_px.max(1);
        let limits = self.limits.clone();
        let embedded =
            !self.converted && matches!(self.format, Format::Docx | Format::Pptx | Format::Xlsx);
        let Document {
            format,
            package,
            fonts,
            laid,
            simplified,
            ..
        } = self;
        let format = *format;
        let out = guarded(&limits, || {
            if embedded {
                if let Some(t) = picture::embedded(package, &limits, max_px) {
                    return Ok(t);
                }
            }
            if guard::expired() {
                return Err(Error::Timeout);
            }
            let list = first_page(format, package, fonts, &limits, laid, simplified)?;
            if guard::expired() {
                return Err(Error::Timeout);
            }
            picture::rasterize(
                &list,
                fonts,
                max_px.min(limit_side(&limits, &list)),
                &limits,
            )
        });
        forget_partial(laid, &out);
        out
    }

    /// Pages `pages` (0-based, end exclusive; `None` for all) as a PDF with a text layer: Word
    /// pages, slides (hidden ones included, as [`Document::page_count`] counts them), or the
    /// printed pages of the first visible worksheet (its print area, else its used range). A
    /// range past the end is cut to the pages there are; [`Error::OutOfRange`] when that
    /// leaves none. Needs the `pdf` feature.
    #[cfg(feature = "pdf")]
    pub fn to_pdf(&mut self, pages: Option<Range<usize>>) -> Result<Vec<u8>, Error> {
        let limits = self.limits.clone();
        let range = pages.unwrap_or(0..usize::MAX);
        if range.start >= range.end {
            return Err(Error::OutOfRange);
        }
        let format = self.format;
        let Document {
            package,
            fonts,
            laid,
            simplified,
            ..
        } = self;
        let out = guarded(&limits, || {
            let lists = pdf_pages(format, package, fonts, &limits, laid, simplified, range)?;
            if guard::expired() {
                return Err(Error::Timeout);
            }
            let refs: Vec<&crate::display::DisplayList> = lists.iter().collect();
            crate::display::pdf::render_pdf(
                &refs,
                fonts,
                &crate::display::pdf::PdfOptions::default(),
            )
            .map_err(|e| Error::Corrupt(e.to_string()))
        });
        forget_partial(laid, &out);
        out
    }

    /// Whether anything was left out or drawn as a stand-in so far: charts, diagrams or
    /// SmartArt drawn as boxes, video or audio, embedded objects, tracked changes shown as
    /// final, content a binary conversion dropped, or no font to draw text with. Reflects the
    /// calls made so far (a layout can add to it).
    pub fn simplified(&self) -> bool {
        self.simplified
    }
}

/// Drops a layout a deadline or depth cap cut short, so a later call never reuses it.
fn forget_partial<T>(laid: &mut Laid, out: &Result<T, Error>) {
    if matches!(out, Err(Error::Timeout | Error::TooLarge(Limit::XmlDepth))) {
        *laid = Laid::None;
    }
}

/// A format's family.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word,
    Slides,
    Sheet,
}

fn kind(format: Format) -> Kind {
    match format {
        Format::Pptx | Format::Ppt => Kind::Slides,
        Format::Xlsx | Format::Xls | Format::Xlsb => Kind::Sheet,
        _ => Kind::Word,
    }
}

/// The long side that keeps a page of `list`'s shape within `limits.max_pixels`.
fn limit_side(limits: &Limits, list: &crate::display::DisplayList) -> u32 {
    let (w, h) = (list.width.max(1e-3) as f64, list.height.max(1e-3) as f64);
    let (long, short) = (w.max(h), w.min(h));
    // long_px * short_px <= max_pixels, short_px = long_px * short / long.
    let side = ((limits.max_pixels as f64) * long / short).sqrt();
    if side.is_finite() {
        side.clamp(1.0, u32::MAX as f64) as u32
    } else {
        1
    }
}

/// Format, OOXML package, whether it was converted, and whether the conversion left
/// something out.
type Loaded = (Format, Vec<u8>, bool, bool);

/// Sniffs, checks and (for binary files) converts.
fn load(bytes: &[u8], hint: Format, limits: &Limits) -> Result<Loaded, Error> {
    match sniff::look(bytes) {
        Found::EncryptedPackage => Err(Error::Encrypted),
        Found::BrokenZip => Err(Error::Corrupt("the zip package does not read".into())),
        Found::Zip(Format::Unknown) => Err(Error::Unsupported(hint)),
        Found::Zip(Format::Xlsb) => convert(Format::Xlsb, bytes),
        Found::Zip(format) => {
            let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
                .map_err(|e| Error::Corrupt(e.to_string()))?;
            crate::zip_limits::check_archive(&mut zip, &limits.zip).map_err(|e| match e {
                crate::zip_limits::LimitError::TooLarge(_) => Error::TooLarge(Limit::Package),
                e => Error::Corrupt(e.to_string()),
            })?;
            Ok((format, bytes.to_vec(), false, false))
        }
        Found::Cfb(Format::Unknown) => match hint {
            Format::Doc | Format::Ppt | Format::Xls => {
                Err(Error::Corrupt("not a readable compound file".into()))
            }
            _ => Err(Error::Unsupported(hint)),
        },
        Found::Cfb(format) => convert(format, bytes),
        Found::Other if hint == Format::Unknown => Err(Error::Unsupported(Format::Unknown)),
        Found::Other => Err(Error::Corrupt(format!("not a {hint:?} file"))),
    }
}

/// A binary file as its OOXML twin (feature `legacy`).
#[cfg(feature = "legacy")]
fn convert(format: Format, bytes: &[u8]) -> Result<Loaded, Error> {
    fn limit_or_corrupt(m: String) -> Error {
        if m.contains("limit") || m.contains("too large") {
            Error::TooLarge(Limit::InputBytes)
        } else {
            Error::Corrupt(m)
        }
    }
    let (out, left, twin) = match format {
        Format::Doc => {
            use crate::doc::DocError;
            let c = crate::doc::convert(bytes).map_err(|e| match e {
                DocError::Encrypted => Error::Encrypted,
                DocError::Limit(m) => limit_or_corrupt(m),
                e => Error::Corrupt(e.to_string()),
            })?;
            let left = !c.report.left.is_empty() || c.report.metafile_placeholders > 0;
            (Format::Doc, left, c.docx)
        }
        Format::Ppt => {
            use crate::ppt::PptError;
            let c = crate::ppt::convert(bytes).map_err(|e| match e {
                PptError::Encrypted => Error::Encrypted,
                PptError::Limit(m) => limit_or_corrupt(m),
                e => Error::Corrupt(e.to_string()),
            })?;
            let r = &c.report;
            let left =
                !r.skipped.is_empty() || r.metafile_placeholders > 0 || r.missing_pictures > 0;
            (Format::Ppt, left, c.pptx)
        }
        Format::Xls => {
            use crate::xls::XlsError;
            let c = crate::xls::convert(bytes).map_err(|e| match e {
                XlsError::Encrypted => Error::Encrypted,
                e => Error::Corrupt(e.to_string()),
            })?;
            (Format::Xls, !c.report.unsupported.is_empty(), c.xlsx)
        }
        Format::Xlsb => {
            use crate::xlsb::XlsbError;
            let c = crate::xlsb::convert(bytes).map_err(|e| match e {
                XlsbError::Encrypted => Error::Encrypted,
                e => Error::Corrupt(e.to_string()),
            })?;
            (Format::Xlsb, !c.report.unsupported.is_empty(), c.xlsx)
        }
        other => return Err(Error::Unsupported(other)),
    };
    if guard::expired() {
        return Err(Error::Timeout);
    }
    Ok((out, twin, true, left))
}

/// Without the `legacy` feature binary files are not previewed.
#[cfg(not(feature = "legacy"))]
fn convert(format: Format, _bytes: &[u8]) -> Result<Loaded, Error> {
    Err(Error::Unsupported(format))
}

/// The display list of the first page, slide or printed sheet page; blank without fonts.
fn first_page(
    format: Format,
    package: &[u8],
    fonts: &FontLibrary,
    limits: &Limits,
    laid: &mut Laid,
    simplified: &mut bool,
) -> Result<crate::display::DisplayList, Error> {
    if fonts.is_empty() {
        *simplified = true;
        return Ok(render::blank(render::blank_size(format)));
    }
    match kind(format) {
        Kind::Word => {
            let (doc, _) = render::word(laid, package, fonts, limits, 1)?;
            *simplified |= !doc.revisions.is_empty();
            doc.pages
                .first()
                .map(|p| p.list.clone())
                .ok_or_else(|| Error::Corrupt("no page".into()))
        }
        Kind::Slides => {
            let (deck, _) = render::deck(laid, package, fonts, limits, 1)?;
            *simplified |= !deck.fallbacks.is_empty();
            Ok(match deck.slides.first() {
                Some(s) => s.list.clone(),
                None => render::blank((deck.width, deck.height)),
            })
        }
        Kind::Sheet => {
            let wb = render::book(laid, package, limits)?;
            let (mut pages, _) = render::sheet_pages(wb, fonts, limits, 0..1)?;
            pages.pop().ok_or_else(|| Error::Corrupt("no page".into()))
        }
    }
}

/// The display lists of `range` for a PDF.
#[cfg(feature = "pdf")]
fn pdf_pages(
    format: Format,
    package: &[u8],
    fonts: &FontLibrary,
    limits: &Limits,
    laid: &mut Laid,
    simplified: &mut bool,
    range: Range<usize>,
) -> Result<Vec<crate::display::DisplayList>, Error> {
    if fonts.is_empty() {
        *simplified = true;
        return if range.start == 0 {
            Ok(vec![render::blank(render::blank_size(format))])
        } else {
            Err(Error::OutOfRange)
        };
    }
    let take = |lists: Vec<&crate::display::DisplayList>, complete: bool| {
        if range.end == usize::MAX && !complete {
            return Err(Error::TooLarge(Limit::Pages));
        }
        let out: Vec<_> = lists
            .into_iter()
            .skip(range.start)
            .take(range.end - range.start)
            .cloned()
            .collect();
        if out.is_empty() {
            Err(Error::OutOfRange)
        } else {
            Ok(out)
        }
    };
    match kind(format) {
        Kind::Word => {
            let (doc, complete) = render::word(laid, package, fonts, limits, range.end)?;
            *simplified |= !doc.revisions.is_empty();
            take(doc.lists(), complete)
        }
        Kind::Slides => {
            let (deck, complete) = render::deck(laid, package, fonts, limits, range.end)?;
            *simplified |= !deck.fallbacks.is_empty();
            take(deck.lists(), complete)
        }
        Kind::Sheet => {
            let wb = render::book(laid, package, limits)?;
            let (pages, total) = render::sheet_pages(wb, fonts, limits, range.clone())?;
            if total == 0 && range.start == 0 {
                return Ok(pages);
            }
            if pages.is_empty() {
                return Err(Error::OutOfRange);
            }
            if range.end == usize::MAX && total > limits.max_pages {
                return Err(Error::TooLarge(Limit::Pages));
            }
            Ok(pages)
        }
    }
}
