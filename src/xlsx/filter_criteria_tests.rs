//! Custom, top 10 and dynamic filters with a fixed "today"; their XML round-trip.

use chrono::NaiveDate;
use rust_xlsxwriter::Workbook as Writer;
use serde_json::json;

use super::*;
use crate::xlsx::sort::Rect;
use crate::xlsx::test_support::{part_text, run};
use crate::xlsx::view::parse_auto_filter;

/// Wednesday 18 November 2026.
fn ctx() -> EvalContext {
    EvalContext {
        today: NaiveDate::from_ymd_opt(2026, 11, 18).unwrap(),
        date1904: false,
    }
}

fn ymd(y: i32, m: u32, d: u32) -> f64 {
    ctx().serial(NaiveDate::from_ymd_opt(y, m, d).unwrap())
}

fn num(n: f64) -> FilterCell {
    FilterCell {
        text: n.to_string(),
        number: Some(n),
        ..Default::default()
    }
}

fn text(t: &str) -> FilterCell {
    FilterCell {
        text: t.into(),
        number: None,
        ..Default::default()
    }
}

fn cond(op: CustomOp, val: &str) -> CustomCond {
    CustomCond {
        op,
        val: val.into(),
    }
}

/// A one-column filter on column 0 over rows holding `cells`; which of them pass.
fn passing(c: FilterColumn, cells: &[FilterCell]) -> Vec<usize> {
    let f = AutoFilter {
        range: Rect {
            first_row: 0,
            last_row: cells.len() as u32,
            first_col: 0,
            last_col: 0,
        },
        columns: vec![FilterColumn { col: 0, ..c }],
    };
    let numbers: Vec<f64> = cells.iter().filter_map(|c| c.number).collect();
    let eval = f.evaluator(ctx(), |_| numbers.clone());
    (0..cells.len())
        .filter(|&i| eval.passes(|_| cells[i].clone()))
        .collect()
}

fn custom(and: bool, conds: Vec<CustomCond>) -> FilterColumn {
    FilterColumn {
        custom: Some(CustomFilters { and, conds }),
        ..Default::default()
    }
}

fn dynamic(kind: &str) -> FilterColumn {
    FilterColumn {
        dynamic: Some(DynamicFilter {
            kind: kind.into(),
            val: None,
            max_val: None,
        }),
        ..Default::default()
    }
}

#[test]
fn custom_number_comparisons_and_or() {
    let cells = [
        num(500.0),
        num(1000.0),
        num(1500.0),
        text("abc"),
        text(""),
        num(2500.0),
    ];
    use CustomOp::*;
    assert_eq!(
        passing(custom(false, vec![cond(GreaterThan, "1000")]), &cells),
        [2, 5]
    );
    assert_eq!(
        passing(
            custom(false, vec![cond(GreaterThanOrEqual, "1000")]),
            &cells
        ),
        [1, 2, 5]
    );
    assert_eq!(
        passing(custom(false, vec![cond(LessThan, "1000")]), &cells),
        [0]
    );
    assert_eq!(
        passing(custom(false, vec![cond(LessThanOrEqual, "1000")]), &cells),
        [0, 1]
    );
    assert_eq!(
        passing(custom(false, vec![cond(Equal, "1500")]), &cells),
        [2]
    );
    // Not equal lets text and blanks through, as Excel does.
    assert_eq!(
        passing(custom(false, vec![cond(NotEqual, "1500")]), &cells),
        [0, 1, 3, 4, 5]
    );
    // And: 1000 < x < 2000; Or: x < 600 or x > 2000.
    assert_eq!(
        passing(
            custom(
                true,
                vec![cond(GreaterThan, "1000"), cond(LessThan, "2000")]
            ),
            &cells
        ),
        [2]
    );
    assert_eq!(
        passing(
            custom(
                false,
                vec![cond(LessThan, "600"), cond(GreaterThan, "2000")]
            ),
            &cells
        ),
        [0, 5]
    );
    // "Non-blanks" as Excel writes it.
    assert_eq!(
        passing(custom(false, vec![cond(NotEqual, " ")]), &cells),
        [0, 1, 2, 3, 5]
    );
}

