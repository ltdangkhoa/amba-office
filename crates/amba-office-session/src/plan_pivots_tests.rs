//! Pivots made, changed and refreshed as operations and undone, and what is refused.

use amba_office::xlsx::pivot::fixture::{monthly_book, source_book};
use amba_office::xlsx::pivot::PivotInfo;
use amba_office::xlsx::Workbook;
use serde_json::json;

use super::*;
use crate::test_store::{refusal, Desk};
use crate::{Actor, OpsOptions, Precondition, WriteMeta};

fn book() -> &'static Path {
    Path::new("a.xlsx")
}

fn create(input: serde_json::Value) -> Op {
    create_pivot_op(book(), &serde_json::from_value(input).unwrap()).unwrap()
}

fn edit(input: serde_json::Value) -> Op {
    edit_pivot_op(book(), &serde_json::from_value(input).unwrap()).unwrap()
}

/// The desk with a pivot of Amount by Region on its own sheet, and its sheet and name.
fn with_pivot() -> (Desk, (String, String)) {
    let d = Desk::new("a.xlsx", source_book());
    let op = create(json!({
        "source": "Data!A1:D9", "rows": ["Region"], "values": [{ "field": "Amount" }], "at": " ",
    }));
    let meta = WriteMeta::new(&Actor::Owner, "grid");
    let base = Precondition::Version(d.version());
    let made = d
        .session
        .apply_ops(&d.target, &[op], &base, OpsOptions::default(), &meta)
        .unwrap();
    let at = created_pivot(&made.report.applied).unwrap();
    (Desk::new("a.xlsx", d.bytes()), at)
}

fn pivots(d: &Desk) -> Vec<PivotInfo> {
    let mut wb = Workbook::open(d.bytes()).unwrap();
    wb.pivot_list().unwrap()
}

#[test]
fn a_pivot_is_made_changed_and_refreshed() {
    let (d, (sheet, name)) = with_pivot();
    let list = pivots(&d);
    assert_eq!((&list[0].sheet, &list[0].name), (&sheet, &name));
    assert!(list[0].refreshable && list[0].refusal.is_none());

    let changed = edit(json!({
        "sheet": sheet, "name": name, "rows": ["Region"], "layout": "tabular",
        "values": [{ "field": "Amount", "agg": "count", "format": "0" }],
    }));
    d.apply_and_undo(&[changed]);
    let Op::RefreshPivot { sheet: s, name: n } = refresh_pivot_op(book(), "", Some(&name)).unwrap()
    else {
        panic!("a refresh");
    };
    assert_eq!((s, n.as_deref()), (None, Some(name.as_str())));
}

/// A pivot of years and months, changed with all that a field panel sends of it: each field
/// comes with the grouping it has.
#[test]
fn a_pivot_of_years_and_months_is_changed_and_undone() {
    let input = |more: serde_json::Value| {
        let mut p = json!({
            "sheet": "Pivot", "name": "PivotTable1",
            "rows": ["Years:years", "Date:months"], "cols": [], "filters": [],
            "values": [{ "field": "Amount", "agg": "sum", "format": null }],
            "layout": "compact", "totals": true,
        });
        for (k, v) in more.as_object().unwrap() {
            p[k] = v.clone();
        }
        p
    };
    let desk = || Desk::new("a.xlsx", monthly_book());
    let sum = json!({ "field": "Amount", "agg": "sum", "format": null });
    let count = json!({ "field": "Amount", "agg": "count", "format": null });
    for more in [
        json!({ "rows": ["Date:months", "Years:years"] }),
        json!({ "rows": ["Date:months"], "cols": ["Years:years"] }),
        json!({ "rows": ["Date:months"] }),
        json!({ "rows": ["Years:years"] }),
        json!({ "values": [sum, count] }),
        json!({ "rows": ["Years:years"], "filters": ["Date"] }),
    ] {
        desk().apply_and_undo(&[edit(input(more.clone()))]);
        // Written, the panel shows the fields as they were sent.
        let d = desk();
        let meta = WriteMeta::new(&Actor::Owner, "grid");
        let base = Precondition::Version(d.version());
        let op = edit(input(more.clone()));
        d.session
            .apply_ops(&d.target, &[op], &base, OpsOptions::default(), &meta)
            .unwrap();
        let mut wb = Workbook::open(d.bytes()).unwrap();
        let shown = serde_json::to_value(wb.pivot_panel("Pivot", "PivotTable1").unwrap()).unwrap();
        let sent = input(more);
        for zone in ["rows", "cols"] {
            let names: Vec<String> = shown[zone]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| {
                    let (f, g) = (a["field"].as_str(), a["group"].as_str());
                    format!("{}:{}", f.unwrap(), g.unwrap())
                })
                .collect();
            assert_eq!(json!(names), sent[zone], "{sent}");
        }
        assert_eq!(shown["filters"], sent["filters"]);
    }

    let d = desk();
    let meta = WriteMeta::new(&Actor::Owner, "grid");
    let other = edit(input(json!({ "rows": ["Years:quarters", "Date:months"] })));
    let base = Precondition::Version(d.version());
    let out = d
        .session
        .apply_ops(&d.target, &[other], &base, OpsOptions::default(), &meta);
    let (_, message) = refusal(out);
    let (_, r) = PivotRefusal::read(&message).expect(&message);
    assert_eq!(
        serde_json::to_value(r).unwrap(),
        json!({ "code": "group_field", "params": { "field": "Years" } })
    );
    d.assert_untouched();
}

#[test]
fn a_refused_pivot_says_why_to_a_viewer() {
    let (d, (sheet, name)) = with_pivot();
    let meta = WriteMeta::new(&Actor::Owner, "grid");
    let refused = |op: Op| {
        let base = Precondition::Version(d.version());
        let out = d
            .session
            .apply_ops(&d.target, &[op], &base, OpsOptions::default(), &meta);
        let (_, message) = refusal(out);
        let (write, r) = PivotRefusal::read(&message).expect(&message);
        (write, serde_json::to_value(r).unwrap())
    };
    let over_data = create(json!({
        "source": "Data!A1:D9", "rows": ["Region"], "values": [{ "field": "Amount" }],
        "at": "Data!B2",
    }));
    let (write, r) = refused(over_data);
    assert_eq!(
        (write, &r["code"]),
        (PivotWrite::Create, &json!("overlap_cell"))
    );
    assert_eq!(r["params"], json!({ "cell": "B2" }));
    let twice = edit(json!({
        "sheet": sheet, "name": name, "rows": ["Region"], "cols": ["Region"],
        "values": [{ "field": "Amount" }],
    }));
    let twice = refused(twice);
    let params = json!({ "code": "field_twice", "params": { "field": "Region" } });
    assert_eq!(twice, (PivotWrite::Edit, params));
    d.assert_untouched();
}

#[test]
fn other_formats_are_refused() {
    assert!(pivots_supported(Path::new("b/A.XLSM")));
    for name in ["a.xls", "a.xlsb", "a.ods", "a"] {
        let (code, message) = refusal(refresh_pivot_op(Path::new(name), "", None));
        assert_eq!(code, "format");
        assert!(message.starts_with("pivot_refresh_refused[format]: "));
        let (write, _) = PivotRefusal::read(&message).unwrap();
        assert_eq!(write, PivotWrite::Refresh);
    }
}
