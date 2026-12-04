//! Pictures from the page view: PNG and JPEG inserted into a file with no media, each in its own
//! paragraph (end, start and middle of a paragraph, an empty one), the media part, relationship
//! and content type added, the size capped at the text width, resize and removal, and the layout
//! drawing the picture at the expected size.

use super::*;
use crate::display::Item;
use crate::docx::test_support::{body, changed, mini, part_text, parts};
use crate::docx_layout::{layout_docx, LayoutOptions};
use crate::gate_docx::verify_docx_edit;
use crate::text::FontLibrary;

const BODY: &str =
    r#"<w:p><w:r><w:t>Hello world</w:t></w:r></w:p><w:p><w:r><w:t>Second</w:t></w:r></w:p>"#;

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut pm = tiny_skia::Pixmap::new(w, h).unwrap();
    pm.fill(tiny_skia::Color::from_rgba8(20, 120, 200, 255));
    pm.encode_png().unwrap()
}

fn jpeg(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(w, h, image::Rgb([200, 40, 40]));
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80)
        .encode_image(&img)
        .unwrap();
    out
}

fn doc_xml(bytes: &[u8]) -> String {
    part_text(bytes, "word/document.xml")
}

/// The texts of the body paragraphs, in order ("" for the picture's).
fn texts(bytes: &[u8]) -> Vec<String> {
    body(bytes).into_iter().map(|(_, t)| t).collect()
}

