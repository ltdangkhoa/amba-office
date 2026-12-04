//! Creating a header or footer in a file that has none, then typing, a bullet and a picture in
//! it (W3, headers and footers): the part, relationship, content type and section reference
//! written, the gate, and the layout drawing what the header holds.

use super::*;
use crate::display::Item;
use crate::docx::owner_format::{format_span, FormatChange, Span};
use crate::docx::owner_image::insert_image;
use crate::docx::para_edit::edit_paragraph_text;
use crate::docx::target::{within, ParaScope};
use crate::docx::test_support::{changed, mini, mini_hf, part_text, parts};
use crate::docx_layout::{layout_docx, LayoutOptions, StoryKind};
use crate::gate_docx::verify_docx_edit;
use crate::text::FontLibrary;

const BODY: &str =
    r#"<w:p><w:r><w:t>Hello world</w:t></w:r></w:p><w:p><w:r><w:t>Second</w:t></w:r></w:p>"#;
const HEADER: &str = "word/header1.xml";

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut pm = tiny_skia::Pixmap::new(w, h).unwrap();
    pm.fill(tiny_skia::Color::from_rgba8(20, 120, 200, 255));
    pm.encode_png().unwrap()
}

/// `mini` whose bullet list has a marker text (the test numbering has none).
fn with_marker(body: &str) -> Vec<u8> {
    use std::io::Write;
    let bytes = mini(body);
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut buf);
    for (n, c) in parts(&bytes) {
        z.start_file(n.as_str(), zip::write::SimpleFileOptions::default())
            .unwrap();
        let text = String::from_utf8_lossy(&c).replace(
            r#"<w:numFmt w:val="bullet"/>"#,
            r#"<w:numFmt w:val="bullet"/><w:lvlText w:val="-"/>"#,
        );
        z.write_all(text.as_bytes()).unwrap();
    }
    z.finish().unwrap();
    buf.into_inner()
}

