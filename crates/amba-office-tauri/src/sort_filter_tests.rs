use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use amba_office::numfmt::Locale;
use amba_office::verifier::package::Package;
use amba_office::xlsx::filter_patch::FAST_FILTER_MIN_BYTES;
use amba_office::xlsx::sort::Rect;
use amba_office::xlsx::view::{CellValue, ViewWorkbook};
use amba_office_session::Version;
use rust_xlsxwriter::{ExcelDateTime, Format, Table, Workbook};
use serde_json::{json, Value};

use crate::changes::Saved;
use crate::edits::undo;
use crate::edits_tests::Desk;
use crate::error::Kind;
use crate::sort_filter::{filter, filters, plan, sort, values, Reader, Sort};
use crate::views::Cell;
use crate::Result;

const HEAD: [&str; 3] = ["Item", "Amount", "Day"];
const ROWS: [(&str, f64, u8); 4] = [
    ("pen", 30.0, 3),
    ("ink", 10.0, 9),
    ("pad", 20.0, 9),
    ("pen", 40.0, 21),
];

/// Three sheets with the same five rows in A1:C5: Plain, Filtered with a filter and Listed with
/// the table `Stock`. Made once: a workbook holds the time it was made.
fn book() -> Vec<u8> {
    static BOOK: LazyLock<Vec<u8>> = LazyLock::new(make_book);
    BOOK.clone()
}

fn make_book() -> Vec<u8> {
    let mut wb = Workbook::new();
    let day = Format::new().set_num_format("yyyy-mm-dd");
    for name in ["Plain", "Filtered", "Listed"] {
        let s = wb.add_worksheet().set_name(name).unwrap();
        for (c, head) in HEAD.iter().enumerate() {
            s.write_string(0, c as u16, *head).unwrap();
        }
        for (r, (item, amount, d)) in (1..).zip(ROWS) {
            s.write_string(r, 0, item).unwrap();
            s.write_number(r, 1, amount).unwrap();
            let on = ExcelDateTime::from_ymd(2026, 5, d).unwrap();
            s.write_datetime_with_format(r, 2, &on, &day).unwrap();
        }
        match name {
            "Filtered" => {
                s.autofilter(0, 0, 4, 2).unwrap();
            }
            "Listed" => {
                let table = Table::new().set_name("Stock");
                s.add_table(0, 0, 4, 2, &table).unwrap();
            }
            _ => {}
        }
    }
    wb.save_to_buffer().unwrap()
}

fn rect(first_row: u32, first_col: u32, last_row: u32, last_col: u32) -> Value {
    json!({ "firstRow": first_row, "firstCol": first_col, "lastRow": last_row, "lastCol": last_col })
}

/// The person's day is the 9th of May 2026.
fn reader() -> Reader {
    let day = json!({ "year": 2026, "month": 5, "day": 9 });
    serde_json::from_value(json!({ "locale": "en", "today": day })).unwrap()
}

/// The rows of `sheet` in A1:C5, by the amount.
fn sorted(d: &Desk, id: &str, sheet: &str, base: &str) -> Result<Saved> {
    let by = json!({ "range": rect(0, 0, 4, 2), "keyCol": 1, "descending": true, "header": true });
    let by: Sort = serde_json::from_value(by).unwrap();
    sort(&d.office, id, sheet, by, base)
}

/// A change of the filter of `place`: a sheet, or a sheet and its table.
fn filtered(d: &Desk, id: &str, place: &str, action: Value, base: &str) -> Result<Saved> {
    let (sheet, table) = match place.split_once('!') {
        Some((sheet, table)) => (sheet, Some(table)),
        None => (place, None),
    };
    let action = serde_json::from_value(action).unwrap();
    filter(&d.office, id, sheet, table, &action, &reader(), base)
}

fn turn_on() -> Value {
    json!({ "kind": "on", "selection": rect(1, 0, 1, 0), "row": 1, "col": 0 })
}

fn only(items: &[&str]) -> Value {
    json!({ "kind": "set", "col": 0, "values": items, "blank": false })
}

