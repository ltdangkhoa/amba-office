//! Changing a pivot with a field that groups another one, `Years` over the months of `Date`. A
//! change names every field with its grouping, as a field panel does.

use serde_json::{json, Value};

use super::create::GroupSpec;
use super::edit::is_saved;
use super::fixture::monthly_book;
use super::group::{By, Group, Range};
use super::tests_create::{assert_round_trip, cells};
use super::tests_edit::{edit, refused};
use crate::xlsx::test_support::{part_text, run};
use crate::xlsx::Workbook;

const TABLE: &str = "xl/pivotTables/pivotTable1.xml";
const CACHE: &str = "xl/pivotCache/pivotCacheDefinition1.xml";

/// The whole pivot as a panel sends it, with `more` changed.
fn panel(more: Value) -> Value {
    let mut p = json!({
        "rows": ["Years:years", "Date:months"], "cols": [], "filters": [],
        "values": [{"field": "Amount", "agg": "sum", "format": null}],
        "layout": "compact", "totals": true,
    });
    for (k, v) in more.as_object().unwrap() {
        p[k] = v.clone();
    }
    p
}

/// The same change with bare names: a field without a grouping keeps the one it has.
fn bare(mut p: Value) -> Value {
    for k in ["rows", "cols"] {
        for f in p[k].as_array_mut().unwrap() {
            *f = json!(f.as_str().unwrap().split(':').next().unwrap());
        }
    }
    p
}

fn groups(book: &[u8]) -> Vec<String> {
    part_text(book, CACHE)
        .replace("&gt;", ">")
        .split("<fieldGroup")
        .skip(1)
        .map(|g| g.split("</fieldGroup>").next().unwrap().to_string())
        .collect()
}

/// Columns A to D of rows 1 to 20 of `sheet`.
fn grid(book: &[u8], sheet: &str) -> Vec<Vec<String>> {
    (1..=20)
        .map(|r| {
            let refs = ["A", "B", "C", "D"].map(|c| format!("{c}{r}"));
            cells(book, sheet, &refs.each_ref().map(|r| r.as_str()))
        })
        .collect()
}

#[test]
fn a_change_keeps_the_grouping_of_every_field() {
    let book = monthly_book();
    let two = json!([{"field": "Amount", "agg": "sum"}, {"field": "Amount", "agg": "count"}]);
    let changes: [(Value, &[&str], &[&str]); 10] = [
        // The order.
        (
            json!({"rows": ["Date:months", "Years:years"]}),
            &["A4", "B4", "A5", "B5", "A6", "B6", "A13", "B13"],
            &["Jan", "45", "2024", "15", "2025", "30", "Grand Total", "80"],
        ),
        // The years, then the months, to the columns.
        (
            json!({"rows": ["Date:months"], "cols": ["Years:years"]}),
            &["B4", "C4", "D4", "A5", "B5", "C5", "D5", "B9", "D9"],
            &[
                "2024",
                "2025",
                "Grand Total",
                "Jan",
                "15",
                "30",
                "45",
                "42",
                "80",
            ],
        ),
        (
            json!({"rows": ["Years:years"], "cols": ["Date:months"]}),
            &["B4", "C4", "D4", "A5", "B5", "A6", "D6"],
            &["Jan", "Feb", "Mar", "2024", "15", "2025", "8"],
        ),
        // One field less.
        (
            json!({"rows": ["Date:months"]}),
            &["A4", "B4", "A8", "B8"],
            &["Jan", "45", "Grand Total", "80"],
        ),
        (
            json!({"rows": ["Years:years"]}),
            &["A4", "B4", "A5", "B5", "A6", "B6"],
            &["2024", "42", "2025", "38", "Grand Total", "80"],
        ),
        // One value more, and another function.
        (
            json!({"values": two}),
            &["B3", "C3", "A5", "B5", "C5", "B11", "C11"],
            &[
                "Sum of Amount",
                "Count of Amount",
                "Jan",
                "15",
                "2",
                "80",
                "6",
            ],
        ),
        (
            json!({"values": [{"field": "Amount", "agg": "max", "format": "0.0"}]}),
            &["B3", "A5", "B5", "B11"],
            &["Max of Amount", "Jan", "10", "30"],
        ),
        // A filter.
        (
            json!({"rows": ["Years:years"], "filters": ["Date"]}),
            &["A1", "B1", "A4", "B4"],
            &["Date", "(All)", "2024", "42"],
        ),
        (
            json!({"rows": ["Date:months"], "filters": ["Years"]}),
            &["A1", "B1", "A4", "B4"],
            &["Years", "(All)", "Jan", "45"],
        ),
        // The layout.
        (
            json!({"layout": "tabular", "totals": false}),
            &["A3", "B3", "C3", "A4", "B4", "C4"],
            &["Years", "Date", "Sum of Amount", "2024", "Jan", "15"],
        ),
    ];
    for (more, refs, want) in changes {
        let change = panel(more.clone());
        let out = edit(&book, change.clone());
        assert_eq!(cells(&out, "Pivot", refs), want, "{more}");
        assert_eq!(groups(&out), groups(&book), "{more}");
        assert_round_trip(&out, "Pivot");
        // The same pivot as the one made without naming the groupings.
        let same = edit(&book, bare(change));
        for part in [TABLE, CACHE] {
            assert_eq!(part_text(&out, part), part_text(&same, part), "{more}");
        }
        assert_eq!(grid(&out, "Pivot"), grid(&same, "Pivot"), "{more}");
        // And back.
        let back = edit(&out, panel(json!({})));
        assert_eq!(groups(&back), groups(&book), "{more}");
        assert_round_trip(&back, "Pivot");
    }
}

