//! PDF quality (TASK-868): link annotations, internal destinations, the outline, JPEG kept as
//! DCT, compressed streams, document metadata, and exact NFC text (ToUnicode, ligatures) from
//! Markdown through the Word layout. Synthetic content and bundled fonts only.

use lopdf::{Dictionary, Document, Object, ObjectId};
use unicode_normalization::UnicodeNormalization;

use super::pdf::{extract, load, page_ids};
use super::pdf_state::test_png;
use super::*;
use crate::display::pdf::{render_pdf, PdfOptions};
use crate::markdown::{markdown_pdf, MarkdownOptions};
use crate::numfmt::Locale;
use crate::text::{layout_paragraph, Paragraph, RunStyle};

fn render(pages: &[&DisplayList], options: &PdfOptions) -> Document {
    load(&render_pdf(pages, &lib(), options).unwrap())
}

fn deref<'a>(doc: &'a Document, o: &'a Object) -> &'a Object {
    match o {
        Object::Reference(id) => doc.get_object(*id).unwrap(),
        o => o,
    }
}

fn dict<'a>(doc: &'a Document, o: &'a Object) -> &'a Dictionary {
    deref(doc, o).as_dict().unwrap()
}

/// The link annotations of a page.
fn links(doc: &Document, page: ObjectId) -> Vec<&Dictionary> {
    let page = doc.get_dictionary(page).unwrap();
    match page.get(b"Annots") {
        Ok(a) => deref(doc, a)
            .as_array()
            .unwrap()
            .iter()
            .map(|o| dict(doc, o))
            .filter(|d| d.get(b"Subtype").unwrap().as_name().unwrap() == b"Link")
            .collect(),
        Err(_) => Vec::new(),
    }
}

fn uri_of<'a>(doc: &'a Document, link: &'a Dictionary) -> Option<&'a [u8]> {
    let a = dict(doc, link.get(b"A").ok()?);
    assert_eq!(a.get(b"S").unwrap().as_name().unwrap(), b"URI");
    Some(a.get(b"URI").unwrap().as_str().unwrap())
}

/// Page index a `/Dest` array points at.
fn dest_page(doc: &Document, dest: &Object) -> usize {
    let arr = deref(doc, dest).as_array().unwrap();
    let id = arr[0].as_reference().unwrap();
    assert_eq!(arr[1].as_name().unwrap(), b"XYZ");
    page_ids(doc).iter().position(|p| *p == id).unwrap()
}

fn rect(doc: &Document, d: &Dictionary) -> Vec<f32> {
    deref(doc, d.get(b"Rect").unwrap())
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_float().unwrap())
        .collect()
}

/// The outline as (depth, title, page index), depth-first.
fn outline(doc: &Document) -> Vec<(usize, String, usize)> {
    fn walk(
        doc: &Document,
        first: Option<&Object>,
        depth: usize,
        out: &mut Vec<(usize, String, usize)>,
    ) {
        let mut cur = first.map(|o| o.as_reference().unwrap());
        while let Some(id) = cur {
            let d = doc.get_dictionary(id).unwrap();
            let title = lopdf::decode_text_string(d.get(b"Title").unwrap()).unwrap();
            out.push((depth, title, dest_page(doc, d.get(b"Dest").unwrap())));
            walk(doc, d.get(b"First").ok(), depth + 1, out);
            cur = d.get(b"Next").ok().map(|o| o.as_reference().unwrap());
        }
    }
    let catalog = doc.catalog().unwrap();
    let Ok(root) = catalog.get(b"Outlines") else {
        return Vec::new();
    };
    let root = dict(doc, root);
    let mut out = Vec::new();
    walk(doc, root.get(b"First").ok(), 0, &mut out);
    assert_eq!(
        root.get(b"Count").unwrap().as_i64().unwrap(),
        out.len() as i64
    );
    out
}

fn page(w: f32, h: f32) -> DisplayListBuilder {
    let mut b = DisplayListBuilder::new(w, h);
    b.fill_rect(Rect::new(0.0, 0.0, w, h), Rgba::WHITE);
    b
}

