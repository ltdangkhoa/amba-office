//! Tests of `Document::render_page` and `Document::info` on synthetic files.

use std::io::{Cursor, Read};

use super::synth;
use super::*;

fn open(bytes: &[u8], name: &str) -> Document {
    Document::open(bytes, Some(name), &Limits::default()).expect("opens")
}

/// The entries of a zip package.
fn entries(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut f = zip.by_index(i).unwrap();
            let name = f.name().unwrap().to_string();
            let mut data = Vec::new();
            f.read_to_end(&mut data).unwrap();
            (name, data)
        })
        .collect()
}

const CORE: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:title>  Quarterly report  </dc:title><dc:subject>Sales</dc:subject><dc:creator>Ann Example</dc:creator><cp:lastModifiedBy>Bob Example</cp:lastModifiedBy><dcterms:created xsi:type="dcterms:W3CDTF">2024-03-01T09:30:00Z</dcterms:created><dcterms:modified xsi:type="dcterms:W3CDTF">2024-03-02T10:00:00Z</dcterms:modified></cp:coreProperties>"#;

const APP: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>Some Office</Application><Pages>7</Pages></Properties>"#;

/// `bytes` with `docProps/core.xml` and `docProps/app.xml` and their package relationships.
fn with_props(bytes: &[u8]) -> Vec<u8> {
    let mut parts = entries(bytes);
    for (name, data) in parts.iter_mut() {
        if name == "_rels/.rels" {
            let rels = String::from_utf8(data.clone()).unwrap().replace(
                "</Relationships>",
                r#"<Relationship Id="rP1" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/><Relationship Id="rP2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties" Target="docProps/app.xml"/></Relationships>"#,
            );
            *data = rels.into_bytes();
        }
    }
    parts.push(("docProps/core.xml".into(), CORE.as_bytes().to_vec()));
    parts.push(("docProps/app.xml".into(), APP.as_bytes().to_vec()));
    synth::package(&parts)
}

/// `bytes` with `part`'s text changed by `edit`.
fn edit_part(bytes: &[u8], part: &str, edit: impl Fn(String) -> String) -> Vec<u8> {
    let mut parts = entries(bytes);
    for (name, data) in parts.iter_mut() {
        if name == part {
            *data = edit(String::from_utf8(data.clone()).unwrap()).into_bytes();
        }
    }
    synth::package(&parts)
}

#[test]
fn info_reads_the_properties_and_the_stored_page_count_without_layout() {
    let bytes = with_props(&synth::docx(40, None));
    let mut doc = open(&bytes, "r.docx");
    let info = doc.info().unwrap();
    assert_eq!(info.title.as_deref(), Some("Quarterly report"));
    assert_eq!(info.subject.as_deref(), Some("Sales"));
    assert_eq!(info.author.as_deref(), Some("Ann Example"));
    assert_eq!(info.last_modified_by.as_deref(), Some("Bob Example"));
    assert_eq!(info.created.as_deref(), Some("2024-03-01T09:30:00Z"));
    assert_eq!(info.modified.as_deref(), Some("2024-03-02T10:00:00Z"));
    assert_eq!(info.application.as_deref(), Some("Some Office"));
    assert_eq!(info.page_size_pt, Some((612.0, 792.0)));
    assert_eq!((info.pages, info.pages_stored), (Some(7), true));
    // Nothing was laid out.
    assert!(matches!(doc.laid, render::Laid::None));
}

#[test]
fn info_of_a_file_without_properties_is_empty_but_has_a_page_size() {
    let a4 = edit_part(&synth::docx(1, None), "word/document.xml", |x| {
        x.replace(
            r#"<w:pgSz w:w="12240" w:h="15840"/>"#,
            r#"<w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/>"#,
        )
    });
    let info = open(&a4, "a.docx").info().unwrap();
    assert_eq!(info.title, None);
    assert_eq!(info.application, None);
    assert_eq!((info.pages, info.pages_stored), (None, false));
    let (w, h) = info.page_size_pt.unwrap();
    assert!(
        (w - 841.9).abs() < 0.1 && (h - 595.3).abs() < 0.1,
        "{w}x{h}"
    );
}