#[test]
fn custom_text_wildcards_ignore_case() {
    let cells = [
        text("Hà Nội"),
        text("Hải Phòng"),
        text("Huế"),
        text("a*b"),
        text(""),
    ];
    use CustomOp::*;
    assert_eq!(
        passing(custom(false, vec![cond(Equal, "h*")]), &cells),
        [0, 1, 2]
    );
    assert_eq!(
        passing(custom(false, vec![cond(Equal, "*Nội")]), &cells),
        [0]
    );
    assert_eq!(
        passing(custom(false, vec![cond(Equal, "H?ế")]), &cells),
        [2]
    );
    assert_eq!(
        passing(custom(false, vec![cond(Equal, "huế")]), &cells),
        [2]
    );
    assert_eq!(
        passing(custom(false, vec![cond(Equal, "a~*b")]), &cells),
        [3]
    );
    assert_eq!(
        passing(custom(false, vec![cond(NotEqual, "*ph*")]), &cells),
        [0, 2, 3, 4]
    );
    assert!(wildcard_match("*", ""));
    assert!(wildcard_match("a*c*e", "abcde"));
    assert!(!wildcard_match("a*c*f", "abcde"));
    // Text against a text bound compares by collation.
    assert_eq!(
        passing(custom(false, vec![cond(LessThan, "Hb")]), &cells),
        [0, 1, 3]
    );
}

/// The text filters as the rule form writes them: the typed text with `~` before `*`, `?` and
/// `~`, and a `*` where anything may stand.
#[test]
fn text_filters_match_typed_wildcards_literally() {
    let cells = [
        text("50% off?"),
        text("50% offer"),
        text("a*b~c"),
        text("aXb~c"),
        text(""),
        text("  A*B~C  "),
    ];
    use CustomOp::*;
    let one = |op, val: &str| passing(custom(false, vec![cond(op, val)]), &cells);
    // equals "50% off?", and does not equal (blanks pass).
    assert_eq!(one(Equal, "50% off~?"), [0]);
    assert_eq!(one(NotEqual, "50% off~?"), [1, 2, 3, 4, 5]);
    // begins with "a*", and does not.
    assert_eq!(one(Equal, "a~**"), [2, 5]);
    assert_eq!(one(NotEqual, "a~**"), [0, 1, 3, 4]);
    // ends with "~c", and does not.
    assert_eq!(one(Equal, "*~~c"), [2, 3, 5]);
    assert_eq!(one(NotEqual, "*~~c"), [0, 1, 4]);
    // contains "*", and does not.
    assert_eq!(one(Equal, "*~**"), [2, 5]);
    assert_eq!(one(NotEqual, "*~**"), [0, 1, 3, 4]);
    // The cell's outer spaces do not count, nor do the typed ones.
    assert_eq!(one(Equal, " a~*b~~c "), [2, 5]);
    // Two conditions.
    let two = |and| {
        passing(
            custom(and, vec![cond(Equal, "50%*"), cond(NotEqual, "*~?")]),
            &cells,
        )
    };
    assert_eq!(two(true), [1]);
    assert_eq!(two(false), [0, 1, 2, 3, 4, 5]);
}

#[test]
fn a_text_pattern_never_matches_a_number() {
    let cells = [num(500.0), text("500"), text("x5"), num(7.0), text("")];
    use CustomOp::*;
    let one = |op, val: &str| passing(custom(false, vec![cond(op, val)]), &cells);
    assert_eq!(one(Equal, "*5*"), [1, 2]);
    assert_eq!(one(Equal, "5*"), [1]);
    assert_eq!(one(NotEqual, "*5*"), [0, 3, 4]);
    // Without a wildcard, equals still sees both.
    assert_eq!(one(Equal, "500"), [0, 1]);
    assert!(!has_wildcard("a~*b~?~~"));
    assert!(has_wildcard("~~*"));
    assert!(has_wildcard("a~b?"));
}

#[test]
fn top_and_bottom_n_and_percent() {
    let cells: Vec<FilterCell> = [10.0, 50.0, 30.0, 20.0, 40.0, 60.0, 70.0, 80.0, 90.0, 100.0]
        .iter()
        .map(|n| num(*n))
        .chain([text("x")])
        .collect();
    let top = |top: bool, percent: bool, val: f64| FilterColumn {
        top10: Some(Top10 {
            top,
            percent,
            val,
            filter_val: None,
        }),
        ..Default::default()
    };
    assert_eq!(passing(top(true, false, 3.0), &cells), [7, 8, 9]);
    assert_eq!(passing(top(false, false, 2.0), &cells), [0, 3]);
    assert_eq!(passing(top(true, true, 20.0), &cells), [8, 9]);
    assert_eq!(passing(top(false, true, 30.0), &cells), [0, 2, 3]);
    // At least one passes; more than there are passes every number.
    assert_eq!(passing(top(true, true, 1.0), &cells), [9]);
    assert_eq!(passing(top(true, false, 50.0), &cells).len(), 10);
    // The threshold is written back for Excel.
    let f = AutoFilter {
        range: Rect::cell(0, 0),
        columns: vec![top(true, false, 3.0)],
    };
    let w = f
        .evaluator(ctx(), |_| vec![1.0, 5.0, 3.0, 9.0])
        .written(0)
        .unwrap();
    assert_eq!(w.top10.unwrap().filter_val, Some(3.0));
}