type Change = fn(&Desk, &str, &str) -> Result<Saved>;

/// Every kind of write of this module, with the rows it leaves hidden on its sheet.
const KINDS: &[(&str, &str, &[u32], Change)] = &[
    ("sort", "Plain", &[], |d, id, base| {
        sorted(d, id, "Plain", base)
    }),
    ("sort a table", "Listed", &[], |d, id, base| {
        sorted(d, id, "Listed", base)
    }),
    ("sort by a colour", "Plain", &[], |d, id, base| {
        let by = json!({ "cell": false, "color": "none" });
        let then = json!([{ "col": 1, "descending": true }]);
        let by = json!({ "range": rect(0, 0, 4, 2), "keyCol": 1, "descending": false, "color": by,
            "then": then, "header": true });
        let by: Sort = serde_json::from_value(by).unwrap();
        sort(&d.office, id, "Plain", by, base)
    }),
    ("filter on", "Plain", &[], |d, id, base| {
        filtered(d, id, "Plain", turn_on(), base)
    }),
    ("filter off", "Filtered", &[], |d, id, base| {
        filtered(d, id, "Filtered", json!({ "kind": "off" }), base)
    }),
    ("values", "Filtered", &[2, 3], |d, id, base| {
        filtered(d, id, "Filtered", only(&["pen"]), base)
    }),
    ("values of a table", "Listed", &[1, 3, 4], |d, id, base| {
        filtered(d, id, "Listed!Stock", only(&["ink"]), base)
    }),
    ("numbers", "Filtered", &[2, 3], |d, id, base| {
        let conds = json!([{ "op": "greaterThan", "val": "25" }]);
        let rule = json!({ "kind": "rule", "col": 1, "custom": { "and": false, "conds": conds } });
        filtered(d, id, "Filtered", rule, base)
    }),
    ("today", "Filtered", &[1, 4], |d, id, base| {
        let rule = json!({ "kind": "rule", "col": 2, "dynamic": { "type": "today" } });
        filtered(d, id, "Filtered", rule, base)
    }),
];

fn open(d: &Desk) -> (String, String, PathBuf) {
    let (id, base) = d.show("a.xlsx", &book());
    (id, base, d.dir.path().join("a.xlsx"))
}

fn read(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap()
}

fn hidden(path: &Path, sheet: &str) -> Vec<u32> {
    let wb = ViewWorkbook::from_bytes(read(path)).unwrap();
    let s = wb.sheet(sheet).unwrap();
    (0..6).filter(|r| s.row_hidden(*r)).collect()
}

#[test]
fn every_change_is_one_revision_and_undo_puts_back_the_same_bytes() {
    for (what, sheet, rows, make) in KINDS {
        let d = Desk::new();
        let (id, base, path) = open(&d);
        let done = make(&d, &id, &base).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        assert_ne!(read(&path), book(), "{what}");
        assert_eq!(hidden(&path, sheet), *rows, "{what}");
        let now = Version::of_file(&path).unwrap().to_string();
        assert_eq!(done.file_version, now, "{what}");
        let rev = done.revision_id.unwrap();
        undo(&d.office, &id, &rev, &done.file_version).unwrap();
        assert_eq!(read(&path), book(), "{what}");
        assert_eq!(d.reports(), [], "{what}");
    }
}

#[test]
fn a_file_changed_on_the_disk_or_a_store_that_fails_stops_every_change() {
    for (what, _, _, make) in KINDS {
        let d = Desk::new();
        let (id, base, path) = open(&d);
        let store = d.dir.path().join("app/revisions");
        std::fs::remove_dir_all(&store).unwrap();
        std::fs::write(&store, b"in the way").unwrap();
        let e = make(&d, &id, &base).unwrap_err();
        assert_eq!(e.code, "record", "{what}");
        assert_eq!(read(&path), book(), "{what}");

        let d = Desk::new();
        let (id, base, path) = open(&d);
        let mut outside = Workbook::new();
        outside.add_worksheet().set_name("Plain").unwrap();
        let outside = outside.save_to_buffer().unwrap();
        d.put("a.xlsx", &outside);
        let e = make(&d, &id, &base).unwrap_err();
        assert_eq!(e.kind, Kind::Conflict, "{what}");
        assert_eq!(read(&path), outside, "{what}");
    }
}

