//! Switching sheets of a multi-sheet workbook: per-sheet caches, cheap sheet names and lazy
//! page counts, background prefetch.

use std::time::{Duration, Instant};

use super::synth::{self, ReportSheet};
use super::*;

/// The report's shape, smaller (debug builds): the input sheet is longer than a head.
const SHEETS: &[ReportSheet<'static>] = &[
    ReportSheet {
        name: "Summary",
        rows: 60,
        cols: 12,
        huge_print_area: false,
    },
    ReportSheet {
        name: "Input",
        rows: 3_000,
        cols: 30,
        huge_print_area: false,
    },
    ReportSheet {
        name: "Brands",
        rows: 400,
        cols: 20,
        huge_print_area: false,
    },
    ReportSheet {
        name: "Lists",
        rows: 200,
        cols: 8,
        huge_print_area: true,
    },
    ReportSheet {
        name: "Notes",
        rows: 30,
        cols: 4,
        huge_print_area: false,
    },
];

fn open(bytes: &[u8]) -> Document {
    Document::open(bytes, Some("report.xlsx"), &Limits::page()).expect("opens")
}

/// Layout JSON, fonts and a tile of each sheet of a fresh document read in full.
fn reference(bytes: &[u8]) -> Vec<(String, Vec<FontUse>, Vec<u8>)> {
    let mut doc = open(bytes);
    (0..SHEETS.len())
        .map(|s| {
            doc.sheet_complete(s).unwrap();
            (
                doc.sheet_layout_json(s).unwrap(),
                doc.sheet_fonts(s).unwrap(),
                doc.sheet_tile(s, 0..64, 0..32).unwrap(),
            )
        })
        .collect()
}

fn timed<T>(f: impl FnOnce() -> T) -> (T, Duration) {
    let t = Instant::now();
    let out = f();
    (out, t.elapsed())
}

