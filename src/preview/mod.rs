//! Previews for file browsers: a thumbnail and a PDF of an Office file, from its bytes.
//!
//! [`Document::open`] takes the bytes of a `.docx`, `.pptx` or `.xlsx` (and, with the default
//! `legacy` feature, `.doc`, `.ppt`, `.xls` and `.xlsb`), finds the format from the content
//! ([`sniff`]) and checks the package against [`Limits`] without laying anything out. A
//! `.csv`, `.tsv` or `.tab` file (known by its name) is read as a one-sheet workbook
//! ([`crate::delimited::to_xlsx`]).
//! [`Document::thumbnail`] returns the file's own embedded thumbnail when it is big enough
//! ([`ThumbSource::Embedded`]), otherwise the first page, slide or printed sheet page drawn
//! ([`ThumbSource::Rendered`]). [`Document::render_page`] draws any page, slide or printed
//! sheet page; [`Document::info`] reads the file's properties, page size and stored page
//! count without layout. [`Document::to_pdf`] (feature `pdf`) writes pages as a PDF with a
//! text layer. A viewer that draws pages itself takes [`Document::page_display`] (an AMBD
//! display list and the fonts it uses), [`Document::page_sizes`], [`Document::sheets`] and
//! [`Document::font_data`]; a workbook grid takes [`Document::sheet_layout`],
//! [`Document::sheet_tile`] (AMBT tiles), [`Document::sheet_fonts`], [`Document::sheet_find`],
//! [`Document::sheet_drawings`] (charts, pictures and shapes over the cells) and
//! [`Document::sheet_complete`] (or a [`SheetLoader`] on a worker thread).
//!
//! Rules of every call here, for hosts with strict invariants:
//! - Bytes in, pixels out: no path, no file read or write, no network, no process, no thread,
//!   no environment variable. The one exception is a font library the host loaded with
//!   [`FontLibrary::load_system_fonts`]: its faces are read from their files when first used.
//! - No panic on any input. Every failure is an [`Error`].
//! - No allocation sized by an untrusted field without a cap: zip sizes, XML depth, page
//!   counts and output pixels are capped by [`Limits`].
//! - A [`Limits::deadline`] and a [`Cancel`] token ([`Limits::with_cancel`]) are checked
//!   between parts, slides, worksheet rows, XML elements, Word paragraphs and the records of
//!   a binary file (`legacy`); once the deadline passes the call returns [`Error::Timeout`],
//!   once the token is cancelled [`Error::Cancelled`], never a partial result.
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

mod display;
mod drawings;
mod find;
mod find_scan;
mod find_text;
mod grid;
mod grid_cache;
mod grid_prefetch;
mod grid_read;
pub(crate) mod guard;
mod info;
mod load;
mod notes;
mod picture;
mod render;
mod sniff;
mod stats;
// The synthetic files of `examples/preview` (bench and tests share one generator).
#[cfg(test)]
#[path = "../../examples/preview/synth.rs"]
#[allow(dead_code)]
mod synth;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_broken;
#[cfg(test)]
mod tests_cancel;
// Every test here needs the fallback faces; the helpers would be dead code without them.
#[cfg(all(test, feature = "fallback-fonts"))]
mod tests_display;
#[cfg(test)]
mod tests_drawings;
#[cfg(test)]
mod tests_find;
#[cfg(test)]
mod tests_find_both;
#[cfg(test)]
mod tests_find_read_cancel;
#[cfg(test)]
mod tests_find_view;
#[cfg(test)]
mod tests_grid;
#[cfg(test)]
mod tests_grid_head;
#[cfg(test)]
mod tests_notes;
#[cfg(test)]
mod tests_page;
#[cfg(all(test, feature = "bundled-fonts"))]
mod tests_page_text;
#[cfg(test)]
mod tests_prefetch_keep;
#[cfg(test)]
mod tests_prefetch_steps;
#[cfg(test)]
mod tests_switch;