#[test]
fn date_buckets_relative_to_today() {
    let days = [
        ymd(2026, 11, 18), // 0 today (Wednesday)
        ymd(2026, 11, 17), // 1 yesterday
        ymd(2026, 11, 19), // 2 tomorrow
        ymd(2026, 11, 1),  // 3 this month
        ymd(2026, 10, 31), // 4 last month
        ymd(2026, 12, 1),  // 5 next month
        ymd(2026, 1, 5),   // 6 this year, Q1
        ymd(2025, 12, 31), // 7 last year, Q4
        ymd(2025, 2, 10),  // 8 last year, Q1
        ymd(2027, 1, 1),   // 9 next year
        ymd(2026, 11, 15), // 10 Sunday: this week
        ymd(2026, 11, 14), // 11 Saturday: last week
    ];
    let mut cells: Vec<FilterCell> = days.iter().map(|d| num(*d)).collect();
    cells[0].number = Some(days[0] + 0.75); // a time of day still counts as today
    cells.push(text("not a date"));
    let got = |k: &str| passing(dynamic(k), &cells);
    assert_eq!(got("today"), [0]);
    assert_eq!(got("yesterday"), [1]);
    assert_eq!(got("tomorrow"), [2]);
    assert_eq!(got("thisWeek"), [0, 1, 2, 10]);
    assert_eq!(got("lastWeek"), [11]);
    assert_eq!(got("thisMonth"), [0, 1, 2, 3, 10, 11]);
    assert_eq!(got("lastMonth"), [4]);
    assert_eq!(got("nextMonth"), [5]);
    assert_eq!(got("thisQuarter"), [0, 1, 2, 3, 4, 5, 10, 11]);
    assert_eq!(got("lastQuarter"), Vec::<usize>::new());
    assert_eq!(got("thisYear"), [0, 1, 2, 3, 4, 5, 6, 10, 11]);
    assert_eq!(got("lastYear"), [7, 8]);
    assert_eq!(got("nextYear"), [9]);
    assert_eq!(got("yearToDate"), [0, 1, 3, 4, 6, 10, 11]);
    assert_eq!(got("Q1"), [6, 8, 9]);
    assert_eq!(got("Q4"), [0, 1, 2, 3, 4, 5, 7, 10, 11]);
    assert_eq!(got("M1"), [6, 9]);
    assert_eq!(got("M2"), [8]);
    assert_eq!(got("M12"), [5, 7]);
    assert_eq!(got("M10"), [4]);
    // January: last month and last quarter roll into the year before.
    let jan = EvalContext {
        today: NaiveDate::from_ymd_opt(2027, 1, 10).unwrap(),
        date1904: false,
    };
    assert_eq!(
        prepare_dynamic("lastMonth", &jan, &[]),
        Some(Prepared::Range(ymd(2026, 12, 1), ymd(2027, 1, 1)))
    );
    assert_eq!(
        prepare_dynamic("lastQuarter", &jan, &[]),
        Some(Prepared::Range(ymd(2026, 10, 1), ymd(2027, 1, 1)))
    );
    assert_eq!(prepare_dynamic("M13", &jan, &[]), None);
    // The bounds are written back for Excel.
    let f = AutoFilter {
        range: Rect::cell(0, 0),
        columns: vec![dynamic("thisMonth")],
    };
    let w = f.evaluator(ctx(), |_| vec![]).written(0).unwrap();
    let d = w.dynamic.unwrap();
    assert_eq!(
        (d.val, d.max_val),
        (Some(ymd(2026, 11, 1)), Some(ymd(2026, 12, 1)))
    );
}

#[test]
fn a_date_group_holds_its_stretch_of_time() {
    let at = |d: f64| num(ymd(2026, 10, 3) + d);
    // 10:00 is kept as a little less than it.
    let cells = [
        at(0.0),
        at(0.416_666_666_6),
        at(1.0),
        at(31.0),
        at(365.0),
        text("2026"),
        at(0.999_999_999),
    ];
    let year = DateGroup {
        year: 2026,
        ..Default::default()
    };
    let month = DateGroup {
        month: Some(10),
        ..year
    };
    let day = DateGroup {
        day: Some(3),
        ..month
    };
    let hour = DateGroup {
        hour: Some(10),
        ..day
    };
    for (group, want) in [
        (year, vec![0, 1, 2, 3, 6]),
        (month, vec![0, 1, 2, 6]),
        (day, vec![0, 1]),
        (hour, vec![1]),
    ] {
        let c = FilterColumn {
            dates: vec![group],
            ..Default::default()
        };
        assert_eq!(passing(c, &cells), want, "{group:?}");
        assert_eq!(DateGroup::read(&group.el()), Some(group));
    }
    assert_eq!(DateGroup::of(ymd(2026, 10, 3), &ctx()), Some(day));
    let ten = DateGroup::of(ymd(2026, 10, 3) + 10.0 / 24.0, &ctx()).unwrap();
    assert_eq!(
        (ten.hour, ten.minute, ten.second),
        (Some(10), Some(0), Some(0))
    );
}