fn gated(input: &[u8], e: &DocEdited) {
    let g = verify_docx_edit(input, &e.bytes, &e.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
}

fn created(input: &[u8], kind: &str) -> Vec<u8> {
    let c = create_header_footer(input, kind, None).expect("create");
    gated(input, &c.edited);
    c.edited.bytes
}

fn in_part<T>(part: &str, f: impl FnOnce() -> T) -> T {
    within(&ParaScope::Part(part.into()), f)
}

fn span(text: &str) -> Span {
    Span {
        from: 0,
        from_text: text.into(),
        from_offset: 0,
        to: 0,
        to_text: text.into(),
        to_offset: text.chars().count(),
    }
}

#[test]
fn a_header_is_created_with_its_part_relationship_content_type_and_reference() {
    let input = mini(BODY);
    let c = create_header_footer(&input, "header", None).expect("create");
    gated(&input, &c.edited);
    assert_eq!(c.part, HEADER);
    let out = &c.edited.bytes;
    let mut diff = changed(&input, out);
    diff.sort();
    assert_eq!(
        diff,
        vec![
            "[Content_Types].xml",
            "word/_rels/document.xml.rels",
            "word/document.xml",
            "word/header1.xml"
        ]
    );
    let header = part_text(out, HEADER);
    assert!(header.contains("<w:hdr"), "{header}");
    assert!(header.contains(r#"<w:pStyle w:val="Header"/>"#), "{header}");
    assert!(part_text(out, "[Content_Types].xml")
        .contains(r#"PartName="/word/header1.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml""#));
    let rels = part_text(out, "word/_rels/document.xml.rels");
    assert!(rels.contains(r#"Target="header1.xml""#), "{rels}");
    let doc = part_text(out, "word/document.xml");
    let sect = &doc[doc.rfind("<w:sectPr").unwrap()..];
    assert!(
        sect.starts_with(r#"<w:sectPr><w:headerReference w:type="default""#),
        "{sect}"
    );
    // The body keeps its two paragraphs; the layout lists the new header's paragraph.
    let d = layout_docx(out, &FontLibrary::bundled(), &LayoutOptions::default()).expect("layout");
    assert!(d
        .stories
        .iter()
        .any(|s| s.kind == StoryKind::Header && s.part.as_deref() == Some(HEADER) && s.index == 0));
}

#[test]
fn a_footer_is_created_and_a_second_header_is_refused_as_no_change() {
    let input = mini(BODY);
    let c = create_header_footer(&input, "footer", None).expect("create");
    gated(&input, &c.edited);
    assert_eq!(c.part, "word/footer1.xml");
    assert!(part_text(&c.edited.bytes, "word/document.xml").contains("w:footerReference"));
    let with_header = created(&input, "header");
    match create_header_footer(&with_header, "header", None) {
        Err(ParaError::Refused(ParaRefusal::NoChange)) => {}
        other => panic!("expected no change, got {:?}", other.map(|c| c.part)),
    }
    // A file with a header only still takes a footer.
    let both = create_header_footer(&with_header, "footer", None).expect("footer");
    gated(&with_header, &both.edited);
    assert!(create_header_footer(&input, "banner", None).is_err());
    assert!(create_header_footer(&input, "header", Some(2)).is_err());
}

#[test]
fn typing_in_the_new_header_reaches_its_part_only() {
    let input = mini(BODY);
    let out = created(&input, "header");
    let typed = in_part(HEADER, || edit_paragraph_text(&out, 0, "", "Trang dau")).expect("typed");
    gated(&out, &typed.edited);
    assert_eq!(changed(&out, &typed.edited.bytes), vec![HEADER.to_string()]);
    assert!(part_text(&typed.edited.bytes, HEADER).contains("Trang dau"));
    let d = layout_docx(
        &typed.edited.bytes,
        &FontLibrary::bundled(),
        &LayoutOptions::default(),
    )
    .expect("layout");
    assert!(d.stories.iter().any(|s| s.text == "Trang dau"));
}

#[test]
fn a_bullet_in_the_new_header_numbers_its_paragraph_and_passes_the_gate() {
    let input = with_marker(BODY);
    let out = created(&input, "header");
    let typed = in_part(HEADER, || edit_paragraph_text(&out, 0, "", "Muc")).expect("typed");
    let bytes = typed.edited.bytes;
    let f = in_part(HEADER, || {
        format_span(
            &bytes,
            &span("Muc"),
            &FormatChange {
                list: Some("bullet".into()),
                ..Default::default()
            },
        )
    })
    .expect("bullet");
    gated(&bytes, &f.edited);
    assert!(changed(&bytes, &f.edited.bytes).contains(&HEADER.to_string()));
    let header = part_text(&f.edited.bytes, HEADER);
    assert!(header.contains("<w:numPr>"), "{header}");
    // The layout draws the marker before the header's text (a glyph run of its own).
    let before = layout_docx(&bytes, &FontLibrary::bundled(), &LayoutOptions::default()).unwrap();
    let after = layout_docx(
        &f.edited.bytes,
        &FontLibrary::bundled(),
        &LayoutOptions::default(),
    )
    .unwrap();
    let runs = |d: &crate::docx_layout::PagedDocument| {
        d.pages[0]
            .list
            .items
            .iter()
            .filter(|i| matches!(i, Item::Glyphs(_)))
            .count()
    };
    assert!(runs(&after) > runs(&before), "the bullet marker is drawn");
}

#[test]
fn a_picture_in_the_header_puts_its_relationship_in_the_headers_own_rels() {
    let input = mini(BODY);
    let out = created(&input, "header");
    let typed = in_part(HEADER, || edit_paragraph_text(&out, 0, "", "Logo")).expect("typed");
    let bytes = typed.edited.bytes;
    let ins = in_part(HEADER, || insert_image(&bytes, 0, "Logo", 4, &png(96, 48))).expect("image");
    gated(&bytes, &ins.edited);
    let after = ins.edited.bytes;
    let mut diff = changed(&bytes, &after);
    diff.sort();
    assert_eq!(
        diff,
        vec![
            "[Content_Types].xml",
            "word/_rels/header1.xml.rels",
            "word/header1.xml",
            "word/media/image1.png"
        ]
    );
    let rels = part_text(&after, "word/_rels/header1.xml.rels");
    assert!(rels.contains(r#"Target="media/image1.png""#), "{rels}");
    assert!(rels.contains("/relationships/image"), "{rels}");
    // The main part's relationships and body are untouched.
    assert_eq!(
        part_text(&after, "word/_rels/document.xml.rels"),
        part_text(&bytes, "word/_rels/document.xml.rels")
    );
    let header = part_text(&after, HEADER);
    assert!(header.contains("r:embed=\"rId1\""), "{header}");
    assert!(!header.contains("amba-pending"), "{header}");
    // Drawn in the header area (above the 72 pt top margin), 96 x 48 px = 72 x 36 pt.
    let d = layout_docx(&after, &FontLibrary::bundled(), &LayoutOptions::default()).unwrap();
    let pics: Vec<_> = d.pages[0]
        .list
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Image { dest, .. } => Some(*dest),
            _ => None,
        })
        .collect();
    assert_eq!(pics.len(), 1, "one picture on page 1");
    assert!(
        (pics[0].w - 72.0).abs() < 0.5 && (pics[0].h - 36.0).abs() < 0.5,
        "{:?}",
        pics[0]
    );
    assert!(pics[0].y < 72.0, "{:?}", pics[0]);
    // A second picture reuses the part and the relationship.
    let again =
        in_part(HEADER, || insert_image(&after, 0, "Logo", 0, &png(96, 48))).expect("again");
    gated(&after, &again.edited);
    assert_eq!(
        part_text(&again.edited.bytes, "word/_rels/header1.xml.rels")
            .matches("<Relationship ")
            .count(),
        1
    );
}

#[test]
fn a_table_and_a_list_already_in_a_header_are_drawn_and_addressable() {
    let table = r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>Cell A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Cell B</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#;
    let list = r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr></w:pPr><w:r><w:t>Item</w:t></w:r></w:p>"#;
    let input = mini_hf(BODY, &format!("{table}{list}<w:p/>"), "<w:p/>");
    let d = layout_docx(&input, &FontLibrary::bundled(), &LayoutOptions::default()).unwrap();
    let texts: Vec<&str> = d
        .stories
        .iter()
        .filter(|s| s.kind == StoryKind::Header)
        .map(|s| s.text.as_str())
        .collect();
    assert_eq!(
        texts,
        vec!["Cell A", "Cell B", "Item", ""],
        "table cells and the list item are story paragraphs"
    );
    let item = d.stories.iter().find(|s| s.text == "Item").expect("item");
    assert_eq!(item.index, 2);
    // The list item takes a level change the way a body paragraph does.
    let moved = in_part(HEADER, || {
        crate::docx::owner_list::list_edit(
            &input,
            &Span {
                from: 2,
                from_text: "Item".into(),
                from_offset: 0,
                to: 2,
                to_text: "Item".into(),
                to_offset: 4,
            },
            crate::docx::owner_list::ListAction::Indent,
        )
    })
    .expect("indent");
    gated(&input, &moved.edited);
    assert!(part_text(&moved.edited.bytes, HEADER).contains(r#"<w:ilvl w:val="1"/>"#));
    let _ = parts(&input);
}
