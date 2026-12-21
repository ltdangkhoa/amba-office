//! A workbook find that has to read a sheet first stops soon after its cancel, even in the
//! middle of the read, and the workbook keeps nothing of the sheet it was reading.

use std::time::{Duration, Instant};

use super::*;
use crate::numfmt::Locale;
use crate::xlsx::cell_patch::tests::{long_book, Extra};
use crate::xlsx::view::ViewWorkbook;

/// Loose for CI: the read checks the token every 256 rows (about 1–2 ms of parsing here).
const MAX_LAG: Duration = Duration::from_millis(250);

#[test]
fn a_cancel_while_a_sheet_is_read_returns_soon_and_keeps_nothing() {
    let bytes = long_book(200_000, &Extra::default());
    // How long reading the sheet takes here.
    let probe = ViewWorkbook::from_bytes(bytes.clone()).unwrap();
    let t = Instant::now();
    let whole = probe.sheet_at(0).unwrap();
    let read = t.elapsed();
    assert!(
        read > Duration::from_millis(120),
        "the sheet reads in {read:?}: too fast to cancel in the middle"
    );

    let wb = ViewWorkbook::from_bytes(bytes).unwrap();
    let table = wb.style_table(Locale::default()).unwrap();
    let mut finder = ViewFinder::new();
    let opts = FindOptions::default();

    // A token cancelled before the call: the sheet is not read at all.
    let token = Cancel::new();
    token.cancel();
    let t = Instant::now();
    let got = finder.workbook_find_page(
        &wb,
        &table,
        &[0],
        "zzz",
        opts,
        (0, 0, 0),
        10,
        &Limits::default().with_cancel(&token),
    );
    assert_eq!(got, Err(Error::Cancelled));
    assert!(t.elapsed() < MAX_LAG, "{:?}", t.elapsed());
    assert_eq!(wb.parsed_sheet_count(), 0);

    // A cancel a quarter of the way into the read.
    let token = Cancel::new();
    let other = token.clone();
    let wait = read / 4;
    let canceller = std::thread::spawn(move || {
        std::thread::sleep(wait);
        let at = Instant::now();
        other.cancel();
        at
    });
    let start = Instant::now();
    let got = finder.workbook_find_page(
        &wb,
        &table,
        &[0],
        "zzz",
        opts,
        (0, 0, 0),
        10,
        &Limits::default().with_cancel(&token),
    );
    let returned = Instant::now();
    let cancelled_at = canceller.join().unwrap();
    assert_eq!(got, Err(Error::Cancelled));
    let lag = returned.saturating_duration_since(cancelled_at);
    assert!(
        lag < MAX_LAG,
        "returned {lag:?} after the cancel (a whole read takes {read:?})"
    );
    assert!(
        returned - start < read,
        "the read was not stopped: {:?} of {read:?}",
        returned - start
    );
    eprintln!(
        "cancel lag while reading: {:.1} ms (whole read {:.0} ms)",
        lag.as_secs_f64() * 1000.0,
        read.as_secs_f64() * 1000.0
    );
    // Nothing of the half-read sheet is kept.
    assert_eq!(wb.parsed_sheet_count(), 0, "a half-read sheet was kept");

    // The next find reads the sheet whole and finds what is there.
    let page = finder
        .workbook_find_page(
            &wb,
            &table,
            &[0],
            "KH-007",
            opts,
            (0, 0, 0),
            5,
            &Limits::default(),
        )
        .unwrap();
    assert_eq!(page.cells.len(), 5);
    assert_eq!(wb.parsed_sheet_count(), 1);
    let s = wb.sheet_at(0).unwrap();
    assert_eq!(s.cell_count(), whole.cell_count());
    assert_eq!(s.held_cell_count(), whole.held_cell_count());
    assert_eq!(s.shown_range(), whole.shown_range());
    assert_eq!(s.row_metas(), whole.row_metas());
    assert_eq!(s.cell(150_000, 7), whole.cell(150_000, 7));
}