#[test]
fn info_of_a_deck_counts_slides_and_of_a_workbook_reads_its_paper() {
    let info = open(&synth::pptx(5), "d.pptx").info().unwrap();
    assert_eq!((info.pages, info.pages_stored), (Some(5), false));
    assert_eq!(info.page_size_pt, Some((960.0, 540.0)));

    let book = synth::xlsx_rows(20);
    let info = open(&book, "b.xlsx").info().unwrap();
    // No page setup: A4 portrait, as printing does.
    let (w, h) = info.page_size_pt.unwrap();
    assert!(
        (w - 595.3).abs() < 0.1 && (h - 841.9).abs() < 0.1,
        "{w}x{h}"
    );
    let landscape = edit_part(&book, "xl/worksheets/sheet1.xml", |x| {
        x.replace(
            "</worksheet>",
            r#"<pageSetup paperSize="1" orientation="landscape"/></worksheet>"#,
        )
    });
    let info = open(&landscape, "b.xlsx").info().unwrap();
    assert_eq!(info.page_size_pt, Some((792.0, 612.0)));
}

#[test]
fn info_honours_cancel_and_the_depth_cap() {
    let bytes = with_props(&synth::docx(2, None));
    let token = Cancel::new();
    token.cancel();
    let mut doc = open(&bytes, "r.docx");
    doc.set_cancel(Some(&token));
    assert_eq!(doc.info(), Err(Error::Cancelled));
    doc.set_cancel(None);
    assert!(doc.info().is_ok());
    let deep = edit_part(&bytes, "docProps/core.xml", |x| {
        x.replace(
            "<dc:subject>",
            &format!("{}<dc:subject>", "<x>".repeat(300) + &"</x>".repeat(300)),
        )
    });
    assert_eq!(
        open(&deep, "r.docx").info(),
        Err(Error::TooLarge(Limit::XmlDepth))
    );
}

#[test]
fn render_page_never_returns_the_embedded_thumbnail() {
    let bytes = synth::docx(2, Some(&synth::png(512, 384)));
    let mut doc = open(&bytes, "x.docx");
    assert_eq!(doc.thumbnail(256).unwrap().source, ThumbSource::Embedded);
    let page = doc.render_page(0, 256).unwrap();
    assert_eq!(page.source, ThumbSource::Rendered);
    assert_eq!(page.height, 256, "Letter is portrait");
}

// The tests below draw text: they need a face.
#[cfg(feature = "fallback-fonts")]
#[test]
fn render_page_draws_a_chosen_slide() {
    let mut doc = open(&synth::pptx(5), "d.pptx");
    let first = doc.render_page(0, 320).unwrap();
    let third = doc.render_page(2, 320).unwrap();
    assert_eq!((third.width, third.height), (320, 180));
    assert_eq!(third.source, ThumbSource::Rendered);
    assert_ne!(first.rgba, third.rgba, "slide 3 differs from slide 1");
    assert_eq!(doc.render_page(5, 320), Err(Error::OutOfRange));
    assert_eq!(doc.render_page(4, 320).map(|t| t.width), Ok(320));
}

#[cfg(feature = "fallback-fonts")]
#[test]
fn render_page_lays_out_a_word_document_only_up_to_the_page() {
    let mut doc = open(&synth::docx(40, None), "long.docx");
    let second = doc.render_page(1, 200).unwrap();
    match &doc.laid {
        render::Laid::Word(d, complete, _) => {
            assert_eq!(d.pages.len(), 2);
            assert!(!complete);
        }
        _ => panic!("laid out as Word"),
    }
    let first = doc.render_page(0, 200).unwrap();
    assert_ne!(first.rgba, second.rgba);
    assert!(second.rgba.chunks(4).any(|p| p[0] < 128), "text was drawn");
}

#[cfg(feature = "fallback-fonts")]
#[test]
fn render_page_of_a_three_page_document_and_out_of_range() {
    let mut doc = open(&synth::docx(3, None), "r.docx");
    let n = doc.page_count().unwrap();
    assert!(n >= 3, "{n} pages");
    let page = doc.render_page(1, 256).unwrap();
    assert_eq!(page.rgba.len(), (page.width * page.height * 4) as usize);
    assert_eq!(doc.render_page(n, 256), Err(Error::OutOfRange));
    assert_eq!(doc.render_page(usize::MAX, 256), Err(Error::OutOfRange));
    // Past `max_pages` of a longer document: over the limit, not out of range.
    let two = Limits::default().with_max_pages(2);
    let mut capped = Document::open(&synth::docx(3, None), Some("r.docx"), &two).unwrap();
    assert!(capped.render_page(1, 64).is_ok());
    assert_eq!(
        capped.render_page(2, 64),
        Err(Error::TooLarge(Limit::Pages))
    );
    // A fresh document finds the end without a page count first.
    let mut fresh = open(&synth::docx(3, None), "r.docx");
    assert_eq!(fresh.render_page(n, 256), Err(Error::OutOfRange));
    assert_eq!(fresh.render_page(n - 1, 256).map(|t| t.height), Ok(256));
}

