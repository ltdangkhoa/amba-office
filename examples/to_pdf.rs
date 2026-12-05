//! Renders a Word document or a PowerPoint deck to PDF with the fonts bundled in the crate.
//!
//! ```text
//! cargo run -p amba-office --example to_pdf -- [IN.docx|IN.pptx] [OUT.pdf]
//! ```
//!
//! Without an input a one-page document is created from the bundled neutral template; without
//! `OUT.pdf` the PDF goes to the system temp directory. The text in the PDF is real text in
//! embedded font subsets, so it can be selected and copied.

use std::path::{Path, PathBuf};

use amba_office::display::pdf::PdfOptions;
use amba_office::docx::ops::parse_ops;
use amba_office::docx_layout::{layout_docx, LayoutOptions};
use amba_office::edit_docx::{render_docx_from_template, DocTemplate, DocTemplateStart};
use amba_office::pptx_layout::pdf::{deck_pdf, DeckPdfOptions};
use amba_office::text::FontLibrary;
use serde_json::json;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = args.get(1).map(PathBuf::from);
    run(args.first().map(PathBuf::from), out)?;
    Ok(())
}

/// Runs the example; returns where the PDF was written.
pub fn run(
    input: Option<PathBuf>,
    out: Option<PathBuf>,
) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let (bytes, is_deck) = match &input {
        Some(path) => {
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            (std::fs::read(path)?, ext.eq_ignore_ascii_case("pptx"))
        }
        None => (new_document()?, false),
    };
    // With the `bundled-fonts` feature this holds metric twins of Calibri, Cambria, Arial,
    // Times New Roman and Courier New; without it, Noto Sans and Fira Mono only.
    let fonts = FontLibrary::bundled();
    let pdf_options = PdfOptions::default().with_title("amba-office example");

    let pdf = if is_deck {
        let options = DeckPdfOptions {
            pdf: pdf_options,
            ..DeckPdfOptions::default()
        };
        deck_pdf(&bytes, &fonts, &options)?
    } else {
        let doc = layout_docx(&bytes, &fonts, &LayoutOptions::default())?;
        println!("laid out {} page(s)", doc.pages.len());
        doc.to_pdf(&fonts, &pdf_options)?
    };
    let out = out.unwrap_or_else(|| std::env::temp_dir().join("amba-office-example.pdf"));
    std::fs::write(&out, &pdf)?;
    println!("wrote {} ({} bytes)", out.display(), pdf.len());
    Ok(out)
}

fn new_document() -> Result<Vec<u8>, String> {
    let start = DocTemplateStart {
        template: DocTemplate::Neutral,
        keep_body: false,
    };
    let ops = parse_ops(&json!([
        { "op": "insert_blocks", "blocks": [
            ["Heading1", "Quarterly report"],
            "Revenue grew 18% on the year. Costs stayed flat.",
            ["Heading2", "Next steps"],
            "Open two new offices before the end of the year."
        ] }
    ]))?;
    render_docx_from_template(&start, Path::new("report.docx"), &ops, &[])
}
