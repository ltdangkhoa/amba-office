//! New files: an empty workbook, document or deck, to be saved and edited.
//!
//! None of them names a title or an author; [`crate::core_props::set_new_file_properties`]
//! gives them those of the host.
//!
//! ```
//! use amba_office::new_file;
//!
//! let book = new_file::workbook("Sheet1")?;
//! let view = amba_office::xlsx::view::ViewWorkbook::from_bytes(book).unwrap();
//! assert_eq!(view.sheets()[0].name, "Sheet1");
//! # Ok::<(), String>(())
//! ```

use std::io::Write;

use crate::core_props::set_new_file_properties;
use crate::edit_docx::edit_docx_bytes;
use crate::edit_pptx;
use crate::opc::{EResult, Parts};
use crate::pptx::apply::Inputs;
use crate::pptx::ops::Op as DeckOp;
use crate::xlsx::sheets::{clean_sheet_name, validate_sheet_name};
use crate::xlsx_pack::esc;

const PROGRAM: &str = "amba-office";
const APP: &str = "docProps/app.xml";
const WORKBOOK: &str = "xl/workbook.xml";

macro_rules! parts {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_str!(concat!("../templates/neutral-book/", $name)))),*]
    };
}

const BOOK: &[(&str, &str)] = parts![
    "[Content_Types].xml",
    "_rels/.rels",
    "docProps/app.xml",
    "docProps/core.xml",
    "xl/workbook.xml",
    "xl/_rels/workbook.xml.rels",
    "xl/styles.xml",
    "xl/theme/theme1.xml",
    "xl/worksheets/sheet1.xml",
];

/// An `.xlsx` workbook with one empty sheet of this name. The error of a name that a workbook does
/// not take (over 31 characters, or with one of `[ ] : * ? / \`) says why.
pub fn workbook(sheet: &str) -> EResult<Vec<u8>> {
    let name = clean_sheet_name(sheet);
    validate_sheet_name(&name)?;
    let failed = |e: String| format!("new workbook: {e}");
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = crate::zip_write::options(zip::CompressionMethod::Deflated);
    for (part, xml) in BOOK {
        let named;
        let xml = if *part == WORKBOOK {
            named = xml.replace(r#"name="Sheet1""#, &format!(r#"name="{}""#, esc(&name)));
            &named
        } else {
            *xml
        };
        zip.start_file(*part, opts)
            .map_err(|e| failed(e.to_string()))?;
        zip.write_all(xml.as_bytes())
            .map_err(|e| failed(e.to_string()))?;
    }
    let done = zip.finish().map_err(|e| failed(e.to_string()))?;
    Ok(done.into_inner())
}

/// A `.docx` document with one empty paragraph on an A4 page, with the page number below it.
pub fn document() -> EResult<Vec<u8>> {
    let template = crate::docx::neutral::template_bytes()?;
    let made = edit_docx_bytes(&template, &[], false, None, true)?.bytes;
    let mut parts = Parts::open(made)?;
    // The name of the template is of no use to its reader.
    let app = &mut parts.doc(APP)?.root;
    app.children
        .retain(|n| !matches!(n, crate::verifier::xml::Node::El(e) if e.local() == "Template"));
    parts.touch(APP);
    let made = without_last_author(parts)?;
    set_new_file_properties(&made, "", "", PROGRAM)
}

/// A `.pptx` deck of wide slides with an empty title slide.
pub fn deck() -> EResult<Vec<u8>> {
    let template = crate::pptx::neutral::template_bytes()?;
    let first: DeckOp =
        serde_json::from_value(serde_json::json!({ "op": "add_slide", "layout": 1 }))
            .map_err(|e| format!("new deck: {e}"))?;
    // The empty title and subtitle stay, to be typed in.
    let keep = |deck: &mut crate::pptx::Deck| {
        deck.keep_empty_placeholders();
        Ok(())
    };
    let made = edit_pptx::edit_with(&template, &[first], &Inputs::default(), true, keep)?.bytes;
    set_new_file_properties(&made, "", "", PROGRAM)
}

/// Nobody has saved a new file yet.
fn without_last_author(mut parts: Parts) -> EResult<Vec<u8>> {
    const CORE: &str = "docProps/core.xml";
    if let Some(by) = parts.doc(CORE)?.root.child_mut("lastModifiedBy") {
        by.set_text("");
        parts.touch(CORE);
    }
    parts.finish()
}

#[cfg(test)]
#[path = "new_file_tests.rs"]
mod tests;
