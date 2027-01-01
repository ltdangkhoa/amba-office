//! The block a sort takes, the sort written and undone, and what is refused.

use rust_xlsxwriter::{Table, Workbook};

use super::*;
use crate::test_store::{refusal, Desk};
use crate::{Actor, OpsOptions, Precondition, Recorded, WriteMeta, WriteOutcome};

/// `Data`: a block A1:C5 (Name, Qty, Price) with a note in E1. `Filter`: the same block under a
/// filter on A1:B5. `Table`: a table on A1:C6 with a totals row. `Empty`: nothing.
fn book() -> Vec<u8> {
    let mut wb = Workbook::new();
    for name in ["Data", "Filter", "Table"] {
        let s = wb.add_worksheet().set_name(name).unwrap();
        for (c, h) in ["Name", "Qty", "Price"].iter().enumerate() {
            s.write_string(0, c as u16, *h).unwrap();
        }
        for (i, (n, q)) in [("d", 4.0), ("a", 1.0), ("c", 3.0), ("b", 2.0)]
            .iter()
            .enumerate()
        {
            let r = i as u32 + 1;
            s.write_string(r, 0, *n).unwrap();
            s.write_number(r, 1, *q).unwrap();
            s.write_number(r, 2, q * 1.5).unwrap();
        }
        match name {
            "Data" => {
                s.write_string(0, 4, "note").unwrap();
            }
            "Filter" => {
                s.autofilter(0, 0, 4, 1).unwrap();
            }
            _ => {
                let t = Table::new().set_name("Sales").set_total_row(true);
                s.add_table(0, 0, 5, 2, &t).unwrap();
            }
        }
    }
    wb.add_worksheet().set_name("Empty").unwrap();
    wb.save_to_buffer().unwrap()
}

fn rect(first_row: u32, last_row: u32, first_col: u32, last_col: u32) -> Rect {
    Rect {
        first_row,
        last_row,
        first_col,
        last_col,
    }
}

#[test]
fn one_cell_stands_for_its_block_table_or_filter() {
    let wb = ViewWorkbook::from_bytes(book()).unwrap();
    let plan = |sheet: &str, sel: Rect| {
        sort_plan(&wb, sheet, sel, sel.first_row, sel.first_col, Locale::EnUs).unwrap()
    };
    let one = Rect::cell(2, 1);
    let p = plan("Data", one).unwrap();
    assert_eq!((p.range, p.header), (rect(0, 4, 0, 2), true));
    assert_eq!(p.headers, ["Name", "Qty", "Price"]);
    let p = plan("Filter", one).unwrap();
    assert_eq!((p.range, p.header), (rect(0, 4, 0, 1), true));
    let p = plan("Table", one).unwrap();
    assert_eq!((p.range, p.header), (rect(0, 4, 0, 2), true), "no totals");
    // A selection is taken as it is, down to the last value.
    let p = plan("Data", rect(1, 1_048_575, 1, 1)).unwrap();
    assert_eq!((p.range, p.header), (rect(1, 4, 1, 1), false));
    assert!(plan("Data", Rect::cell(20, 20)).is_none());
    assert!(plan("Empty", one).is_none());
}

#[test]
fn the_region_is_the_block_around_a_cell() {
    let wb = ViewWorkbook::from_bytes(book()).unwrap();
    let at = |sheet: &str, row, col| region_at(&wb, sheet, row, col).unwrap();
    assert_eq!(at("Data", 3, 0), rect(0, 4, 0, 2));
    assert_eq!(at("Data", 0, 4), Rect::cell(0, 4));
    assert_eq!(at("Empty", 7, 7), Rect::cell(7, 7));
}

#[test]
fn a_sort_is_one_write_and_undone_in_one_step() {
    let d = Desk::new("a.xlsx", book());
    let op = sort_op("Data", rect(0, 4, 0, 2), 1, false, true).unwrap();
    let saved = d.apply_and_undo(&[op]);
    let plan = |r| {
        let sel = rect(r, r, 0, 2);
        let p = sort_plan(&saved, "Data", sel, r, 0, Locale::EnUs).unwrap();
        p.unwrap().headers[0].clone()
    };
    assert_eq!([0, 1, 2, 3, 4].map(plan), ["Name", "a", "b", "c", "d"]);
}

/// Sorts A1:C5 of `Data` by the quantity.
fn sort_data(d: &Desk) -> WriteOutcome {
    sort_by(d, "Data", 1)
}