use std::fmt;
#[cfg(feature = "pdf")]
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub use crate::text::FontLibrary;
pub use crate::xlsx::replace::LookIn;
pub use crate::xlsx::tile_codec::TILE_FORMAT_VERSION;
pub use crate::xlsx::view::{
    AxisRun, CellPoint, CellRange, Frozen, LayoutTable, LayoutTableStyleOptions, SheetLayout,
};
pub use display::{FontUse, PageDisplay, PageSizes, SheetInfo};
pub use drawings::{DrawingKind, SheetDrawing, SheetDrawings};
pub use find::{FindPage, ViewFinder, WorkbookFindPage, WorkbookMatches};
pub use grid::{FindOptions, GridLayout, SheetMatches};
pub use grid_prefetch::{
    FinishedSheet, LayoutPrefetch, PrefetchQueue, PrefetchedLayouts, PrefetchedSheet, Prioritized,
};
pub use grid_read::{LoadedSheet, SheetLoader};
pub use info::Info;
pub use sniff::sniff;

#[cfg(feature = "encryption")]
pub(crate) use drawings::base64;
use load::load;
use render::Laid;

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
    /// Comma- or semicolon-separated text (`.csv`): known by its name only.
    Csv,
    /// Tab-separated text (`.tsv`, `.tab`): known by its name only.
    Tsv,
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
    /// [`Limits::max_spin_count`], or a header of an encrypted package that is much too long.
    Encryption,
}

/// Why a preview failed.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The file is protected with a password. [`Document::open`] tries none, not even the one
    /// of a workbook nobody chose a password for
    /// (`encrypted::DEFAULT_WORKBOOK_PASSWORD`); [`Document::open_with_password`] takes one.
    Encrypted,
    /// The password given is not the one of the file.
    WrongPassword,
    /// The file is encrypted in a way this build does not read (the message says which).
    UnsupportedEncryption(String),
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
    /// The call's [`Cancel`] token was cancelled.
    Cancelled,
    /// The options ask for something no call answers (the message says what), for example
    /// a find with [`LookIn::Both`] and [`FindOptions::for_replace`].
    InvalidOptions(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Encrypted => f.write_str("the file is protected with a password"),
            Error::WrongPassword => f.write_str("the password is not the one of the file"),
            Error::UnsupportedEncryption(m) => write!(f, "unsupported encryption: {m}"),
            Error::Unsupported(k) => write!(f, "no preview for this format ({k:?})"),
            Error::Corrupt(m) => write!(f, "the file cannot be read: {m}"),
            Error::TooLarge(l) => write!(f, "the file is over the {l:?} limit"),
            Error::Timeout => f.write_str("the preview ran past its deadline"),
            Error::OutOfRange => f.write_str("no page in the requested range"),
            Error::Cancelled => f.write_str("the preview was cancelled"),
            Error::InvalidOptions(m) => write!(f, "invalid options: {m}"),
        }
    }
}

impl std::error::Error for Error {}

/// A cancel token for previews: [`Cancel::cancel`] from any thread makes a preview call that
/// carries it ([`Limits::with_cancel`], [`Document::set_cancel`]) stop at its next check and
/// return [`Error::Cancelled`]. Clones share one flag. A token stays cancelled; give the next
/// call a new one.
///
/// ```
/// use amba_office::preview::Cancel;
///
/// let token = Cancel::new();
/// let other = token.clone();
/// assert!(!token.is_cancelled());
/// std::thread::spawn(move || other.cancel()).join().unwrap();
/// assert!(token.is_cancelled());
/// ```
#[derive(Clone, Debug, Default)]
pub struct Cancel(pub(crate) Arc<AtomicBool>);

impl Cancel {
    /// A token not cancelled yet.
    pub fn new() -> Cancel {
        Cancel::default()
    }

