//! Tests of the cancel token, the legacy converters' deadline, the workbook thumbnail's cell
//! cap, blank embedded thumbnails and the fixed date of a preview.

use std::time::{Duration, Instant};

use super::synth;
use super::*;

#[test]
fn a_token_cancelled_before_the_call_stops_it_at_once() {
    let bytes = synth::docx(30, None);
    let token = Cancel::new();
    token.cancel();
    let limits = Limits::default().with_cancel(&token);
    let t = Instant::now();
    assert_eq!(
        Document::open(&bytes, None, &limits).unwrap_err(),
        Error::Cancelled
    );
    let mut doc = Document::open(&bytes, None, &Limits::default()).unwrap();
    doc.set_cancel(Some(&token));
    assert_eq!(doc.thumbnail(64).unwrap_err(), Error::Cancelled);
    assert_eq!(doc.page_count().unwrap_err(), Error::Cancelled);
    assert!(t.elapsed() < Duration::from_secs(2));
    assert_eq!(Error::Cancelled.to_string(), "the preview was cancelled");
    // Outside a preview call nothing is cancelled.
    assert!(!guard::expired());
}

#[cfg(feature = "fallback-fonts")]
/// Cancels `token` from another thread after `after`, while `work` runs here; `work`'s
/// result and how long it ran past the cancel.
fn cancel_during<T>(
    token: &Cancel,
    after: Duration,
    work: impl FnOnce() -> T,
) -> (T, Option<Duration>) {
    let other = token.clone();
    let fired = std::thread::spawn(move || {
        std::thread::sleep(after);
        other.cancel();
        Instant::now()
    });
    let out = work();
    let end = Instant::now();
    let at = fired.join().unwrap();
    (out, end.checked_duration_since(at))
}

// Lays out text: needs a face.
#[cfg(feature = "fallback-fonts")]
#[test]
fn cancelling_from_another_thread_stops_a_long_layout_and_the_document_stays_usable() {
    // Every page of a long Word document.
    let bytes = synth::docx(300, None);
    let token = Cancel::new();
    let mut doc = Document::open(&bytes, None, &Limits::default().with_cancel(&token)).unwrap();
    let (out, late) = cancel_during(&token, Duration::from_millis(20), || doc.page_count());
    assert_eq!(out, Err(Error::Cancelled));
    let late = late.expect("cancelled while laying out");
    assert!(
        late < Duration::from_millis(1500),
        "{late:?} after the cancel"
    );
    // The next call with a fresh token works.
    doc.set_cancel(Some(&Cancel::new()));
    assert!(doc.page_count().unwrap() > 250);

    // Every row of a large workbook (its PDF).
    #[cfg(feature = "pdf")]
    {
        let bytes = synth::xlsx_streamed_rows(150_000);
        let token = Cancel::new();
        let mut book =
            Document::open(&bytes, None, &Limits::default().with_cancel(&token)).unwrap();
        let (out, late) = cancel_during(&token, Duration::from_millis(20), || {
            book.to_pdf(Some(0..1))
        });
        assert_eq!(out, Err(Error::Cancelled));
        let late = late.expect("cancelled while reading");
        assert!(
            late < Duration::from_millis(1500),
            "{late:?} after the cancel"
        );
        book.set_cancel(None);
        assert!(book.thumbnail(64).is_ok());
    }
}

#[cfg(feature = "legacy")]
#[test]
fn a_binary_conversion_stops_at_the_deadline_inside_its_record_loop() {
    use crate::xls::test_writer::{number, ole, sheet, standard_globals, stream};
    let mut cells = Vec::new();
    for r in 0..40_000u16 {
        for c in 0..4u16 {
            cells.push(number(r, c, 15, f64::from(r) + f64::from(c)));
        }
    }
    let book = ole(
        &stream(&standard_globals(), &[sheet("Data", cells)]),
        "Workbook",
        &[],
    );
    let t = Instant::now();
    Document::open(&book, None, &Limits::default()).expect("converts");
    let full = t.elapsed();
    let soon = Limits::default().with_timeout(full / 10);
    let t = Instant::now();
    assert_eq!(
        Document::open(&book, None, &soon).unwrap_err(),
        Error::Timeout
    );
    assert!(t.elapsed() < full / 2, "{:?} of {full:?}", t.elapsed());
    // Cancelled the same way.
    let token = Cancel::new();
    token.cancel();
    assert_eq!(
        Document::open(&book, None, &Limits::default().with_cancel(&token)).unwrap_err(),
        Error::Cancelled
    );
}