/// The inserted package (gate passed), the picture's paragraph and the caret's.
fn insert(input: &[u8], para: u32, text: &str, at: usize, image: &[u8]) -> (Vec<u8>, u32, u32) {
    let done = insert_image(input, para, text, at, image).expect("insert");
    let g = verify_docx_edit(input, &done.edited.bytes, &done.edited.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    assert_eq!(done.index, 0);
    (done.edited.bytes, done.paragraph, done.caret_paragraph)
}

/// Image dests (x, y, w, h) of page 1.
fn drawn(bytes: &[u8]) -> Vec<(f32, f32, f32, f32)> {
    let d = layout_docx(bytes, &FontLibrary::bundled(), &LayoutOptions::default()).expect("layout");
    d.pages[0]
        .list
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Image { dest, .. } => Some((dest.x, dest.y, dest.w, dest.h)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_png_in_the_middle_splits_the_paragraph_around_its_own_paragraph() {
    let input = mini(BODY);
    let (out, pic, caret) = insert(&input, 0, "Hello world", 5, &png(96, 48));
    assert_eq!((pic, caret), (1, 2));
    assert_eq!(texts(&out), vec!["Hello", "", " world", "Second"]);
    let mut diff = changed(&input, &out);
    diff.sort();
    assert_eq!(
        diff,
        vec![
            "[Content_Types].xml",
            "word/_rels/document.xml.rels",
            "word/document.xml",
            "word/media/image1.png"
        ]
    );
    assert!(part_text(&out, "[Content_Types].xml")
        .contains(r#"<Default Extension="png" ContentType="image/png"/>"#));
    let rels = part_text(&out, "word/_rels/document.xml.rels");
    assert!(rels.contains(r#"Target="media/image1.png""#), "{rels}");
    assert!(rels.contains("relationships/image"), "{rels}");
    let xml = doc_xml(&out);
    assert!(
        xml.contains(r#"<wp:extent cx="914400" cy="457200"/>"#),
        "{xml}"
    );
    assert!(xml.contains(r#"<a:ext cx="914400" cy="457200"/>"#), "{xml}");
    assert!(xml.contains("r:embed=\"rId"), "{xml}");
    assert!(xml.contains("<w:p><w:r><w:t>Second</w:t></w:r></w:p>"));
    // The picture is alone in its paragraph: no text run in it.
    let at = xml.find("<w:drawing>").unwrap();
    let start = xml[..at].rfind("<w:p>").unwrap();
    let end = at + xml[at..].find("</w:p>").unwrap();
    assert!(!xml[start..end].contains("<w:t"), "{}", &xml[start..end]);
}

#[test]
fn a_picture_at_the_end_goes_after_and_at_the_start_before_the_paragraph() {
    let input = mini(BODY);
    let (end, pic, caret) = insert(&input, 0, "Hello world", 11, &png(30, 30));
    assert_eq!((pic, caret), (1, 2));
    assert_eq!(texts(&end), vec!["Hello world", "", "Second"]);
    let (start, pic, caret) = insert(&input, 1, "Second", 0, &png(30, 30));
    assert_eq!((pic, caret), (1, 2));
    assert_eq!(texts(&start), vec!["Hello world", "", "Second"]);
    // At the end of the last paragraph an empty one follows for the caret.
    let (last, pic, caret) = insert(&input, 1, "Second", 6, &png(30, 30));
    assert_eq!((pic, caret), (2, 3));
    assert_eq!(texts(&last), vec!["Hello world", "Second", "", ""]);
}

#[test]
fn an_empty_paragraph_just_receives_the_picture_and_the_paragraph_properties_are_copied() {
    let input = mini(
        r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr><w:jc w:val="right"/></w:pPr><w:r><w:t>Item</w:t></w:r></w:p><w:p/><w:p><w:pPr><w:jc w:val="center"/></w:pPr><w:r><w:t>Giữa</w:t></w:r></w:p>"#,
    );
    let (empty, pic, caret) = insert(&input, 1, "", 0, &png(30, 30));
    assert_eq!((pic, caret), (1, 2));
    assert_eq!(texts(&empty), vec!["Item", "", "Giữa"]);
    // List and right alignment are not copied to the picture's paragraph.
    let (out, _, _) = insert(&input, 0, "Item", 4, &png(30, 30));
    let xml = doc_xml(&out);
    let at = xml.find("<w:drawing>").unwrap();
    let start = xml[..at].rfind("<w:p>").unwrap();
    assert!(
        !xml[start..at].contains("numPr") && !xml[start..at].contains("w:jc"),
        "{xml}"
    );
    // A centred paragraph gives a centred picture.
    let (out, _, _) = insert(&input, 2, "Giữa", 4, &png(30, 30));
    let xml = doc_xml(&out);
    let at = xml.find("<w:drawing>").unwrap();
    let start = xml[..at].rfind("<w:p>").unwrap();
    assert!(
        xml[start..at].contains(r#"<w:jc w:val="center"/>"#),
        "{xml}"
    );
}

#[test]
fn a_jpeg_takes_its_extension_and_a_wide_picture_is_capped_at_the_text_width() {
    let input = mini(BODY);
    // 1200 px at 96 dpi is 12.5 in, wider than the 6.27 in A4 text column.
    let (out, _, _) = insert(&input, 1, "Second", 6, &jpeg(1200, 600));
    assert!(parts(&out).contains_key("word/media/image1.jpeg"));
    assert!(part_text(&out, "[Content_Types].xml")
        .contains(r#"<Default Extension="jpeg" ContentType="image/jpeg"/>"#));
    let xml = doc_xml(&out);
    // Text width 11906 - 2 * 1440 twips = 9026 twips = 5 731 510 EMU; ratio 2:1.
    assert!(
        xml.contains(r#"<wp:extent cx="5731510" cy="2865755"/>"#),
        "{xml}"
    );
}

#[test]
fn the_layout_draws_the_picture_at_the_inserted_size() {
    let input = mini(BODY);
    let (out, _, _) = insert(&input, 0, "Hello world", 11, &png(192, 96));
    let imgs = drawn(&out);
    assert_eq!(imgs.len(), 1, "{imgs:?}");
    let (_, _, w, h) = imgs[0];
    assert!(
        (w - 144.0).abs() < 0.01 && (h - 72.0).abs() < 0.01,
        "{:?}",
        imgs[0]
    );
}

#[test]
fn a_second_picture_reuses_the_media_part_and_continues_the_drawing_ids() {
    let input = mini(BODY);
    let image = png(40, 40);
    let (one, _, _) = insert(&input, 0, "Hello world", 0, &image);
    let (two, pic, _) = insert(&one, 1, "Hello world", 11, &image);
    assert_eq!(pic, 2);
    let media: Vec<String> = parts(&two)
        .keys()
        .filter(|k| k.starts_with("word/media/"))
        .cloned()
        .collect();
    assert_eq!(media, vec!["word/media/image1.png"]);
    let xml = doc_xml(&two);
    assert_eq!(xml.matches("<wp:inline").count(), 2);
    assert!(
        xml.contains(r#"<wp:docPr id="1""#) && xml.contains(r#"<wp:docPr id="2""#),
        "{xml}"
    );
}

#[test]
fn bad_input_is_refused_and_changes_nothing() {
    let input = mini(BODY);
    let png = png(8, 8);
    assert!(matches!(
        insert_image(&input, 0, "Other text", 0, &png),
        Err(ParaError::Refused(_))
    ));
    assert!(matches!(
        insert_image(&input, 0, "Hello world", 99, &png),
        Err(ParaError::Refused(ParaRefusal::BadText))
    ));
    assert!(matches!(
        insert_image(&input, 9, "Hello world", 0, &png),
        Err(ParaError::Refused(ParaRefusal::NotFound))
    ));
    let mut bmp = b"BM".to_vec();
    bmp.extend_from_slice(&[0; 64]);
    assert!(matches!(
        insert_image(&input, 0, "Hello world", 0, &bmp),
        Err(ParaError::Failed(_))
    ));
    assert!(matches!(
        insert_image(&input, 0, "Hello world", 0, b"not an image"),
        Err(ParaError::Failed(_))
    ));
    let mut big = png.clone();
    big.resize(MAX_IMAGE_BYTES + 1, 0);
    assert!(matches!(
        insert_image(&input, 0, "Hello world", 0, &big),
        Err(ParaError::Failed(_))
    ));
}

#[test]
fn a_picture_resizes_with_its_ratio_and_is_capped_at_the_text_width() {
    let input = mini(BODY);
    let (with, pic, _) = insert(&input, 0, "Hello world", 5, &png(200, 100));
    let r = resize_image(&with, pic, "\u{FFFC}", 0, 100.0).expect("resize");
    let g = verify_docx_edit(&with, &r.edited.bytes, &r.edited.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    let xml = doc_xml(&r.edited.bytes);
    assert!(
        xml.contains(r#"<wp:extent cx="1270000" cy="635000"/>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<a:ext cx="1270000" cy="635000"/>"#),
        "{xml}"
    );
    // Only document.xml differs from the file before.
    assert_eq!(changed(&with, &r.edited.bytes), vec!["word/document.xml"]);
    let (_, _, w, h) = drawn(&r.edited.bytes)[0];
    assert!((w - 100.0).abs() < 0.01 && (h - 50.0).abs() < 0.01);
    // Far too wide: the text column.
    let wide = resize_image(&with, pic, "\u{FFFC}", 0, 5000.0).expect("resize");
    assert!(doc_xml(&wide.edited.bytes).contains(r#"<wp:extent cx="5731510""#));
    // The same size is no change; a missing picture is not found.
    assert!(matches!(
        resize_image(&r.edited.bytes, pic, "\u{FFFC}", 0, 100.0),
        Err(ParaError::Refused(ParaRefusal::NoChange))
    ));
    assert!(matches!(
        resize_image(&with, pic, "\u{FFFC}", 3, 100.0),
        Err(ParaError::Refused(ParaRefusal::NotFound))
    ));
}

#[test]
fn removing_a_picture_takes_its_run_and_keeps_the_text() {
    let input = mini(BODY);
    let (with, pic, _) = insert(&input, 0, "Hello world", 5, &png(30, 30));
    let r = remove_image(&with, pic, "\u{FFFC}", 0).expect("remove");
    let xml = doc_xml(&r.edited.bytes);
    assert!(!xml.contains("<w:drawing"), "{xml}");
    assert_eq!(
        texts(&r.edited.bytes),
        vec!["Hello", "", " world", "Second"]
    );
    assert!(drawn(&r.edited.bytes).is_empty());
    assert!(matches!(
        remove_image(&r.edited.bytes, pic, "", 0),
        Err(ParaError::Refused(ParaRefusal::NotFound))
    ));
}
