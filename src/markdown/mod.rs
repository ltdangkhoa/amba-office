//! Markdown and plain text as a Word document and as a PDF, set on the Word layout engine.
//!
//! The source is converted to a small `.docx` package in memory (its own style sheet, list
//! numbering, a page-number footer), which [`crate::docx_layout`] lays out into pages and
//! [`crate::display::pdf`] writes as a PDF. A Markdown file therefore prints exactly like a
//! well-set Word document: real, selectable text in embedded fonts (Vietnamese included),
//! page breaks that keep headings with their text, and table header rows repeated on every
//! page.
//!
//! # What is converted
//!
//! CommonMark plus the GitHub extensions for tables, task lists and strikethrough:
//!
//! * headings `#`…`######` → the styles Heading 1–6 (with outline levels, so they show in a
//!   document map);
//! * paragraphs, *emphasis*, **strong**, ~~strikethrough~~, `inline code`, hard line breaks;
//!   stars that are no emphasis stay in the text (`10*20*30`, `x**2 + y**2`);
//! * fenced and indented code blocks → one shaded, boxed monospace paragraph; leading spaces
//!   are kept, tabs become four spaces, long lines wrap (a word longer than the line breaks
//!   between characters), no text is dropped;
//! * block quotes (nested ones indent further), ordered and unordered lists (nested, each
//!   item keeping its number, and `15. 3. 2026` staying a date), task list items with a box (□ open, ■ done);
//! * horizontal rules → a thin line; four or more `_` are a line to fill in and stay text;
//! * links → their text in link colour, underlined; in the `.docx` they are real hyperlinks
//!   (external targets only). The PDF does not carry link annotations yet;
//! * images → the picture when [`MarkdownOptions::images`] returns PNG or JPEG bytes for its
//!   address (scaled to the text width at 96 dpi), otherwise a placeholder with the alt text
//!   (remote addresses are never fetched here: the loader decides);
//! * tables → a bordered table at the full text width with a shaded header row that repeats
//!   on each page, column widths by content, and the column alignment of the delimiter row;
//!   cells of a row beyond the header's columns are kept, below an empty heading;
//! * raw HTML → its text without tags (`<br>` is a line break, comments are dropped);
//!   YAML front matter is skipped.
//!
//! [`MarkdownOptions::plain_text`] reads the input as plain text instead: every line is
//! kept as written (leading spaces too), and blank lines separate paragraphs.
//!
//! # Page
//!
//! A4 portrait with 20 mm margins, body text in Noto Sans 11 pt (bundled, full Vietnamese
//! coverage), code in Fira Mono (bundled), and a centred footer `Page N of M` (English) or
//! `Trang N/M` (Vietnamese) by [`MarkdownOptions::locale`].
//!
//! # Example
//!
//! ```
//! use amba_office::markdown::{markdown_pdf, MarkdownOptions};
//! use amba_office::numfmt::Locale;
//! use amba_office::text::FontLibrary;
//!
//! let md = "# Báo cáo\n\nDoanh thu **tăng** 12%.\n\n| Quý | Doanh thu |\n|---|---:|\n| 1 | 120 |\n";
//! let opts = MarkdownOptions::default().with_title("Báo cáo").with_locale(Locale::ViVn);
//! let pdf = markdown_pdf(md, &FontLibrary::bundled(), &opts)?;
//! assert!(pdf.starts_with(b"%PDF-"));
//! # Ok::<(), amba_office::markdown::MarkdownError>(())
//! ```

mod emphasis;
mod numbers;
mod package;
mod rows;
// Shared with the AMBA app's own writers; not part of the API.
#[doc(hidden)]
pub mod signs;
mod slug;
mod writer;

#[cfg(test)]
mod tests;

use std::sync::Arc;

#[cfg(feature = "pdf")]
use crate::display::pdf::PdfOptions;
use crate::display::DisplayError;
use crate::docx_layout::{layout_docx, LayoutError, LayoutOptions, PagedDocument};
use crate::numfmt::Locale;
use crate::text::FontLibrary;

/// Returns the bytes of the image at a Markdown image address (as written in the source,
/// for example `images/chart.png`), or `None` when it is not available. The caller decides
/// what an address may reach (confinement to a folder, no network); PNG and JPEG are drawn,
/// anything else shows the placeholder.
pub type ImageLoader = Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>;

/// Options of [`markdown_docx`], [`markdown_pages`] and [`markdown_pdf`].
#[derive(Clone, Default)]
#[non_exhaustive]
pub struct MarkdownOptions {
    /// Document title: the PDF `/Title` and the `.docx` core property. Not printed on the page.
    pub title: Option<String>,
    /// Language of the page footer (`Page N of M` or `Trang N/M`), of image placeholders and
    /// of the PDF `/Lang`.
    pub locale: Locale,
    /// Read the input as plain text (every line kept) instead of Markdown.
    pub plain_text: bool,
    /// Image bytes by address; `None` shows every image as its placeholder.
    pub images: Option<ImageLoader>,
    /// The PDF's creation date; `None` writes none (same bytes every time).
    pub creation_date: Option<chrono::DateTime<chrono::Utc>>,
    /// BCP 47 tag written as the document's East Asian language (`w:lang w:eastAsia`), for
    /// example the export's UI language `ja` or `ko`: Han characters in a paragraph without
    /// kana or Hangul take that language's installed faces. `None`: Japanese, then Chinese.
    pub east_asian_lang: Option<String>,
}

