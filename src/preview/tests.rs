//! Tests of the preview API on synthetic files.

use std::sync::Arc;
#[cfg(feature = "fallback-fonts")]
use std::time::{Duration, Instant};

use super::synth;
use super::*;

fn open(bytes: &[u8], name: &str) -> Document {
    Document::open(bytes, Some(name), &Limits::default()).expect("opens")
}

fn assert_send_sync<T: Send + Sync>() {}

#[test]
fn the_shared_types_cross_threads() {
    assert_send_sync::<FontLibrary>();
    assert_send_sync::<Arc<FontLibrary>>();
    assert_send_sync::<Limits>();
    assert_send_sync::<Thumbnail>();
    fn send<T: Send>() {}
    send::<Document>();
}

// Asserts on drawn text: needs a face.
#[cfg(feature = "fallback-fonts")]
#[test]
fn word_document_thumbnail_page_count_and_pdf() {
    let bytes = synth::docx(4, None);
    let mut doc = open(&bytes, "report.docx");
    assert_eq!(doc.format(), Format::Docx);
    let t = doc.thumbnail(256).unwrap();
    assert_eq!(t.source, ThumbSource::Rendered);
    assert_eq!(t.height, 256, "Letter is portrait");
    assert!((195..=200).contains(&t.width), "{}", t.width);
    assert_eq!(t.rgba.len(), (t.width * t.height * 4) as usize);
    // Not a white page: text was drawn.
    assert!(t.rgba.chunks(4).any(|p| p[0] < 128));
    let n = doc.page_count().unwrap();
    assert!((3..=8).contains(&n), "{n} pages");
    #[cfg(feature = "pdf")]
    {
        let pdf = doc.to_pdf(Some(0..2)).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(doc.to_pdf(Some(50..60)) == Err(Error::OutOfRange));
        assert!(doc.to_pdf(None).unwrap().len() > pdf.len());
    }
    assert!(!doc.simplified());
    let png = t.to_png().unwrap();
    assert!(png.starts_with(b"\x89PNG"));
}

// Asserts on drawn text: needs a face.
#[cfg(feature = "fallback-fonts")]
#[test]
fn a_thumbnail_lays_out_only_the_first_page() {
    let bytes = synth::docx(40, None);
    let mut doc = open(&bytes, "long.docx");
    doc.thumbnail(128).unwrap();
    match &doc.laid {
        render::Laid::Word(d, complete, _) => {
            assert_eq!(d.pages.len(), 1);
            assert!(!complete);
        }
        _ => panic!("laid out as Word"),
    }
}

#[test]
fn the_embedded_thumbnail_comes_first_when_big_enough() {
    let bytes = synth::docx(2, Some(&synth::png(512, 384)));
    let mut doc = open(&bytes, "x.docx");
    let t = doc.thumbnail(256).unwrap();
    assert_eq!(t.source, ThumbSource::Embedded);
    assert_eq!((t.width, t.height), (256, 192));
    // Never scaled up: a 1024 request gets the 512 picture.
    let t = doc.thumbnail(1024).unwrap();
    assert_eq!(
        (t.source, t.width, t.height),
        (ThumbSource::Embedded, 512, 384)
    );
    // Too small for the request: drawn instead.
    let small = synth::docx(2, Some(&synth::png(120, 90)));
    let t = open(&small, "x.docx").thumbnail(256).unwrap();
    assert_eq!(t.source, ThumbSource::Rendered);
    // A small request accepts a small picture.
    let t = open(&small, "x.docx").thumbnail(96).unwrap();
    assert_eq!((t.source, t.width), (ThumbSource::Embedded, 96));
}

// Asserts on drawn text: needs a face.
#[cfg(feature = "fallback-fonts")]
#[test]
fn deck_slides_are_counted_without_drawing() {
    let bytes = synth::pptx(3);
    let mut doc = open(&bytes, "deck.pptx");
    assert_eq!(doc.format(), Format::Pptx);
    assert_eq!(doc.page_count().unwrap(), 3);
    assert!(matches!(doc.laid, render::Laid::None));
    let t = doc.thumbnail(320).unwrap();
    assert_eq!((t.width, t.height), (320, 180));
    // The blue box is drawn.
    assert!(t.rgba.chunks(4).any(|p| p[2] > 150 && p[0] < 80));
    #[cfg(feature = "pdf")]
    assert!(doc.to_pdf(Some(1..3)).unwrap().starts_with(b"%PDF-"));
}

#[test]
fn an_empty_deck_has_a_blank_slide() {
    let mut doc = open(&synth::pptx(0), "empty.pptx");
    assert_eq!(doc.page_count().unwrap(), 0);
    let t = doc.thumbnail(64).unwrap();
    assert_eq!((t.width, t.height), (64, 36));
}