/// Sorts A1:C5 of `sheet` by the column `key`.
fn sort_by(d: &Desk, sheet: &str, key: u32) -> WriteOutcome {
    let op = sort_op(sheet, rect(0, 4, 0, 2), key, false, true).unwrap();
    let base = Precondition::Version(d.version());
    let (options, meta) = (OpsOptions::default(), WriteMeta::new(&Actor::Owner, "grid"));
    let out = d.session.apply_ops(&d.target, &[op], &base, options, &meta);
    out.unwrap()
}

/// Otherwise the first undo after such a sort would seem to do nothing.
#[test]
fn a_sort_of_rows_in_order_writes_nothing_and_leaves_no_step_to_undo() {
    let d = Desk::new("a.xlsx", book());
    let first = sort_data(&d);
    assert!(first.recorded.revision().is_some());
    d.check(1);
    let (sorted, version) = (d.bytes(), d.version());
    let again = sort_data(&d);
    assert_eq!(again.recorded, Recorded::Unchanged);
    assert_eq!(again.recorded.revision(), None);
    assert_eq!((again.version, again.bytes_written), (Some(version), 0));
    assert!(d.bytes() == sorted);
    // One revision, and the announced write was taken back.
    d.check(1);
    // The next change goes on from the same version, and the first sort is still the last step.
    let meta = WriteMeta::new(&Actor::Owner, "grid");
    let rev = first.recorded.revision().unwrap();
    d.session.undo(&d.target, rev, &d.version(), &meta).unwrap();
    assert!(d.bytes() == d.original);
}

/// A table keeps the column it is sorted by, and its filter button shows it.
#[test]
fn a_sort_that_moves_no_row_but_names_another_column_is_written_and_undone() {
    let d = Desk::new("a.xlsx", book());
    sort_by(&d, "Table", 1);
    let by_quantity = d.bytes();
    // The prices are in the order of the quantities: no row moves.
    let by_price = sort_by(&d, "Table", 2);
    let rev = by_price.recorded.revision().expect("a step to undo");
    assert!(d.bytes() != by_quantity);
    // Now nothing is left to change.
    assert_eq!(sort_by(&d, "Table", 2).recorded, Recorded::Unchanged);
    let meta = WriteMeta::new(&Actor::Owner, "grid");
    d.session.undo(&d.target, rev, &d.version(), &meta).unwrap();
    assert!(d.bytes() == by_quantity);
}

#[test]
fn refusals_have_their_code_and_text() {
    let wb = ViewWorkbook::from_bytes(book()).unwrap();
    let is = |got: (String, String), code: &str, text: &str| {
        assert_eq!((got.0.as_str(), got.1.as_str()), (code, text));
    };
    for (range, key) in [(rect(0, 4, 0, 2), 3), (rect(4, 0, 0, 2), 1)] {
        let e = refusal(sort_op("Data", range, key, false, true));
        is(e, "sort_column", "the sort column is outside the range");
    }
    let one = Rect::cell(0, 0);
    let unknown = "no sheet named 'None'";
    let e = refusal(sort_plan(&wb, "None", one, 0, 0, Locale::EnUs));
    is(e, "no_sheet", unknown);
    is(refusal(region_at(&wb, "None", 0, 0)), "no_sheet", unknown);
    assert!(check_sortable(Path::new("a/b.XLSX")).is_ok());
    assert!(check_sortable(Path::new("b.xlsm")).is_ok());
    let text = "only .xlsx and .xlsm files can be sorted or filtered, not .xls";
    is(
        refusal(check_sortable(Path::new("b.xls"))),
        "file_type",
        text,
    );
}

#[test]
fn a_sort_by_several_columns_names_them_in_order() {
    let range = Rect::parse("B2:D9").unwrap();
    let key = |col, descending| SortKey { col, descending };
    let op = sort_op_by("Data", range, &[key(3, true), key(1, false)], true).unwrap();
    let Op::SortRange {
        key: first,
        descending,
        then,
        ..
    } = op
    else {
        panic!("{op:?}");
    };
    let b = SortThen {
        key: "B".into(),
        descending: false,
    };
    assert_eq!((first.as_str(), descending, then), ("D", true, vec![b]));
    for keys in [
        vec![],
        vec![key(1, false), key(4, false)],
        vec![key(1, false); 65],
    ] {
        assert_eq!(
            refusal(sort_op_by("Data", range, &keys, true)).0,
            "sort_column"
        );
    }
}
