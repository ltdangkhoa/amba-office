//! Formats and merges through the session: spliced where that is possible, else written by the
//! engine byte for byte as before; the open view after them, and undo.

use amba_office::edit::edit_xlsx_bytes;
use amba_office::verifier::package::Package;
use amba_office::xlsx::ops::parse_ops;
use rust_xlsxwriter::{Format as CellFormat, Formula, Workbook as Writer};
use serde_json::{json, Value};

use super::*;
use crate::plan_format::{plan_format, FormatAction};
use crate::test_store::Desk;
use crate::{Actor, CellArea, CellBatch, CellEdit};

const SHEET: &str = "xl/worksheets/sheet1.xml";

/// `Data`: numbers in A1:C8, sums in D, a merge F1:G2; `Other`: one formula.
fn book() -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    for r in 0..8u32 {
        for c in 0..3u16 {
            s.write_number(r, c, f64::from(r) + 1.0).unwrap();
        }
        let sum = Formula::new(format!("=SUM(A{0}:C{0})", r + 1));
        let sum = sum.set_result((3 * (r + 1)).to_string());
        s.write_formula(r, 3, sum).unwrap();
    }
    s.merge_range(0, 5, 1, 6, "merged", &CellFormat::new())
        .unwrap();
    let o = wb.add_worksheet().set_name("Other").unwrap();
    let one = Formula::new("=Data!A1").set_result("1");
    o.write_formula(0, 0, one).unwrap();
    wb.save_to_buffer().unwrap()
}

fn with_part(book: &[u8], part: &str, f: impl Fn(String) -> String) -> Vec<u8> {
    let mut p = Package::open(book.to_vec()).unwrap();
    let old = p.read_str(part).unwrap();
    let new = f(old.clone());
    assert!(new != old, "{part} is as it was");
    p.write(part, new.into_bytes());
    p.save().unwrap()
}

fn bold(range: &str) -> Value {
    json!({ "op": "set_format", "sheet": "Data", "range": range, "style": { "bold": true } })
}

fn meta() -> WriteMeta<'static> {
    WriteMeta::new(&Actor::Owner, "grid")
}

fn apply_to(d: &Desk, ops: &[Op], o: OpsOptions) -> WriteOutcome {
    let base = Precondition::Version(d.version());
    let out = d.session.apply_ops(&d.target, ops, &base, o, &meta());
    out.unwrap()
}

fn undo(d: &Desk, out: &WriteOutcome) {
    let rev = out.recorded.revision().unwrap();
    let done = d.session.undo(&d.target, rev, &d.version(), &meta());
    done.unwrap();
}

fn area(first_row: u32, first_col: u32, last_row: u32, last_col: u32) -> CellArea {
    CellArea {
        first_row,
        first_col,
        last_row,
        last_col,
    }
}

/// Each kind of batch the splice leaves alone gives the engine's bytes.
#[test]
fn what_is_not_spliced_is_written_by_the_engine() {
    let plain = book();
    let uncached = with_part(&plain, SHEET, |s| s.replace("<v>12</v>", ""));
    let elsewhere = with_part(&plain, "xl/worksheets/sheet2.xml", |s| {
        s.replace("<v>1</v>", "")
    });
    let empty_row = with_part(&plain, SHEET, |s| {
        s.replace("</sheetData>", r#"<row r="12"/></sheetData>"#)
    });
    let comment = with_part(&plain, SHEET, |s| {
        s.replace("<pageMargins", "<!-- note --><pageMargins")
    });
    let blank = {
        let mut wb = Writer::new();
        wb.add_worksheet().set_name("Data").unwrap();
        wb.save_to_buffer().unwrap()
    };
    let copy = |from: &str, to: &str| json!({ "op": "copy_format", "sheet": "Data", "from": from, "to": to });
    let set = json!({ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "A2", "value": 5 }] });
    let other =
        json!({ "op": "set_format", "sheet": "Other", "range": "A1", "style": { "bold": true } });
    let from =
        json!({ "op": "set_format", "sheet": "Data", "range": "A2", "style_from": "Other!A1" });
    let clear =
        json!({ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "B2", "value": null }] });
    let merge = json!({ "op": "merge_cells", "sheet": "Data", "range": "A2:B2" });
    for (what, input, v) in [
        ("a value too", &plain, json!([bold("A2"), set])),
        ("a merge that empties cells", &plain, json!([clear, merge])),
        ("two sheets", &plain, json!([bold("A2"), other])),
        ("whole columns", &plain, json!([bold("B:C")])),
        ("whole rows", &plain, json!([bold("2:3")])),
        ("a copied column", &plain, json!([copy("A1:A8", "C1:C8")])),
        ("a format of another sheet", &plain, json!([from])),
        ("too many cells", &plain, json!([bold("A1:A20001")])),
        ("a formula without a value", &uncached, json!([bold("A2")])),
        ("one on another sheet", &elsewhere, json!([bold("A2")])),
        ("an empty row element", &empty_row, json!([bold("A12")])),
        ("a comment", &comment, json!([bold("A2")])),
        ("an empty sheet", &blank, json!([bold("A2")])),
    ] {
        let ops = parse_ops(&v).unwrap();
        let d = Desk::new("a.xlsx", input.clone());
        let out = apply_to(&d, &ops, OpsOptions::default());
        assert!(!out.report.fast, "{what} was spliced");
        let engine = edit_xlsx_bytes(input, &ops).unwrap();
        assert!(d.bytes() == engine.bytes, "{what}: not the engine's bytes");
        d.check(1);
    }
}