    /// Cancels every call that carries this token (or a clone of it).
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Whether [`Cancel::cancel`] was called on this token or a clone.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Two tokens are equal when they are clones of each other (one flag).
impl PartialEq for Cancel {
    fn eq(&self, other: &Cancel) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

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
    /// A token whose [`Cancel::cancel`] makes a call give up with [`Error::Cancelled`].
    /// Default none.
    pub cancel: Option<Cancel>,
    /// Most worksheet cells read for a workbook's thumbnail: once the first visible sheet
    /// has this many, the rest of its rows are skipped and page 1 is planned and drawn from
    /// the cells read. Page 1 of a sheet scaled to fit a number of pages tall, or footers
    /// that print the page total, can then differ from [`Document::to_pdf`]'s, which reads
    /// every cell. Default 10,000 (page 1 at 100 % shows a few hundred).
    pub max_thumb_cells: usize,
    /// Most cells [`Document::sheet_find`] returns; past it the result is truncated.
    /// Default 10,000.
    pub max_find_results: usize,
    /// Most rounds the password of an encrypted package is hashed: the file asks for a number,
    /// and one over this is [`Limit::Encryption`]. Default 10,000,000, the most the format allows,
    /// which can take a few seconds. Office writes 100,000; lower it for files of strangers.
    pub max_spin_count: u32,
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
            cancel: None,
            max_thumb_cells: 10_000,
            max_find_results: 10_000,
            max_spin_count: 10_000_000,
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

    /// Sets [`Limits::cancel`] to (a clone of) `cancel`.
    pub fn with_cancel(mut self, cancel: &Cancel) -> Limits {
        self.cancel = Some(cancel.clone());
        self
    }

    /// Sets [`Limits::max_thumb_cells`] (at least 1).
    pub fn with_max_thumb_cells(mut self, n: usize) -> Limits {
        self.max_thumb_cells = n.max(1);
        self
    }

    /// Sets [`Limits::max_spin_count`].
    pub fn with_max_spin_count(mut self, n: u32) -> Limits {
        self.max_spin_count = n;
        self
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

/// An Office file opened for previews. Open once, then ask for its info, a thumbnail, a page,
/// the page count or a PDF; layouts are kept between calls. Each call applies the [`Limits`] given to `open`.
pub struct Document {
    format: Format,
    /// The OOXML package (a binary file's converted twin), shared with the readers.
    package: Arc<[u8]>,
    converted: bool,
    limits: Limits,
    fonts: Arc<FontLibrary>,
    simplified: bool,
    laid: Laid,
    /// The first rows of the sheet a grid looks at, before its whole read (`grid_read.rs`).
    head: Option<grid_read::Head>,
    /// Locale of the grid's number formats ([`Document::set_locale`]).
    locale: crate::numfmt::Locale,
    /// Per-sheet whole reads, layouts, fonts and page counts (`grid_cache.rs`).
    grid: grid_cache::GridCache,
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

/// Runs `f` in a guard scope for `limits` and turns a cancel, a tripped deadline or depth cap
/// into its error, whatever `f` returned.
fn guarded<T>(limits: &Limits, f: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    let cancel = limits.cancel.as_ref().map(|c| c.0.clone());
    let scope = guard::Scope::enter(limits.deadline, cancel, limits.max_xml_depth);
    let out = if guard::expired() {
        Err(Error::Timeout)
    } else {
        f()
    };
    let tripped = scope.tripped();
    if tripped.cancelled {
        return Err(Error::Cancelled);
    }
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
        Self::open_as(bytes, name_hint, None, limits, fonts)
    }

    /// [`Document::open_with_fonts`] for a file that may be protected with `password`: a
    /// `.docx`, `.xlsx` or `.pptx` (feature `encryption`), a `.doc`, `.xls` or `.ppt` (feature
    /// `legacy`). A file without a password opens too. The password is not kept, and is in no
    /// error. Hashing it takes most of the time; the deadline and the cancel token stop it.
    pub fn open_with_password(
        bytes: &[u8],
        name_hint: Option<&str>,
        password: &str,
        limits: &Limits,
        fonts: Arc<FontLibrary>,
    ) -> Result<Self, Error> {
        Self::open_as(bytes, name_hint, Some(password), limits, fonts)
    }

    fn open_as(
        bytes: &[u8],
        name_hint: Option<&str>,
        password: Option<&str>,
        limits: &Limits,
        fonts: Arc<FontLibrary>,
    ) -> Result<Self, Error> {
        if bytes.len() as u64 > limits.max_input_bytes {
            return Err(Error::TooLarge(Limit::InputBytes));
        }
        let hint = name_hint.map(sniff::from_name).unwrap_or(Format::Unknown);
        let (format, package, converted, simplified) =
            guarded(limits, || load(bytes, hint, password, limits))?;
        let simplified = simplified || fonts.is_empty() || render::skips_by_name(&package, format);
        Ok(Document {
            format,
            package,
            converted,
            limits: limits.clone(),
            fonts,
            simplified,
            laid: Laid::None,
            head: None,
            locale: crate::numfmt::Locale::default(),
            grid: grid_cache::GridCache::default(),
        })
    }

    /// The file's format.
    pub fn format(&self) -> Format {
        self.format
    }

    /// Replaces the cancel token of the calls that follow ([`Limits::cancel`]; `None` for
    /// none). A call that returned [`Error::Cancelled`] leaves the document usable: give the
    /// next call a fresh token.
    pub fn set_cancel(&mut self, cancel: Option<&Cancel>) {
        self.limits.cancel = cancel.cloned();
    }

    /// Replaces the deadline of the calls that follow ([`Limits::deadline`]), for example a
    /// new [`Instant`] per call. A call that returned [`Error::Timeout`] leaves the document
    /// usable.
    pub fn set_deadline(&mut self, deadline: Option<Instant>) {
        self.limits.deadline = deadline;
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
            Kind::Slides => Ok(render::presentation(package, &limits)?.0),
            // Counting tabs reads no sheet: a capped open serves.
            Kind::Sheet => Ok(render::book(laid, package, &limits, true)?.sheets().len()),
        });
        forget_partial(laid, &out);
        out
    }