// Asserts on drawn text: needs a face.
#[cfg(feature = "fallback-fonts")]
#[test]
fn workbook_first_sheet_prints() {
    let bytes = synth::xlsx_rows(300);
    let mut doc = open(&bytes, "book.xlsx");
    assert_eq!(doc.format(), Format::Xlsx);
    assert_eq!(doc.page_count().unwrap(), 1, "one sheet");
    let t = doc.thumbnail(256).unwrap();
    assert_eq!(t.source, ThumbSource::Rendered);
    assert!(t.rgba.chunks(4).any(|p| p[0] < 128), "cells drawn");
    #[cfg(feature = "pdf")]
    assert!(doc.to_pdf(Some(0..2)).unwrap().starts_with(b"%PDF-"));
}

#[test]
fn content_decides_the_format() {
    let docx = synth::docx(1, None);
    assert_eq!(sniff(&docx, Some("a.xlsx")), Some(Format::Docx));
    assert_eq!(open(&docx, "a.xlsx").format(), Format::Docx);
    assert_eq!(sniff(&synth::pptx(1), None), Some(Format::Pptx));
    assert_eq!(
        sniff(&synth::xlsx_rows(3), Some("x.bin")),
        Some(Format::Xlsx)
    );
    assert_eq!(sniff(b"", Some("a.docx")), None);
    let e = Document::open(b"hello", Some("a.docx"), &Limits::default()).unwrap_err();
    assert!(matches!(e, Error::Corrupt(_)), "{e:?}");
    let e = Document::open(b"hello", Some("a.txt"), &Limits::default()).unwrap_err();
    assert_eq!(e, Error::Unsupported(Format::Unknown));
}

// Asserts on drawn text: needs a face.
#[cfg(feature = "fallback-fonts")]
#[test]
fn limits_refuse_before_work() {
    let bytes = synth::docx(10, None);
    let tiny = Limits::default().with_max_input_bytes(100);
    assert_eq!(
        Document::open(&bytes, None, &tiny).unwrap_err(),
        Error::TooLarge(Limit::InputBytes)
    );
    let few = Limits::default().with_max_pages(2);
    let mut doc = Document::open(&bytes, None, &few).unwrap();
    assert_eq!(doc.page_count(), Err(Error::TooLarge(Limit::Pages)));
    // The thumbnail still works within the page cap.
    assert!(doc.thumbnail(64).is_ok());
    let px = Limits::default().with_max_pixels(64 * 64);
    let mut doc = Document::open(&bytes, None, &px).unwrap();
    let t = doc.thumbnail(1000).unwrap();
    assert!(
        u64::from(t.width) * u64::from(t.height) <= 64 * 64,
        "{}x{}",
        t.width,
        t.height
    );
}

// Asserts on drawn text: needs a face.
#[cfg(feature = "fallback-fonts")]
#[test]
fn a_passed_deadline_times_out_without_a_result() {
    let bytes = synth::docx(30, None);
    let past = Limits::default().with_deadline(Some(Instant::now()));
    assert_eq!(
        Document::open(&bytes, None, &past).unwrap_err(),
        Error::Timeout
    );
    // A deadline that passes during the layout of every page.
    let soon = Limits::default().with_timeout(Duration::from_millis(5));
    let mut doc = Document::open(&bytes, None, &Limits::default()).unwrap();
    doc.limits = soon;
    let t = Instant::now();
    assert_eq!(doc.page_count(), Err(Error::Timeout));
    assert!(t.elapsed() < Duration::from_secs(5));
    // Outside a preview call the guard is off.
    assert!(!guard::expired());
}

#[test]
fn without_fonts_pages_render_blank() {
    let bytes = synth::docx(2, None);
    let empty = Arc::new(FontLibrary::new());
    let mut doc = Document::open_with_fonts(&bytes, None, &Limits::default(), empty).unwrap();
    assert!(doc.simplified());
    let t = doc.thumbnail(100).unwrap();
    assert_eq!(t.height, 100);
    assert!(t.rgba.iter().all(|&b| b == 255), "white");
    #[cfg(feature = "pdf")]
    assert!(doc.to_pdf(None).unwrap().starts_with(b"%PDF-"));
    let mut deck = Document::open_with_fonts(
        &synth::pptx(2),
        None,
        &Limits::default(),
        Arc::new(FontLibrary::new()),
    )
    .unwrap();
    assert_eq!(deck.thumbnail(64).unwrap().width, 64);
}

#[test]
fn caller_fonts_are_shared() {
    #[allow(unused_mut)]
    let mut lib = FontLibrary::new();
    #[cfg(feature = "fallback-fonts")]
    lib.add_font_data(crate::fonts::NOTO_SANS_TTF.to_vec());
    let lib = Arc::new(lib);
    let bytes = synth::docx(1, None);
    for _ in 0..2 {
        let mut doc =
            Document::open_with_fonts(&bytes, None, &Limits::default(), lib.clone()).unwrap();
        assert!(doc.thumbnail(64).is_ok());
    }
    assert!(Arc::strong_count(&lib) == 1);
}

