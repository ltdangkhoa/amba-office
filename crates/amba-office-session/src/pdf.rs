//! The options of a PDF. In a build without the feature `pdf` they are stand-ins of the same names, so
//! that an app compiles either way; [`Session::print_pdf`](crate::Session::print_pdf) and
//! [`Session::deck_pdf`](crate::Session::deck_pdf) then refuse with the code `pdf_not_in_build`.

pub use amba_office::display::pdf::{collect_missing_scripts, PdfOptions};
pub use amba_office::pptx_layout::pdf::DeckPdfOptions;

pub(crate) use amba_office::pptx_layout::pdf::slides_pdf;
pub(crate) use amba_office::xlsx::print::workbook_pdf_with;

/// Refuses in a build without PDF output.
pub(crate) fn needed() -> Result<(), crate::SessionError> {
    Ok(())
}
