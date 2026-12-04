//! Lays out a Word document into pages and writes them as one PDF and one PNG per page, for
//! comparing with another renderer (for example LibreOffice's PDF export).
//!
//! ```text
//! cargo run -p amba-office --example docx_pages -- IN.docx [OUT_DIR] [SCALE]
//! ```
//!
//! `OUT_DIR` defaults to `amba-docx-pages` in the system temp directory; `SCALE` is pixels
//! per point for the PNGs (default 1.5, about 108 dpi). Without `IN.docx` the bundled
//! neutral template is laid out. Only the fonts bundled in the crate are used, so the output
//! is the same on every machine. A summary (pages, numbers, document map) goes to stdout.

use std::path::PathBuf;

use amba_office::display::pdf::PdfOptions;
use amba_office::display::render_png;
use amba_office::docx_layout::{layout_docx, LayoutOptions};
use amba_office::text::FontLibrary;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (bytes, name) = match args.first() {
        Some(path) => (
            std::fs::read(path)?,
            PathBuf::from(path)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
        ),
        None => (
            amba_office::docx::neutral::template_bytes()?,
            "neutral".to_string(),
        ),
    };
    let out = args
        .get(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("amba-docx-pages"));
    let scale: f32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1.5);
    std::fs::create_dir_all(&out)?;

    let fonts = FontLibrary::bundled();
    let started = std::time::Instant::now();
    let doc = layout_docx(&bytes, &fonts, &LayoutOptions::default())?;
    let took = started.elapsed();

    let pdf = doc.to_pdf(&fonts, &PdfOptions::default().with_title(name.clone()))?;
    let pdf_path = out.join(format!("{name}.pdf"));
    std::fs::write(&pdf_path, pdf)?;
    for page in &doc.pages {
        let png = render_png(&page.list, &fonts, scale)?;
        std::fs::write(out.join(format!("{name}-{:03}.png", page.index + 1)), png)?;
    }

    println!(
        "{} pages in {:.1} ms{}",
        doc.pages.len(),
        took.as_secs_f64() * 1000.0,
        if doc.truncated { " (truncated)" } else { "" }
    );
    for p in &doc.pages {
        println!(
            "  page {:>3}: number {:>5}, section {}, {:.1} x {:.1} pt",
            p.index + 1,
            p.number,
            p.section + 1,
            p.list.width,
            p.list.height
        );
    }
    println!("document map:");
    for h in &doc.headings {
        let indent = "  ".repeat(h.level.max(1) as usize);
        println!(
            "{indent}{} {}  (page {}, y {:.1})",
            h.label.as_deref().unwrap_or(""),
            h.text,
            h.page + 1,
            h.y
        );
    }
    println!("written to {}", out.display());
    Ok(())
}
