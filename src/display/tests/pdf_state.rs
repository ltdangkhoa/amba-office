//! PDF output, part two: state operators, opacity, images, refusal of invalid lists,
//! determinism, missing faces, external tools and the ignored release bench.
//!
//! `cargo test --release -p amba-office display_pdf_bench -- --ignored --nocapture`

use std::time::Instant;

use unicode_normalization::UnicodeNormalization;

use super::pdf::*;
use super::*;
use crate::display::pdf::{render_pdf, PdfOptions};
use crate::location::Location;
use crate::text::{Align, ParagraphProps};

#[test]
fn clips_transforms_and_strokes_write_balanced_operators() {
    let mut b = DisplayListBuilder::new(200.0, 200.0);
    b.push_clip_rect(Rect::new(10.0, 10.0, 180.0, 180.0));
    b.push_transform(Affine::translate(100.0, 100.0).then_after(Affine::rotate(30.0)));
    b.push_clip_path(
        Path::ellipse(Rect::new(-50.0, -30.0, 100.0, 60.0)),
        FillRule::EvenOdd,
    );
    b.fill_path(
        Path::new()
            .move_to(-40.0, 0.0)
            .quad_to(0.0, -40.0, 40.0, 0.0)
            .cubic_to(30.0, 20.0, -30.0, 20.0, -40.0, 0.0)
            .close(),
        FillRule::NonZero,
        Rgba::rgb(0, 112, 192),
    );
    let stroke = Stroke {
        cap: LineCap::Round,
        join: LineJoin::Bevel,
        miter_limit: 3.0,
        ..Stroke::new(2.0).with_dash(vec![3.0, 2.0, 1.0], 1.0)
    };
    b.stroke_path(
        Path::new()
            .move_to(-40.0, 10.0)
            .line_to(40.0, 10.0)
            .line_to(40.0, 20.0),
        stroke,
        Rgba::BLACK,
    );
    b.pop();
    b.stroke_rect(
        Rect::new(-20.0, -20.0, 40.0, 40.0),
        Stroke::new(1.0),
        Rgba::rgb(255, 0, 0),
    );
    b.pop();
    b.pop();
    b.region(Rect::new(0.0, 0.0, 50.0, 50.0), Location::Page { index: 0 });
    let list = b.finish();
    let doc = load(&pdf(&[&list]));
    let content = content_of(&doc, page_ids(&doc)[0]);
    assert!(balanced(&content), "{content}");
    assert_eq!(content.matches("q\n").count(), 3);
    assert!(content.starts_with("1 0 0 -1 0 200 cm\n"));
    assert!(content.contains("10 10 180 180 re W n"));
    assert!(content.contains("W* n"));
    assert!(
        content.contains("0.866 0.5 -0.5 0.866 100 100 cm"),
        "{content}"
    );
    // The quadratic curve is raised to a cubic; the subpath is closed.
    assert_eq!(content.matches(" c\n").count(), 2 + 4, "{content}");
    assert!(content.contains("h\nf\n"));
    // Stroke parameters: width, round cap, bevel join, miter limit, dash (odd list doubled).
    for op in ["2 w", "1 J", "2 j", "3 M", "[3 2 1 3 2 1] 1 d", "re S"] {
        assert!(content.contains(op), "{op} missing in {content}");
    }
    // The hit region draws nothing: no rectangle at its place.
    assert!(!content.contains("0 0 50 50 re"));
}

#[test]
fn opacity_uses_an_ext_gstate_and_a_transparency_group() {
    let mut b = DisplayListBuilder::new(100.0, 100.0);
    b.push_opacity(0.5);
    b.fill_rect(Rect::new(10.0, 10.0, 50.0, 50.0), Rgba::rgb(255, 0, 0));
    b.fill_rect(Rect::new(30.0, 30.0, 50.0, 50.0), Rgba::rgb(0, 0, 255));
    b.pop();
    b.fill_rect(Rect::new(0.0, 0.0, 10.0, 10.0), Rgba(0x00FF_0080));
    b.push_opacity(0.3);
    b.pop(); // empty: nothing written
    let list = b.finish();
    let doc = load(&pdf(&[&list]));
    let page = page_ids(&doc)[0];
    let content = content_of(&doc, page);
    assert!(content.contains("/Fm0 Do"));
    assert!(!content.contains("/Fm1"));
    assert!(balanced(&content));
    let res = doc
        .get_dictionary(
            doc.get_dictionary(page)
                .unwrap()
                .get(b"Resources")
                .unwrap()
                .as_reference()
                .unwrap(),
        )
        .unwrap();
    let gs = res.get(b"ExtGState").unwrap().as_dict().unwrap();
    let alphas: Vec<f32> = gs
        .iter()
        .map(|(_, d)| d.as_dict().unwrap().get(b"ca").unwrap().as_float().unwrap())
        .collect();
    assert!(alphas.iter().any(|a| (a - 0.5).abs() < 1e-4), "{alphas:?}");
    assert!(
        alphas.iter().any(|a| (a - 128.0 / 255.0).abs() < 1e-3),
        "{alphas:?}"
    );
    let xo = res.get(b"XObject").unwrap().as_dict().unwrap();
    let form = doc
        .get_object(xo.get(b"Fm0").unwrap().as_reference().unwrap())
        .unwrap()
        .as_stream()
        .unwrap();
    let group = form.dict.get(b"Group").unwrap().as_dict().unwrap();
    assert_eq!(group.get(b"S").unwrap().as_name().unwrap(), b"Transparency");
    let inner = String::from_utf8(form.get_plain_content().unwrap()).unwrap();
    assert_eq!(inner.matches("re f").count(), 2);
}

