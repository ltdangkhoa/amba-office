//! Filters turned on, set and off again, the checklist of a column, the dates that count from the
//! given day, and what is refused.

use amba_office::xlsx::filter_criteria::{CustomCond, CustomOp};
use rust_xlsxwriter::{
    ConditionalFormatIconSet, ConditionalFormatIconType, ExcelDateTime, Format, Table, Workbook,
};

use super::*;
use crate::test_store::{refusal, Desk};

const TODAY: Day = Day {
    year: 2026,
    month: 11,
    day: 18,
};

/// `Data` and `Table`: A1:C5 (Name, Qty, Day); a table named Sales on the second.
fn book() -> Vec<u8> {
    let mut wb = Workbook::new();
    let date = Format::new().set_num_format("dd/mm/yyyy");
    for name in ["Data", "Table"] {
        let s = wb.add_worksheet().set_name(name).unwrap();
        for (c, h) in ["Name", "Qty", "Day"].iter().enumerate() {
            s.write_string(0, c as u16, *h).unwrap();
        }
        let rows = [
            ("Tea", 500.0, (2026, 11, 18)),
            ("tea ", 1500.0, (2026, 10, 5)),
            ("Rice", 2500.0, (2025, 3, 1)),
            ("", 1000.0, (2026, 11, 2)),
        ];
        for (i, (n, q, (y, m, d))) in rows.iter().enumerate() {
            let r = i as u32 + 1;
            s.write_string(r, 0, *n).unwrap();
            s.write_number(r, 1, *q).unwrap();
            let day = ExcelDateTime::from_ymd(*y, *m, *d).unwrap();
            s.write_datetime_with_format(r, 2, day, &date).unwrap();
        }
        if name == "Table" {
            let t = Table::new().set_name("Sales").set_autofilter(false);
            s.add_table(0, 0, 4, 2, &t).unwrap();
        }
    }
    wb.save_to_buffer().unwrap()
}

fn on(row: u32, col: u32) -> FilterAction {
    FilterAction::On {
        selection: Rect::cell(row, col),
        row,
        col,
    }
}

fn set(col: u32, values: &[&str], blank: bool) -> FilterAction {
    FilterAction::Set {
        col,
        values: values.iter().map(|v| v.to_string()).collect(),
        blank,
        dates: vec![],
    }
}

fn rule(col: u32, custom: Option<CustomFilters>, bucket: Option<&str>) -> FilterAction {
    let dynamic = bucket.map(|kind| DynamicFilter {
        kind: kind.into(),
        val: None,
        max_val: None,
    });
    FilterAction::Rule {
        col,
        custom,
        top10: None,
        dynamic,
    }
}

fn over(val: &str) -> CustomFilters {
    CustomFilters {
        and: false,
        conds: vec![CustomCond {
            op: CustomOp::GreaterThan,
            val: val.into(),
        }],
    }
}

fn plan(
    wb: &ViewWorkbook,
    sheet: &str,
    table: Option<&str>,
    action: &FilterAction,
) -> Result<Op, SessionError> {
    filter_op(wb, sheet, table, action, Locale::ViVn, TODAY)
}

/// The book with the filter of `sheet` turned on and `actions` applied, each undone as it goes.
fn after(sheet: &str, table: Option<&str>, actions: &[FilterAction]) -> ViewWorkbook {
    let mut bytes = book();
    for a in [on(1, 1)].iter().chain(actions) {
        let d = Desk::new("a.xlsx", bytes);
        let op = plan(&d.view(), sheet, table, a).unwrap();
        d.apply_and_undo(std::slice::from_ref(&op));
        bytes = amba_office::edit::edit_xlsx_bytes(&d.bytes(), &[op])
            .unwrap()
            .bytes;
    }
    ViewWorkbook::from_bytes(bytes).unwrap()
}

fn hidden(wb: &ViewWorkbook, sheet: &str) -> Vec<u32> {
    let s = wb.sheet(sheet).unwrap();
    (0..6).filter(|&r| s.row_hidden(r)).collect()
}

fn values(wb: &ViewWorkbook, sheet: &str, table: Option<&str>, col: u32) -> FilterValues {
    filter_values(wb, sheet, table, col, Locale::ViVn, TODAY).unwrap()
}

#[test]
fn a_rule_hides_rows_and_narrows_the_other_checklists() {
    let wb = after("Data", None, &[]);
    let f = sheet_filters(&wb, "Data").unwrap();
    assert!(f.tables.is_empty() && f.sheet.unwrap().columns.is_empty());
    let names = values(&wb, "Data", None, 0);
    assert_eq!(names.items, ["Rice", "Tea"], "one entry for tea");
    assert!(names.blank && !names.truncated);
    let kinds = [0, 1, 2].map(|c| values(&wb, "Data", None, c).kind);
    assert_eq!(
        kinds,
        [ColumnKind::Text, ColumnKind::Number, ColumnKind::Date]
    );

    let many = rule(1, Some(over("1000")), None);
    let wb = after("Data", None, std::slice::from_ref(&many));
    assert_eq!(hidden(&wb, "Data"), [1, 4]);
    let names = values(&wb, "Data", None, 0);
    assert_eq!((names.items.len(), names.blank), (2, false));
    assert_eq!(values(&wb, "Data", None, 1).items.len(), 4, "its own list");

    let wb = after("Data", None, &[many.clone(), set(0, &["TEA"], false)]);
    assert_eq!(hidden(&wb, "Data"), [1, 3, 4]);
    let wb = after("Data", None, &[many, FilterAction::Off]);
    assert!(hidden(&wb, "Data").is_empty());
    assert!(sheet_filters(&wb, "Data").unwrap().sheet.is_none());
}