#[test]
fn an_encrypted_package_is_refused() {
    let mut w = crate::cfb::Writer::new();
    w.stream("EncryptionInfo", vec![4, 0, 4, 0, 0x40, 0, 0, 0]);
    w.stream("EncryptedPackage", vec![0; 64]);
    let bytes = w.finish().unwrap();
    assert_eq!(sniff(&bytes, Some("secret.xlsx")), Some(Format::Xlsx));
    assert_eq!(sniff(&bytes, None), None);
    assert_eq!(
        Document::open(&bytes, Some("secret.xlsx"), &Limits::default()).unwrap_err(),
        Error::Encrypted
    );
}

/// An encrypted package made without this crate (`encrypted/vectors/make.py`).
#[cfg(feature = "encryption")]
#[test]
fn an_encrypted_package_opens_with_its_password() {
    use crate::encrypted::test_support::{file, PASSWORD, SHA512, STANDARD};
    let open = |bytes: &[u8], password: &str, limits: &Limits| {
        Document::open_with_password(bytes, None, password, limits, bundled_fonts())
    };
    let limits = Limits::default();
    for (vector, format) in [(SHA512, Format::Docx), (STANDARD, Format::Xlsx)] {
        let bytes = file(vector);
        let mut doc = open(&bytes, PASSWORD, &limits).unwrap();
        assert_eq!(doc.format(), format);
        assert!(doc.thumbnail(64).is_ok());
        assert_eq!(open(&bytes, "x", &limits).err(), Some(Error::WrongPassword));
        let closed = Document::open(&bytes, None, &limits);
        assert_eq!(closed.err(), Some(Error::Encrypted));
    }
    let bytes = file(SHA512);
    let few = Limits::default().with_max_spin_count(99_999);
    let refused = open(&bytes, PASSWORD, &few).err();
    assert_eq!(refused, Some(Error::TooLarge(Limit::Encryption)));
    let late = Limits::default().with_deadline(Some(Instant::now()));
    assert_eq!(open(&bytes, PASSWORD, &late).err(), Some(Error::Timeout));

    // The package goes through the limits of any other.
    let mut limits = Limits::default();
    limits.zip = limits.zip.with_max_parts(2);
    let refused = open(&bytes, PASSWORD, &limits).err();
    assert_eq!(refused, Some(Error::TooLarge(Limit::Package)));

    // A password for a file that has none does no harm.
    let plain = crate::docx::neutral::template_bytes().unwrap();
    assert!(open(&plain, PASSWORD, &Limits::default()).is_ok());
}

#[cfg(feature = "legacy")]
#[test]
fn a_protected_binary_file_opens_with_its_password() {
    use crate::offcrypto::{lock_new, Method};
    let plain = crate::xls::test_writer::sample_book();
    let bytes = lock_new(&plain, Method::CryptoApi, "tổng").unwrap();
    let open = |password: &str| {
        let limits = Limits::default();
        Document::open_with_password(&bytes, None, password, &limits, bundled_fonts())
    };
    assert_eq!(open("tổng").unwrap().format(), Format::Xls);
    assert_eq!(open("x").err(), Some(Error::WrongPassword));
}

#[cfg(feature = "legacy")]
#[test]
fn binary_files_preview_through_their_twin() {
    use crate::xls::test_writer::{number, ole, sheet, standard_globals, stream};
    let book = ole(
        &stream(
            &standard_globals(),
            &[sheet(
                "Data",
                vec![number(0, 0, 15, 1.0), number(1, 0, 15, 2.0)],
            )],
        ),
        "Workbook",
        &[],
    );
    let doc_bytes = crate::doc::test_writer::sample(crate::doc::test_writer::Pieces::Unicode);
    let deck = crate::ppt::test_writer::sample(false);
    for (bytes, format) in [
        (book, Format::Xls),
        (doc_bytes, Format::Doc),
        (deck, Format::Ppt),
    ] {
        assert_eq!(sniff(&bytes, None), Some(format));
        let mut doc = Document::open(&bytes, None, &Limits::default()).unwrap();
        assert_eq!(doc.format(), format);
        let t = doc.thumbnail(128).unwrap();
        assert_eq!(t.source, ThumbSource::Rendered);
        assert!(doc.page_count().unwrap() >= 1);
    }
    // RC4-protected: refused, no password tried.
    let plain = crate::doc::test_writer::sample(crate::doc::test_writer::Pieces::Unicode);
    let locked = crate::offcrypto::lock_new(&plain, crate::offcrypto::Method::Rc4, "pw").unwrap();
    assert_eq!(
        Document::open(&locked, Some("a.doc"), &Limits::default()).unwrap_err(),
        Error::Encrypted
    );
}

#[cfg(not(feature = "legacy"))]
#[test]
fn binary_files_need_the_legacy_feature() {
    let mut w = crate::cfb::Writer::new();
    w.stream("WordDocument", vec![0; 512]);
    let bytes = w.finish().unwrap();
    assert_eq!(
        Document::open(&bytes, None, &Limits::default()).unwrap_err(),
        Error::Unsupported(Format::Doc)
    );
}