pub(super) fn test_png(w: u32, h: u32) -> Vec<u8> {
    let mut pm = tiny_skia::Pixmap::new(w, h).unwrap();
    for (i, px) in pm.pixels_mut().iter_mut().enumerate() {
        let a = if i % 2 == 0 { 255 } else { 128 };
        *px = tiny_skia::ColorU8::from_rgba((i * 40) as u8, 100, 200, a).premultiply();
    }
    pm.encode_png().unwrap()
}

#[test]
fn images_are_embedded_once_with_alpha_and_crop() {
    let png = test_png(4, 2);
    let page = |crop| {
        let mut b = DisplayListBuilder::new(100.0, 100.0);
        let id = b.image("image/png", &png);
        b.draw_image(id, Rect::new(10.0, 20.0, 40.0, 30.0), crop);
        let jpeg = b.image("image/jpeg", b"not decoded");
        b.draw_image(jpeg, Rect::new(0.0, 0.0, 5.0, 5.0), None);
        b.finish()
    };
    let cropped = page(Some(Rect::new(0.25, 0.0, 0.5, 1.0)));
    let whole = page(None);
    let doc = load(&pdf(&[&cropped, &whole]));
    let pages = page_ids(&doc);
    let c0 = content_of(&doc, pages[0]);
    // Crop: clipped to the destination, the full image scaled 2× wider and shifted left.
    assert!(
        c0.contains("10 20 40 30 re W n\n80 0 0 -30 -10 50 cm\n/Im0 Do"),
        "{c0}"
    );
    let c1 = content_of(&doc, pages[1]);
    assert!(
        c1.contains("40 0 0 -30 10 50 cm\n/Im0 Do") && !c1.contains("re W n"),
        "{c1}"
    );
    assert!(!c0.contains("/Im1"), "JPEG is skipped, as in the raster");
    let images: Vec<&lopdf::Stream> = doc
        .objects
        .values()
        .filter_map(|o| o.as_stream().ok())
        .filter(|s| s.dict.get(b"Subtype").ok().and_then(|v| v.as_name().ok()) == Some(b"Image"))
        .collect();
    // One RGB image and its alpha soft mask, shared by both pages.
    assert_eq!(images.len(), 2);
    let rgb = images
        .iter()
        .find(|s| s.dict.get(b"SMask").is_ok())
        .unwrap();
    assert_eq!(rgb.dict.get(b"Width").unwrap().as_i64().unwrap(), 4);
    assert_eq!(rgb.dict.get(b"Height").unwrap().as_i64().unwrap(), 2);
    assert_eq!(rgb.get_plain_content().unwrap().len(), 4 * 2 * 3);
    let mask = doc
        .get_object(rgb.dict.get(b"SMask").unwrap().as_reference().unwrap())
        .unwrap()
        .as_stream()
        .unwrap();
    assert_eq!(
        mask.get_plain_content().unwrap(),
        vec![255, 128, 255, 128, 255, 128, 255, 128]
    );
}

#[test]
fn invalid_lists_and_empty_documents_are_refused() {
    let ok = DisplayListBuilder::new(10.0, 10.0).finish();
    let mut bad = ok.clone();
    bad.items.push(Item::Pop);
    match render_pdf(&[&ok, &bad], &lib(), &PdfOptions::default()) {
        Err(DisplayError::Invalid(m)) => assert!(m.starts_with("page 2:"), "{m}"),
        r => panic!("expected Invalid, got {r:?}"),
    }
    let mut nan = ok.clone();
    nan.items.push(Item::FillRect {
        rect: Rect::new(f32::NAN, 0.0, 1.0, 1.0),
        color: Rgba::BLACK,
    });
    assert!(matches!(
        render_pdf(&[&nan], &lib(), &PdfOptions::default()),
        Err(DisplayError::Invalid(_))
    ));
    assert!(matches!(
        render_pdf(&[], &lib(), &PdfOptions::default()),
        Err(DisplayError::Invalid(_))
    ));
}