#[test]
fn a_uri_link_is_an_annotation_with_its_address_and_rect() {
    let mut b = page(200.0, 100.0);
    b.link(
        Rect::new(10.0, 20.0, 50.0, 12.0),
        LinkTarget::Uri("https://example.com/a?b=1".into()),
    );
    // Continues the same link on the same line: one rectangle.
    b.link(
        Rect::new(60.0, 20.0, 15.0, 12.0),
        LinkTarget::Uri("https://example.com/a?b=1".into()),
    );
    b.link(
        Rect::new(10.0, 40.0, 30.0, 12.0),
        LinkTarget::Uri("mailto:ke.toan@example.vn".into()),
    );
    // Not written: a scheme a PDF link must not open.
    b.link(
        Rect::new(10.0, 60.0, 30.0, 12.0),
        LinkTarget::Uri("javascript:alert(1)".into()),
    );
    b.link(
        Rect::new(10.0, 70.0, 30.0, 12.0),
        LinkTarget::Uri("file:///etc/passwd".into()),
    );
    b.link(
        Rect::new(10.0, 80.0, 30.0, 12.0),
        LinkTarget::Uri("https://vi.example.com/báo cáo".into()),
    );
    let list = b.finish();
    let doc = render(&[&list], &PdfOptions::default());
    let ls = links(&doc, page_ids(&doc)[0]);
    assert_eq!(ls.len(), 3);
    assert_eq!(uri_of(&doc, ls[0]), Some(&b"https://example.com/a?b=1"[..]));
    assert_eq!(
        rect(&doc, ls[0]),
        vec![10.0, 68.0, 75.0, 80.0],
        "x0 y0 x1 y1, y up"
    );
    assert_eq!(uri_of(&doc, ls[1]), Some(&b"mailto:ke.toan@example.vn"[..]));
    assert_eq!(
        uri_of(&doc, ls[2]),
        Some(&b"https://vi.example.com/b%C3%A1o%20c%C3%A1o"[..]),
        "a PDF URI is ASCII"
    );
    for l in &ls {
        let border: Vec<i64> = l
            .get(b"Border")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_i64().unwrap())
            .collect();
        assert_eq!(border, vec![0, 0, 0], "no box drawn around links");
    }
}

#[test]
fn an_internal_link_goes_to_the_page_of_its_anchor() {
    let mut p1 = page(300.0, 400.0);
    p1.link(
        Rect::new(20.0, 30.0, 80.0, 14.0),
        LinkTarget::Anchor("ket-luan".into()),
    );
    p1.link(
        Rect::new(20.0, 50.0, 80.0, 14.0),
        LinkTarget::Anchor("khong-co".into()),
    );
    let p1 = p1.finish();
    let p2 = page(300.0, 400.0).finish();
    let mut p3 = page(300.0, 400.0);
    p3.anchor("ket-luan", 100.0);
    let p3 = p3.finish();
    let doc = render(&[&p1, &p2, &p3], &PdfOptions::default());
    let ls = links(&doc, page_ids(&doc)[0]);
    assert_eq!(ls.len(), 1, "a link to a name no page holds is dropped");
    let dest = ls[0].get(b"Dest").unwrap();
    assert_eq!(dest_page(&doc, dest), 2);
    let top = deref(&doc, dest).as_array().unwrap()[3].as_i64().unwrap();
    assert_eq!(top, 300, "the anchor's top, y up");
}

#[test]
fn the_outline_nests_entries_by_level_across_pages() {
    let mut p1 = page(300.0, 400.0);
    p1.outline(1, "1. Giới thiệu", 40.0);
    p1.outline(2, "1.1 Phạm vi", 120.0);
    let p1 = p1.finish();
    let mut p2 = page(300.0, 400.0);
    p2.outline(3, "1.1.1 Chi tiết", 20.0);
    p2.outline(2, "1.2 Đối tượng", 200.0);
    p2.outline(1, "2. Kết luận", 300.0);
    let p2 = p2.finish();
    let options = PdfOptions::default().with_outline_entry(1, 1, "Phụ lục");
    let doc = render(&[&p1, &p2], &options);
    assert_eq!(
        outline(&doc),
        vec![
            (0, "1. Giới thiệu".to_string(), 0),
            (1, "1.1 Phạm vi".to_string(), 0),
            (2, "1.1.1 Chi tiết".to_string(), 1),
            (1, "1.2 Đối tượng".to_string(), 1),
            (0, "2. Kết luận".to_string(), 1),
            (0, "Phụ lục".to_string(), 1),
        ]
    );
    assert_eq!(
        doc.catalog()
            .unwrap()
            .get(b"PageMode")
            .unwrap()
            .as_name()
            .unwrap(),
        b"UseOutlines"
    );
    // No entries: no outline and no page mode.
    let plain = render(&[&page(10.0, 10.0).finish()], &PdfOptions::default());
    assert!(plain.catalog().unwrap().get(b"Outlines").is_err());
    assert!(plain.catalog().unwrap().get(b"PageMode").is_err());
}

