//! The marks of old values that need other sheets come after the sheet, with an event, on synthetic
//! workbooks. The writer sets `fullCalcOnLoad`; PROB stands for a function the evaluator does not have.

use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use amba_office::xlsx::tile_codec::{decode_tile, DecodedTile, DecodedValue};
use rust_xlsxwriter::{Formula, Table, TableColumn, Workbook, Worksheet};

use super::*;
use crate::race_tests::owner_types;
use crate::test_store::Desk;

fn formula(ws: &mut Worksheet, row: u32, col: u16, text: &str) {
    let f = Formula::new(text).set_result("1");
    ws.write_formula(row, col, f).unwrap();
}

/// `Data`: A1 reads the last cell of `Other`, B1 a number, `rows` numbers in D. `Other`: `far`
/// formulas in B that all read B1, which is `first`; with `table`, one that names a table, and one
/// whose text does not say what it reads.
fn book(rows: u32, far: u32, first: &str, table: bool) -> Vec<u8> {
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet().set_name("Data").unwrap();
    formula(ws, 0, 0, &format!("Other!B{far}"));
    ws.write_number(0, 1, 7.0).unwrap();
    for r in 0..rows {
        ws.write_number(r, 3, f64::from(r)).unwrap();
    }
    let ws = wb.add_worksheet().set_name("Other").unwrap();
    formula(ws, 0, 1, first);
    for r in 1..far {
        formula(ws, r, 1, &format!("$B$1*{r}"));
    }
    if table {
        let columns = [TableColumn::new().set_header("Qty")];
        let table = Table::new().set_name("Sales").set_columns(&columns);
        ws.write_number(1, 5, 2.0).unwrap();
        ws.add_table(0, 5, 2, 5, &table).unwrap();
        formula(ws, 0, 7, "SUM(Sales[Qty])");
        formula(ws, 1, 7, "INDIRECT(\"F2\")");
    }
    let ws = wb.add_worksheet().set_name("Small").unwrap();
    formula(ws, 0, 0, "Other!B1");
    crate::test_store::as_saved(wb.save_to_buffer().unwrap())
}

const UNKNOWN: &str = "PROB(1,A1:A2)";

/// `Data`: `own` formulas in A that all read the last cell of `Other`, and a number in B1. `Other`:
/// `far` formulas in B that all read the one that cannot be calculated.
fn long_book(own: u32, far: u32) -> Vec<u8> {
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet().set_name("Data").unwrap();
    formula(ws, 0, 0, &format!("Other!B{far}"));
    ws.write_number(0, 1, 7.0).unwrap();
    for r in 1..own {
        formula(ws, r, 0, &format!("$A$1*{r}"));
    }
    let ws = wb.add_worksheet().set_name("Other").unwrap();
    formula(ws, 0, 1, UNKNOWN);
    for r in 1..far {
        formula(ws, r, 1, &format!("$B$1*{r}"));
    }
    crate::test_store::as_saved(wb.save_to_buffer().unwrap())
}

type Ready = (Version, u32, Box<SheetInfo>);

/// A file on a desk, and what is said about its sheets.
fn desk(bytes: Vec<u8>) -> (Desk, Receiver<Ready>) {
    let d = Desk::new("a.xlsx", bytes);
    let (tell, ready) = channel();
    d.host.on_event(move |e| {
        if let SessionEvent::SheetReady {
            version,
            sheet,
            layout,
            ..
        } = e
        {
            let layout = layout.as_ref().unwrap().clone();
            let _ = tell.send((version.clone(), *sheet, layout));
        }
    });
    (d, ready)
}

fn soon(ready: &Receiver<Ready>) -> Ready {
    ready.recv_timeout(Duration::from_secs(60)).unwrap()
}

fn silent(ready: &Receiver<Ready>) -> bool {
    ready.recv_timeout(Duration::from_millis(300)).is_err()
}

fn tile(d: &Desk, sheet: SheetRef<'_>) -> DecodedTile {
    let area = TileArea {
        row: 0,
        col: 0,
        rows: 100,
        cols: 5,
    };
    let bytes = d
        .session
        .tile(&d.target, sheet, area, Locale::EnUs, None)
        .unwrap();
    decode_tile(&bytes).unwrap()
}