#[test]
fn a_table_has_its_own_filter() {
    let named = Some("sales");
    let wb = after("Table", None, &[]);
    let f = sheet_filters(&wb, "Table").unwrap();
    assert!(f.sheet.is_none() && f.tables[0].filter.is_some());
    assert_eq!(values(&wb, "Table", named, 0).items, ["Rice", "Tea"]);

    let wb = after("Table", named, &[set(0, &[], true)]);
    assert_eq!(hidden(&wb, "Table"), [1, 2, 3]);
    // Turned on again, the filter goes off.
    let wb = after("Table", named, &[set(0, &[], true), on(1, 1)]);
    assert!(hidden(&wb, "Table").is_empty());
    let f = sheet_filters(&wb, "Table").unwrap();
    assert!(f.tables[0].filter.is_none());
}

#[test]
fn dates_count_from_the_given_day() {
    let wb = after("Data", None, &[]);
    let hide = |bucket: &str, today: Day| {
        let action = rule(2, None, Some(bucket));
        match filter_op(&wb, "Data", None, &action, Locale::ViVn, today).unwrap() {
            Op::SetAutoFilter { hide, .. } => hide,
            o => panic!("{o:?}"),
        }
    };
    assert_eq!(hide("today", TODAY), [3, 4, 5]);
    assert_eq!(hide("thisMonth", TODAY), [3, 4]);
    let october = Day { month: 10, ..TODAY };
    assert_eq!(hide("thisMonth", october), [2, 4, 5]);
}

#[test]
fn dates_are_listed_as_days_and_pass_by_month() {
    let wb = after("Data", None, &[]);
    let found = values(&wb, "Data", None, 2);
    assert!(found.items.is_empty());
    let days: Vec<_> = found
        .days
        .iter()
        .map(|d| (d.day.as_str(), d.text.as_str()))
        .collect();
    assert_eq!(days[0], ("2025-03-01", "01/03/2025"));
    assert_eq!(
        days[1..].iter().map(|d| d.0).collect::<Vec<_>>(),
        ["2026-10-05", "2026-11-02", "2026-11-18"]
    );
    let november =
        r#"{"kind":"set","col":2,"values":[],"blank":false,"dates":[{"year":2026,"month":11}]}"#;
    let wb = after("Data", None, &[serde_json::from_str(november).unwrap()]);
    assert_eq!(hidden(&wb, "Data"), [2, 3]);
}