#[test]
fn above_and_below_average_and_1904_dates() {
    let cells = [num(10.0), num(20.0), num(30.0), num(40.0), text("x")];
    assert_eq!(passing(dynamic("aboveAverage"), &cells), [2, 3]);
    assert_eq!(passing(dynamic("belowAverage"), &cells), [0, 1]);
    let c = EvalContext {
        today: NaiveDate::from_ymd_opt(2026, 11, 18).unwrap(),
        date1904: true,
    };
    assert_eq!(c.serial(c.today), ymd(2026, 11, 18) - 1462.0);
    assert_eq!(c.date(c.serial(c.today) + 0.5), Some(c.today));
}

/// Header "Số" over 1500, 800, 2500, 1000 in A2:A5.
fn book() -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Sổ").unwrap();
    s.write_string(0, 0, "Số").unwrap();
    for (i, n) in [1500.0, 800.0, 2500.0, 1000.0].iter().enumerate() {
        s.write_number(i as u32 + 1, 0, *n).unwrap();
    }
    wb.save_to_buffer().unwrap()
}

#[test]
fn criteria_xml_round_trips() {
    let set = json!([{ "col": 0, "values": [], "blank": false,
        "custom": { "and": true, "conds": [{ "op": "greaterThan", "val": "1000" }, { "op": "notEqual", "val": "2500" }] } }]);
    let (out, _) = run(
        &book(),
        json!([{ "op": "set_auto_filter", "sheet": "Sổ", "range": "A1:A5", "set": set, "hide": [3, 4, 5] }]),
    );
    let xml = part_text(&out.bytes, "xl/worksheets/sheet1.xml");
    assert!(xml.contains(r#"<filterColumn colId="0"><customFilters and="1"><customFilter operator="greaterThan" val="1000"/><customFilter operator="notEqual" val="2500"/></customFilters></filterColumn>"#), "{xml}");
    let f = parse_auto_filter(xml.as_bytes()).unwrap();
    let c = &f.columns[0];
    assert!(!c.other && c.custom.as_ref().unwrap().and);
    let set = json!([{ "col": 0, "values": [], "blank": false, "top10": { "top": false, "percent": true, "val": 25, "filterVal": 800 } }]);
    let (top, _) = run(
        &out.bytes,
        json!([{ "op": "set_auto_filter", "sheet": "Sổ", "range": "A1:A5", "set": set }]),
    );
    let xml = part_text(&top.bytes, "xl/worksheets/sheet1.xml");
    assert!(
        xml.contains(r#"<top10 top="0" percent="1" val="25" filterVal="800"/>"#),
        "{xml}"
    );
    let t = parse_auto_filter(xml.as_bytes()).unwrap().columns[0]
        .top10
        .clone()
        .unwrap();
    assert!(!t.top && t.percent && t.val == 25.0 && t.filter_val == Some(800.0));

    let set = json!([{ "col": 0, "values": [], "blank": false, "dynamic": { "type": "aboveAverage", "val": 1450 } }]);
    let (dy, _) = run(
        &top.bytes,
        json!([{ "op": "set_auto_filter", "sheet": "Sổ", "range": "A1:A5", "set": set }]),
    );
    let xml = part_text(&dy.bytes, "xl/worksheets/sheet1.xml");
    assert!(
        xml.contains(r#"<dynamicFilter type="aboveAverage" val="1450"/>"#),
        "{xml}"
    );
    assert_eq!(
        parse_auto_filter(xml.as_bytes()).unwrap().columns[0]
            .dynamic
            .as_ref()
            .unwrap()
            .kind,
        "aboveAverage"
    );
    // An unknown dynamic type or an icon the set does not have is kept as "other".
    let other = br#"<worksheet><autoFilter ref="A1:B5"><filterColumn colId="0"><dynamicFilter type="nextDecade"/></filterColumn><filterColumn colId="1"><iconFilter iconSet="3Arrows" iconId="3"/></filterColumn></autoFilter></worksheet>"#;
    let o = parse_auto_filter(other).unwrap();
    assert!(o.columns.iter().all(|c| c.other));
}

#[test]
fn a_small_or_a_large_number_is_equal_to_itself_only() {
    let meets = |n: f64, val: &str| {
        let cell = FilterCell {
            text: n.to_string(),
            number: Some(n),
            ..Default::default()
        };
        cond(CustomOp::Equal, val).passes(&cell)
    };
    assert!(!meets(1e-10, "0"));
    assert!(!meets(1_000_000_000_500.0, "1000000000000"));
    assert!(meets(0.1 + 0.2, "0.3"));
}