fn marked(d: &Desk) -> Vec<(u32, u32)> {
    tile(d, SheetRef::First).outdated
}

#[test]
fn marks_that_need_another_sheet_come_with_one_event() {
    let (d, ready) = desk(book(1, 3, UNKNOWN, false));
    let first = d.session.layout(&d.target, SheetRef::First).unwrap();
    assert!(first.complete);
    // A second view of the file asks meanwhile.
    d.session.layout(&d.target, SheetRef::First).unwrap();
    let (version, sheet, layout) = soon(&ready);
    assert_eq!((version, sheet), (d.version(), 0));
    assert!(layout.complete && layout.file_version == first.file_version);
    assert_eq!(layout.layout, first.layout);
    assert_eq!(marked(&d), [(0, 0)]);
    assert!(silent(&ready), "one event for one look");
    d.session.layout(&d.target, SheetRef::First).unwrap();
    assert!(silent(&ready), "nothing is missing any more");
}

#[test]
fn no_event_when_no_mark_was_missing() {
    let (d, ready) = desk(book(1, 3, "1+1", false));
    d.session.layout(&d.target, SheetRef::First).unwrap();
    assert!(silent(&ready) && marked(&d).is_empty());
}

#[test]
fn a_large_sheet_is_whole_first_and_marked_then() {
    let (d, ready) = desk(book(12_000, 3, UNKNOWN, false));
    let head = d.session.layout(&d.target, SheetRef::First).unwrap();
    assert!(!head.complete);
    let (rest, marks) = (soon(&ready), soon(&ready));
    assert_eq!(rest.0, marks.0);
    assert!(rest.2.complete && rest.2.layout == marks.2.layout);
    assert_eq!(marked(&d), [(0, 0)]);
    assert!(silent(&ready));
}

/// The edit makes a new version while the look at the old one runs.
#[test]
fn an_edit_during_the_look_gets_the_marks_of_its_own_version_only() {
    let (d, ready) = desk(book(1, 3, UNKNOWN, false));
    let (_, look) = d.session.layout_head(&d.target, SheetRef::First).unwrap();
    let look = look.expect("marks are missing");
    owner_types(&d.session, &d.target, (0, 1), "8", &look.version).unwrap();
    assert!(d.version() != look.version);
    let reading = d.session.reading(&d.path);
    d.session.read_rest(&d.path, &look, true, &reading);
    assert!(silent(&ready), "the old version is shown nowhere");
    let new = |d: &Desk| {
        let cells = tile(d, SheetRef::First).cells;
        let at = cells.iter().find(|c| (c.row, c.col) == (0, 1)).unwrap();
        at.value.clone()
    };
    assert_eq!(new(&d), DecodedValue::Number(8.0));

    d.session.layout(&d.target, SheetRef::First).unwrap();
    assert_eq!(soon(&ready).0, d.version());
    assert_eq!(marked(&d), [(0, 0)]);
    assert_eq!(new(&d), DecodedValue::Number(8.0));
}

/// An edit that calculates the workbook reads the sheet again, and what the other sheets say too.
#[test]
fn a_sheet_that_an_edit_reads_again_is_never_shown_without_its_marks() {
    let (d, ready) = desk(book(1, 3, UNKNOWN, true));
    d.session.layout(&d.target, SheetRef::First).unwrap();
    soon(&ready);
    let out = owner_types(&d.session, &d.target, (0, 1), "8", &d.version()).unwrap();
    assert!(!out.write.report.fast);
    assert_eq!(marked(&d), [(0, 0)]);
    d.session.layout(&d.target, SheetRef::First).unwrap();
    assert!(silent(&ready), "nothing is missing");
    assert_eq!(marked(&d), [(0, 0)]);
}

