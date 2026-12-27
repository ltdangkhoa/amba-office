//! Limits a host sets on what is inside a file, the first slides before the rest, and reads that
//! are given up.

use std::time::{Duration, Instant};

use amba_office::docx::test_support::mini;
use amba_office::edit_pptx::edit_pptx_bytes;
use amba_office::pptx::{apply::Inputs, neutral::template_bytes, ops::parse_ops};
use rust_xlsxwriter::Workbook;

use super::*;
use crate::deck_slides::SlideEditOp;
use crate::test_store::{host_session, refusal, Desk};
use crate::{
    Actor, LayoutAsk, Limits, OverLimit, Precondition, SessionEvent, SheetRef, ShownLayout,
    TileArea, Version, WriteMeta,
};

fn text(paragraphs: usize) -> Vec<u8> {
    let one =
        |i| format!("<w:p><w:r><w:t>Paragraph {i} of a long text, with words.</w:t></w:r></w:p>");
    mini(&(0..paragraphs).map(one).collect::<String>())
}

fn deck(slides: usize) -> Vec<u8> {
    let one = |i| {
        serde_json::json!({ "op": "add_slide", "layout": "Title and Content",
            "title": format!("Slide {i}"), "body": ["One", "Two"], "notes": format!("Note {i}") })
    };
    let ops = parse_ops(&(0..slides).map(one).collect()).unwrap();
    let edited = edit_pptx_bytes(&template_bytes().unwrap(), &ops, &Inputs::default(), true);
    edited.unwrap().bytes
}

fn sheet(rows: u32) -> Vec<u8> {
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    for row in 0..rows {
        for col in 0..10 {
            ws.write_number(row, col, f64::from(row)).unwrap();
        }
    }
    wb.save_to_buffer().unwrap()
}

/// The code of a refusal and its numbers.
fn over<T: std::fmt::Debug>(r: Result<T, SessionError>) -> (String, Option<(u64, Option<u64>)>) {
    match r {
        Err(SessionError::Invalid { code, over, .. }) => {
            (code, over.map(|OverLimit { max, found }| (max, found)))
        }
        other => panic!("not refused: {other:?}"),
    }
}