    /// A thumbnail whose long side is at most `max_px`: the embedded one when the package has
    /// one at least `min(max_px, 256)` pixels on its long side, else page 1, slide 1 or the
    /// first printed page of the first visible worksheet, drawn on white. A workbook's
    /// thumbnail reads at most [`Limits::max_thumb_cells`] cells.
    pub fn thumbnail(&mut self, max_px: u32) -> Result<Thumbnail, Error> {
        self.draw(None, max_px)
    }

    /// Page `index` (0-based) drawn on white, its long side at most `max_px`, always
    /// [`ThumbSource::Rendered`] (never the embedded thumbnail): a Word page, a slide (hidden
    /// ones included, as [`Document::page_count`] counts them) or a printed page of the first
    /// visible worksheet, the same pages as [`Document::to_pdf`]. A workbook is read in full
    /// for this: [`Limits::max_thumb_cells`] applies to [`Document::thumbnail`] only.
    ///
    /// A Word document is laid out up to page `index` only (layouts are kept for the next
    /// call). [`Error::OutOfRange`] when the file has no page `index`;
    /// [`Error::TooLarge`]`(`[`Limit::Pages`]`)` when `index` is past [`Limits::max_pages`]
    /// of a document that has more pages. For a workbook `index` counts the printed pages of
    /// its first visible worksheet, not the sheets [`Document::page_count`] counts. Without
    /// a font (an empty [`FontLibrary`]) only page 0 is drawn, blank. The output is capped by
    /// [`Limits::max_pixels`], and the call honours the deadline and the [`Cancel`] token.
    pub fn render_page(&mut self, index: usize, max_px: u32) -> Result<Thumbnail, Error> {
        self.draw(Some(index), max_px)
    }

    /// Cheap facts about the file, read from its properties and main part without laying
    /// anything out (see [`Info`] for where each field comes from). A part that is missing or
    /// does not read leaves its fields `None`; a part over the zip limits is
    /// [`Error::TooLarge`]. Honours the deadline, the [`Cancel`] token and the XML depth cap.
    pub fn info(&mut self) -> Result<Info, Error> {
        let limits = self.limits.clone();
        let (format, package) = (self.format, self.package.clone());
        guarded(&limits, || info::read(&package, kind(format), &limits))
    }