#[test]
fn switching_back_to_a_sheet_read_in_full_is_a_cache_hit() {
    let bytes = synth::xlsx_report(SHEETS);
    let want = reference(&bytes);
    let mut doc = open(&bytes);
    // The input sheet's head first: partial layouts are not kept.
    let partial = doc.sheet_layout(1).unwrap();
    assert!(!partial.complete);
    assert!(!doc
        .sheet_layout_json(1)
        .unwrap()
        .contains(r#""complete":true"#));
    for s in 0..SHEETS.len() {
        doc.sheet_complete(s).unwrap();
    }
    // More whole sheets than the workbook keeps parsed: the document keeps them all.
    assert_eq!(doc.grid.kept_tabs().len(), SHEETS.len());
    for round in 0..3 {
        for (s, (json, fonts, tile)) in want.iter().enumerate() {
            let (got, t_json) = timed(|| doc.sheet_layout_json(s).unwrap());
            let (got_fonts, t_fonts) = timed(|| doc.sheet_fonts(s).unwrap());
            assert_eq!(&got, json, "round {round} sheet {s}");
            assert_eq!(&got_fonts, fonts, "round {round} sheet {s}");
            assert_eq!(&doc.sheet_tile(s, 0..64, 0..32).unwrap(), tile);
            assert!(doc.sheet_layout(s).unwrap().complete);
            // Microseconds in a release build; a generous bound for debug ones.
            assert!(t_json < Duration::from_millis(20), "json {t_json:?}");
            assert!(t_fonts < Duration::from_millis(20), "fonts {t_fonts:?}");
        }
    }
    // The locale changes number formats only: the layouts and fonts stay kept.
    doc.set_locale(crate::numfmt::Locale::ViVn);
    assert_eq!(doc.sheet_layout_json(1).unwrap(), want[1].0);
    // A cancelled token stops a cache hit too, and the document stays usable.
    let cancel = Cancel::new();
    cancel.cancel();
    doc.set_cancel(Some(&cancel));
    assert_eq!(doc.sheet_layout_json(1), Err(Error::Cancelled));
    assert_eq!(doc.sheet_fonts(1), Err(Error::Cancelled));
    doc.set_cancel(None);
    assert_eq!(doc.sheet_layout_json(1).unwrap(), want[1].0);
}

#[test]
fn a_loaded_sheet_keeps_its_layout_for_the_next_switch() {
    let bytes = synth::xlsx_report(SHEETS);
    let want = reference(&bytes);
    let mut doc = open(&bytes);
    doc.sheet_tile(1, 0..64, 0..32).unwrap();
    let loaded = doc.sheet_loader(1).unwrap().load().unwrap();
    doc.finish_sheet(loaded).unwrap();
    for s in [0, 2, 3, 4] {
        doc.sheet_complete(s).unwrap();
    }
    assert_eq!(doc.sheet_layout_json(1).unwrap(), want[1].0);
    assert_eq!(doc.sheet_tile(1, 64..128, 0..32).unwrap(), {
        let mut fresh = open(&bytes);
        fresh.sheet_complete(1).unwrap();
        fresh.sheet_tile(1, 64..128, 0..32).unwrap()
    });
}

#[test]
fn sheet_names_are_cheap_and_page_counts_come_per_sheet() {
    let bytes = synth::xlsx_report(SHEETS);
    let mut doc = open(&bytes);
    let names = doc.sheet_names().unwrap();
    assert_eq!(names, ["Summary", "Input", "Brands", "Lists", "Notes"]);
    // Names read no sheet.
    assert!(doc.grid.kept_tabs().is_empty());
    let huge = doc.sheet_page_count(3).unwrap_err();
    assert!(
        matches!(&huge, Error::Corrupt(m) if m.contains("more than 5000 pages")),
        "{huge:?}"
    );
    assert!(doc.sheet_page_count(0).unwrap() >= 1);
    assert_eq!(doc.sheet_page_count(9), Err(Error::OutOfRange));

    // The list never fails for one sheet: it reports the error on that sheet.
    let sheets = doc.sheets().unwrap();
    assert_eq!(sheets.len(), 5);
    for (s, info) in sheets.iter().enumerate() {
        assert_eq!(info.name, names[s]);
        if s == 3 {
            assert_eq!((info.pages, info.pages_error.as_ref()), (0, Some(&huge)));
        } else {
            assert_eq!(info.pages_error, None);
            assert_eq!(info.pages, doc.sheet_page_count(s).unwrap());
            assert!(info.pages >= 1);
        }
    }
    // A planned sheet pages as before.
    assert!(doc.sheet_page_display(1, 0).is_ok());
    let mut words = open(&synth::docx(1, None));
    assert_eq!(words.sheet_names(), Err(Error::Unsupported(Format::Docx)));
    assert_eq!(
        words.sheet_page_count(0),
        Err(Error::Unsupported(Format::Docx))
    );
}

#[test]
fn a_prefetch_on_another_thread_fills_every_sheet_cache() {
    fn send<T: Send>() {}
    send::<LayoutPrefetch>();
    send::<PrefetchedLayouts>();
    let bytes = synth::xlsx_report(SHEETS);
    let want = reference(&bytes);
    let mut doc = open(&bytes);
    // The first sheet is shown (read in full, its fonts registered) before the prefetch.
    doc.sheet_complete(0).unwrap();
    doc.sheet_fonts(0).unwrap();
    let prefetch = doc.prefetch_layouts().unwrap();
    assert_eq!(prefetch.sheets(), [1, 2, 3, 4]);
    let done = std::thread::spawn(move || prefetch.run())
        .join()
        .unwrap()
        .unwrap();
    assert_eq!(done.sheets(), [1, 2, 3, 4]);
    assert_eq!(doc.finish_prefetch(done).unwrap(), 4);
    assert_eq!(
        doc.grid.kept_tabs().last(),
        Some(&0),
        "the sheet in use stays most recent"
    );
    for (s, (json, fonts, tile)) in want.iter().enumerate() {
        let (got, t) = timed(|| doc.sheet_layout_json(s).unwrap());
        assert_eq!(&got, json, "sheet {s}");
        assert!(t < Duration::from_millis(20), "{t:?}");
        assert_eq!(&doc.sheet_fonts(s).unwrap(), fonts);
        assert_eq!(&doc.sheet_tile(s, 0..64, 0..32).unwrap(), tile);
    }
    assert!(doc.prefetch_layouts().unwrap().sheets().is_empty());

    // A sheet read in full whose fonts were never asked for is not read again.
    let mut fresh = open(&bytes);
    fresh.sheet_complete(0).unwrap();
    assert_eq!(fresh.prefetch_layouts().unwrap().sheets(), [1, 2, 3, 4]);
    assert_eq!(&fresh.sheet_fonts(0).unwrap(), &want[0].1);

    // Another document's prefetch is refused; a cancelled one keeps nothing.
    let mut other = open(&bytes);
    let theirs = other.prefetch_layouts().unwrap().run().unwrap();
    assert_eq!(doc.finish_prefetch(theirs), Err(Error::OutOfRange));
    let cancel = Cancel::new();
    other.set_cancel(Some(&cancel));
    let stopped = other.prefetch_layouts().unwrap();
    cancel.cancel();
    assert_eq!(stopped.run().err(), Some(Error::Cancelled));
    other.set_deadline(Some(Instant::now()));
    other.set_cancel(None);
    let timed_out = other.prefetch_layouts();
    assert_eq!(timed_out.err(), Some(Error::Timeout));
    assert!(other.grid.kept_tabs().is_empty());

    let mut words = open(&synth::docx(1, None));
    assert_eq!(
        words.prefetch_layouts().err(),
        Some(Error::Unsupported(Format::Docx))
    );
}

/// The switch profile on the bench's full-size report (release:
/// `cargo test --release --lib switch_profile -- --ignored --nocapture`).
#[test]
#[ignore]
fn switch_profile() {
    let bytes = synth::xlsx_report(synth::REPORT_SHEETS);
    let mut doc = open(&bytes);
    for s in 0..synth::REPORT_SHEETS.len() {
        let (_, t) = timed(|| doc.sheet_complete(s).unwrap());
        eprintln!("sheet {s}: complete {t:?}");
    }
    for round in 0..2 {
        for s in 0..synth::REPORT_SHEETS.len() {
            let (j, a) = timed(|| doc.sheet_layout_json(s).unwrap());
            let (_, b) = timed(|| doc.sheet_fonts(s).unwrap());
            let (_, c) = timed(|| doc.sheet_tile(s, 0..64, 0..32).unwrap());
            eprintln!(
                "round {round} sheet {s}: json {a:?} ({} B), fonts {b:?}, tile {c:?}",
                j.len()
            );
        }
    }
}