// Draws text: needs a face.
#[cfg(all(feature = "fallback-fonts", feature = "pdf"))]
#[test]
fn a_capped_workbook_thumbnail_draws_the_top_left_cells_and_the_pdf_is_unchanged() {
    let bytes = synth::xlsx_rows(3_000);
    let full_limits = Limits::default().with_max_thumb_cells(usize::MAX);
    let capped_limits = Limits::default().with_max_thumb_cells(40);
    let full = Document::open(&bytes, None, &full_limits)
        .unwrap()
        .thumbnail(400)
        .unwrap();
    let mut doc = Document::open(&bytes, None, &capped_limits).unwrap();
    let capped = doc.thumbnail(400).unwrap();
    match &doc.laid {
        render::Laid::Book(wb, true) => {
            let cells = wb.sheet_at(0).unwrap().cell_count();
            assert!((40..=60).contains(&cells), "{cells} cells read");
        }
        _ => panic!("a capped workbook"),
    }
    assert_eq!((capped.width, capped.height), (full.width, full.height));
    // The header row and the first data rows: the same pixels, and text drawn.
    let band = (capped.width * 4) as usize * (capped.height as usize / 10);
    assert_eq!(capped.rgba[..band], full.rgba[..band]);
    assert!(capped.rgba[..band].chunks(4).any(|p| p[0] < 128));
    // The PDF reads every cell, whatever the thumbnail read before.
    let after = doc.to_pdf(Some(0..3)).unwrap();
    let fresh = Document::open(&bytes, None, &capped_limits)
        .unwrap()
        .to_pdf(Some(0..3))
        .unwrap();
    assert_eq!(after, fresh);
    // Counting tabs works on the capped open.
    assert_eq!(doc.page_count().unwrap(), 1);
}

fn white_png(w: u32, h: u32) -> Vec<u8> {
    let mut pm = tiny_skia::Pixmap::new(w, h).unwrap();
    pm.fill(tiny_skia::Color::WHITE);
    pm.encode_png().unwrap()
}

#[test]
fn a_blank_embedded_thumbnail_is_drawn_instead() {
    let blank = synth::docx(2, Some(&white_png(395, 512)));
    let mut doc = Document::open(&blank, None, &Limits::default()).unwrap();
    assert_eq!(doc.thumbnail(256).unwrap().source, ThumbSource::Rendered);
    let real = synth::docx(2, Some(&synth::png(395, 512)));
    let mut doc = Document::open(&real, None, &Limits::default()).unwrap();
    assert_eq!(doc.thumbnail(256).unwrap().source, ThumbSource::Embedded);
}

#[test]
fn a_preview_takes_a_fixed_today_for_time_period_rules() {
    let xml = br#"<worksheet><conditionalFormatting sqref="A1"><cfRule type="timePeriod" timePeriod="today" priority="1" dxfId="0"><formula>FLOOR(A1,1)=TODAY()</formula></cfRule></conditionalFormatting></worksheet>"#;
    let rules = crate::xlsx::cond_format::parse_conditional_formats(xml);
    let rule = &rules[0].rules[0];
    // 2000-01-01 is serial 36526.
    let cells = |_: u32, _: u32| crate::evaluator::Val::Num(36526.0);
    let in_preview = {
        let _scope = guard::Scope::enter(None, None, 64);
        rule.evaluate((1, 1), 1, 1, &cells)
    };
    assert_eq!(in_preview, Some(true));
    assert_eq!(
        rule.evaluate((1, 1), 1, 1, &cells),
        Some(false),
        "the real today"
    );
}