fn jpeg(w: u32, h: u32, gray: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85);
    if gray {
        let img = image::GrayImage::from_fn(w, h, |x, _| image::Luma([(x * 30) as u8]));
        enc.encode_image(&img).unwrap();
    } else {
        let img = image::RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([200, (x * 20) as u8, (y * 20) as u8])
        });
        enc.encode_image(&img).unwrap();
    }
    out
}

#[test]
fn jpeg_is_embedded_as_dct_and_every_other_stream_is_flate() {
    let rgb = jpeg(16, 8, false);
    let gray = jpeg(8, 8, true);
    let mut b = page(200.0, 100.0);
    let a = b.image("image/jpeg", &rgb);
    let g = b.image("image/jpeg", &gray);
    let p = b.image("image/png", &test_png(4, 2));
    b.draw_image(a, Rect::new(10.0, 10.0, 40.0, 20.0), None);
    b.draw_image(g, Rect::new(60.0, 10.0, 20.0, 20.0), None);
    b.draw_image(p, Rect::new(90.0, 10.0, 20.0, 10.0), None);
    let para = layout_paragraph(
        &lib(),
        &Paragraph::plain("Ảnh chụp", RunStyle::new("Noto Sans", 11.0)),
        150.0,
    )
    .unwrap();
    b.paragraph(&para, 10.0, 50.0);
    let list = b.finish();
    let bytes = render_pdf(&[&list], &lib(), &PdfOptions::default()).unwrap();
    let doc = load(&bytes);
    let mut dct = Vec::new();
    let mut flate = 0;
    for obj in doc.objects.values() {
        let Object::Stream(s) = obj else { continue };
        let filter = s
            .dict
            .get(b"Filter")
            .ok()
            .and_then(|f| f.as_name().ok())
            .map(<[u8]>::to_vec);
        if filter.as_deref() == Some(&b"DCTDecode"[..]) {
            dct.push((
                s.content.clone(),
                s.dict
                    .get(b"ColorSpace")
                    .unwrap()
                    .as_name()
                    .unwrap()
                    .to_vec(),
            ));
        } else if s.content.len() >= 64 {
            // Flate is kept only where it makes the stream smaller (a few-byte mask is not).
            assert_eq!(
                filter.as_deref(),
                Some(&b"FlateDecode"[..]),
                "stream {:?} is compressed",
                s.dict
            );
            flate += 1;
        }
    }
    assert!(
        flate >= 3,
        "content, font program, ToUnicode map: {flate} Flate streams"
    );
    dct.sort();
    let mut want = vec![
        (rgb.clone(), b"DeviceRGB".to_vec()),
        (gray.clone(), b"DeviceGray".to_vec()),
    ];
    want.sort();
    assert_eq!(dct, want, "the JPEG files themselves, not re-encoded");
    // The raster draws JPEG too (it skipped it before).
    let png = crate::display::render_png(&list, &lib(), 1.0).unwrap();
    let pm = tiny_skia::Pixmap::decode_png(&png).unwrap();
    let px = pm.pixel(30, 20).unwrap();
    assert!(
        px.red() > 150 && px.blue() < 200,
        "JPEG pixels drawn: {px:?}"
    );
    // A damaged JPEG is skipped, never embedded as a broken image.
    let mut b = page(50.0, 50.0);
    let bad = b.image("image/jpeg", &rgb[..rgb.len() / 3]);
    b.draw_image(bad, Rect::new(0.0, 0.0, 10.0, 10.0), None);
    let _ = render_pdf(&[&b.finish()], &lib(), &PdfOptions::default()).unwrap();
}

#[test]
fn metadata_has_title_language_producer_and_date_but_no_author() {
    let date = chrono::DateTime::parse_from_rfc3339("2026-11-12T08:00:00Z")
        .unwrap()
        .with_timezone(&chrono::Utc);
    let options = PdfOptions::default()
        .with_title("Báo cáo tài chính")
        .with_lang("vi")
        .with_creation_date(date);
    let doc = render(&[&page(100.0, 100.0).finish()], &options);
    let info = doc
        .get_dictionary(doc.trailer.get(b"Info").unwrap().as_reference().unwrap())
        .unwrap();
    assert_eq!(
        lopdf::decode_text_string(info.get(b"Title").unwrap()).unwrap(),
        "Báo cáo tài chính"
    );
    assert_eq!(
        info.get(b"Producer").unwrap().as_str().unwrap(),
        b"AMBA Office"
    );
    assert_eq!(
        info.get(b"CreationDate").unwrap().as_str().unwrap(),
        b"D:20261112080000Z"
    );
    assert!(info.get(b"Author").is_err());
    let keys: Vec<Vec<u8>> = info.iter().map(|(k, _)| k.clone()).collect();
    for k in &keys {
        assert!(
            [&b"Title"[..], b"Producer", b"CreationDate", b"ModDate"].contains(&k.as_slice()),
            "{}",
            String::from_utf8_lossy(k)
        );
    }
    assert_eq!(
        doc.catalog()
            .unwrap()
            .get(b"Lang")
            .unwrap()
            .as_str()
            .unwrap(),
        b"vi"
    );
}

