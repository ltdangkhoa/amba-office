//! How a document looks: the format of its text, lists, headers and footers, the page and the
//! table of contents.
//!
//! Each call is one write of one document. Paragraphs are named as in
//! [`document_text`](crate::document_text).

use amba_office::docx::owner_field::insert_page_field;
use amba_office::docx::owner_format::{format_span, read_format};
use amba_office::docx::owner_hf;
use amba_office::docx::owner_list::list_edit;
use amba_office::docx::owner_page;
use amba_office::docx::toc;
use amba_office::docx_layout::{LayoutOptions, TypedRange};
use serde::Serialize;

pub use amba_office::docx::owner_field::PageFieldKind;
pub use amba_office::docx::owner_format::{FormatChange, FormatReadout, Span};
pub use amba_office::docx::owner_list::ListAction;
pub use amba_office::docx::owner_page::{PageReadout, PageSetupIn};

use crate::document_text::TextPlace;
use crate::document_typed::typed as typed_ask;
use crate::{
    DocumentEdit, DocumentEditError, DocumentOptions, Precondition, Session, Target, WriteMeta,
};

/// A header or footer, created.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct HeaderFooterAdded {
    /// The name of the new part, such as `word/header1.xml`. It has one empty paragraph.
    pub part: String,
}

/// The switch for a different first page, changed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct TitlePageSet {
    /// The names of the headers and footers created for the first page.
    pub parts: Vec<String>,
}

/// Sections or tables of contents, changed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct PageEdited {
    /// How many.
    pub count: usize,
}

impl Session {
    /// Formats the text of `span`, or the paragraph of a caret, as `change` says.
    pub fn format_document(
        &self,
        t: &Target,
        span: &Span,
        change: &FormatChange,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<()>, DocumentEditError> {
        let options = DocumentOptions::default();
        let written = self.write_document_edit(t, base, options, m, |package| {
            Ok((format_span(package, span, change)?.edited, ()))
        })?;
        // The format of text that was just typed. Another change is not followed.
        if span.from == span.to && span.from_offset < span.to_offset {
            let range = TypedRange {
                text: 0,
                start: span.from_offset as u32,
                end: span.to_offset as u32,
            };
            let text = span.from_text.as_str();
            let ask = typed_ask(span.from, 1, &[text], (0, span.to_offset));
            let ask = ask.with_format(range, change.clone());
            self.follow_typed(t, base, &[text], &ask, &written.document);
        }
        Ok(written)
    }

    /// The format of the text of `span`, or at a caret, in the file as it is now.
    pub fn document_format(
        &self,
        t: &Target,
        span: &Span,
    ) -> Result<FormatReadout, DocumentEditError> {
        Ok(read_format(&self.document_package(t)?, span)?)
    }

    /// Makes the paragraphs of `span` a list, takes them out of it or changes their level.
    pub fn edit_document_list(
        &self,
        t: &Target,
        span: &Span,
        action: ListAction,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<()>, DocumentEditError> {
        let options = DocumentOptions::default();
        self.write_document_edit(t, base, options, m, |package| {
            Ok((list_edit(package, span, action)?.edited, ()))
        })
    }

    /// Creates a `header` or `footer` (`kind`) for the `default`, `first` or `even` pages of a
    /// section (from 1; the last one when `None`). A section that has it already is refused.
    pub fn add_header_footer(
        &self,
        t: &Target,
        (kind, pages): (&str, &str),
        section: Option<usize>,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<HeaderFooterAdded>, DocumentEditError> {
        let options = DocumentOptions::default();
        self.write_document_edit(t, base, options, m, |package| {
            let e = owner_hf::create_header_footer_of(package, kind, section, pages)?;
            Ok((e.edited, HeaderFooterAdded { part: e.part }))
        })
    }

    /// Gives the first page of a section (from 1; the last one when `None`) a header and footer
    /// of its own, or takes them away.
    pub fn set_title_page(
        &self,
        t: &Target,
        section: Option<usize>,
        on: bool,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<TitlePageSet>, DocumentEditError> {
        let options = DocumentOptions::default();
        self.write_document_edit(t, base, options, m, |package| {
            let e = owner_hf::set_title_page(package, section, on)?;
            Ok((e.edited, TitlePageSet { parts: e.parts }))
        })
    }

    /// Inserts a page number after the text `prefix`. Call it inside
    /// [`within`](crate::document_text::within) a header or footer.
    pub fn insert_page_number(
        &self,
        t: &Target,
        at: &TextPlace<'_>,
        kind: PageFieldKind,
        prefix: &str,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<()>, DocumentEditError> {
        let options = DocumentOptions::default();
        self.write_document_edit(t, base, options, m, |package| {
            let (paragraph, expected) = (at.paragraph, at.expected);
            let edited = insert_page_field(package, paragraph, expected, at.offset, kind, prefix)?;
            Ok((edited, ()))
        })
    }

    /// Sets the paper size, orientation and margins of sections. Answers how many sections.
    pub fn set_document_page(
        &self,
        t: &Target,
        setup: &PageSetupIn,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<PageEdited>, DocumentEditError> {
        let options = DocumentOptions::default();
        self.write_document_edit(t, base, options, m, |package| {
            let e = owner_page::set_page_setup(package, setup)?;
            let count = e.sections.len();
            Ok((e.edited, PageEdited { count }))
        })
    }

    /// The page of a section (from 1; the last one when `None`) in the file as it is now.
    pub fn document_page_setup(
        &self,
        t: &Target,
        section: Option<usize>,
    ) -> Result<PageReadout, DocumentEditError> {
        Ok(owner_page::read_page(&self.document_package(t)?, section)?)
    }

    /// Brings the tables of contents up to date with the headings and their pages, laid out with
    /// the fonts of [`Ports::fonts`](crate::Ports::fonts). Answers how many. One that is up to
    /// date already is written again.
    pub fn update_toc(
        &self,
        t: &Target,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<PageEdited>, DocumentEditError> {
        let options = DocumentOptions::default();
        self.write_document_edit(t, base, options, m, |package| {
            let fonts = self.ports().fonts.fonts();
            let (edited, count) = toc::update_toc(package, fonts, &LayoutOptions::default())?;
            Ok((edited, PageEdited { count }))
        })
    }

    /// Inserts a table of contents at `at`.
    pub fn insert_toc(
        &self,
        t: &Target,
        at: &TextPlace<'_>,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<PageEdited>, DocumentEditError> {
        let options = DocumentOptions::default();
        self.write_document_edit(t, base, options, m, |package| {
            let edited = toc::insert_toc(
                package,
                self.ports().fonts.fonts(),
                &LayoutOptions::default(),
                at.paragraph,
                at.expected,
                at.offset,
            )?;
            Ok((edited, PageEdited { count: 1 }))
        })
    }
}