#[test]
fn same_input_gives_same_bytes_and_dates_only_on_request() {
    let list = paragraph_page(
        VI,
        ParagraphProps {
            align: Align::Justify,
            ..ParagraphProps::default()
        },
        250.0,
    );
    let options = PdfOptions::default()
        .with_title("Báo cáo năm")
        .with_lang("vi")
        .with_creator("test");
    let a = render_pdf(&[&list, &list], &lib(), &options).unwrap();
    let b = render_pdf(&[&list, &list], &lib(), &options).unwrap();
    assert_eq!(a, b);
    assert!(!String::from_utf8_lossy(&a).contains("CreationDate"));

    let date = chrono::DateTime::parse_from_rfc3339("2026-11-08T09:30:00Z")
        .unwrap()
        .with_timezone(&chrono::Utc);
    let dated = render_pdf(&[&list], &lib(), &options.clone().with_creation_date(date)).unwrap();
    let doc = load(&dated);
    let info = doc
        .get_dictionary(doc.trailer.get(b"Info").unwrap().as_reference().unwrap())
        .unwrap();
    assert_eq!(
        info.get(b"CreationDate").unwrap().as_str().unwrap(),
        b"D:20261108093000Z"
    );
    assert_eq!(
        info.get(b"Producer").unwrap().as_str().unwrap(),
        b"AMBA Office"
    );
    let title = info.get(b"Title").unwrap().as_str().unwrap();
    assert_eq!(
        lopdf::decode_text_string(info.get(b"Title").unwrap()).unwrap(),
        "Báo cáo năm",
        "{title:?}"
    );
    let catalog = doc.catalog().unwrap();
    assert_eq!(catalog.get(b"Lang").unwrap().as_str().unwrap(), b"vi");
}

#[test]
fn missing_faces_and_bad_glyph_ids_are_skipped() {
    let mut b = DisplayListBuilder::new(100.0, 40.0);
    let missing = b.font(&ResolvedFont {
        face: FaceId(99),
        ..noto(false)
    });
    let present = b.font(&noto(false));
    for (font, id) in [(missing, 5u16), (present, 60_000)] {
        b.glyph_run(GlyphRun {
            font,
            size: 10.0,
            color: Rgba::BLACK,
            x: 5.0,
            y: 20.0,
            letter_spacing: 0.0,
            text: "x".into(),
            glyphs: vec![RunGlyph { id, x: 0.0, y: 0.0 }],
        });
    }
    let list = b.finish();
    let doc = load(&pdf(&[&list]));
    assert!(!content_of(&doc, page_ids(&doc)[0]).contains("BT"));
}

/// Checks with `qpdf` and `pdftotext` when they are installed; skips otherwise.
#[test]
fn external_tools_accept_the_output_when_installed() {
    let have = |tool: &str| {
        std::process::Command::new(tool)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    };
    let (qpdf, pdftotext) = (have("qpdf"), have("pdftotext"));
    if !qpdf && !pdftotext {
        eprintln!("qpdf and pdftotext not installed; skipped");
        return;
    }
    let list = paragraph_page(
        VI,
        ParagraphProps {
            align: Align::Justify,
            ..ParagraphProps::default()
        },
        260.0,
    );
    let dir = std::env::temp_dir().join(format!("amba-office-pdf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("vi.pdf");
    std::fs::write(&path, pdf(&[&list])).unwrap();
    if qpdf {
        let out = std::process::Command::new("qpdf")
            .arg("--check")
            .arg(&path)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
    }
    if pdftotext {
        let out = std::process::Command::new("pdftotext")
            .arg("-raw")
            .arg(&path)
            .arg("-")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        let squash = |s: &str| s.nfc().filter(|c| !c.is_whitespace()).collect::<String>();
        assert_eq!(squash(&text), squash(VI));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// One A4 page of justified Vietnamese (as the display list bench), then 100 such pages.
#[test]
#[ignore]
fn display_pdf_bench() {
    let list = super::bench::a4_page();
    let fonts = lib();
    let options = PdfOptions::default();
    let t = Instant::now();
    let one = render_pdf(&[&list], &fonts, &options).unwrap();
    let first = t.elapsed();
    let n = 10;
    let t = Instant::now();
    for _ in 0..n {
        std::hint::black_box(render_pdf(&[&list], &fonts, &options).unwrap());
    }
    let page = t.elapsed() / n;
    let pages: Vec<&DisplayList> = (0..100).map(|_| &list).collect();
    let t = Instant::now();
    let hundred = render_pdf(&pages, &fonts, &options).unwrap();
    let many = t.elapsed();
    let bold = {
        let mut l = list.clone();
        l.fonts[0] = noto(true);
        l
    };
    let t = Instant::now();
    let bold_pdf = render_pdf(&[&bold], &fonts, &options).unwrap();
    let bold_t = t.elapsed();
    eprintln!(
        "display pdf bench: A4 justified Vietnamese page {} bytes, first {first:.2?}, then {page:.2?}; \
         100 pages {} bytes in {many:.2?}; bold (wght 700 instance) page {} bytes in {bold_t:.2?}",
        one.len(),
        hundred.len(),
        bold_pdf.len()
    );
}