#[test]
fn a_sort_is_planned_around_the_active_cell_and_moves_whole_rows() {
    let d = Desk::new();
    let (id, base, path) = open(&d);
    let one: Rect = serde_json::from_value(rect(2, 1, 2, 1)).unwrap();
    let at = |row, col| {
        let cell = Cell { row, col };
        plan(&d.office, &id, "Plain", one, cell, Locale::EnUs).unwrap()
    };
    let found = serde_json::to_value(at(2, 1)).unwrap();
    let all = json!({ "range": rect(0, 0, 4, 2), "header": true, "headers": HEAD });
    assert_eq!(found, all);
    assert_eq!(d.version(&id), base);
    sorted(&d, &id, "Plain", &base).unwrap();
    let wb = ViewWorkbook::from_bytes(read(&path)).unwrap();
    let s = wb.sheet("Plain").unwrap();
    let column = |c| -> Vec<String> {
        let shown = |r| match s.cell(r, c).unwrap().value {
            CellValue::Text(t) => t.to_string(),
            CellValue::Number(n) => n.to_string(),
            other => panic!("{other:?}"),
        };
        (0..5).map(shown).collect()
    };
    assert_eq!(column(0), ["Item", "pen", "pen", "pad", "ink"]);
    assert_eq!(column(1), ["Amount", "40", "30", "20", "10"]);
}

#[test]
fn the_filters_are_read_with_their_tables_and_the_values_of_a_column() {
    let d = Desk::new();
    let (id, base, _) = open(&d);
    let s = &d.office;
    let of = |sheet: &str| serde_json::to_value(filters(s, &id, sheet).unwrap()).unwrap();
    assert_eq!(of("Plain"), json!({ "sheet": null, "tables": [] }));
    assert_eq!(of("Filtered")["sheet"]["range"], rect(0, 0, 4, 2));
    assert_eq!(of("Listed")["tables"][0]["name"], json!("Stock"));
    let items = |sheet: &str, table: Option<&str>, col| {
        let v = values(s, &id, sheet, table, col, &reader()).unwrap();
        serde_json::to_value(v).unwrap()
    };
    let names = json!({ "items": ["ink", "pad", "pen"], "days": [], "fills": [], "inks": [], "icons": [], "blank": false, "truncated": false, "kind": "text" });
    assert_eq!(items("Filtered", None, 0), names);
    assert_eq!(items("Listed", Some("Stock"), 0), names);
    assert_eq!(items("Filtered", None, 2)["kind"], json!("date"));
    assert_eq!(d.version(&id), base);
}

/// The page has a text for each of these codes.
#[test]
fn a_change_that_is_refused_writes_nothing_and_says_why() {
    let d = Desk::new();
    let (id, base, path) = open(&d);
    let s = &d.office;
    let code = |place: &str, action: Value| {
        let e = filtered(&d, &id, place, action, &base).unwrap_err();
        assert_eq!(e.kind, Kind::Invalid, "{e:?}");
        e.code
    };
    assert_eq!(code("Plain", json!({ "kind": "off" })), "no_filter");
    assert_eq!(code("Filtered", turn_on()), "has_filter");
    let far = json!({ "kind": "clear", "col": 9 });
    assert_eq!(code("Filtered", far), "outside_filter");
    let none = json!({ "kind": "rule", "col": 1 });
    assert_eq!(code("Filtered", none), "empty_rule");
    let empty = json!({ "kind": "on", "selection": rect(20, 9, 20, 9), "row": 20, "col": 9 });
    assert_eq!(code("Plain", empty), "no_data");
    assert_eq!(code("Listed!Gone", only(&["pen"])), "no_table");
    assert_eq!(code("Gone", turn_on()), "no_sheet");

    let by = json!({ "range": rect(0, 0, 4, 1), "keyCol": 2, "descending": false, "header": true });
    let by = serde_json::from_value(by).unwrap();
    let e = sort(s, &id, "Plain", by, &base).unwrap_err();
    assert_eq!((e.kind, e.code.as_str()), (Kind::Invalid, "sort_column"));
    let by = json!({ "range": rect(0, 0, 4, 1), "keyCol": 0, "descending": false, "then": [{ "col": 2, "descending": true }], "header": true });
    let e = sort(s, &id, "Plain", serde_json::from_value(by).unwrap(), &base).unwrap_err();
    assert_eq!(e.code, "sort_column");
    let mut wrong = reader();
    wrong.today.month = 13;
    let e = values(s, &id, "Filtered", None, 0, &wrong).unwrap_err();
    assert_eq!((e.kind, e.code.as_str()), (Kind::Invalid, "bad_date"));
    assert_eq!(read(&path), book());
    assert_eq!(d.version(&id), base);
}

