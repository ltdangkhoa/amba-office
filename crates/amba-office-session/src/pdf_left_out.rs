//! The names of the options of a PDF, in a build without the feature `pdf`: they hold nothing of what
//! writes one. [`Session::print_pdf`](crate::Session::print_pdf),
//! [`Session::document_pdf`](crate::Session::document_pdf) and
//! [`Session::deck_pdf`](crate::Session::deck_pdf) refuse with the code `pdf_not_in_build`.

use amba_office::docx_layout::PagedDocument;
use amba_office::numfmt::NumberLocale;
use amba_office::pptx_layout::SlideDeck;
use amba_office::text::FontLibrary;
use amba_office::xlsx::print::{PrintOptions, SheetSelection};
use amba_office::xlsx::view::ViewWorkbook;

use crate::left_out::LeftOut;
use crate::SessionError;

const LEFT_OUT: LeftOut = LeftOut {
    code: "pdf_not_in_build",
    why: "this build writes no PDF (feature `pdf`)",
};

/// The settings of a PDF document. Without the feature `pdf` nothing reads them, and a date cannot be
/// set.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct PdfOptions {
    /// Document title.
    pub title: Option<String>,
    /// Producing software.
    pub producer: String,
    /// The application that made the content.
    pub creator: Option<String>,
    /// Natural language of the text.
    pub lang: Option<String>,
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
}

/// Which slides [`Session::deck_pdf`](crate::Session::deck_pdf) writes. Without the feature `pdf`
/// nothing reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct DeckPdfOptions {
    /// Slide numbers, from 1; `None`: all.
    pub slides: Option<Vec<u32>>,
    /// Hidden slides too.
    pub include_hidden: bool,
    /// Notes pages in place of slides.
    pub notes_pages: bool,
    /// The settings of the document.
    pub pdf: PdfOptions,
    /// The language of the labels.
    pub locale: String,
    /// The signs of numbers and dates in charts; `None`: those of `locale`.
    pub numbers: Option<NumberLocale>,
}

impl Default for DeckPdfOptions {
    fn default() -> DeckPdfOptions {
        DeckPdfOptions {
            slides: None,
            include_hidden: false,
            notes_pages: false,
            pdf: PdfOptions::default(),
            locale: "en".into(),
            numbers: None,
        }
    }
}

/// Runs `f`. No PDF is written, so no script is missing in one.
pub fn collect_missing_scripts<R>(f: impl FnOnce() -> R) -> (R, Vec<String>) {
    (f(), Vec::new())
}

/// Refuses in a build without PDF output.
pub(crate) fn needed() -> Result<(), SessionError> {
    Err(SessionError::invalid(LEFT_OUT.code, LEFT_OUT.why))
}

pub(crate) fn pages_pdf(
    _: &PagedDocument,
    _: &FontLibrary,
    _: &PdfOptions,
) -> Result<Vec<u8>, LeftOut> {
    Err(LEFT_OUT)
}

pub(crate) fn slides_pdf(
    _: &SlideDeck,
    _: &FontLibrary,
    _: &DeckPdfOptions,
) -> Result<Vec<u8>, LeftOut> {
    Err(LEFT_OUT)
}

pub(crate) fn workbook_pdf_with(
    _: &ViewWorkbook,
    _: &SheetSelection,
    _: &PrintOptions,
    _: &FontLibrary,
) -> Result<Vec<u8>, String> {
    Err(LEFT_OUT.why.into())
}
