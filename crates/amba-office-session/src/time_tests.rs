//! Workbooks with `TODAY()` in a session that knows the time: what is shown, what is written, and
//! that opening writes nothing. The clock is set by the test.

use std::sync::{Arc, Mutex};

use amba_office::clock::LocalTime;
use amba_office::numfmt::Locale;
use amba_office::text::FontLibrary;
use amba_office::xlsx::ops::{parse_ops, Op};
use amba_office::xlsx::view::{CellValue, ViewWorkbook};
use serde_json::{json, Value};

use crate::plan_sizes::ColSize;
use crate::test_store::{Desk, Host};
use crate::{
    Actor, CellBatch, CellEdit, Limits, OpsOptions, Ports, Precondition, Recorded, Session,
    WriteMeta, WriteOutcome,
};

/// The hands of a clock the test moves, and how often it was read.
#[derive(Clone)]
struct Wall(Arc<Mutex<(Option<LocalTime>, usize)>>);

impl Wall {
    fn at(day: u32) -> Wall {
        Wall(Arc::new(Mutex::new((noon(day), 0))))
    }

    fn move_to(&self, day: u32) {
        self.0.lock().unwrap().0 = noon(day);
    }

    fn read(&self) -> Option<LocalTime> {
        let mut wall = self.0.lock().unwrap();
        wall.1 += 1;
        wall.0
    }

    fn reads(&self) -> usize {
        self.0.lock().unwrap().1
    }
}

/// Noon of a day in March 2026: the 15th is 46096.
fn noon(day: u32) -> Option<LocalTime> {
    LocalTime::new(2026, 3, day, 12, 0, 0)
}

/// Saved on another day: `Bills` asks for the time, `Sum` reads it, `Other` does not.
fn bills() -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let formula = |f: &str, saved: &str| rust_xlsxwriter::Formula::new(f).set_result(saved);
    let s = wb.add_worksheet().set_name("Bills").unwrap();
    s.write(0, 0, 46_090).unwrap();
    s.write(0, 1, formula("=TODAY()-A1", "1")).unwrap();
    s.write(1, 0, 46_091).unwrap();
    s.write(1, 1, formula("=TODAY()-A2", "0")).unwrap();
    let s = wb.add_worksheet().set_name("Sum").unwrap();
    s.write(0, 0, formula("=SUM(Bills!B1:B2)", "1")).unwrap();
    let s = wb.add_worksheet().set_name("Other").unwrap();
    s.write(0, 0, 1).unwrap();
    wb.save_to_buffer().unwrap()
}

/// A desk whose session reads `wall`.
fn desk(bytes: Vec<u8>, wall: &Wall) -> Desk {
    let mut desk = Desk::new("bills.xlsx", bytes);
    let host = Arc::new(Host::default());
    let wall = wall.clone();
    let ports = Ports::new(FontLibrary::bundled())
        .with_events(host.clone())
        .with_revisions(host.clone())
        .with_busy(host.clone())
        .with_clock(move || wall.read());
    desk.session = Session::new(ports, Limits::default());
    desk.host = host;
    desk
}

/// `B1` and `B2` of `Bills`, and `A1` of `Sum`.
fn days(wb: &ViewWorkbook) -> [f64; 3] {
    [("Bills", 0, 1), ("Bills", 1, 1), ("Sum", 0, 0)].map(|(sheet, row, col)| {
        match wb.sheet(sheet).unwrap().cell(row, col).unwrap().value {
            CellValue::Number(n) => n,
            other => panic!("{other:?}"),
        }
    })
}

fn saved(d: &Desk) -> [f64; 3] {
    days(&ViewWorkbook::from_bytes(d.bytes()).unwrap())
}

fn owner() -> WriteMeta<'static> {
    WriteMeta::new(&Actor::Owner, "grid")
}

fn apply(d: &Desk, ops: Value) -> WriteOutcome {
    let ops: Vec<Op> = parse_ops(&ops).unwrap();
    let base = Precondition::Version(d.version());
    d.session
        .apply_ops(&d.target, &ops, &base, OpsOptions::default(), &owner())
        .unwrap()
}

fn type_in(d: &Desk, sheet: &str, row: u32, col: u32, text: &str) -> WriteOutcome {
    let cells = [CellEdit::new(row, col, text)];
    let batch = CellBatch::new(sheet, &cells, Locale::EnUs);
    let out = d
        .session
        .edit_cells(&d.target, batch, &d.version(), &owner());
    out.unwrap().write
}

fn undo(d: &Desk, out: &WriteOutcome) {
    let rev = out.recorded.revision().unwrap();
    d.session
        .undo(&d.target, rev, &d.version(), &owner())
        .unwrap();
    assert!(d.bytes() == d.original, "byte for byte");
}

#[test]
fn opening_shows_today_and_writes_nothing() {
    let wall = Wall::at(15);
    let d = desk(bills(), &wall);
    d.session.open(&d.target).unwrap();
    assert_eq!(days(&d.view()), [6.0, 5.0, 11.0]);
    // One moment for the opened file, however long it is looked at.
    wall.move_to(16);
    assert_eq!(days(&d.view()), [6.0, 5.0, 11.0]);
    assert_eq!(wall.reads(), 1);
    d.assert_untouched();
    // Without a clock, the file.
    let plain = Desk::new("bills.xlsx", bills());
    assert_eq!(days(&plain.view()), [1.0, 0.0, 1.0]);
}

