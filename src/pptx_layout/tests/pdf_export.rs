//! Slides → PDF (TASK-865): page count and sizes, hidden slides, notes pages, text, charts.

use lopdf::Document;
use serde_json::json;

use super::super::pdf::{deck_pdf, slides_pdf, DeckPdfError, DeckPdfOptions, A4};
use super::fixture::{para, placeholder, png, shape, DeckSpec, SlideSpec};
use crate::pptx::test_support::run;
use crate::text::FontLibrary;

fn slide(title: &str, notes: Option<&str>) -> SlideSpec {
    let mut s = SlideSpec::new(placeholder(2, "title", 0, &para(title)));
    s.notes = notes.map(str::to_string);
    s
}

/// Four slides, the third hidden; slide 1 and 3 have notes.
fn deck(size: Option<(u64, u64)>) -> Vec<u8> {
    let mut hidden = slide("Trang ẩn", Some("Ghi chú ẩn"));
    hidden.attrs = r#"show="0""#.into();
    DeckSpec {
        slide_size: size,
        ..DeckSpec::default()
    }
    .with_slide(slide("Mở đầu", Some("Chào mừng quý khách")))
    .with_slide(slide("Doanh thu", None))
    .with_slide(hidden)
    .with_slide(slide("Kết luận", None))
    .bytes()
}

fn load(bytes: &[u8]) -> Document {
    assert!(bytes.starts_with(b"%PDF-"));
    Document::load_mem(bytes).expect("lopdf parses the output")
}

fn sizes(doc: &Document) -> Vec<(f32, f32)> {
    doc.get_pages()
        .values()
        .map(|id| {
            let mb = doc
                .get_dictionary(*id)
                .unwrap()
                .get(b"MediaBox")
                .unwrap()
                .as_array()
                .unwrap()
                .clone();
            let n = |o: &lopdf::Object| {
                o.as_float()
                    .or_else(|_| o.as_i64().map(|i| i as f32))
                    .unwrap()
            };
            (n(&mb[2]) - n(&mb[0]), n(&mb[3]) - n(&mb[1]))
        })
        .collect()
}

