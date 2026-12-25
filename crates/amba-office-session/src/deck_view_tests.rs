//! Decks drawn through the session: one drawing for a viewer's calls, a new one after a change,
//! no slide of another version, memory given back, and the PDF.

use std::sync::Arc;

use amba_office::display::{decode, pdf::PdfOptions};
use amba_office::edit_pptx::edit_pptx_bytes;
use amba_office::ppt::test_writer::sample;
use amba_office::pptx::apply::Inputs;
use amba_office::pptx::neutral::template_bytes;
use amba_office::pptx::ops::parse_ops;
use amba_office::pptx_layout::pdf::{deck_pdf, DeckPdfOptions};
use amba_office::text::FontLibrary;
use serde_json::json;

use crate::deck_slides::SlideEditOp;
use crate::deck_view::{SlideLookInfo, SlideRunInfo};
use crate::test_store::{refusal, Desk};
use crate::{
    Actor, Limits, OpenError, Precondition, SessionError, SessionEvent, Target, Version, WriteMeta,
};

fn deck(title: &str) -> Vec<u8> {
    let ops = parse_ops(&json!([
        { "op": "add_slide", "layout": "Title and Content", "title": title, "body": ["Một"], "notes": "Ghi chú" },
        { "op": "add_slide", "layout": "Title Only", "title": "Hai" }
    ]))
    .unwrap();
    let template = template_bytes().unwrap();
    edit_pptx_bytes(&template, &ops, &Inputs::default(), true)
        .unwrap()
        .bytes
}

fn drawings(d: &Desk) -> usize {
    let events = d.host.events.lock().unwrap();
    let drawn = |e: &&SessionEvent| matches!(e, SessionEvent::DeckDrawn { .. });
    events.iter().filter(drawn).count()
}

#[test]
fn one_drawing_serves_the_layout_the_slides_and_the_pdf() {
    let d = Desk::new("a.pptx", deck("Kết quả"));
    let l = d.session.deck_layout(&d.target, "vi").unwrap();
    assert_eq!((l.slide_count, l.slides.len()), (2, 2));
    assert_eq!(l.slides[0].title, "Kết quả");
    assert_eq!(l.slides[0].notes, "Ghi chú");
    assert!(l.texts.iter().any(|t| t.text == "Một" && t.slide == 0));
    let held = Version::from(l.file_version.as_str());
    for slide in 0..2 {
        let bytes = d.session.deck_slide(&d.target, slide, &held, "vi").unwrap();
        assert!((decode(&bytes).unwrap().width - l.width).abs() < 0.01);
    }
    let missing = d.session.deck_slide(&d.target, 2, &held, "vi");
    assert_eq!(
        refusal(missing),
        (
            "no_slide".into(),
            "No slide 2: the deck has 2 slides".into()
        )
    );
    let o = DeckPdfOptions {
        pdf: PdfOptions::default().with_title("a"),
        locale: "vi".into(),
        ..DeckPdfOptions::default()
    };
    let pdf = d.session.deck_pdf(&d.target, &o).unwrap();
    let alone = deck_pdf(&d.original, &FontLibrary::bundled(), &o).unwrap();
    assert!(pdf == alone, "the bytes the engine makes");
    assert_eq!(drawings(&d), 1);
    d.session.deck_layout(&d.target, "en").unwrap();
    assert_eq!((drawings(&d), d.session.decks().len()), (2, 1));
}

#[test]
fn an_edit_draws_the_deck_again_and_other_slides_keep_their_digest() {
    let d = Desk::new("a.pptx", deck("Một"));
    let old = d.session.deck_layout(&d.target, "en").unwrap();
    let base = Precondition::Version(d.version());
    let meta = WriteMeta::new(&Actor::Owner, "slides");
    let ops = [SlideEditOp::Delete { slide: 2 }];
    d.session
        .edit_slides(&d.target, &ops, &base, &meta)
        .unwrap();
    assert!(d.session.decks().is_empty(), "the old drawing is gone");
    let held = Version::from(old.file_version.as_str());
    let stale = d.session.deck_slide(&d.target, 0, &held, "en");
    assert!(
        matches!(stale, Err(SessionError::Conflict { .. })),
        "{stale:?}"
    );
    let new = d.session.deck_layout(&d.target, "en").unwrap();
    assert_eq!(new.slide_count, 1);
    assert_eq!(new.slides[0].digest, old.slides[0].digest);
}