/// Waits until `done`.
fn wait(what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_text_over_a_limit_is_refused_with_its_numbers() {
    let ask = LayoutAsk::new(false);
    let laid = |limits| {
        let d = Desk::with("a.docx", text(400), limits);
        let whole = d.session.document_layout(&d.target, &ask);
        let first = d.session.document_layout(&d.target, &ask.first(1));
        assert_eq!(
            whole.is_ok(),
            d.session.laid_document(&d.target, true).is_ok()
        );
        (whole, first)
    };
    let (whole, _) = laid(Limits::default());
    let pages = whole.unwrap().pages.len() as u32;
    assert!(pages > 3, "{pages}");

    // The size the package declares is told, and the first pages are refused as well.
    let (whole, first) = laid(Limits::default().with_document_xml_bytes(5_000));
    let (code, numbers) = over(whole);
    assert_eq!(code, "document_too_large");
    let (max, found) = numbers.unwrap();
    assert!(max == 5_000 && found.unwrap() > 20_000, "{found:?}");
    assert_eq!(over(first).0, "document_too_large");
    assert!(laid(Limits::default().with_document_xml_bytes(1_000_000))
        .0
        .is_ok());

    let few = Limits::default().with_document_pages(pages - 1);
    let (whole, first) = laid(few);
    let refused = (
        "document_too_long".to_string(),
        Some((u64::from(pages - 1), None)),
    );
    assert_eq!(over(whole), refused);
    // The first page comes before the others are counted.
    assert!(first.unwrap().partial.is_some());
    assert!(laid(Limits::default().with_document_pages(pages)).0.is_ok());
    // A limit within the first pages.
    let one = Limits::default().with_document_pages(1);
    assert_eq!(over(laid(one).1).0, "document_too_long");
}

#[test]
fn a_deck_or_a_file_over_a_limit_is_refused_with_its_numbers() {
    let d = Desk::with("a.pptx", deck(5), Limits::default().with_deck_slides(4));
    let refused = ("deck_too_long".to_string(), Some((4, Some(5))));
    assert_eq!(over(d.session.deck_layout(&d.target, "en")), refused);
    let first = d.session.deck_layout_first(&d.target, 2, true, "en");
    assert_eq!(over(first), refused);
    assert!(d.session.decks().is_empty());
    let d = Desk::with("a.pptx", deck(5), Limits::default().with_deck_slides(5));
    assert!(d.session.deck_layout(&d.target, "en").is_ok());

    let small = Limits::default()
        .with_deck_bytes(100)
        .with_document_bytes(100)
        .with_workbook_bytes(100);
    for (name, bytes) in [
        ("a.pptx", deck(1)),
        ("a.docx", text(1)),
        ("a.xlsx", sheet(1)),
    ] {
        let size = bytes.len() as u64;
        let d = Desk::with(name, bytes, small.clone());
        let refused = ("too_large".to_string(), Some((100, Some(size))));
        assert_eq!(over(d.session.open(&d.target)), refused);
    }
}

#[test]
fn the_first_slides_come_before_the_rest() {
    let d = Desk::new("a.pptx", deck(12));
    let first = d
        .session
        .deck_layout_first(&d.target, 3, true, "en")
        .unwrap();
    assert_eq!((first.partial, first.slide_count), (Some(12), 3));
    assert_eq!(first.lines.as_ref().unwrap().len(), 3);
    let held = Version::from(first.file_version.as_str());
    // One that is drawn and one that is not.
    let shown = d.session.deck_slide(&d.target, 2, &held, "en").unwrap();
    assert!(d.session.deck_slide(&d.target, 11, &held, "en").is_ok());

    let whole = d.session.deck_layout_with_lines(&d.target, "en").unwrap();
    assert_eq!((whole.partial, whole.slide_count), (None, 12));
    assert_eq!(whole.file_version, first.file_version);
    assert_eq!(whole.slides[..3], first.slides[..]);
    assert_eq!(whole.lines.as_ref().unwrap()[..3], first.lines.unwrap()[..]);
    let texts: Vec<_> = whole
        .texts
        .iter()
        .filter(|t| t.slide < 3)
        .cloned()
        .collect();
    assert_eq!(texts, first.texts);
    assert_eq!(
        d.session.deck_slide(&d.target, 2, &held, "en").unwrap(),
        shown
    );
    // The thread, the slide and the layout shared one drawing of the whole deck.
    wait("the thread ends", || d.session.reads().list().is_empty());
    let events = d.host.events.lock().unwrap();
    let whole = events
        .iter()
        .filter(|e| matches!(e, SessionEvent::DeckDrawn { .. }));
    assert_eq!(whole.count(), 1);
    drop(events);

    // It is kept: nothing is partial any more. A short deck never is.
    let again = d
        .session
        .deck_layout_first(&d.target, 3, false, "en")
        .unwrap();
    assert_eq!((again.partial, again.slide_count), (None, 12));
    let d = Desk::new("a.pptx", deck(2));
    let all = d
        .session
        .deck_layout_first(&d.target, 3, false, "en")
        .unwrap();
    assert_eq!((all.partial, all.slide_count), (None, 2));
    assert_eq!(all, d.session.deck_layout(&d.target, "en").unwrap());
}

#[test]
fn first_slides_go_with_an_edit_and_with_the_viewer() {
    let d = Desk::new("a.pptx", deck(12));
    d.session
        .deck_layout_first(&d.target, 3, true, "en")
        .unwrap();
    let base = Precondition::Version(d.version());
    let meta = WriteMeta::new(&Actor::Owner, "slides");
    let ops = [SlideEditOp::Delete { slide: 1 }];
    d.session
        .edit_slides(&d.target, &ops, &base, &meta)
        .unwrap();
    let first = d
        .session
        .deck_layout_first(&d.target, 3, true, "en")
        .unwrap();
    assert_eq!(first.slides[0].title, "Slide 1");
    d.session.cancel_reads(&d.target);
    d.session.close(&d.target);
    wait("the thread ends", || d.session.reads().list().is_empty());
    assert!(d.session.decks().is_empty());
    let l = crate::DeckLocale::from("en");
    assert!(d.session.decks().kept(&d.path, &d.version(), l).is_none());
}

#[test]
fn a_read_that_takes_too_long_ends_with_its_code_and_keeps_nothing() {
    let short = Limits::default().with_read_time(Duration::from_millis(2));
    let ended = |r| assert_eq!(refusal(r).0, "read_timeout");

    let d = Desk::with("a.docx", text(5_000), short.clone());
    let ask = LayoutAsk::new(false);
    ended(d.session.document_layout(&d.target, &ask).map(drop));
    ended(
        d.session
            .document_layout(&d.target, &ask.first(2))
            .map(drop),
    );
    let version = d.version();
    let docs = d.session.documents();
    assert!(docs.cached(&d.path, &version, false).is_none());
    assert!(docs.cached_first(&d.path, &version, false).is_none());
    let held = ShownLayout::new(version, false);
    ended(d.session.document_update(&d.target, &held).map(drop));

    let d = Desk::with("a.pptx", deck(60), short.clone());
    ended(d.session.deck_layout(&d.target, "en").map(drop));
    assert!(d.session.decks().is_empty());

    let d = Desk::with("a.xlsx", sheet(30_000), short);
    ended(d.session.whole_layout(&d.target, SheetRef::First).map(drop));
    // A sheet has all rows or none.
    assert!(d.session.reads().list().is_empty());

    let long = Limits::default().with_read_time(Duration::from_secs(600));
    let d = Desk::with("a.docx", text(50), long);
    assert!(d.session.document_layout(&d.target, &ask).is_ok());
}

/// Starts `read` on a thread, cancels the reads of the file once it is on its way and gives its
/// answer.
fn cancelled<T: Send>(
    d: &Desk,
    read: impl FnOnce() -> Result<T, SessionError> + Send,
) -> Option<SessionError> {
    std::thread::scope(|s| {
        let reader = s.spawn(read);
        wait("the read begins", || !d.session.reads().list().is_empty());
        d.session.cancel_reads(&d.target);
        d.session.close(&d.target);
        reader.join().unwrap().err()
    })
}

#[test]
fn reads_of_a_closed_file_end_and_keep_nothing() {
    let gone = Some(SessionError::Cancelled);
    let d = Desk::new("a.docx", text(30_000));
    let ask = LayoutAsk::new(false);
    let read = || d.session.document_layout(&d.target, &ask);
    assert_eq!(cancelled(&d, read), gone);
    let version = d.version();
    assert!(d
        .session
        .documents()
        .cached(&d.path, &version, false)
        .is_none());

    let d = Desk::new("a.pptx", deck(200));
    let read = || d.session.deck_layout(&d.target, "en");
    assert_eq!(cancelled(&d, read), gone);
    assert!(d.session.decks().is_empty());

    let d = Desk::new("a.xlsx", sheet(60_000));
    let read = || d.session.whole_layout(&d.target, SheetRef::First);
    assert_eq!(cancelled(&d, read), gone);

    // A read that begins later is a new one, and another file is not touched.
    let area = TileArea {
        row: 59_000,
        col: 0,
        rows: 10,
        cols: 5,
    };
    let locale = amba_office::numfmt::Locale::EnUs;
    let tile = d
        .session
        .tile(&d.target, SheetRef::First, area, locale, None);
    assert!(tile.is_ok());
    let reading = d.session.reading(&d.path);
    d.session
        .cancel_reads(&Target::without_revisions("other.xlsx"));
    assert_eq!(reading.run(|| Ok(1)), Ok(1));
}

#[test]
fn a_read_that_waits_for_its_thread_is_cancelled_too() {
    let (session, _host) = host_session(Limits::default());
    let t = Target::without_revisions("a.docx");
    let reading = session.reading(&t.path);
    session.cancel_reads(&t);
    let read = reading.run(|| -> Result<(), _> { panic!("nothing is read") });
    assert_eq!(read, Err(SessionError::Cancelled));
    drop(reading);
    assert!(session.reads().list().is_empty());
}