/// With one of the two fields left, the pivot shows what a new one with that field shows.
#[test]
fn a_field_less_equals_a_new_pivot() {
    let book = monthly_book();
    for (left, new) in [
        ("Years:years", "Date:years"),
        ("Date:months", "Date:months"),
    ] {
        let out = edit(&book, panel(json!({"rows": [left]})));
        let op = json!([{"op": "create_pivot", "source": "Data!A1:B7",
                         "pivot": {"rows": [new], "values": ["Amount"]}}]);
        let made = run(&book, op).0.bytes;
        let list = Workbook::open(made.clone()).unwrap().pivot_list().unwrap();
        let at = list.iter().find(|p| p.sheet != "Pivot").unwrap();
        assert_eq!(grid(&out, "Pivot"), grid(&made, &at.sheet), "{left}");
    }
}

/// `Years` has no column in the source, so it gets no other grouping and is not ungrouped.
#[test]
fn a_field_that_groups_another_gets_no_other_grouping() {
    let book = monthly_book();
    for row in [
        json!("Years:quarters"),
        json!("Years:months"),
        json!("Years:range:1"),
        json!({"field": "Years", "group": null}),
    ] {
        let e = refused(&book, panel(json!({"rows": [row, "Date:months"]})));
        assert!(
            e.contains("pivot_edit_refused[group_field]") && e.contains("Years"),
            "{row}: {e}"
        );
    }
}

#[test]
fn a_grouping_is_the_saved_one_by_unit_step_and_bounds() {
    let range = |by, interval| Range {
        by,
        start: 0.0,
        end: 100.0,
        interval,
        auto_start: false,
        auto_end: false,
        days: super::data::Calendar::new(false),
    };
    let numbers = Group::new_range(0, range(By::Numbers, 10.0));
    let asked = |v: Value| serde_json::from_value::<GroupSpec>(v).unwrap();
    for same in [
        json!({"interval": 10.0}),
        json!({"start": 0.0, "end": 100.0, "interval": 10.0}),
    ] {
        assert!(is_saved(&asked(same.clone()), &numbers), "{same}");
    }
    for other in [
        json!({"interval": 20.0}),
        json!({"start": 5.0, "interval": 10.0}),
        json!({"end": 90.0, "interval": 10.0}),
        json!("years"),
    ] {
        assert!(!is_saved(&asked(other.clone()), &numbers), "{other}");
    }
    let quarters = Group::new_range(0, range(By::Quarters, 1.0));
    assert!(is_saved(&asked(json!("Quarters")), &quarters));
    assert!(!is_saved(&asked(json!("years")), &quarters));
    assert!(!is_saved(&asked(json!({"interval": 1.0})), &quarters));
}