#[test]
fn a_closed_deck_leaves_nothing_and_few_decks_are_kept() {
    let d = Desk::with("a.pptx", deck("Một"), Limits::default().with_open_decks(1));
    let other = Target::without_revisions(d.dir.file("b.pptx", &deck("Hai")));
    let opened = d.session.open(&d.target).unwrap();
    assert!(opened.version == d.version() && opened.sheet_names.is_empty());
    let drawn = d.session.drawn_deck(&d.target, "en").unwrap();
    d.session.deck_layout(&other, "en").unwrap();
    assert_eq!(d.session.decks().len(), 1);
    assert_eq!(Arc::strong_count(&drawn), 1, "only the test holds it");
    d.session.close(&other);
    assert!(d.session.decks().is_empty());
}

#[test]
fn older_decks_are_drawn_and_what_is_no_deck_is_refused() {
    let d = Desk::new("a.ppt", sample(false));
    assert_eq!(
        d.session.deck_layout(&d.target, "en").unwrap().slide_count,
        3
    );
    let file = |name: &str, bytes: &[u8]| Target::without_revisions(d.dir.file(name, bytes));
    let layout = |t: &Target| d.session.deck_layout(t, "en");
    let damaged = layout(&file("b.pptx", b"no zip"));
    assert!(
        matches!(damaged, Err(SessionError::Open(OpenError::Unreadable(_)))),
        "{damaged:?}"
    );
    let damaged = layout(&file("b.ppt", b"no compound file"));
    assert!(matches!(damaged, Err(SessionError::Open(_))), "{damaged:?}");
    let (code, text) = refusal(layout(&file("b.odp", b"x")));
    assert_eq!(code, "unsupported_format");
    assert_eq!(
        text,
        "Slide view is only available for pptx files, not .odp"
    );
    let missing = Target::without_revisions(d.dir.path().join("c.pptx"));
    assert_eq!(layout(&missing).unwrap_err(), SessionError::NotFound);
    let small = Desk::with("a.pptx", deck("x"), Limits::default().with_deck_bytes(10));
    let (code, text) = refusal(small.session.deck_layout(&small.target, "en"));
    assert_eq!(code, "too_large");
    assert!(text.contains("the slide view opens decks up to"), "{text}");
}

/// The phone reads what the slide shows, an editor the letters of the file.
#[test]
fn the_texts_as_drawn_are_in_capitals_with_their_own_offsets() {
    let look = SlideLookInfo {
        font: String::new(),
        size: 24.0,
        shift: 0.0,
        color: String::new(),
        underline: false,
        strike: false,
        capitals: false,
    };
    let d = Desk::new("a.pptx", deck("Kết quả"));
    let mut l = d.session.deck_layout(&d.target, "vi").unwrap();
    assert_eq!(l.clone().as_drawn(), l, "nothing is in capitals");
    let mut line = l.texts[0].clone();
    let capitals = SlideLookInfo {
        capitals: true,
        ..look.clone()
    };
    let run = |start, end, look: &SlideLookInfo| SlideRunInfo {
        start,
        end,
        look: look.clone(),
    };
    (line.start, line.text) = (0, "aß b".into());
    line.carets = vec![(0, 0.0), (1, 10.0), (2, 30.0), (3, 35.0), (4, 45.0)];
    line.runs = vec![run(0, 3, &capitals), run(3, 4, &look)];
    let mut next = line.clone();
    (next.start, next.text) = (5, "c".into());
    next.carets = vec![(5, 0.0), (6, 10.0)];
    next.runs = vec![run(5, 6, &look)];
    let mut other = next.clone();
    other.paragraph += 1;
    l.texts = vec![line, next, other];
    let texts = l.as_drawn().texts;
    let said: Vec<_> = texts.iter().map(|t| (t.start, &t.text[..])).collect();
    assert_eq!(said, [(0, "ASS b"), (6, "c"), (5, "c")]);
    let places: Vec<u32> = texts[0].carets.iter().map(|c| c.0).collect();
    assert_eq!(places, [0, 1, 3, 4, 5]);
    assert_eq!((texts[0].runs[1].start, texts[1].carets[1].0), (4, 7));
}