#[test]
fn every_kind_of_edit_saves_the_values_of_its_moment() {
    let wall = Wall::at(15);
    let d = desk(bills(), &wall);
    let _ = d.view();
    wall.move_to(16);
    let expected = [7.0, 6.0, 13.0];
    type Edit<'a> = Box<dyn Fn() -> WriteOutcome + 'a>;
    let edits: [(&str, Edit<'_>); 5] = [
        (
            "typed elsewhere",
            Box::new(|| type_in(&d, "Other", 0, 0, "5")),
        ),
        ("typed beside", Box::new(|| type_in(&d, "Bills", 4, 4, "5"))),
        (
            "operation",
            Box::new(|| {
                apply(
                    &d,
                    json!([{ "op": "set_cells", "sheet": "Other",
                        "cells": [{ "ref": "B1", "value": 2 }] }]),
                )
            }),
        ),
        (
            "format",
            Box::new(|| {
                apply(
                    &d,
                    json!([{ "op": "set_format", "sheet": "Other", "range": "A1",
                        "style": { "bold": true } }]),
                )
            }),
        ),
        (
            "size",
            Box::new(|| {
                let wide = [ColSize {
                    col: 0,
                    width: 30.0,
                }];
                let base = d.version();
                let out = d
                    .session
                    .resize(&d.target, "Other", &wide, &[], &base, &owner());
                out.unwrap().write
            }),
        ),
    ];
    for (name, edit) in &edits {
        let before = wall.reads();
        let out = edit();
        assert_eq!(wall.reads() - before, 1, "{name}: one moment");
        assert_eq!(saved(&d), expected, "{name}");
        assert_eq!(days(&d.view()), expected, "{name}");
        undo(&d, &out);
        assert_eq!(days(&d.view()), expected, "{name}: shown after the undo");
    }
}

/// The moment of the check is that of the write: a clock that moves with every question passes.
#[test]
fn a_clock_that_never_stands_still() {
    let seconds = Mutex::new(0);
    let ports_clock = move || {
        let mut s = seconds.lock().unwrap();
        *s += 1;
        LocalTime::new(2026, 3, 15, 23, 59, 50 + *s)
    };
    let mut wb = rust_xlsxwriter::Workbook::new();
    let s = wb.add_worksheet().set_name("Bills").unwrap();
    let now = rust_xlsxwriter::Formula::new("=NOW()").set_result("1");
    s.write(0, 0, now).unwrap();
    let mut d = Desk::new("now.xlsx", wb.save_to_buffer().unwrap());
    let ports = Ports::new(FontLibrary::bundled())
        .with_revisions(d.host.clone())
        .with_clock(ports_clock);
    d.session = Session::new(ports, Limits::default());
    let out = type_in(&d, "Bills", 0, 1, "5");
    let value = |wb: &ViewWorkbook| {
        let sheet = wb.sheet("Bills").unwrap();
        let value = sheet.cell(0, 0).unwrap().value;
        format!("{value:?}")
    };
    let written = ViewWorkbook::from_bytes(d.bytes()).unwrap();
    assert_eq!(value(&d.view()), value(&written));
    undo(&d, &out);
}

/// Rows that were in order stay a change of nothing, although the days are new.
#[test]
fn a_sort_of_rows_in_order_writes_nothing() {
    let d = desk(crate::test_store::as_saved(bills()), &Wall::at(15));
    let sort = |desc| {
        json!([{ "op": "sort_range", "sheet": "Bills", "range": "A1:B2",
            "key": "B", "descending": desc }])
    };
    let out = apply(&d, sort(true));
    assert!(matches!(out.recorded, Recorded::Unchanged));
    d.assert_untouched();
    let out = apply(&d, sort(false));
    assert_eq!(saved(&d), [5.0, 6.0, 11.0]);
    undo(&d, &out);
}

/// Calculated by hand: an edit leaves the values that were there, says that they wait, and a
/// calculation asked for ends it.
#[test]
fn a_workbook_calculated_by_hand_waits() {
    use amba_office::verifier::package::Package;
    let mut p = Package::open(bills()).unwrap();
    let xml = p.read_str("xl/workbook.xml").unwrap();
    let from = xml.find("<calcPr").unwrap();
    let to = from + xml[from..].find("/>").unwrap() + 2;
    let hand = r#"<calcPr calcId="191029" calcMode="manual"/>"#;
    p.write(
        "xl/workbook.xml",
        format!("{}{hand}{}", &xml[..from], &xml[to..]).into_bytes(),
    );
    let d = desk(p.save().unwrap(), &Wall::at(15));
    let waits = |d: &Desk| {
        d.session
            .layout(&d.target, Some("Sum").into())
            .unwrap()
            .values_wait
    };
    assert_eq!(days(&d.view()), [1.0, 0.0, 1.0]);
    assert!(!waits(&d));
    type_in(&d, "Bills", 0, 0, "46000");
    assert_eq!(days(&d.view()), [1.0, 0.0, 1.0]);
    assert!(waits(&d));
    apply(&d, json!([{"op": "calculate"}]));
    assert_eq!(days(&d.view()), [96.0, 5.0, 101.0]);
    assert_eq!(saved(&d), [96.0, 5.0, 101.0]);
    assert!(!waits(&d));
}
