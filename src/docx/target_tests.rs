//! Owner edits in header and footer parts and in text boxes (W3, F-w3-hdr-txbx): edit, split,
//! join and format reach the paragraph the scope names, write only the part they must and
//! pass the gate; body addresses are untouched.

use super::*;
use crate::docx::owner_format::{format_span, FormatChange, Span};
use crate::docx::para_edit::{check_paragraph, edit_paragraph_text, ParaError, ParaRefusal};
use crate::docx::para_split::{merge_paragraphs, split_paragraph};
use crate::docx::test_support::{changed, mini_hf, part_text, texts};
use crate::edit_docx::DocEdited;
use crate::gate_docx::verify_docx_edit;

const HEADER: &str = "word/header1.xml";
const FOOTER: &str = "word/footer1.xml";

fn p(text: &str) -> String {
    format!(r#"<w:p><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#)
}

/// A body paragraph holding a text box with these paragraphs, then a plain paragraph.
fn boxed(inner: &str) -> String {
    format!(
        r#"<w:p><w:r><w:drawing><wp:anchor xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="1" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="margin"><wp:posOffset>0</wp:posOffset></wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV><wp:extent cx="1905000" cy="635000"/><wp:wrapNone/><wp:docPr id="9" name="F"/><a:graphic><a:graphicData uri="x"><wps:wsp xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:txbx><w:txbxContent>{inner}</w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r><w:r><w:t>Host</w:t></w:r></w:p>"#
    )
}

fn package() -> Vec<u8> {
    mini_hf(
        &format!(
            "{}{}",
            boxed(&format!("{}{}", p("Box one"), p("Box two"))),
            p("Body")
        ),
        &format!("{}{}", p("Head one"), p("Head two")),
        &p("Foot"),
    )
}

/// The text of a part's XML: every tag dropped, paragraphs separated by `|`.
fn plain(xml: &str) -> String {
    let mut out = String::new();
    let mut tag = String::new();
    let mut inside = false;
    for c in xml.chars() {
        match c {
            '<' => {
                inside = true;
                tag.clear();
            }
            '>' => {
                inside = false;
                if tag.starts_with("/w:p") && !tag.starts_with("/w:pPr") {
                    out.push('|');
                }
            }
            _ if inside => tag.push(c),
            _ => out.push(c),
        }
    }
    out
}

fn part_scope(part: &str) -> ParaScope {
    ParaScope::Part(part.into())
}

fn gate(input: &[u8], e: &DocEdited, only: &[&str]) {
    let g = verify_docx_edit(input, &e.bytes, &e.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    assert_eq!(
        changed(input, &e.bytes),
        only.iter().map(|s| s.to_string()).collect::<Vec<_>>()
    );
}

fn refused<T>(r: Result<T, ParaError>) -> ParaRefusal {
    match r {
        Err(ParaError::Refused(r)) => r,
        Err(ParaError::Failed(m)) => panic!("failed instead of refused: {m}"),
        Ok(_) => panic!("not refused"),
    }
}

fn span(from: u32, text: &str, a: usize, b: usize) -> Span {
    Span {
        from,
        from_text: text.into(),
        from_offset: a,
        to: from,
        to_text: text.into(),
        to_offset: b,
    }
}

#[test]
fn header_text_edit_writes_only_the_header_part() {
    let input = package();
    let done = within(&part_scope(HEADER), || {
        edit_paragraph_text(&input, 1, "Head two", "Head 2")
    })
    .unwrap();
    assert_eq!(done.previous, "Head two");
    gate(&input, &done.edited, &[HEADER]);
    let xml = part_text(&done.edited.bytes, HEADER);
    assert!(plain(&xml).contains("Head one|Head 2|"), "{}", plain(&xml));
    // The body and the footer are byte for byte as they were.
    assert_eq!(texts(&done.edited.bytes), texts(&input));
    assert_eq!(
        part_text(&done.edited.bytes, FOOTER),
        part_text(&input, FOOTER)
    );
}

#[test]
fn footer_edit_and_read_only_check() {
    let input = package();
    let info = within(&part_scope(FOOTER), || check_paragraph(&input, 0, "Foot")).unwrap();
    assert_eq!(info.text, "Foot");
    let done = within(&part_scope(FOOTER), || {
        edit_paragraph_text(&input, 0, "Foot", "Footer!")
    })
    .unwrap();
    gate(&input, &done.edited, &[FOOTER]);
    // Stale text is not written over.
    assert_eq!(
        refused(within(&part_scope(FOOTER), || edit_paragraph_text(
            &input, 0, "Other", "x"
        ))),
        ParaRefusal::Unsupported("")
    );
}

#[test]
fn header_split_and_join() {
    let input = package();
    let scope = part_scope(HEADER);
    let split = within(&scope, || split_paragraph(&input, 0, "Head one", 4)).unwrap();
    assert_eq!(
        (split.first.as_str(), split.second.as_str()),
        ("Head", " one")
    );
    gate(&input, &split.edited, &[HEADER]);
    let xml = part_text(&split.edited.bytes, HEADER);
    assert_eq!(
        xml.matches("<w:p>").count() + xml.matches("<w:p ").count(),
        3
    );
    // The join puts it back: paragraph 0 and 1 of the split header.
    let merged = within(&scope, || {
        merge_paragraphs(&split.edited.bytes, 0, "Head", " one")
    })
    .unwrap();
    assert_eq!(merged.text, "Head one");
    gate(&split.edited.bytes, &merged.edited, &[HEADER]);
    // Never across parts: the last header paragraph has no next one in its own part.
    assert_eq!(
        refused(within(&scope, || merge_paragraphs(
            &input, 1, "Head two", "Foot"
        ))),
        ParaRefusal::NotFound
    );
}

#[test]
fn header_format_bold() {
    let input = package();
    let bold = FormatChange {
        bold: Some(true),
        ..Default::default()
    };
    let done = within(&part_scope(HEADER), || {
        format_span(&input, &span(0, "Head one", 0, 4), &bold)
    })
    .unwrap();
    gate(&input, &done.edited, &[HEADER]);
    let xml = part_text(&done.edited.bytes, HEADER);
    assert!(xml.contains("<w:b/>"), "{xml}");
    assert!(!part_text(&done.edited.bytes, "word/document.xml").contains("<w:b/>"));
}

#[test]
fn text_box_edit_split_join_and_format() {
    let input = package();
    let scope = ParaScope::TextBox {
        host: 0,
        ordinal: 0,
    };
    let done = within(&scope, || {
        edit_paragraph_text(&input, 1, "Box two", "Box 2")
    })
    .unwrap();
    gate(&input, &done.edited, &["word/document.xml"]);
    let xml = part_text(&done.edited.bytes, "word/document.xml");
    assert!(
        plain(&xml).contains("Box one|Box 2|Host|Body|"),
        "{}",
        plain(&xml)
    );
    assert_eq!(
        part_text(&done.edited.bytes, HEADER),
        part_text(&input, HEADER)
    );

    let split = within(&scope, || split_paragraph(&input, 0, "Box one", 3)).unwrap();
    assert_eq!(
        (split.first.as_str(), split.second.as_str()),
        ("Box", " one")
    );
    gate(&input, &split.edited, &["word/document.xml"]);
    let merged = within(&scope, || {
        merge_paragraphs(&split.edited.bytes, 0, "Box", " one")
    })
    .unwrap();
    assert_eq!(merged.text, "Box one");
    gate(&split.edited.bytes, &merged.edited, &["word/document.xml"]);
    // Box paragraphs never join the body paragraph after the box.
    assert_eq!(
        refused(within(&scope, || merge_paragraphs(
            &input, 1, "Box two", "Body"
        ))),
        ParaRefusal::NotFound
    );

    let bold = FormatChange {
        bold: Some(true),
        ..Default::default()
    };
    let f = within(&scope, || {
        format_span(&input, &span(1, "Box two", 0, 3), &bold)
    })
    .unwrap();
    gate(&input, &f.edited, &["word/document.xml"]);
    assert!(part_text(&f.edited.bytes, "word/document.xml").contains("<w:b/>"));
}

#[test]
fn the_host_paragraph_and_the_body_keep_their_own_addresses() {
    let input = package();
    // Body paragraph 1 is "Body" (0 is the host with the text box): untouched addressing.
    let done = edit_paragraph_text(&input, 1, "Body", "Body!").unwrap();
    gate(&input, &done.edited, &["word/document.xml"]);
    // The host's own text takes typing around its floating box; the box's text stays.
    let host = edit_paragraph_text(&input, 0, "Host", "Host!").unwrap();
    gate(&input, &host.edited, &["word/document.xml"]);
    let xml = part_text(&host.edited.bytes, "word/document.xml");
    assert!(
        xml.contains(">Host<")
            && xml.contains(">!<")
            && xml.contains("Box one")
            && xml.contains("Box two"),
        "{xml}"
    );
}

#[test]
fn unknown_targets_are_refused_and_the_scope_is_left_afterwards() {
    let input = package();
    let missing = ParaScope::TextBox {
        host: 0,
        ordinal: 3,
    };
    assert_eq!(
        refused(within(&missing, || edit_paragraph_text(
            &input, 0, "Box one", "x"
        ))),
        ParaRefusal::NotFound
    );
    let host = ParaScope::TextBox {
        host: 9,
        ordinal: 0,
    };
    assert_eq!(
        refused(within(&host, || edit_paragraph_text(
            &input, 0, "Box one", "x"
        ))),
        ParaRefusal::NotFound
    );
    let past = part_scope(HEADER);
    assert_eq!(
        refused(within(&past, || edit_paragraph_text(&input, 5, "x", "y"))),
        ParaRefusal::NotFound
    );
    // Not a header or footer part of the document: an error, nothing written.
    let main = part_scope("word/document.xml");
    assert!(matches!(
        within(&main, || edit_paragraph_text(&input, 0, "Box one", "x")),
        Err(ParaError::Failed(_))
    ));
    // Outside `within`, paragraph 0 is the body's again (its text is "Host", not "Box one").
    assert_eq!(
        refused(edit_paragraph_text(&input, 0, "Box one", "x")),
        ParaRefusal::Unsupported("")
    );
    assert!(edit_paragraph_text(&input, 0, "Host", "Host!").is_ok());
}

/// A body paragraph with a text box in `mc:AlternateContent`: a DrawingML Choice and a VML Fallback.
fn alternate(choice: &[&str], fallback: &[&str]) -> String {
    let paras = |ts: &[&str]| ts.iter().map(|t| p(t)).collect::<String>();
    format!(
        r#"<w:p><w:r><mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice Requires="wps"><w:drawing><wp:anchor xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="1" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/><wp:positionH relativeFrom="margin"><wp:posOffset>0</wp:posOffset></wp:positionH><wp:positionV relativeFrom="paragraph"><wp:posOffset>0</wp:posOffset></wp:positionV><wp:extent cx="1905000" cy="635000"/><wp:wrapNone/><wp:docPr id="9" name="F"/><a:graphic><a:graphicData uri="x"><wps:wsp xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:txbx><w:txbxContent>{}</w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></mc:Choice><mc:Fallback><w:pict><v:shape xmlns:v="urn:schemas-microsoft-com:vml"><v:textbox><w:txbxContent>{}</w:txbxContent></v:textbox></v:shape></w:pict></mc:Fallback></mc:AlternateContent></w:r><w:r><w:t>Host</w:t></w:r></w:p>"#,
        paras(choice),
        paras(fallback)
    )
}

#[test]
fn a_text_box_edit_keeps_the_vml_fallback_text_in_step() {
    let input = mini_hf(
        &format!(
            "{}{}",
            alternate(&["Box one", "Box two"], &["Box one", "Box two"]),
            p("Body")
        ),
        &p("Head"),
        &p("Foot"),
    );
    let scope = ParaScope::TextBox {
        host: 0,
        ordinal: 0,
    };
    let done = within(&scope, || {
        edit_paragraph_text(&input, 1, "Box two", "Box 2")
    })
    .unwrap();
    gate(&input, &done.edited, &["word/document.xml"]);
    let xml = part_text(&done.edited.bytes, "word/document.xml");
    let (choice, fallback) = xml.split_once("<mc:Fallback>").expect("fallback kept");
    assert!(
        plain(choice).contains("Box one|Box 2|"),
        "{}",
        plain(choice)
    );
    assert!(
        plain(fallback).contains("Box one|Box 2|"),
        "{}",
        plain(fallback)
    );
    assert!(
        !fallback.contains("Box two"),
        "no stale text in the fallback"
    );
    // A split in the box reaches the fallback too.
    let split = within(&scope, || {
        split_paragraph(&done.edited.bytes, 0, "Box one", 3)
    })
    .unwrap();
    let xml = part_text(&split.edited.bytes, "word/document.xml");
    let (_, fallback) = xml.split_once("<mc:Fallback>").expect("fallback kept");
    assert!(
        plain(fallback).contains("Box| one|Box 2|"),
        "{}",
        plain(fallback)
    );
    // A fallback with more paragraphs takes the Choice's content whole: nothing stale is left.
    let odd = mini_hf(
        &format!(
            "{}{}",
            alternate(&["Box one"], &["Box one", "Extra"]),
            p("Body")
        ),
        &p("Head"),
        &p("Foot"),
    );
    let done = within(&scope, || edit_paragraph_text(&odd, 0, "Box one", "Box 1")).unwrap();
    gate(&odd, &done.edited, &["word/document.xml"]);
    let xml = part_text(&done.edited.bytes, "word/document.xml");
    assert!(
        xml.contains("mc:Fallback") && plain(&xml).contains("Box 1|") && !xml.contains("Extra"),
        "{xml}"
    );
}

#[test]
fn shapes_that_do_not_pair_up_lose_their_fallback_rather_than_disagree() {
    let xml = r#"<w:p xmlns:w="w"><w:r><mc:AlternateContent xmlns:mc="m"><mc:Choice><w:drawing><wps:wsp xmlns:wps="s"><wps:txbx><w:txbxContent><w:p><w:r><w:t>New</w:t></w:r></w:p></w:txbxContent></wps:txbx></wps:wsp></w:drawing></mc:Choice><mc:Fallback><w:pict><w:txbxContent><w:p><w:r><w:t>Old</w:t></w:r></w:p></w:txbxContent><w:txbxContent><w:p><w:r><w:t>Old 2</w:t></w:r></w:p></w:txbxContent></w:pict></mc:Fallback></mc:AlternateContent></w:r></w:p>"#;
    let mut doc = crate::verifier::xml::parse(xml.as_bytes()).unwrap();
    assert!(sync_fallbacks(&mut doc.root));
    let mut fallbacks = 0;
    doc.root.walk(&mut |e| {
        if e.local() == "Fallback" {
            fallbacks += 1;
        }
    });
    assert_eq!(fallbacks, 0, "the unpaired fallback is dropped");
}

#[test]
fn textbox_routes_skip_the_fallback_copy() {
    let xml = r#"<w:p xmlns:w="w"><w:r><mc:AlternateContent xmlns:mc="m"><mc:Choice><w:drawing><wps:wsp xmlns:wps="s"><wps:txbx><w:txbxContent><w:p/></w:txbxContent></wps:txbx></wps:wsp></w:drawing></mc:Choice><mc:Fallback><w:pict><w:txbxContent><w:p/></w:txbxContent></w:pict></mc:Fallback></mc:AlternateContent></w:r></w:p>"#;
    let doc = crate::verifier::xml::parse(xml.as_bytes()).unwrap();
    assert_eq!(textbox_routes(&doc.root).len(), 1);
}
