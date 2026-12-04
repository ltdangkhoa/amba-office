//! Inline pictures in the light text edit (WP1): the layout counts a picture as one character
//! and boxes it on its fragment; typing and Enter on either side keep its run byte for byte;
//! Backspace or Delete on its character removes it; it never comes back as typed text; charts
//! stay refused.

use crate::docx::owner_image::insert_image;
use crate::docx::para_edit::{check_paragraph, edit_paragraph_text, ParaError, ParaRefusal};
use crate::docx::para_split::{merge_paragraphs, split_paragraph};
use crate::docx::test_support::{mini, part_text};
use crate::docx_layout::{layout_docx, LayoutOptions, PagedDocument};
use crate::edit_docx::DocEdited;
use crate::gate_docx::verify_docx_edit;
use crate::text::FontLibrary;

use super::PIC_CH;

const BODY: &str =
    r#"<w:p><w:r><w:t>Hello world</w:t></w:r></w:p><w:p><w:r><w:t>Second</w:t></w:r></w:p>"#;

fn png() -> Vec<u8> {
    let mut pm = tiny_skia::Pixmap::new(30, 20).unwrap();
    pm.fill(tiny_skia::Color::from_rgba8(20, 120, 200, 255));
    pm.encode_png().unwrap()
}

fn gated(before: &[u8], e: &DocEdited) -> Vec<u8> {
    let g = verify_docx_edit(before, &e.bytes, &e.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    e.bytes.clone()
}

fn layout(bytes: &[u8]) -> PagedDocument {
    layout_docx(bytes, &FontLibrary::bundled(), &LayoutOptions::default()).expect("layout")
}

/// The XML of the run holding the picture.
fn picture_run(bytes: &[u8]) -> String {
    let xml = part_text(bytes, "word/document.xml");
    let d = xml.find("<w:drawing").expect("a picture");
    let start = xml[..d]
        .rfind("<w:r>")
        .or_else(|| xml[..d].rfind("<w:r "))
        .unwrap();
    let end = d + xml[d..].find("</w:r>").unwrap() + "</w:r>".len();
    xml[start..end].to_string()
}

/// "Hello" + picture + " world" in paragraph 0, "Second" after it.
fn with_picture() -> Vec<u8> {
    let input = mini(BODY);
    let ins = insert_image(&input, 0, "Hello world", 5, &png()).expect("insert");
    let one = gated(&input, &ins.edited);
    let pic = PIC_CH.to_string();
    let m = merge_paragraphs(&one, 0, "Hello", &pic).expect("merge picture");
    let two = gated(&one, &m.edited);
    let m = merge_paragraphs(&two, 0, &format!("Hello{pic}"), " world").expect("merge text");
    gated(&two, &m.edited)
}

fn edit(bytes: &[u8], new: &str) -> Vec<u8> {
    let e = edit_paragraph_text(bytes, 0, "Hello\u{FFFC} world", new).expect("edit");
    gated(bytes, &e.edited)
}

#[test]
fn the_layout_counts_a_picture_as_one_character_and_boxes_it() {
    let bytes = with_picture();
    let d = layout(&bytes);
    assert_eq!(d.texts[0], "Hello\u{FFFC} world");
    let f = &d.fragments[0];
    assert_eq!((f.start, f.end), (0, 12));
    assert_eq!(f.objects.len(), 1, "{:?}", f.objects);
    let o = &f.objects[0];
    assert_eq!(o.at, 5);
    assert!((o.x1 - o.x0 - 22.5).abs() < 0.1, "30 px at 96 dpi: {o:?}");
    assert!(o.top < o.baseline && o.baseline <= f.rect.y + f.rect.h + 0.01);
    let info = check_paragraph(&bytes, 0, &d.texts[0]).expect("editable");
    assert!(info.links.is_empty() && info.fields.is_empty());
}

#[test]
fn typing_before_and_after_a_picture_keeps_its_run() {
    let bytes = with_picture();
    let run = picture_run(&bytes);
    let before = edit(&bytes, "HelloX\u{FFFC} world");
    assert_eq!(picture_run(&before), run);
    assert_eq!(layout(&before).texts[0], "HelloX\u{FFFC} world");
    let after = edit(&bytes, "Hello\u{FFFC}Y world");
    assert_eq!(picture_run(&after), run);
    assert_eq!(layout(&after).texts[0], "Hello\u{FFFC}Y world");
    // The new text takes the look of the text beside it, not the picture's run.
    let xml = part_text(&after, "word/document.xml");
    assert!(xml.contains("<w:t xml:space=\"preserve\">Y</w:t>"), "{xml}");
}

#[test]
fn typing_in_a_paragraph_that_starts_with_a_picture() {
    let input = mini(BODY);
    let ins = insert_image(&input, 0, "Hello world", 0, &png()).expect("insert");
    let bytes = gated(&input, &ins.edited);
    let p = ins.paragraph;
    let run = picture_run(&bytes);
    for new in ["A\u{FFFC}", "\u{FFFC}B"] {
        let e = edit_paragraph_text(&bytes, p, "\u{FFFC}", new).expect("edit");
        let out = gated(&bytes, &e.edited);
        assert_eq!(picture_run(&out), run);
        assert_eq!(layout(&out).texts[p as usize], new);
    }
}

#[test]
fn enter_splits_on_either_side_of_a_picture() {
    let bytes = with_picture();
    let run = picture_run(&bytes);
    for (at, first, second) in [
        (5, "Hello", "\u{FFFC} world"),
        (6, "Hello\u{FFFC}", " world"),
    ] {
        let s = split_paragraph(&bytes, 0, "Hello\u{FFFC} world", at).expect("split");
        let out = gated(&bytes, &s.edited);
        assert_eq!(picture_run(&out), run);
        let d = layout(&out);
        assert_eq!((d.texts[0].as_str(), d.texts[1].as_str()), (first, second));
    }
}

#[test]
fn backspace_after_a_picture_removes_it_and_its_run() {
    let bytes = with_picture();
    for new in ["Hello world", "Hell world", "HelloZ world"] {
        let out = edit(&bytes, new);
        let xml = part_text(&out, "word/document.xml");
        assert!(!xml.contains("<w:drawing"), "{xml}");
        assert!(
            !xml.contains("<w:r><w:rPr><w:noProof/></w:rPr></w:r>"),
            "{xml}"
        );
        assert_eq!(layout(&out).texts[0], new);
        assert!(layout(&out).fragments[0].objects.is_empty());
    }
}

#[test]
fn a_picture_is_never_typed_back_as_text() {
    let bytes = with_picture();
    let gone = edit(&bytes, "Hello world");
    // Undo puts the edit's revision back (bytes); the text alone cannot bring a picture.
    assert!(matches!(
        edit_paragraph_text(&gone, 0, "Hello world", "Hello\u{FFFC} world"),
        Err(ParaError::Refused(ParaRefusal::BadText))
    ));
}

#[test]
fn an_inline_chart_is_still_refused() {
    let chart = r#"<w:p><w:r><w:t>See </w:t></w:r><w:r><w:drawing><wp:inline><wp:extent cx="100" cy="100"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId9"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#;
    let bytes = mini(chart);
    assert!(matches!(
        check_paragraph(&bytes, 0, "See "),
        Err(ParaError::Refused(ParaRefusal::Object))
    ));
}
