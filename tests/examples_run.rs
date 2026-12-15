//! Runs the four integration examples (`examples/edit_xlsx.rs`, `docx_tracked_edit.rs`,
//! `to_pdf.rs`, `legacy_roundtrip.rs`) through their `run` functions, so they cannot rot. The
//! example files are compiled into this test as modules; their `main` is unused here.

use std::path::PathBuf;

#[allow(dead_code)]
#[path = "../examples/edit_xlsx.rs"]
mod edit_xlsx;

#[allow(dead_code)]
#[path = "../examples/docx_tracked_edit.rs"]
mod docx_tracked_edit;

#[cfg(feature = "pdf")]
#[allow(dead_code)]
#[path = "../examples/to_pdf.rs"]
mod to_pdf;

#[cfg(feature = "legacy")]
#[allow(dead_code)]
#[path = "../examples/legacy_roundtrip.rs"]
mod legacy_roundtrip;

/// A fresh directory for one test's files, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!(
            "amba-office-examples-{name}-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
    fn path(&self, file: &str) -> PathBuf {
        self.0.join(file)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn edit_xlsx_creates_and_reedits() {
    let s = Scratch::new("xlsx");
    let first = edit_xlsx::run(None, Some(s.path("a.xlsx"))).unwrap();
    // The same batch on the saved file: an existing workbook from disk.
    edit_xlsx::run(Some(first), Some(s.path("b.xlsx"))).unwrap();
}

#[test]
fn docx_tracked_edit_writes_a_revision() {
    let s = Scratch::new("docx");
    let out = docx_tracked_edit::run(None, Some(s.path("t.docx")), "Nguyễn Thị Lan & Co").unwrap();
    let bytes = std::fs::read(out).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("word/document.xml").unwrap(), &mut xml)
        .unwrap();
    assert!(xml.contains("<w:ins ") && xml.contains("delivery moves to June"));
    assert!(
        xml.contains(r#"w:author="Nguyễn Thị Lan &amp; Co""#),
        "{xml}"
    );
}

#[cfg(feature = "pdf")]
#[test]
fn to_pdf_renders_a_document_and_a_deck() {
    let s = Scratch::new("pdf");
    let pdf = to_pdf::run(None, Some(s.path("doc.pdf"))).unwrap();
    assert!(std::fs::read(pdf).unwrap().starts_with(b"%PDF-"));
    let deck = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/corpus/deck_filled.pptx");
    let pdf = to_pdf::run(Some(deck), Some(s.path("deck.pdf"))).unwrap();
    assert!(std::fs::read(pdf).unwrap().starts_with(b"%PDF-"));
}

// The synthetic .xls and .doc writers exist in debug builds only (no public API writes a new
// binary file); the example itself takes any real file.
#[cfg(all(debug_assertions, feature = "legacy"))]
#[test]
fn legacy_roundtrip_saves_xls_and_doc() {
    use amba_office::doc::test_writer::{sample, Pieces};
    use amba_office::xls::test_writer::{number, ole, sheet, standard_globals, stream};
    let s = Scratch::new("legacy");
    let sheets = [sheet(
        "Data",
        vec![number(0, 0, 15, 1.0), number(1, 0, 15, 2.0)],
    )];
    let book = ole(&stream(&standard_globals(), &sheets), "Workbook", &[]);
    for (name, bytes) in [("in.xls", book), ("in.doc", sample(Pieces::Unicode))] {
        let input = s.path(name);
        std::fs::write(&input, bytes).unwrap();
        let out = legacy_roundtrip::run(input, Some(s.path(&format!("out-{name}")))).unwrap();
        // Still a compound file, not a zip package.
        assert!(std::fs::read(out)
            .unwrap()
            .starts_with(&[0xD0, 0xCF, 0x11, 0xE0]));
    }
}