    /// The thumbnail (`page` `None`) or page `page` as pixels: the one code path of
    /// [`Document::thumbnail`] and [`Document::render_page`].
    fn draw(&mut self, page: Option<usize>, max_px: u32) -> Result<Thumbnail, Error> {
        let max_px = max_px.max(1);
        let limits = self.limits.clone();
        let embedded = page.is_none()
            && !self.converted
            && matches!(self.format, Format::Docx | Format::Pptx | Format::Xlsx);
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
            let list = page_list(format, package, fonts, &limits, laid, simplified, page, 0)?;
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

/// Drops a layout a deadline, cancel or depth cap cut short, so a later call never reuses it.
fn forget_partial<T>(laid: &mut Laid, out: &Result<T, Error>) {
    if matches!(
        out,
        Err(Error::Timeout | Error::Cancelled | Error::TooLarge(Limit::XmlDepth))
    ) {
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
        Format::Xlsx | Format::Xls | Format::Xlsb | Format::Csv | Format::Tsv => Kind::Sheet,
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

/// The display list of page `page` (0-based), or of the thumbnail's first page for `None`
/// (a workbook read up to [`Limits::max_thumb_cells`] cells); blank page 0 without fonts.
/// A workbook's pages are those of visible worksheet `sheet` (0 for other formats).
#[allow(clippy::too_many_arguments)]
fn page_list(
    format: Format,
    package: &Arc<[u8]>,
    fonts: &FontLibrary,
    limits: &Limits,
    laid: &mut Laid,
    simplified: &mut bool,
    page: Option<usize>,
    sheet: usize,
) -> Result<crate::display::DisplayList, Error> {
    let index = page.unwrap_or(0);
    if fonts.is_empty() {
        *simplified = true;
        return if index == 0 {
            Ok(render::blank(render::blank_size(format)))
        } else {
            Err(Error::OutOfRange)
        };
    }
    // No such page: past the end of a complete layout, or past `max_pages` of a longer one.
    let missing = |complete: bool| {
        if page.is_none() {
            Error::Corrupt("no page".into())
        } else if complete {
            Error::OutOfRange
        } else {
            Error::TooLarge(Limit::Pages)
        }
    };
    match kind(format) {
        Kind::Word => {
            let want = index.saturating_add(1);
            let (doc, complete) = render::word(laid, package, fonts, limits, want)?;
            *simplified |= !doc.revisions.is_empty();
            match doc.pages.get(index) {
                Some(p) => Ok(p.list.clone()),
                None => Err(missing(complete)),
            }
        }
        Kind::Slides => {
            let want = index.saturating_add(1);
            let (deck, complete) = render::deck(laid, package, fonts, limits, want)?;
            *simplified |= !deck.fallbacks.is_empty();
            match deck.slides.get(index) {
                Some(s) => Ok(s.list.clone()),
                // A deck without slides has a blank thumbnail.
                None if page.is_none() => Ok(render::blank((deck.width, deck.height))),
                None => Err(missing(complete)),
            }
        }
        Kind::Sheet => {
            let wb = render::book(laid, package, limits, page.is_none())?;
            let (mut pages, total) =
                render::sheet_pages(wb, sheet, fonts, limits, index..index.saturating_add(1))?;
            // A sheet that prints nothing has one blank page, as in `to_pdf`.
            if index > 0 && index >= total {
                return Err(Error::OutOfRange);
            }
            pages.pop().ok_or_else(|| missing(true))
        }
    }
}

/// The display lists of `range` for a PDF.
#[cfg(feature = "pdf")]
fn pdf_pages(
    format: Format,
    package: &Arc<[u8]>,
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
            let wb = render::book(laid, package, limits, false)?;
            let (pages, total) = render::sheet_pages(wb, 0, fonts, limits, range.clone())?;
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
