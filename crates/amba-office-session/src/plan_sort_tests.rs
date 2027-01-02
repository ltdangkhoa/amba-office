//! The block a sort takes, the sort written and undone, and what is refused.

use rust_xlsxwriter::{ConditionalFormatCell, ConditionalFormatCellRule, Format, Table, Workbook};

use amba_office::xlsx::sort::SortColor;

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
    let key = |col, descending| SortKey {
        col,
        descending,
        color: None,
    };
    let wb = ViewWorkbook::from_bytes(book()).unwrap();
    let op = sort_op_by(&wb, "Data", range, &[key(3, true), key(1, false)], true).unwrap();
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
        color: None,
    };
    assert_eq!((first.as_str(), descending, then), ("D", true, vec![b]));
    for keys in [
        vec![],
        vec![key(1, false), key(4, false)],
        vec![key(1, false); 65],
    ] {
        assert_eq!(
            refusal(sort_op_by(&wb, "Data", range, &keys, true)).0,
            "sort_column"
        );
    }
}

/// `Owed`: names in A, amounts in B2:B7. The rows 2 and 4 are yellow, row 3 is by a conditional format,
/// row 5 has a red text, the rows 6 and 7 are plain. `Listed`: the same in a table.
fn colored() -> Vec<u8> {
    let mut wb = Workbook::new();
    let plain = Format::new();
    let yellow = Format::new().set_background_color(0xFFFF00);
    let red = Format::new().set_font_color(0xFF0000);
    for name in ["Owed", "Listed"] {
        let s = wb.add_worksheet().set_name(name).unwrap();
        s.write_string(0, 0, "Name").unwrap();
        s.write_string(0, 1, "Sum").unwrap();
        let rows = [
            (10.0, &yellow),
            (60.0, &plain),
            (20.0, &yellow),
            (30.0, &red),
            (40.0, &plain),
            (45.0, &plain),
        ];
        for (r, (sum, format)) in (1..).zip(rows) {
            s.write_string(r, 0, format!("n{}", r + 1)).unwrap();
            s.write_number_with_format(r, 1, sum, format).unwrap();
        }
        let over = ConditionalFormatCell::new()
            .set_rule(ConditionalFormatCellRule::GreaterThan(50))
            .set_format(&yellow);
        s.add_conditional_format(1, 1, 6, 1, &over).unwrap();
        if name == "Listed" {
            let t = Table::new().set_name("Sums");
            s.add_table(0, 0, 6, 1, &t).unwrap();
        }
    }
    wb.save_to_buffer().unwrap()
}

fn by_color(cell: bool, color: &str, descending: bool) -> SortKey {
    let color = Some(SortColor {
        cell,
        color: color.into(),
        rows: vec![],
    });
    SortKey {
        col: 1,
        descending,
        color,
    }
}

/// The names of `sheet` after a sort of it by `keys`.
fn names_after(d: &Desk, sheet: &str, keys: &[SortKey]) -> String {
    let wb = ViewWorkbook::from_bytes(d.bytes()).unwrap();
    let op = sort_op_by(&wb, sheet, rect(0, 6, 0, 1), keys, true).unwrap();
    let base = Precondition::Version(d.version());
    let (options, meta) = (OpsOptions::default(), WriteMeta::new(&Actor::Owner, "grid"));
    let out = d.session.apply_ops(&d.target, &[op], &base, options, &meta);
    out.unwrap();
    let wb = ViewWorkbook::from_bytes(d.bytes()).unwrap();
    let s = wb.sheet(sheet).unwrap();
    let text = |r| match value_at(&s, r, 0) {
        SortValue::Text(t) => t,
        other => panic!("{other:?}"),
    };
    (1..7).map(text).collect::<Vec<_>>().join(" ")
}

#[test]
fn a_sort_by_a_colour_puts_what_shows_it_at_one_end() {
    let value = SortKey {
        col: 1,
        descending: true,
        color: None,
    };
    let yellow = |bottom| by_color(true, "FFFF00", bottom);
    for (keys, want) in [
        (vec![yellow(false)], "n2 n3 n4 n5 n6 n7"),
        (vec![yellow(true)], "n5 n6 n7 n2 n3 n4"),
        (vec![by_color(false, "FF0000", false)], "n5 n2 n3 n4 n6 n7"),
        (vec![by_color(true, "none", false)], "n5 n6 n7 n2 n3 n4"),
        // Two colours of one column, then its values.
        (
            vec![yellow(false), by_color(false, "FF0000", true), value],
            "n3 n4 n2 n7 n6 n5",
        ),
    ] {
        let d = Desk::new("a.xlsx", colored());
        assert_eq!(names_after(&d, "Owed", &keys), want, "{keys:?}");
    }
}

#[test]
fn a_table_keeps_the_colour_it_is_sorted_by() {
    let d = Desk::new("a.xlsx", colored());
    let keys = [
        by_color(true, "FFFF00", true),
        by_color(false, "FF0000", false),
    ];
    assert_eq!(names_after(&d, "Listed", &keys), "n5 n6 n7 n2 n3 n4");
    let mut package = amba_office::verifier::package::Package::open(d.bytes()).unwrap();
    let table = package.read_str("xl/tables/table1.xml").unwrap();
    for by in [
        r#"<sortCondition descending="1" sortBy="cellColor" dxfId=""#,
        r#"<sortCondition sortBy="fontColor" dxfId=""#,
    ] {
        assert!(table.contains(by), "{table}");
    }
    // The same sort again changes nothing.
    let before = d.bytes();
    names_after(&d, "Listed", &keys);
    assert!(d.bytes() == before);
}

#[test]
fn the_colours_of_a_column_are_offered_when_there_is_a_choice() {
    let wb = ViewWorkbook::from_bytes(colored()).unwrap();
    let of = |range, col| sort_colors(&wb, "Owed", range, true, col).unwrap();
    let all = of(rect(0, 6, 0, 1), 1);
    assert_eq!(all.fills, ["FFFF00", "none"]);
    assert_eq!(all.inks, ["none", "FF0000"]);
    assert_eq!(of(rect(0, 6, 0, 1), 0), SortColors::default());
    // Rows far below the data cost nothing.
    assert_eq!(of(rect(0, 1_048_575, 0, 1), 1), all);
}

#[test]
fn a_colour_that_is_none_is_refused() {
    let wb = ViewWorkbook::from_bytes(colored()).unwrap();
    let keys = [by_color(true, "sunny", false)];
    let refused = refusal(sort_op_by(&wb, "Owed", rect(0, 6, 0, 1), &keys, true));
    assert_eq!(refused.0, "sort_color");
}