#[cfg(feature = "fallback-fonts")]
#[test]
fn render_page_of_a_workbook_prints_its_first_sheet_in_full() {
    let bytes = synth::xlsx_rows(400);
    // A one-cell thumbnail cap leaves render_page alone.
    let limits = Limits::default().with_max_thumb_cells(1);
    let mut doc = Document::open(&bytes, Some("b.xlsx"), &limits).unwrap();
    let p1 = doc.render_page(1, 256).unwrap();
    assert!(p1.rgba.chunks(4).any(|p| p[0] < 128), "page 2 has cells");
    assert_eq!(doc.render_page(10_000, 256), Err(Error::OutOfRange));
}

#[cfg(feature = "fallback-fonts")]
#[test]
fn render_page_honours_cancel_and_max_pixels() {
    let bytes = synth::docx(3, None);
    let token = Cancel::new();
    token.cancel();
    let mut doc = open(&bytes, "r.docx");
    doc.set_cancel(Some(&token));
    assert_eq!(doc.render_page(1, 256), Err(Error::Cancelled));
    doc.set_cancel(None);
    assert!(doc.render_page(1, 256).is_ok(), "usable after a cancel");
    let small = Limits::default().with_max_pixels(100 * 100);
    let mut doc = Document::open(&bytes, Some("r.docx"), &small).unwrap();
    let t = doc.render_page(1, 4096).unwrap();
    assert!(u64::from(t.width) * u64::from(t.height) <= 100 * 100);
}

#[cfg(feature = "fallback-fonts")]
#[test]
fn an_all_white_page_renders() {
    // Page 2 holds an empty paragraph after a page break.
    let blank = edit_part(&synth::docx(1, None), "word/document.xml", |x| {
        let start = x.find("<w:body>").unwrap() + "<w:body>".len();
        let end = x.find("<w:sectPr>").unwrap();
        format!(
            "{}{}{}",
            &x[..start],
            r#"<w:p><w:r><w:t>One</w:t></w:r><w:r><w:br w:type="page"/></w:r></w:p><w:p/>"#,
            &x[end..]
        )
    });
    let mut doc = open(&blank, "b.docx");
    assert_eq!(doc.page_count(), Ok(2));
    let t = doc.render_page(1, 128).unwrap();
    assert!(t.rgba.iter().all(|&c| c == 255), "a white page");
    assert_eq!(doc.render_page(2, 128), Err(Error::OutOfRange));
}

#[test]
fn without_fonts_only_a_blank_page_zero_renders() {
    let fonts = std::sync::Arc::new(FontLibrary::new());
    let bytes = synth::pptx(3);
    let mut doc =
        Document::open_with_fonts(&bytes, Some("d.pptx"), &Limits::default(), fonts).unwrap();
    let t = doc.render_page(0, 64).unwrap();
    assert!(t.rgba.iter().all(|&c| c == 255));
    assert_eq!(doc.render_page(1, 64), Err(Error::OutOfRange));
    assert!(doc.simplified());
}

#[cfg(feature = "legacy")]
#[test]
fn info_of_binary_files_reads_their_converted_twins() {
    let doc = crate::doc::test_writer::sample(crate::doc::test_writer::Pieces::Unicode);
    let info = open(&doc, "a.doc").info().unwrap();
    assert!(!info.pages_stored);
    assert!(info.page_size_pt.is_some());
    let deck = crate::ppt::test_writer::sample(false);
    let mut deck = open(&deck, "a.ppt");
    let n = deck.page_count().unwrap();
    let info = deck.info().unwrap();
    assert_eq!((info.pages, info.pages_stored), (Some(n), false));
    assert!(info.page_size_pt.is_some());
}