/// The page's text with every whitespace removed (extractors differ on spaces).
fn text(doc: &Document, page: u32) -> String {
    doc.extract_text(&[page])
        .unwrap()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

fn squash(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

#[test]
fn one_page_per_visible_slide_at_the_slide_size() {
    let fonts = FontLibrary::bundled();
    for (size, (w, h)) in [
        (None, (960.0, 540.0)),
        (Some((9_144_000, 6_858_000)), (720.0, 540.0)),
    ] {
        let doc = load(&deck_pdf(&deck(size), &fonts, &DeckPdfOptions::default()).unwrap());
        let s = sizes(&doc);
        assert_eq!(s.len(), 3, "the hidden slide is skipped");
        for (pw, ph) in s {
            assert!(
                (pw - w).abs() < 0.5 && (ph - h).abs() < 0.5,
                "{pw}x{ph} != {w}x{h}"
            );
        }
        assert!(
            text(&doc, 1).contains(&squash("Mở đầu")),
            "{:?}",
            text(&doc, 1)
        );
        assert!(text(&doc, 3).contains(&squash("Kết luận")));
        assert!(!(1..=3).any(|p| text(&doc, p).contains(&squash("Trang ẩn"))));
    }
}

#[test]
fn hidden_slides_on_request_and_slide_lists() {
    let fonts = FontLibrary::bundled();
    let bytes = deck(None);
    let all = DeckPdfOptions {
        include_hidden: true,
        ..DeckPdfOptions::default()
    };
    let doc = load(&deck_pdf(&bytes, &fonts, &all).unwrap());
    assert_eq!(doc.get_pages().len(), 4);
    assert!(text(&doc, 3).contains(&squash("Trang ẩn")));

    let picked = DeckPdfOptions {
        slides: Some(vec![4, 2, 3]),
        ..DeckPdfOptions::default()
    };
    let doc = load(&deck_pdf(&bytes, &fonts, &picked).unwrap());
    assert_eq!(doc.get_pages().len(), 2, "listed order, hidden 3 skipped");
    assert!(text(&doc, 1).contains(&squash("Kết luận")));
    assert!(text(&doc, 2).contains(&squash("Doanh thu")));

    let bad = DeckPdfOptions {
        slides: Some(vec![9]),
        ..DeckPdfOptions::default()
    };
    assert_eq!(
        deck_pdf(&bytes, &fonts, &bad).unwrap_err(),
        DeckPdfError::NoSuchSlide(9)
    );
    let only_hidden = DeckPdfOptions {
        slides: Some(vec![3]),
        ..DeckPdfOptions::default()
    };
    assert_eq!(
        deck_pdf(&bytes, &fonts, &only_hidden).unwrap_err(),
        DeckPdfError::NoSlides
    );
}

#[test]
fn notes_pages_are_a4_with_the_slide_and_its_notes() {
    let fonts = FontLibrary::bundled();
    let mut options = DeckPdfOptions {
        notes_pages: true,
        ..DeckPdfOptions::default()
    };
    options.pdf = options.pdf.with_title("Báo cáo quý").with_lang("vi");
    let doc = load(&deck_pdf(&deck(None), &fonts, &options).unwrap());
    let s = sizes(&doc);
    assert_eq!(s.len(), 3);
    for (w, h) in s {
        assert!((w - A4.0).abs() < 0.5 && (h - A4.1).abs() < 0.5, "{w}x{h}");
    }
    let first = text(&doc, 1);
    assert!(first.contains(&squash("Mở đầu")), "{first:?}");
    assert!(first.contains(&squash("Chào mừng quý khách")), "{first:?}");
    // Title and language in the document metadata.
    let info = doc.trailer.get(b"Info").unwrap().as_reference().unwrap();
    let info = doc.get_dictionary(info).unwrap();
    let title = info.get(b"Title").unwrap().as_str().unwrap();
    assert!(!title.is_empty());
}

#[test]
fn long_notes_continue_on_another_page() {
    let fonts = FontLibrary::bundled();
    let long: Vec<String> = (1..=80).map(|i| format!("Dòng ghi chú số {i}")).collect();
    let mut s = slide("Dài", None);
    s.notes = Some(long.join("</a:t></a:r></a:p><a:p><a:r><a:t>"));
    let bytes = DeckSpec::default().with_slide(s).bytes();
    let options = DeckPdfOptions {
        notes_pages: true,
        ..DeckPdfOptions::default()
    };
    let doc = load(&deck_pdf(&bytes, &fonts, &options).unwrap());
    assert!(doc.get_pages().len() >= 2, "{}", doc.get_pages().len());
    let last = text(&doc, doc.get_pages().len() as u32);
    assert!(last.contains(&squash("Dòng ghi chú số 80")), "{last:?}");
}

#[test]
fn a_chart_slide_is_vector_content_and_pictures_are_embedded() {
    let template = crate::pptx::neutral::template_bytes().unwrap();
    let e = run(
        &template,
        json!([
            { "op": "add_slide", "layout": "Title Only", "title": "Doanh thu" },
            { "op": "add_chart", "slide": 1, "type": "column", "title": "Theo quý", "categories": ["Q1", "Q2"], "series": [{ "name": "DT", "values": [2.1, 2.4] }] }
        ]),
    );
    let fonts = FontLibrary::bundled();
    let deck = crate::pptx_layout::layout_pptx(
        &e.bytes,
        &fonts,
        &crate::pptx_layout::SlideOptions::default(),
    )
    .unwrap();
    let last = deck.slides.len() as u32;
    let options = DeckPdfOptions {
        slides: Some(vec![last]),
        ..DeckPdfOptions::default()
    };
    let doc = load(&slides_pdf(&deck, &fonts, &options).unwrap());
    let page = *doc.get_pages().values().next().unwrap();
    let content = String::from_utf8_lossy(&doc.get_page_content(page)).into_owned();
    assert!(
        content.matches(" re").count() >= 2,
        "bars drawn as vector rectangles"
    );
    let has_image = doc.objects.values().any(|o| {
        o.as_stream()
            .is_ok_and(|s| s.dict.get(b"Subtype").and_then(|v| v.as_name()).ok() == Some(b"Image"))
    });
    assert!(!has_image, "a native chart, not a picture");
    let t = text(&doc, 1);
    assert!(t.contains("Theoquý") && t.contains("Q2"), "{t:?}");

    // A video frame: its poster picture is drawn like any picture.
    let pic = r#"<p:pic><p:nvPicPr><p:cNvPr id="5" name="Video 1"/><p:cNvPicPr/><p:nvPr><a:videoFile r:link="rIdV"/></p:nvPr></p:nvPicPr><p:blipFill><a:blip r:embed="rIdImg"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="2540000" cy="1270000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#;
    let mut s = SlideSpec::new(pic);
    s.rels.push((
        "rIdImg".into(),
        "image".into(),
        "../media/image1.png".into(),
    ));
    s.rels
        .push(("rIdV".into(), "video".into(), "../media/clip.mp4".into()));
    let bytes = DeckSpec {
        parts: vec![("ppt/media/image1.png".into(), png())],
        ..DeckSpec::default()
    }
    .with_slide(s)
    .bytes();
    let doc = load(&deck_pdf(&bytes, &fonts, &DeckPdfOptions::default()).unwrap());
    let has_image = doc.objects.values().any(|o| {
        o.as_stream()
            .is_ok_and(|s| s.dict.get(b"Subtype").and_then(|v| v.as_name()).ok() == Some(b"Image"))
    });
    assert!(has_image, "the poster frame is embedded");
}

/// A 60-slide agent deck (title, bullets, notes; a chart every fifth slide) to PDF.
/// `cargo test -p amba-office --release pdf_export_bench -- --ignored --nocapture`
#[test]
#[ignore = "timing; run by hand"]
fn pdf_export_bench() {
    let mut ops = Vec::new();
    for i in 1..=60 {
        ops.push(json!({ "op": "add_slide", "layout": "Title and Content", "title": format!("Trang {i}: kết quả kinh doanh"), "body": ["Doanh thu tăng 18% so với cùng kỳ", "Biên lợi nhuận gộp đạt 32%", "Chi phí vận hành giảm 4%"], "notes": "Nhấn mạnh biên lợi nhuận và kế hoạch quý tới" }));
        if i % 5 == 0 {
            ops.push(json!({ "op": "add_slide", "layout": "Title Only", "title": format!("Biểu đồ {i}") }));
        }
    }
    let template = crate::pptx::neutral::template_bytes().unwrap();
    let mut e = run(&template, serde_json::Value::Array(ops));
    let n = crate::pptx_layout::layout_pptx(
        &e.bytes,
        &FontLibrary::bundled(),
        &crate::pptx_layout::SlideOptions::default(),
    )
    .unwrap()
    .slides
    .len();
    let charts: Vec<_> = (1..=n).rev().step_by(6).map(|s| json!({ "op": "add_chart", "slide": s, "type": "column", "title": "Theo quý", "categories": ["Q1", "Q2", "Q3", "Q4"], "series": [{ "name": "DT", "values": [2.1, 2.4, 2.2, 2.9] }] })).collect();
    e = run(&e.bytes, serde_json::Value::Array(charts));
    let fonts = FontLibrary::bundled();
    let t = std::time::Instant::now();
    let pdf = deck_pdf(&e.bytes, &fonts, &DeckPdfOptions::default()).unwrap();
    let slides = t.elapsed();
    let t = std::time::Instant::now();
    let notes = deck_pdf(
        &e.bytes,
        &fonts,
        &DeckPdfOptions {
            notes_pages: true,
            ..DeckPdfOptions::default()
        },
    )
    .unwrap();
    println!(
        "{n} slides: {slides:?} ({} bytes); notes pages {:?} ({} bytes)",
        pdf.len(),
        t.elapsed(),
        notes.len()
    );
}

/// The PDF outline's top-level titles and their page numbers (1-based), in order (TASK-868).
fn outline_titles(doc: &lopdf::Document) -> Vec<(String, usize)> {
    let pages: Vec<lopdf::ObjectId> = doc.get_pages().values().copied().collect();
    let root = doc
        .catalog()
        .unwrap()
        .get(b"Outlines")
        .unwrap()
        .as_reference()
        .unwrap();
    let mut cur = doc
        .get_dictionary(root)
        .unwrap()
        .get(b"First")
        .ok()
        .map(|o| o.as_reference().unwrap());
    let mut out = Vec::new();
    while let Some(id) = cur {
        let d = doc.get_dictionary(id).unwrap();
        let title = lopdf::decode_text_string(d.get(b"Title").unwrap()).unwrap();
        let page = d.get(b"Dest").unwrap().as_array().unwrap()[0]
            .as_reference()
            .unwrap();
        out.push((title, pages.iter().position(|p| *p == page).unwrap() + 1));
        cur = d.get(b"Next").ok().map(|o| o.as_reference().unwrap());
    }
    out
}

#[test]
fn the_outline_has_one_entry_per_slide_by_title_or_number() {
    let fonts = FontLibrary::bundled();
    let untitled = SlideSpec::new(placeholder(3, "body", 1, &para("Chỉ có nội dung")));
    let bytes = DeckSpec::default()
        .with_slide(slide("Mở đầu", Some("Ghi chú")))
        .with_slide(untitled)
        .with_slide(slide("Kết luận", None))
        .bytes();
    let doc = load(&deck_pdf(&bytes, &fonts, &DeckPdfOptions::default()).unwrap());
    assert_eq!(
        outline_titles(&doc),
        vec![
            ("Mở đầu".to_string(), 1),
            ("Slide 2".to_string(), 2),
            ("Kết luận".to_string(), 3)
        ]
    );
    // Notes pages: the entry opens the slide's first notes page.
    let notes = DeckPdfOptions {
        notes_pages: true,
        ..DeckPdfOptions::default()
    };
    let doc = load(&deck_pdf(&bytes, &fonts, &notes).unwrap());
    assert_eq!(outline_titles(&doc).len(), 3);
    assert_eq!(outline_titles(&doc)[0].1, 1);
}

/// Slide 1: a text run with a link, a rotated text box with one (no link rectangle), and a
/// shape that is itself a link (`mailto:`), plus a link whose address is not allowed.
fn linked_deck() -> Vec<u8> {
    let run = |rid: &str, text: &str| {
        format!(
            r#"<a:r><a:rPr lang="vi-VN"><a:hlinkClick r:id="{rid}"/></a:rPr><a:t>{text}</a:t></a:r>"#
        )
    };
    let text = format!(
        "<a:p><a:r><a:rPr lang=\"vi-VN\"/><a:t>Xem </a:t></a:r>{}<a:r><a:rPr lang=\"vi-VN\"/><a:t> ngay</a:t></a:r></a:p>",
        run("rIdH1", "trang web")
    );
    let mut tree = shape(2, (100.0, 100.0, 400.0, 60.0), "", Some(("", &text)));
    let rotated = shape(
        3,
        (100.0, 300.0, 300.0, 60.0),
        "",
        Some(("", &run("rIdH1", "xoay"))),
    );
    tree += &rotated.replace("<a:xfrm>", r#"<a:xfrm rot="1800000">"#);
    let mail = shape(4, (600.0, 100.0, 120.0, 60.0), "", None);
    tree += &mail.replace(
        r#"name="Shape 4"/>"#,
        r#"name="Shape 4"><a:hlinkClick r:id="rIdH2"/></p:cNvPr>"#,
    );
    let mut s = SlideSpec::new(tree);
    s.rels = vec![
        (
            "rIdH1".into(),
            "hyperlink".into(),
            "https://example.com/bao-cao?q=1".into(),
        ),
        (
            "rIdH2".into(),
            "hyperlink".into(),
            "mailto:ke.toan@example.com".into(),
        ),
    ];
    DeckSpec::default().with_slide(s).bytes()
}

#[test]
fn slide_hyperlinks_on_runs_and_shapes_become_pdf_link_annotations() {
    let fonts = FontLibrary::bundled();
    let doc = load(&deck_pdf(&linked_deck(), &fonts, &DeckPdfOptions::default()).unwrap());
    let page = *doc.get_pages().values().next().unwrap();
    let annots = doc
        .get_dictionary(page)
        .unwrap()
        .get(b"Annots")
        .unwrap()
        .as_array()
        .unwrap()
        .clone();
    let mut found = Vec::new();
    for a in annots {
        let d = doc.get_dictionary(a.as_reference().unwrap()).unwrap();
        let uri = d.get(b"A").unwrap().as_dict().unwrap().get(b"URI").unwrap();
        let rect: Vec<f32> = d
            .get(b"Rect")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|o| {
                o.as_float()
                    .or_else(|_| o.as_i64().map(|i| i as f32))
                    .unwrap()
            })
            .collect();
        found.push((
            String::from_utf8_lossy(uri.as_str().unwrap()).into_owned(),
            rect,
        ));
    }
    assert_eq!(found.len(), 2, "the rotated box has no link: {found:?}");
    let (u, r) = &found[0];
    assert_eq!(u, "https://example.com/bao-cao?q=1");
    // The run sits inside its text box (x 100..500, y 100..160 of a 540 pt tall page), and
    // only the linked words are covered, not the whole box.
    assert!(r[0] > 100.0 && r[2] < 500.0 && r[2] - r[0] > 20.0, "{r:?}");
    assert!(
        r[1] > 540.0 - 160.0 - 1.0 && r[3] < 540.0 - 100.0 + 1.0,
        "{r:?}"
    );
    let (u, r) = &found[1];
    assert_eq!(u, "mailto:ke.toan@example.com");
    assert!(
        (r[0] - 600.0).abs() < 1.0 && (r[2] - r[0] - 120.0).abs() < 1.0,
        "{r:?}"
    );
}