/// What the caller adds to the edit needs the engine too.
#[test]
fn autofit_and_a_last_change_go_to_the_engine() {
    let ops = parse_ops(&json!([bold("A2:C4")])).unwrap();
    let d = Desk::new("a.xlsx", book());
    let out = apply_to(&d, &ops, OpsOptions::default().with_autofit(true));
    assert!(!out.report.fast);
    let mut ran = false;
    let hook = |_: &mut Workbook| {
        ran = true;
        Ok(())
    };
    let (base, o) = (Precondition::Any, OpsOptions::default());
    let out = d
        .session
        .apply_ops_with(&d.target, &ops, &base, o, &meta(), hook)
        .unwrap();
    assert!(!out.report.fast && ran);
    let out = apply_to(&d, &ops, OpsOptions::default());
    assert!(out.report.fast, "the same batch alone is spliced");
}

/// The actions of the format bar, planned and written in one go.
#[test]
fn the_format_bar_is_spliced() {
    let one = area(1, 0, 3, 2);
    for (v, areas, merges) in [
        (
            json!({ "kind": "style", "style": { "bold": true } }),
            vec![one, area(5, 5, 6, 6)],
            false,
        ),
        (json!({ "kind": "thousands" }), vec![one], false),
        (json!({ "kind": "clear" }), vec![one], false),
        (json!({ "kind": "merge" }), vec![area(9, 0, 10, 1)], true),
        (json!({ "kind": "unmerge" }), vec![area(0, 5, 1, 6)], true),
    ] {
        let action: FormatAction = serde_json::from_value(v.clone()).unwrap();
        let d = Desk::new("a.xlsx", book());
        d.view().sheet_at(0).unwrap();
        let plan = |wb: &ViewWorkbook| Ok(plan_format(wb, "Data", &areas, &action)?.ops);
        let (o, m) = (OpsOptions::default(), meta());
        let out = d
            .session
            .plan_and_apply(&d.target, &d.version(), o, &m, plan)
            .unwrap();
        assert!(out.report.fast, "{v} was not spliced");
        assert_eq!(out.version, Some(d.version()));
        // The open view was carried over, and shows what the file holds.
        let kept = d.session.views().cached(&d.path).expect("a view is kept");
        let fresh = ViewWorkbook::from_bytes(d.bytes()).unwrap();
        let shown = |wb: &ViewWorkbook| {
            let s = wb.sheet_at(0).unwrap();
            let cells: Vec<String> = s
                .cells_in(0..100, 0..100)
                .map(|c| format!("{} {} {} {:?}", c.row, c.col, c.style, c.value))
                .collect();
            (cells, format!("{:?}", s.merges()))
        };
        assert_eq!(shown(&kept), shown(&fresh), "{v}");
        let before = ViewWorkbook::from_bytes(book()).unwrap();
        assert_eq!(shown(&fresh).1 != shown(&before).1, merges, "{v}");
        undo(&d, &out);
        assert!(d.bytes() == d.original, "{v}: byte for byte");
        d.check(2);
    }
}

/// A format write opens no file that was not open.
#[test]
fn no_view_is_opened_for_a_write() {
    let d = Desk::new("a.xlsx", book());
    let ops = parse_ops(&json!([bold("A2")])).unwrap();
    assert!(apply_to(&d, &ops, OpsOptions::default()).report.fast);
    assert!(d.session.views().is_empty());
}

/// A format, a typed value, and both undone in order.
#[test]
fn a_format_and_a_value_are_undone_in_order() {
    let d = Desk::new("a.xlsx", book());
    d.view().sheet_at(0).unwrap();
    let ops = parse_ops(&json!([bold("A2:C4")])).unwrap();
    let first = apply_to(&d, &ops, OpsOptions::default());
    assert!(first.report.fast);
    let formatted = d.bytes();
    let cells = [CellEdit::new(2, 1, "70")];
    let batch = CellBatch::new("Data", &cells, amba_office::numfmt::Locale::EnUs);
    let second = d
        .session
        .edit_cells(&d.target, batch, &d.version(), &meta())
        .unwrap();
    // The first change is not the last one any more.
    let rev = first.recorded.revision().unwrap();
    let early = d.session.undo(&d.target, rev, &d.version(), &meta());
    assert!(matches!(early, Err(SessionError::Conflict { .. })));
    undo(&d, &second.write);
    assert!(d.bytes() == formatted, "the value is undone");
    undo(&d, &first);
    assert!(d.bytes() == d.original, "the format is undone");
    d.check(4);
}