impl std::fmt::Debug for MarkdownOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MarkdownOptions")
            .field("title", &self.title)
            .field("locale", &self.locale)
            .field("plain_text", &self.plain_text)
            .field("images", &self.images.is_some())
            .field("creation_date", &self.creation_date)
            .field("east_asian_lang", &self.east_asian_lang)
            .finish()
    }
}

impl MarkdownOptions {
    /// Sets the title.
    pub fn with_title(mut self, title: impl Into<String>) -> MarkdownOptions {
        self.title = Some(title.into());
        self
    }

    /// Sets the locale.
    pub fn with_locale(mut self, locale: Locale) -> MarkdownOptions {
        self.locale = locale;
        self
    }

    /// Reads the input as plain text (`true`) or Markdown (`false`, the default).
    pub fn with_plain_text(mut self, plain: bool) -> MarkdownOptions {
        self.plain_text = plain;
        self
    }

    /// Sets the PDF's creation date.
    pub fn with_creation_date(mut self, date: chrono::DateTime<chrono::Utc>) -> MarkdownOptions {
        self.creation_date = Some(date);
        self
    }

    /// Sets the East Asian language (see [`MarkdownOptions::east_asian_lang`]).
    pub fn with_east_asian_lang(mut self, tag: impl Into<String>) -> MarkdownOptions {
        self.east_asian_lang = Some(tag.into());
        self
    }

    /// Sets the image loader.
    pub fn with_images(mut self, loader: ImageLoader) -> MarkdownOptions {
        self.images = Some(loader);
        self
    }
}

/// Errors of the Markdown conversions.
#[derive(Debug, Clone, PartialEq)]
pub enum MarkdownError {
    /// The generated package could not be written (the message says why).
    Package(String),
    /// The Word layout failed.
    Layout(LayoutError),
    /// The document has more pages than the layout limit (the number laid out).
    TooManyPages(usize),
    /// The PDF writer failed.
    Pdf(DisplayError),
}

impl std::fmt::Display for MarkdownError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MarkdownError::Package(e) => write!(f, "cannot build the document: {e}"),
            MarkdownError::Layout(e) => e.fmt(f),
            MarkdownError::TooManyPages(n) => write!(f, "the document has more than {n} pages"),
            MarkdownError::Pdf(e) => write!(f, "cannot write the PDF: {e}"),
        }
    }
}

impl std::error::Error for MarkdownError {}

/// The source as a `.docx` package (see the [module docs](self) for what is converted).
pub fn markdown_docx(source: &str, options: &MarkdownOptions) -> Result<Vec<u8>, MarkdownError> {
    let body = writer::convert(source, options);
    package::zip(&body, options).map_err(MarkdownError::Package)
}

/// The source laid out into pages, as the Word page view lays out the `.docx` of
/// [`markdown_docx`]. Refuses a document longer than the layout's page limit.
pub fn markdown_pages(
    source: &str,
    fonts: &FontLibrary,
    options: &MarkdownOptions,
) -> Result<PagedDocument, MarkdownError> {
    let docx = markdown_docx(source, options)?;
    let layout = LayoutOptions {
        hit_regions: false,
        ..LayoutOptions::default()
    };
    let doc = layout_docx(&docx, fonts, &layout).map_err(MarkdownError::Layout)?;
    if doc.truncated {
        return Err(MarkdownError::TooManyPages(doc.pages.len()));
    }
    Ok(doc)
}

/// The source as a PDF: the pages of [`markdown_pages`], with the title and language of
/// `options` as document metadata. `fonts` is the library to lay out and embed with
/// ([`FontLibrary::bundled`] holds every face the style sheet names). Needs the `pdf` feature.
#[cfg(feature = "pdf")]
pub fn markdown_pdf(
    source: &str,
    fonts: &FontLibrary,
    options: &MarkdownOptions,
) -> Result<Vec<u8>, MarkdownError> {
    let doc = markdown_pages(source, fonts, options)?;
    let mut pdf = PdfOptions::default().with_lang(match options.locale.language() {
        crate::numfmt::Language::ViVn => "vi",
        _ => "en",
    });
    if let Some(title) = options.title.as_deref().filter(|t| !t.trim().is_empty()) {
        pdf = pdf.with_title(title);
    }
    if let Some(d) = options.creation_date {
        pdf = pdf.with_creation_date(d);
    }
    doc.to_pdf(fonts, &pdf).map_err(MarkdownError::Pdf)
}
