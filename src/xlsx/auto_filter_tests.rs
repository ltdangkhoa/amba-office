//! AutoFilter: the XML written round-trips through the viewer's parser, hidden rows, and the
//! value matching.

use rust_xlsxwriter::Workbook as Writer;
use serde_json::json;

use super::*;
use crate::xlsx::test_support::{part_text, run};
use crate::xlsx::view::parse_auto_filter;

fn book() -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Sổ").unwrap();
    for (c, h) in ["Loại", "Kho", "Số tiền"].iter().enumerate() {
        s.write_string(0, c as u16, *h).unwrap();
    }
    let rows = [
        ("Thu", "Hà Nội", 10.0),
        ("Chi", "Đà Nẵng", 20.0),
        ("Thu", "Đà Nẵng", 30.0),
        ("Chi & phí", "", 40.0),
    ];
    for (i, (a, b, n)) in rows.iter().enumerate() {
        let r = i as u32 + 1;
        s.write_string(r, 0, *a).unwrap();
        if !b.is_empty() {
            s.write_string(r, 1, *b).unwrap();
        }
        s.write_number(r, 2, *n).unwrap();
    }
    s.set_row_height(2, 30).unwrap();
    wb.save_to_buffer().unwrap()
}

#[test]
fn the_filter_xml_round_trips_and_rows_hide() {
    let input = book();
    let set = json!([{ "col": 0, "values": ["Thu", "Chi & phí"], "blank": false }, { "col": 1, "values": ["Đà Nẵng"], "blank": true }]);
    let (out, _) = run(
        &input,
        json!([{ "op": "set_auto_filter", "sheet": "Sổ", "range": "A1:C5", "set": set, "hide": [2, 3] }]),
    );
    let xml = part_text(&out.bytes, "xl/worksheets/sheet1.xml");
    assert!(xml.contains(r#"<autoFilter ref="A1:C5"><filterColumn colId="0"><filters><filter val="Thu"/><filter val="Chi &amp; phí"/></filters></filterColumn><filterColumn colId="1"><filters blank="1"><filter val="Đà Nẵng"/></filters></filterColumn></autoFilter>"#), "{xml}");
    assert!(xml.find("<autoFilter").unwrap() < xml.find("<pageMargins").unwrap());
    assert!(
        xml.contains(r#"<row r="2" spans="1:3" hidden="1">"#)
            || xml.contains(r#"<row r="2" hidden="1""#)
            || xml.contains(r#"hidden="1""#),
        "{xml}"
    );
    // Row 3 keeps its height while hidden.
    let row4 = xml
        .split(r#"<row r="3""#)
        .nth(1)
        .unwrap()
        .split('>')
        .next()
        .unwrap();
    assert!(
        row4.contains(r#"ht="30""#) && row4.contains(r#"hidden="1""#),
        "{row4}"
    );

    let parsed = parse_auto_filter(xml.as_bytes()).unwrap();
    assert_eq!(
        parsed,
        read_auto_filter(&crate::verifier::xml::parse(xml.as_bytes()).unwrap().root).unwrap()
    );
    assert_eq!(
        parsed.range,
        Rect {
            first_row: 0,
            last_row: 4,
            first_col: 0,
            last_col: 2
        }
    );
    assert_eq!(parsed.columns.len(), 2);
    assert_eq!(parsed.columns[0].values, ["Thu", "Chi & phí"]);
    assert!(parsed.columns[1].blank && !parsed.columns[0].blank);

    // Clearing column B and showing the rows again keeps column A's filter.
    let (cleared, _) = run(
        &out.bytes,
        json!([{ "op": "set_auto_filter", "sheet": "Sổ", "range": "A1:C5", "clear": [1], "show": [2, 3] }]),
    );
    let xml = part_text(&cleared.bytes, "xl/worksheets/sheet1.xml");
    let f = parse_auto_filter(xml.as_bytes()).unwrap();
    assert_eq!(f.columns.iter().map(|c| c.col).collect::<Vec<_>>(), [0]);
    assert!(!xml.contains(r#"<row r="2" hidden"#) && !xml.contains(r#"<row r="3" hidden"#));
    let row4 = xml
        .split(r#"<row r="3""#)
        .nth(1)
        .unwrap()
        .split('>')
        .next()
        .unwrap();
    assert!(
        row4.contains(r#"ht="30""#) && !row4.contains("hidden"),
        "{row4}"
    );

    // Off: the element goes.
    let (off, _) = run(
        &cleared.bytes,
        json!([{ "op": "set_auto_filter", "sheet": "Sổ", "range": null }]),
    );
    let xml = part_text(&off.bytes, "xl/worksheets/sheet1.xml");
    assert!(!xml.contains("autoFilter"));
    assert!(parse_auto_filter(xml.as_bytes()).is_none());
}

#[test]
fn hiding_a_row_without_a_row_element_creates_it_in_order() {
    let input = book();
    let (out, _) = run(
        &input,
        json!([{ "op": "set_auto_filter", "sheet": "Sổ", "range": "A1:C9", "hide": [8, 7] }]),
    );
    let xml = part_text(&out.bytes, "xl/worksheets/sheet1.xml");
    let a = xml.find(r#"<row r="7" hidden="1"/>"#).expect(&xml);
    let b = xml.find(r#"<row r="8" hidden="1"/>"#).expect(&xml);
    assert!(xml.find(r#"<row r="5""#).unwrap() < a && a < b);
    let (shown, _) = run(
        &out.bytes,
        json!([{ "op": "set_auto_filter", "sheet": "Sổ", "range": "A1:C9", "show": [7, 8] }]),
    );
    let xml = part_text(&shown.bytes, "xl/worksheets/sheet1.xml");
    assert!(
        !xml.contains(r#"<row r="7""#) && !xml.contains(r#"<row r="8""#),
        "{xml}"
    );
}

#[test]
fn values_match_ignoring_case_and_other_criteria_pass() {
    let f = AutoFilter {
        range: Rect {
            first_row: 0,
            last_row: 9,
            first_col: 1,
            last_col: 3,
        },
        columns: vec![
            FilterColumn {
                col: 1,
                values: vec!["Thu".into()],
                ..Default::default()
            },
            FilterColumn {
                col: 3,
                other: true,
                ..Default::default()
            },
        ],
    };
    let ctx = crate::xlsx::filter_criteria::EvalContext {
        today: chrono::NaiveDate::from_ymd_opt(2026, 11, 18).unwrap(),
        date1904: false,
    };
    let eval = f.evaluator(ctx, |_| vec![]);
    let cell = |t: &str| crate::xlsx::filter_criteria::FilterCell {
        text: t.into(),
        number: None,
        ..Default::default()
    };
    assert!(eval.passes(|c| if c == 1 { cell(" thu ") } else { cell("x") }));
    assert!(!eval.passes(|c| if c == 1 { cell("Chi") } else { cell("") }));
    assert!(!eval.passes(|_| cell("")));
    assert!(eval.passes_except(1, |_| cell("")));
    assert!(FilterColumn {
        blank: true,
        ..Default::default()
    }
    .passes(""));
    assert_eq!(f.column(3).map(|c| c.other), Some(true));
}

#[test]
fn the_parser_reads_prefixed_and_other_filters() {
    let xml = br#"<x:worksheet xmlns:x="m"><x:sheetData><x:row r="1"><x:c r="A1" t="inlineStr"><x:is><x:t>autoFilter here</x:t></x:is></x:c></x:row></x:sheetData><x:autoFilter ref="B2:D9"><x:filterColumn colId="1"><x:customFilters><x:customFilter operator="greaterThan" val="5"/></x:customFilters></x:filterColumn><x:filterColumn colId="2"><x:filters><x:filter val="a"/><x:dateGroupItem year="2020" dateTimeGrouping="year"/></x:filters></x:filterColumn><x:filterColumn colId="0"><x:filters><x:dateGroupItem year="2020" dateTimeGrouping="month"/></x:filters></x:filterColumn></x:autoFilter></x:worksheet>"#;
    let f = parse_auto_filter(xml).unwrap();
    assert_eq!(
        f.range,
        Rect {
            first_row: 1,
            last_row: 8,
            first_col: 1,
            last_col: 3
        }
    );
    assert_eq!(f.columns.len(), 3);
    assert!(!f.columns[0].other && f.columns[0].col == 2);
    let cf = f.columns[0].custom.as_ref().unwrap();
    assert_eq!(
        cf.conds[0].op,
        crate::xlsx::filter_criteria::CustomOp::GreaterThan
    );
    assert_eq!(cf.conds[0].val, "5");
    assert!(!f.columns[1].other && f.columns[1].values == ["a"]);
    assert_eq!(
        (f.columns[1].dates[0].year, f.columns[1].dates[0].month),
        (2020, None)
    );
    assert!(f.columns[2].other, "a month group without its month");
    assert!(parse_auto_filter(b"<worksheet><sheetData/></worksheet>").is_none());
}

#[test]
fn the_hidden_filter_database_name_follows_the_filter() {
    let (on, _) = run(
        &book(),
        json!([{ "op": "set_auto_filter", "sheet": "Sổ", "range": "A1:C5" }]),
    );
    let wb = part_text(&on.bytes, "xl/workbook.xml");
    assert!(
        wb.contains(r#"<definedName name="_xlnm._FilterDatabase" localSheetId="0" hidden="1">'Sổ'!$A$1:$C$5</definedName>"#),
        "{wb}"
    );
    assert!(crate::xlsx::test_support::model(&on.bytes)
        .defined_names
        .contains_key("Sổ!_xlnm._FilterDatabase"));
    // A wider range rewrites it; turning the filter off removes it (and the empty list).
    let (wide, _) = run(
        &on.bytes,
        json!([{ "op": "set_auto_filter", "sheet": "Sổ", "range": "A1:C9" }]),
    );
    let wb = part_text(&wide.bytes, "xl/workbook.xml");
    assert_eq!(wb.matches("_xlnm._FilterDatabase").count(), 1, "{wb}");
    assert!(wb.contains("'Sổ'!$A$1:$C$9"), "{wb}");
    let (off, _) = run(
        &wide.bytes,
        json!([{ "op": "set_auto_filter", "sheet": "Sổ", "range": null }]),
    );
    let wb = part_text(&off.bytes, "xl/workbook.xml");
    assert!(
        !wb.contains("_FilterDatabase") && !wb.contains("<definedNames"),
        "{wb}"
    );
}

#[test]
fn a_filter_of_very_many_values_is_told_without_them() {
    let values: String = (0..200_000)
        .map(|i| format!(r#"<filter val="value {i}"/>"#))
        .collect();
    let xml = format!(
        r#"<worksheet><sheetData/><autoFilter ref="B1:D9"><filterColumn colId="1"><filters>{values}</filters></filterColumn><filterColumn colId="2"><filters blank="1"/></filterColumn></autoFilter></worksheet>"#
    );
    let f = parse_auto_filter(xml.as_bytes()).unwrap();
    assert_eq!(f.range, Rect::parse("B1:D9").unwrap());
    let told: Vec<_> = f
        .columns
        .iter()
        .map(|c| (c.col, c.other, c.values.len()))
        .collect();
    assert_eq!(
        told,
        [
            (f.range.first_col + 1, true, 0),
            (f.range.first_col + 2, true, 0)
        ]
    );
    assert!(f.columns[0].passes("anything"));
}
