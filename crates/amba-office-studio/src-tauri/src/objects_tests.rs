use std::sync::LazyLock;

use amba_office::numfmt::Locale;
use amba_office::ppt::test_writer::png;
use amba_office::xls::test_writer::picture_book;
use rust_xlsxwriter::{Chart, ChartType, Image, Workbook};
use serde_json::{json, Value};

use crate::changes::Saved;
use crate::edits_tests::{check_writes, check_writes_of, Change, Desk};
use crate::error::Kind;
use crate::objects::{change_object, edit_chart, ObjectChange};
use crate::views;
use crate::Result;

/// `Data`: three numbers, a picture (0) and a chart of the numbers (1).
fn book() -> Vec<u8> {
    static BOOK: LazyLock<Vec<u8>> = LazyLock::new(|| {
        let mut wb = Workbook::new();
        let s = wb.add_worksheet().set_name("Data").unwrap();
        for r in 0..3u32 {
            s.write_number(r, 0, f64::from(r + 1)).unwrap();
        }
        let image = Image::new_from_buffer(&png()).unwrap();
        s.insert_image(1, 3, &image).unwrap();
        let mut chart = Chart::new(ChartType::Column);
        chart.add_series().set_values("Data!$A$1:$A$3");
        s.insert_chart(6, 3, &chart).unwrap();
        wb.save_to_buffer().unwrap()
    });
    BOOK.clone()
}

/// Over rows 10–13 and columns E–G.
fn moved() -> Value {
    let at = |row: u32, col: u32| json!({ "row": row, "col": col, "dx": 0, "dy": 0 });
    let to = json!({
        "from": at(9, 4), "to": at(12, 6), "x": 256, "y": 180, "width": 128, "height": 60,
    });
    json!({ "kind": "move", "to": to })
}

fn linked() -> Value {
    json!({ "kind": "link", "link": { "url": "https://example.com/", "location": null } })
}

/// Changes an object as the page asks for it.
fn change(d: &Desk, id: &str, at: (&str, u32), ask: Value, base: &str) -> Result<Saved> {
    let ask: ObjectChange = serde_json::from_value(ask).unwrap();
    change_object(&d.studio, id, at.0, at.1, &ask, base)
}

fn chart(d: &Desk, id: &str, edit: Value, base: &str) -> Result<Saved> {
    edit_chart(&d.studio, id, "Data", 1, &edit, base)
}

const KINDS: &[(&str, Change)] = &[
    ("move a picture", |d, id, base| {
        change(d, id, ("Data", 0), moved(), base)
    }),
    ("move a chart", |d, id, base| {
        change(d, id, ("Data", 1), moved(), base)
    }),
    ("delete a picture", |d, id, base| {
        change(d, id, ("Data", 0), json!({ "kind": "delete" }), base)
    }),
    ("link a picture", |d, id, base| {
        change(d, id, ("Data", 0), linked(), base)
    }),
    ("name a chart", |d, id, base| {
        chart(
            d,
            id,
            json!({ "op": "set_chart_title", "text": "Sales" }),
            base,
        )
    }),
    ("the type of a chart", |d, id, base| {
        chart(
            d,
            id,
            json!({ "op": "set_chart_type", "type": "line" }),
            base,
        )
    }),
];

#[test]
fn every_change_of_an_object_is_one_step_and_stops_at_a_changed_file() {
    check_writes(&book(), KINDS);
}

#[test]
fn an_object_of_an_xls_is_changed_the_same_way() {
    let kinds: &[(&str, Change)] = &[
        ("move a picture", |d, id, base| {
            change(d, id, ("Hình", 2), moved(), base)
        }),
        ("delete a picture", |d, id, base| {
            change(d, id, ("Hình", 0), json!({ "kind": "delete" }), base)
        }),
    ];
    check_writes_of("a.xls", &picture_book(&png()), kinds);
}

#[test]
fn a_link_is_set_shown_and_taken_away() {
    let d = Desk::new();
    let (id, base) = d.show("a.xlsx", &book());
    let link = || {
        let shown = views::charts(&d.studio, &id, Some("Data"), Locale::EnUs).unwrap();
        let shown = serde_json::to_value(&*shown).unwrap();
        shown["charts"][0]["link"]["url"].clone()
    };
    assert_eq!(link(), Value::Null);
    let done = change(&d, &id, ("Data", 0), linked(), &base).unwrap();
    assert_eq!(link(), "https://example.com/");
    let none = json!({ "kind": "link", "link": null });
    change(&d, &id, ("Data", 0), none, &done.file_version).unwrap();
    assert_eq!(link(), Value::Null);
}

/// The page has a text for each of these codes, and finds the reason of a bad address in the message.
#[test]
fn what_is_refused_writes_nothing_and_says_why() {
    let d = Desk::new();
    let (id, base) = d.show("a.xlsx", &book());
    let code = |done: Result<Saved>| {
        let e = done.unwrap_err();
        assert_eq!(e.kind, Kind::Invalid, "{e:?}");
        e.code
    };
    let gone = || json!({ "kind": "delete" });
    assert_eq!(code(change(&d, &id, ("Data", 9), gone(), &base)), "edit");
    let nowhere = json!({ "kind": "link", "link": { "url": "", "location": null } });
    let e = change(&d, &id, ("Data", 0), nowhere, &base).unwrap_err();
    assert!(e.message.contains("bad drawing link:"), "{e:?}");
    let other = json!({ "op": "set_cells" });
    assert_eq!(code(chart(&d, &id, other, &base)), "chart_edit");
    assert_eq!(d.version(&id), base);

    let (xls, base) = d.show("b.xls", &picture_book(&png()));
    let e = change(&d, &xls, ("Hình", 0), linked(), &base).unwrap_err();
    assert_eq!(e.code, "xls_edit_unsupported");
    assert!(e.message.starts_with("xls_edit_unsupported"), "{e:?}");
    assert_eq!(d.version(&xls), base);
}