#[test]
fn colours_are_offered_and_filter() {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    let yellow = Format::new().set_background_color(0xFFFF00);
    for (r, name) in ["Name", "a", "b", "c"].iter().enumerate() {
        s.write_string(r as u32, 0, *name).unwrap();
        s.write_string(r as u32, 1, *name).unwrap();
    }
    s.write_string_with_format(2, 0, "b", &yellow).unwrap();
    s.autofilter(0, 0, 3, 1).unwrap();
    let wb = ViewWorkbook::from_bytes(wb.save_to_buffer().unwrap()).unwrap();
    let found = values(&wb, "Data", None, 0);
    assert_eq!(
        (found.fills, found.inks),
        (vec!["none".to_string(), "FFFF00".into()], vec![])
    );
    assert!(
        values(&wb, "Data", None, 1).fills.is_empty(),
        "one colour is no choice"
    );
    let action = serde_json::from_str(r#"{"kind":"color","col":0,"cell":true,"color":"FFFF00"}"#);
    let op = filter_op(&wb, "Data", None, &action.unwrap(), Locale::ViVn, TODAY).unwrap();
    let Op::SetAutoFilter { hide, set, .. } = op else {
        panic!()
    };
    assert_eq!(hide, [2, 4]);
    assert_eq!(
        set[0].color.as_ref().unwrap().color.as_deref(),
        Some("FFFF00")
    );
}

#[test]
fn icons_are_offered_and_filter() {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    for (c, name) in ["Score", "Name"].iter().enumerate() {
        s.write_string(0, c as u16, *name).unwrap();
    }
    for (r, n) in (1..).zip([1.0, 5.0, 9.0]) {
        s.write_number(r, 0, n).unwrap();
        s.write_number(r, 1, n).unwrap();
    }
    let arrows =
        ConditionalFormatIconSet::new().set_icon_type(ConditionalFormatIconType::ThreeArrows);
    s.add_conditional_format(1, 0, 3, 0, &arrows).unwrap();
    s.autofilter(0, 0, 3, 1).unwrap();
    let wb = ViewWorkbook::from_bytes(wb.save_to_buffer().unwrap()).unwrap();
    let icons = values(&wb, "Data", None, 0).icons;
    // The best first.
    let icon = |index| IconFilter {
        set: "3Arrows".into(),
        index,
    };
    assert_eq!(icons, [icon(2), icon(1), icon(0)]);
    assert!(values(&wb, "Data", None, 1).icons.is_empty());
    let action = serde_json::from_str(r#"{"kind":"icon","col":0,"set":"3Arrows","index":1}"#);
    let op = filter_op(&wb, "Data", None, &action.unwrap(), Locale::ViVn, TODAY).unwrap();
    let Op::SetAutoFilter { hide, set, .. } = op else {
        panic!()
    };
    assert_eq!((hide, set[0].icon.clone()), (vec![2, 4], Some(icon(1))));
}

#[test]
fn a_cells_value_filters_and_all_criteria_go_at_once() {
    let plain = ViewWorkbook::from_bytes(book()).unwrap();
    for (sheet, table) in [("Data", None), ("Table", Some("Sales"))] {
        // Without a filter the change turns one on over the block, or over the cell's table.
        let by_cell = FilterAction::CellValue { row: 2, col: 0 };
        let Op::SetAutoFilter {
            table: own,
            range,
            set: written,
            hide,
            ..
        } = plan(&plain, sheet, None, &by_cell).unwrap()
        else {
            panic!()
        };
        assert_eq!((own.as_deref(), range.as_deref()), (table, Some("A1:C5")));
        assert_eq!(
            (written[0].values.join("|"), hide),
            ("tea".into(), vec![4, 5])
        );
        let filtered = after(sheet, table, &[by_cell, rule(1, Some(over("1000")), None)]);
        assert_eq!(hidden(&filtered, sheet), [1, 3, 4]);
        let again = plan(&filtered, sheet, table, &FilterAction::Reapply).unwrap();
        let Op::SetAutoFilter { hide, show, .. } = again else {
            panic!()
        };
        assert!(hide.is_empty() && show.is_empty());
        let clear = [
            set(0, &["Rice"], false),
            rule(1, Some(over("1000")), None),
            FilterAction::ClearAll,
        ];
        let cleared = after(sheet, table, &clear);
        assert!(hidden(&cleared, sheet).is_empty());
        let all = sheet_filters(&cleared, sheet).unwrap();
        let f = all.sheet.or_else(|| all.tables[0].filter.clone()).unwrap();
        assert!(f.columns.is_empty());
    }
    let header = FilterAction::CellValue { row: 0, col: 0 };
    assert_eq!(refusal(plan(&plain, "Data", None, &header)).0, "no_data");
}

#[test]
fn refusals_have_their_code_and_text() {
    let plain = ViewWorkbook::from_bytes(book()).unwrap();
    let filtered = after("Data", None, &[]);
    let table = after("Table", None, &[]);
    let no_filter = ("no_filter", "the sheet has no filter");
    let outside = ("outside_filter", "the column is outside the filter");
    let empty = ("empty_rule", "the filter rule is empty");
    let no_table = ("no_table", "no table named 'T9' on this sheet");
    for (wb, sheet, table, action, want) in [
        (&plain, "Data", None, FilterAction::Off, no_filter),
        (&plain, "Data", None, set(0, &["a"], false), no_filter),
        (&plain, "Table", Some("Sales"), FilterAction::Off, no_filter),
        (
            &plain,
            "Data",
            None,
            on(30, 30),
            (
                "no_data",
                "filter refused [empty]: select a cell in a block of data",
            ),
        ),
        (
            &filtered,
            "Data",
            None,
            on(1, 1),
            ("has_filter", "the sheet already has a filter"),
        ),
        (
            &filtered,
            "Data",
            None,
            FilterAction::Clear { col: 3 },
            outside,
        ),
        (
            &table,
            "Table",
            Some("Sales"),
            FilterAction::Clear { col: 3 },
            outside,
        ),
        (&filtered, "Data", None, rule(0, None, None), empty),
        (&table, "Table", Some("Sales"), rule(0, None, None), empty),
        (&plain, "Data", Some("T9"), FilterAction::Off, no_table),
        (
            &plain,
            "None",
            None,
            FilterAction::Off,
            ("no_sheet", "no sheet named 'None'"),
        ),
    ] {
        let (code, text) = refusal(plan(wb, sheet, table, &action));
        assert_eq!((code.as_str(), text.as_str()), want);
    }
    for (wb, col, want) in [(&plain, 0, no_filter), (&filtered, 3, outside)] {
        let got = filter_values(wb, "Data", None, col, Locale::ViVn, TODAY);
        let (code, text) = refusal(got);
        assert_eq!((code.as_str(), text.as_str()), want);
    }
    let never = Day { month: 13, ..TODAY };
    let got = filter_values(&filtered, "Data", None, 0, Locale::ViVn, never);
    let want = ("bad_date".to_string(), "2026-13-18 is not a day".into());
    assert_eq!(refusal(got), want);
}