const MD_VI: &str = "Người Việt ở Hà Nội ước mơ: ễnh ương, thuở ấy, Đà Nẵng.";

fn md_doc(source: &str) -> Document {
    let options = MarkdownOptions::default()
        .with_title("Báo cáo")
        .with_locale(Locale::ViVn);
    load(&markdown_pdf(source, &lib(), &options).unwrap())
}

fn md_source() -> String {
    let filler: String = (0..60)
        .map(|i| format!("Đoạn văn số {i} của phần giới thiệu.\n\n"))
        .collect();
    format!(
        "# Giới thiệu\n\nXem [trang AMBA](https://ambadesk.com/vi) hoặc [phần kết luận](#ket-luan).\n\n{MD_VI}\n\n\
         ## Phạm vi\n\n{filler}## Đối tượng\n\nNội dung.\n\n# Kết luận\n\nHết.\n"
    )
}

#[test]
fn markdown_links_become_annotations_and_headings_the_outline() {
    let doc = md_doc(&md_source());
    let pages = page_ids(&doc);
    assert!(pages.len() >= 2, "the filler spills onto a second page");
    let ls = links(&doc, pages[0]);
    let uri: Vec<_> = ls
        .iter()
        .filter_map(|l| l.get(b"A").ok().map(|_| uri_of(&doc, l).unwrap()))
        .collect();
    assert_eq!(uri, vec![&b"https://ambadesk.com/vi"[..]]);
    let internal: Vec<usize> = ls
        .iter()
        .filter_map(|l| l.get(b"Dest").ok())
        .map(|d| dest_page(&doc, d))
        .collect();
    let tree = outline(&doc);
    let conclusion = tree
        .iter()
        .find(|e| e.1 == "Kết luận")
        .expect("the last heading is in the outline")
        .2;
    assert!(conclusion >= 1);
    assert_eq!(
        internal,
        vec![conclusion],
        "#ket-luan jumps to the heading's page"
    );
    let titles: Vec<(usize, &str)> = tree.iter().map(|(d, t, _)| (*d, t.as_str())).collect();
    assert_eq!(
        titles,
        vec![
            (0, "Giới thiệu"),
            (1, "Phạm vi"),
            (1, "Đối tượng"),
            (0, "Kết luận")
        ]
    );
    // The link's rectangle covers its text's line on the page.
    let r = rect(&doc, ls[0]);
    assert!(r[2] > r[0] + 20.0 && r[3] > r[1] + 8.0, "{r:?}");
}

#[test]
fn markdown_vietnamese_extracts_as_exact_nfc_through_tounicode() {
    // Precomposed source, and the same sentence decomposed (NFD): both copy out as NFC.
    for source in [MD_VI.to_string(), MD_VI.nfd().collect::<String>()] {
        let doc = md_doc(&format!("{source}\n"));
        let text = extract(&doc, page_ids(&doc)[0], false);
        assert!(
            text.contains(MD_VI),
            "ToUnicode alone gives the NFC text: {text:?}"
        );
    }
}

#[test]
fn ligatures_copy_out_as_their_letters() {
    // Carlito (Calibri's metric twin) forms fi / ffi / fl ligatures.
    let text = "office affinity fluffy fjord";
    let para = Paragraph::plain(text, RunStyle::new("Calibri", 14.0));
    let laid = layout_paragraph(&lib(), &para, 400.0).unwrap();
    let mut b = page(450.0, 60.0);
    b.paragraph(&laid, 10.0, 10.0);
    let list = b.finish();
    let glyphs: usize = list
        .items
        .iter()
        .map(|i| {
            if let Item::Glyphs(r) = i {
                r.glyphs.len()
            } else {
                0
            }
        })
        .sum();
    assert!(
        glyphs < text.chars().count(),
        "ligatures were formed ({glyphs} glyphs)"
    );
    let doc = render(&[&list], &PdfOptions::default());
    assert_eq!(extract(&doc, page_ids(&doc)[0], false), text);
}
