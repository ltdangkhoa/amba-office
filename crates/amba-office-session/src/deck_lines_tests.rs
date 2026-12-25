//! The lines of the slides as a viewer gets them: they decode, lead from line to line, and stay the
//! same string for a slide that did not change.

use amba_office::docx_layout::LineBytes;
use amba_office::edit_pptx::edit_pptx_bytes;
use amba_office::pptx::apply::Inputs;
use amba_office::pptx::neutral::template_bytes;
use amba_office::pptx::ops::parse_ops;
use amba_office_view::{PageLinks, Story};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde_json::json;

use crate::deck_slides::SlideEditOp;
use crate::test_store::Desk;
use crate::{Actor, Precondition, WriteMeta};

fn deck() -> Vec<u8> {
    let ops = parse_ops(&json!([
        { "op": "add_slide", "layout": "Title and Content", "title": "Kết quả", "body": ["Một", "Hai"] },
        { "op": "add_slide", "layout": "Title Only", "title": "Theo khu vực" }
    ]))
    .unwrap();
    let template = template_bytes().unwrap();
    edit_pptx_bytes(&template, &ops, &Inputs::default(), true)
        .unwrap()
        .bytes
}

/// The two parts of a slide's block, and nothing after them.
fn read(block: &str) -> (PageLinks, LineBytes) {
    let bytes = STANDARD.decode(block).unwrap();
    let u32_at = |i: usize| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
    let links = u32_at(8);
    let (page, head) = PageLinks::from_bytes(&bytes[..links]).unwrap();
    assert_eq!((head.page, head.file_version.as_str()), (0, ""));
    assert_eq!(&bytes[links..links + 4], b"AMBP");
    let lines = u32_at(links + 4);
    assert_eq!(u32_at(links + 8), 0, "no drawing");
    assert_eq!(bytes.len(), links + 12 + lines);
    let lines = LineBytes::from_bytes(bytes[links + 12..].to_vec());
    lines.decode().unwrap();
    (page, lines)
}

#[test]
fn a_step_stays_in_its_shape_and_goes_on_in_it() {
    let d = Desk::new("a.pptx", deck());
    let l = d.session.deck_layout_with_lines(&d.target, "vi").unwrap();
    let blocks = l.lines.as_ref().unwrap();
    assert_eq!(blocks.len(), 2);
    let (links, lines) = read(&blocks[0]);
    let lines = lines.decode().unwrap();
    let texts: Vec<_> = l.texts.iter().filter(|t| t.slide == 0).collect();
    let piece = |text: &str| {
        let own = texts.iter().find(|t| t.text == text).unwrap().paragraph;
        lines
            .pieces
            .iter()
            .position(|p| p.paragraph == own)
            .unwrap()
    };
    let (title, one, two) = (piece("Kết quả"), piece("Một"), piece("Hai"));
    let story = |i: usize| links.pieces[i].story;
    assert!(matches!(story(title), Story::TextBox(_)));
    assert!(story(one) == story(two) && story(title) != story(one));
    let line = |i: usize| &links.pieces[i].lines[0];
    assert!(line(title).down.is_none() && line(title).next.is_none());
    assert_eq!(line(one).down.as_ref().unwrap().first.piece, two as u32);
    assert_eq!(line(two).previous.unwrap().0.piece, one as u32);
    assert!(line(one).up.is_none() && line(two).down.is_none());
}

#[test]
fn an_empty_paragraph_is_one_of_the_texts_for_an_editor_only() {
    let ops = parse_ops(&json!([{ "op": "add_slide", "layout": "Title and Content", "title": "A", "body": ["Một", " ", "Hai"] }])).unwrap();
    let template = template_bytes().unwrap();
    let edited = edit_pptx_bytes(&template, &ops, &Inputs::default(), true).unwrap();
    let d = Desk::new("a.pptx", edited.bytes);
    let texts = |l: crate::deck_view::DeckLayout| -> Vec<String> {
        let last = l.slide_count - 1;
        let own = l.texts.into_iter().filter(|t| t.slide == last);
        own.map(|t| t.text).collect()
    };
    let with = d.session.deck_layout_with_lines(&d.target, "vi").unwrap();
    let block = with.lines.as_ref().unwrap().last().unwrap();
    assert_eq!(read(block).0.pieces.len(), 4);
    assert_eq!(texts(with), ["A", "Một", " ", "Hai"]);
    let without = d.session.deck_layout(&d.target, "vi").unwrap();
    assert_eq!(texts(without), ["A", "Một", "Hai"]);
}

#[test]
fn a_slide_that_did_not_change_has_the_same_block_in_the_next_version() {
    let d = Desk::new("a.pptx", deck());
    let ask = || d.session.deck_layout_with_lines(&d.target, "vi").unwrap();
    let old = ask();
    let base = Precondition::Version(d.version());
    let meta = WriteMeta::new(&Actor::Owner, "slides");
    let ops = [SlideEditOp::Delete { slide: 1 }];
    d.session
        .edit_slides(&d.target, &ops, &base, &meta)
        .unwrap();
    let new = ask();
    assert_ne!(new.file_version, old.file_version);
    assert_eq!(new.lines.unwrap(), old.lines.unwrap()[1..]);
}
