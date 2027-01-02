//! Slides that the file names and that cannot be read.

use super::fixture::{para, shape, DeckSpec, SlideSpec};
use crate::xlsx::test_support::{part_replaced, part_text};

fn slide(text: &str) -> SlideSpec {
    SlideSpec::new(shape(
        2,
        (10.0, 10.0, 200.0, 40.0),
        "",
        Some(("", &para(text))),
    ))
}

/// An edit names a slide by its number in the file, so a view must not close the gap.
#[test]
fn a_slide_that_cannot_be_read_keeps_its_place() {
    let deck = ["one", "two", "three"].map(slide);
    let bytes = deck
        .into_iter()
        .fold(DeckSpec::default(), DeckSpec::with_slide)
        .bytes();
    let rels = "ppt/_rels/presentation.xml.rels";
    let main = part_text(&bytes, rels);
    let named = main
        .split('"')
        .find(|v| v.ends_with("slides/slide2.xml"))
        .unwrap();
    let broken = part_replaced(bytes.clone(), "ppt/slides/slide2.xml", "</p:cSld>", "");
    let gone = part_replaced(bytes.clone(), rels, named, "slides/none.xml");
    for bytes in [broken, gone] {
        let deck = super::super::layout_pptx(
            &bytes,
            &crate::text::FontLibrary::bundled(),
            &super::super::SlideOptions::default(),
        )
        .unwrap();
        let seen: Vec<(u32, bool, usize)> = deck
            .slides
            .iter()
            .map(|s| (s.index, s.unreadable, s.shapes.len()))
            .collect();
        assert_eq!(seen, [(0, false, 1), (1, true, 0), (2, false, 1)]);
        assert!(!deck.truncated);
    }
}
