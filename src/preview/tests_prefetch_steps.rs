//! The incremental prefetch: one sheet per step, a clicked sheet first, finish per sheet.

use std::time::Instant;

use super::synth::{self, ReportSheet};
use super::*;

const SHEETS: &[ReportSheet<'static>] = &[
    ReportSheet {
        name: "Summary",
        rows: 40,
        cols: 8,
        huge_print_area: false,
    },
    ReportSheet {
        name: "Input",
        rows: 300,
        cols: 12,
        huge_print_area: false,
    },
    ReportSheet {
        name: "Brands",
        rows: 120,
        cols: 10,
        huge_print_area: false,
    },
    ReportSheet {
        name: "Notes",
        rows: 20,
        cols: 4,
        huge_print_area: false,
    },
];

fn open(bytes: &[u8]) -> Document {
    Document::open(bytes, Some("report.xlsx"), &Limits::page()).expect("opens")
}

#[test]
fn steps_read_one_sheet_each_in_tab_order_and_fill_the_caches() {
    fn send<T: Send>() {}
    send::<PrefetchedSheet>();
    send::<PrefetchQueue>();
    let bytes = synth::xlsx_report(SHEETS);
    let mut reference = open(&bytes);
    let mut doc = open(&bytes);
    doc.sheet_complete(0).unwrap();
    let mut prefetch = doc.prefetch_layouts().unwrap();
    assert_eq!(prefetch.sheets(), [1, 2, 3]);
    let mut order = Vec::new();
    while let Some(step) = prefetch.run_next() {
        let step = step.unwrap();
        order.push(step.sheet());
        assert_eq!(prefetch.queue().in_flight(), None);
        let s = step.sheet();
        assert!(doc.finish_prefetched_sheet(step).unwrap());
        assert!(doc.grid.layout(s).is_some() && doc.grid.fonts(s).is_some());
        assert!(doc.grid.drawings(s, doc.locale()).is_some());
    }
    assert_eq!(order, [1, 2, 3]);
    assert!(prefetch.run_next().is_none());
    for s in 1..SHEETS.len() {
        assert_eq!(
            doc.sheet_layout_json(s).unwrap(),
            reference.sheet_layout_json(s).unwrap()
        );
        assert_eq!(doc.sheet_fonts(s).unwrap(), {
            reference.sheet_complete(s).unwrap();
            reference.sheet_fonts(s).unwrap()
        });
    }
}

#[test]
fn prioritize_moves_a_clicked_sheet_to_the_front_from_another_thread() {
    let bytes = synth::xlsx_report(SHEETS);
    let mut doc = open(&bytes);
    let mut prefetch = doc.prefetch_layouts().unwrap();
    assert_eq!(prefetch.sheets(), [0, 1, 2, 3]);
    let first = prefetch.run_next().unwrap().unwrap();
    assert_eq!(first.sheet(), 0);
    let queue = prefetch.queue();
    let ui = std::thread::spawn(move || queue.prioritize(3))
        .join()
        .unwrap();
    assert_eq!(ui, Prioritized::Next);
    assert_eq!(prefetch.sheets(), [3, 1, 2]);
    assert_eq!(
        prefetch.prioritize(0),
        Prioritized::NotQueued,
        "read already"
    );
    assert_eq!(prefetch.prioritize(9), Prioritized::NotQueued);
    // While a step reads a sheet, a click on it is told to wait for that step.
    let queue = prefetch.queue();
    let worker = std::thread::spawn(move || {
        let step = prefetch.run_next();
        (prefetch, step)
    });
    while !worker.is_finished() {
        if queue.in_flight() == Some(3) {
            // In flight, or just finished between the two calls; never queued again.
            let p = queue.prioritize(3);
            assert!(
                matches!(p, Prioritized::InFlight | Prioritized::NotQueued),
                "{p:?}"
            );
            break;
        }
        std::thread::yield_now();
    }
    let (mut prefetch, step) = worker.join().unwrap();
    let step = step.unwrap().unwrap();
    assert_eq!(step.sheet(), 3);
    assert!(doc.finish_prefetched_sheet(step).unwrap());
    assert!(doc.finish_prefetched_sheet(first).unwrap());
    let rest: Vec<usize> = std::iter::from_fn(|| prefetch.run_next())
        .map(|s| s.unwrap().sheet())
        .collect();
    assert_eq!(rest, [1, 2]);
}

#[test]
fn finish_skips_a_sheet_the_document_read_while_the_step_ran() {
    let bytes = synth::xlsx_report(SHEETS);
    let mut doc = open(&bytes);
    let mut prefetch = doc.prefetch_layouts().unwrap();
    prefetch.prioritize(2);
    let step = prefetch.run_next().unwrap().unwrap();
    assert_eq!(step.sheet(), 2);
    // The host read sheet 2 itself meanwhile.
    let own = doc.sheet_layout_json(2).unwrap();
    doc.sheet_complete(2).unwrap();
    let own_complete = doc.sheet_layout_json(2).unwrap();
    assert!(own_complete.contains(r#""complete":true"#), "{own}");
    let kept = doc.grid.layout(2).unwrap();
    assert!(!doc.finish_prefetched_sheet(step).unwrap(), "skipped");
    assert!(std::sync::Arc::ptr_eq(&kept, &doc.grid.layout(2).unwrap()));
    // The batch finish skips it too and counts only what it took.
    let rest = prefetch.run().unwrap();
    assert_eq!(rest.sheets(), [0, 1, 3]);
    doc.sheet_complete(0).unwrap();
    assert_eq!(doc.finish_prefetch(rest).unwrap(), 2);
    // Another document's step is refused.
    let mut other = open(&bytes);
    let theirs = other
        .prefetch_layouts()
        .unwrap()
        .run_next()
        .unwrap()
        .unwrap();
    assert_eq!(doc.finish_prefetched_sheet(theirs), Err(Error::OutOfRange));
}

#[test]
fn cancel_and_deadline_stop_between_steps_and_keep_the_sheet_queued() {
    let bytes = synth::xlsx_report(SHEETS);
    let mut doc = open(&bytes);
    let cancel = Cancel::new();
    doc.set_cancel(Some(&cancel));
    let mut prefetch = doc.prefetch_layouts().unwrap();
    let first = prefetch.run_next().unwrap().unwrap();
    assert_eq!(first.sheet(), 0);
    cancel.cancel();
    assert_eq!(prefetch.run_next().unwrap().err(), Some(Error::Cancelled));
    assert_eq!(
        prefetch.sheets(),
        [1, 2, 3],
        "the stopped sheet stays first"
    );
    assert_eq!(prefetch.queue().in_flight(), None);
    doc.set_cancel(None);
    assert!(doc.finish_prefetched_sheet(first).unwrap());

    doc.set_deadline(Some(Instant::now() + std::time::Duration::from_millis(200)));
    let mut timed = doc.prefetch_layouts().unwrap();
    assert_eq!(timed.sheets(), [1, 2, 3]);
    std::thread::sleep(std::time::Duration::from_millis(250));
    assert_eq!(timed.run_next().unwrap().err(), Some(Error::Timeout));
    assert_eq!(timed.sheets(), [1, 2, 3]);
    assert!(
        doc.grid.layout(1).is_none(),
        "nothing kept from a stopped step"
    );
}
