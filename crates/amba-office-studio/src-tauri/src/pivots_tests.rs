use amba_office::xlsx::pivot::fixture::{monthly_book, sales_book, source_book};
use serde_json::{json, Value};

use crate::changes::Saved;
use crate::edits_tests::{check_writes, Change, Desk};
use crate::error::Kind;
use crate::{pivots, Result};

fn create(d: &Desk, id: &str, base: &str) -> Result<pivots::Created> {
    let ask = json!({
        "source": "Data!A1:D9", "rows": ["Region"], "cols": [], "filters": [], "at": null,
        "values": [{ "field": "Amount", "agg": "sum" }],
    });
    pivots::create(&d.studio, id, &serde_json::from_value(ask).unwrap(), base)
}

/// Changes the pivot of years and months: `more` over what its field panel sends.
fn edit(d: &Desk, id: &str, more: Value, base: &str) -> Result<Saved> {
    let mut ask = json!({
        "sheet": "Pivot", "name": "PivotTable1",
        "rows": ["Years:years", "Date:months"], "cols": [], "filters": [],
        "values": [{ "field": "Amount", "agg": "sum", "format": null }],
        "layout": "compact", "totals": true,
    });
    for (k, v) in more.as_object().unwrap() {
        ask[k] = v.clone();
    }
    pivots::edit(&d.studio, id, &serde_json::from_value(ask).unwrap(), base)
}

#[test]
fn a_new_pivot_is_one_step_and_stops_at_a_changed_file() {
    check_writes(
        &source_book(),
        &[("create", |d, id, base| Ok(create(d, id, base)?.saved))],
    );
}

#[test]
fn a_changed_pivot_is_one_step_and_stops_at_a_changed_file() {
    let kinds: &[(&str, Change)] = &[
        ("move a field", |d, id, base| {
            let to = json!({ "rows": ["Date:months"], "cols": ["Years:years"] });
            edit(d, id, to, base)
        }),
        ("a second value", |d, id, base| {
            let sum = json!({ "field": "Amount", "agg": "sum", "format": null });
            let count = json!({ "field": "Amount", "agg": "count", "format": null });
            edit(d, id, json!({ "values": [sum, count] }), base)
        }),
        ("a filter", |d, id, base| {
            let to = json!({ "rows": ["Years:years"], "filters": ["Date"] });
            edit(d, id, to, base)
        }),
    ];
    check_writes(&monthly_book(), kinds);
}

/// The new amount is typed first, for a refresh that changes something.
#[test]
fn a_refresh_is_one_step_and_stops_at_a_changed_file() {
    use crate::edits::{edit_cells, CellInput};
    use amba_office::numfmt::Locale;
    let d = Desk::new();
    let (id, base) = d.show("a.xlsx", &sales_book(false));
    let amount = CellInput {
        row: 1,
        col: 3,
        value: "100".into(),
        ..CellInput::default()
    };
    edit_cells(&d.studio, &id, "Data", vec![amount], &base, Locale::EnUs).unwrap();
    let stale = std::fs::read(d.dir.path().join("a.xlsx")).unwrap();
    check_writes(
        &stale,
        &[
            ("one", |d, id, base| {
                pivots::refresh(&d.studio, id, "Pivot", Some("PivotTable1"), base)
            }),
            ("all of the sheet", |d, id, base| {
                pivots::refresh(&d.studio, id, "Pivot", None, base)
            }),
        ],
    );
}

#[test]
fn a_new_pivot_is_listed_and_its_fields_are_read() {
    let d = Desk::new();
    let (id, base) = d.show("a.xlsx", &source_book());
    assert!(pivots::list(&d.studio, &id).unwrap().pivots.is_empty());
    let made = create(&d, &id, &base).unwrap();
    let list = pivots::list(&d.studio, &id).unwrap();
    assert_eq!(list.file_version, made.saved.file_version);
    assert_eq!(
        (&list.pivots[0].sheet, &list.pivots[0].name),
        (&made.sheet, &made.name)
    );
    let fields = pivots::fields(&d.studio, &id, &made.sheet, &made.name).unwrap();
    assert_eq!(fields.file_version, made.saved.file_version);
    let panel = serde_json::to_value(&fields.panel).unwrap();
    assert_eq!(panel["rows"][0]["field"], "Region");
}

/// The page words a refusal by its code and values.
#[test]
fn a_refusal_carries_its_code_and_values_and_writes_nothing() {
    let d = Desk::new();
    let (id, base) = d.show("a.xlsx", &source_book());
    let refused = |row: &str, at: Value| {
        let ask = json!({
            "source": "Data!A1:D9", "rows": [row], "at": at,
            "values": [{ "field": "Amount", "agg": "sum" }],
        });
        let ask = serde_json::from_value(ask).unwrap();
        let e = pivots::create(&d.studio, &id, &ask, &base).unwrap_err();
        assert_eq!(e.kind, Kind::Invalid, "{e:?}");
        assert!(e.message.contains("pivot_create_refused["), "{e:?}");
        assert_eq!(d.version(&id), base);
        serde_json::to_value(&e).unwrap()
    };
    let sent = refused("Region", json!("Data!B2"));
    assert_eq!(sent["code"], "overlap_cell");
    assert_eq!(sent["params"], json!({ "cell": "B2" }));
    // A field's name stands in the sentence only.
    let sent = refused("Nowhere", Value::Null);
    assert_eq!(sent["code"], "unknown_field");
    assert_eq!(sent["params"], json!({}));
    assert!(sent["message"].as_str().unwrap().contains("Nowhere"));

    let (calc, base) = d.show("b.xlsx", &sales_book(true));
    let e = pivots::refresh(&d.studio, &calc, "Pivot", None, &base).unwrap_err();
    assert_eq!(e.code, "calc_field", "{e:?}");
    assert_eq!(d.version(&calc), base);
}

#[test]
fn another_format_has_no_pivots_to_change() {
    let d = Desk::new();
    let xls = amba_office::xls::test_writer::pivot_book();
    let (id, base) = d.show("a.xls", &xls);
    assert!(pivots::list(&d.studio, &id).unwrap().pivots.is_empty());
    let e = pivots::refresh(&d.studio, &id, "", None, &base).unwrap_err();
    assert_eq!(e.code, "format", "{e:?}");
    let e = pivots::fields(&d.studio, &id, "Pivot", "x").unwrap_err();
    assert_eq!(e.code, "format", "{e:?}");
}