/// The type is asked first: nothing of such a file is read for a sort or a filter.
#[test]
fn only_the_newer_workbooks_are_sorted_and_filtered() {
    let d = Desk::new();
    let id = d.office.files.add(&d.put("a.csv", b"b,2\na,1\n"));
    let id = id.unwrap().id;
    let s = &d.office;
    let one: Rect = serde_json::from_value(rect(0, 0, 0, 0)).unwrap();
    let at = Cell { row: 0, col: 0 };
    let codes = [
        plan(s, &id, "a", one, at, Locale::EnUs).map(drop),
        filters(s, &id, "a").map(drop),
        values(s, &id, "a", None, 0, &reader()).map(drop),
        sorted(&d, &id, "a", "1:1").map(drop),
        filtered(&d, &id, "a", turn_on(), "1:1").map(drop),
    ];
    for e in codes {
        let e = e.unwrap_err();
        assert_eq!((e.kind, e.code.as_str()), (Kind::Invalid, "file_type"));
    }
}

/// A sheet of more than 32 MB of text is filtered on a way of its own: the same rows are hidden,
/// it is one step to undo, and a rule that is refused still says why.
#[test]
fn a_very_large_sheet_is_filtered_like_a_small_one() {
    const SHEET: &str = "xl/worksheets/sheet2.xml";
    // Numbered: the same words over and over shrink so far that the package is refused.
    let line = "note ".repeat(20);
    let note: String = (0..85_000).map(|n| format!("{n} {line}")).collect();
    let mut p = Package::open(book()).unwrap();
    let mut xml = p.read_str(SHEET).unwrap();
    for r in 2..=5 {
        let end = format!(r#"<row r="{r}""#);
        let at = xml.find(&end).unwrap();
        let at = at + xml[at..].find("</row>").unwrap();
        let cell = format!(r#"<c r="E{r}" t="inlineStr"><is><t>{note}</t></is></c>"#);
        xml.insert_str(at, &cell);
    }
    assert!(xml.len() as u64 >= FAST_FILTER_MIN_BYTES);
    p.write(SHEET, xml.into_bytes());
    let large = p.save().unwrap();

    let d = Desk::new();
    let (id, base) = d.show("a.xlsx", &large);
    let path = d.dir.path().join("a.xlsx");
    let far = json!({ "kind": "clear", "col": 9 });
    let e = filtered(&d, &id, "Filtered", far, &base).unwrap_err();
    assert_eq!(e.code, "outside_filter");
    let e = filtered(&d, &id, "Filtered", only(&["pen"]), "1:1").unwrap_err();
    assert_eq!(e.kind, Kind::Conflict);
    assert!(read(&path) == large);

    let done = filtered(&d, &id, "Filtered", only(&["pen"]), &base).unwrap();
    assert_eq!(hidden(&path, "Filtered"), [2, 3]);
    assert_eq!(done.file_version, d.version(&id));
    let rev = done.revision_id.unwrap();
    undo(&d.office, &id, &rev, &done.file_version).unwrap();
    assert!(read(&path) == large);
    assert_eq!(d.reports(), []);
}
