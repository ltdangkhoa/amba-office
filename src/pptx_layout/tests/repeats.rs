//! What a deck may repeat on its slides.

use super::fixture::{para, shape, DeckSpec, SlideSpec};

fn text(id: u32, t: &str) -> String {
    shape(id, (50.0, 50.0, 600.0, 200.0), "", Some(("", &para(t))))
}

fn deck(layout_text: usize, slides: usize) -> super::super::SlideDeck {
    let mut d = DeckSpec {
        layout_tree: text(9, &"a ".repeat(layout_text)),
        ..DeckSpec::default()
    };
    for i in 0..slides {
        d = d.with_slide(SlideSpec::new(text(5, &format!("Slide {i}"))));
    }
    d.layout()
}

#[test]
fn a_layout_drawn_on_too_many_slides_cuts_the_deck() {
    let d = deck(10_000, 60);
    assert!(d.truncated);
    assert!((30..50).contains(&d.slides.len()), "{}", d.slides.len());
    // The slides that are there are whole.
    let own = |i: usize| format!("Slide {i}");
    let whole = |(i, s): (usize, &super::super::Slide)| s.texts.iter().any(|t| t.text == own(i));
    assert!(d.slides.iter().enumerate().all(whole));
    let d = deck(50, 60);
    assert!(!d.truncated && d.slides.len() == 60);
}