/// Too many formulas to mark at once: the old marks are shown until the new ones are made.
#[test]
fn a_long_sheet_keeps_its_marks_through_an_edit() {
    let (d, ready) = desk(long_book(60_000, 3));
    d.session.layout(&d.target, SheetRef::First).unwrap();
    // The rest of the sheet, and its marks.
    soon(&ready);
    soon(&ready);
    assert_eq!(marked(&d).len(), 100);
    let out = owner_types(&d.session, &d.target, (0, 1), "8", &d.version()).unwrap();
    assert!(out.write.report.fast);
    d.session.layout_head(&d.target, SheetRef::First).unwrap();
    assert!(d.view().marks_open(0), "the look is still to come");
    assert_eq!(marked(&d).len(), 100);
    d.session.layout(&d.target, SheetRef::First).unwrap();
    let start = Instant::now();
    while d.view().marks_open(0) {
        assert_eq!(marked(&d).len(), 100);
        assert!(start.elapsed() < Duration::from_secs(60));
    }
    assert_eq!(marked(&d).len(), 100);
    assert!(silent(&ready), "they are the same");
}

#[test]
fn the_whole_layout_has_all_marks_without_an_event() {
    for rows in [1, 12_000] {
        let (d, ready) = desk(book(rows, 3, UNKNOWN, false));
        d.session.whole_layout(&d.target, SheetRef::First).unwrap();
        assert_eq!(marked(&d), [(0, 0)], "{rows}");
        assert!(silent(&ready));
    }
}

/// How long a layout and the slowest tile take while the marks are being made, and when they came.
fn waits(d: &Desk, sheet: SheetRef<'_>, ready: &Receiver<Ready>, events: usize) -> String {
    let start = Instant::now();
    d.session.layout(&d.target, sheet).unwrap();
    let layout = start.elapsed();
    let (mut slowest, mut seen, mut tiles) = (Duration::ZERO, 0, 0);
    while tiles == 0 || seen < events {
        let t = Instant::now();
        tile(d, sheet);
        slowest = slowest.max(t.elapsed());
        tiles += 1;
        seen += ready.try_iter().count();
        assert!(start.elapsed() < Duration::from_secs(60), "{seen} events");
    }
    let all = start.elapsed();
    format!(
        "layout {layout:.1?}, slowest of {tiles} tiles {slowest:.1?}, all marks after {all:.1?}"
    )
}

/// `Other` is just under the 8 MB that are read of other sheets.
#[test]
#[ignore = "timing report; run on demand"]
fn no_layout_and_no_tile_waits_for_the_marks() {
    const FAR: u32 = 105_000;
    for first in ["1+1", UNKNOWN] {
        let events = usize::from(first == UNKNOWN);
        let (d, ready) = desk(book(1, FAR, first, false));
        let one = waits(&d, SheetRef::First, &ready, events);
        eprintln!("1. first opening, B1 = {first}: {one}");
        let (d, ready) = desk(book(1, FAR, first, false));
        d.session.layout(&d.target, SheetRef::First).unwrap();
        // One event for each of the two sheets.
        let two = waits(&d, SheetRef::Name("Small"), &ready, 2 * events);
        eprintln!("2. another sheet during the look, B1 = {first}: {two}");
    }
    for own in [50_000, 50_001, 100_000] {
        let (d, ready) = desk(long_book(own, FAR));
        d.session.layout(&d.target, SheetRef::First).unwrap();
        soon(&ready);
        soon(&ready);
        owner_types(&d.session, &d.target, (0, 1), "8", &d.version()).unwrap();
        let three = waits(&d, SheetRef::First, &ready, 0);
        // Also while the look at so many formulas is still to come.
        assert_eq!(marked(&d).len(), 100);
        eprintln!("3. after an edit, {own} own formulas, the other sheet kept: {three}");
    }
    let (d, ready) = desk(book(1, FAR, UNKNOWN, true));
    d.session.layout(&d.target, SheetRef::First).unwrap();
    soon(&ready);
    owner_types(&d.session, &d.target, (0, 1), "8", &d.version()).unwrap();
    let four = waits(&d, SheetRef::First, &ready, 0);
    eprintln!("4. after an edit, the other sheet names a table: {four}");
}
