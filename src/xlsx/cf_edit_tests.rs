use serde_json::{json, Value};

use crate::edit::edit_xlsx_bytes;
use crate::gate::verify_xlsx_edit;
use crate::verifier::package::Package;
use crate::xlsx::cond_format::{CfKind, ConditionalFormat};
use crate::xlsx::ops::parse_ops;
use crate::xlsx::view::ViewWorkbook;

const PART: &str = "xl/worksheets/sheet1.xml";

/// Numbers in A1:C6 and three rules: A1:A6 above B1, B1:B6 a data bar of the newer kind, C1:C6 above 3.
fn book() -> Vec<u8> {
    use rust_xlsxwriter::*;
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("S").unwrap();
    for r in 0..6u32 {
        for c in 0..3u16 {
            s.write(r, c, r + u32::from(c)).unwrap();
        }
    }
    let red = Format::new().set_background_color(Color::Red);
    let rule = ConditionalFormatFormula::new()
        .set_rule("=A1>$B1")
        .set_format(&red);
    s.add_conditional_format(0, 0, 5, 0, &rule).unwrap();
    s.add_conditional_format(0, 1, 5, 1, &ConditionalFormatDataBar::new())
        .unwrap();
    let over = ConditionalFormatCell::new()
        .set_rule(ConditionalFormatCellRule::GreaterThan(3))
        .set_format(&red);
    s.add_conditional_format(0, 2, 5, 2, &over).unwrap();
    wb.save_to_buffer().unwrap()
}

fn try_edit(book: &[u8], change: Value) -> Result<Vec<u8>, String> {
    let mut op = json!({ "op": "edit_conditional_formats", "sheet": "S" });
    op.as_object_mut()
        .unwrap()
        .extend(change.as_object().unwrap().clone());
    let ops = parse_ops(&json!([op])).map_err(|e| e.to_string())?;
    let e = edit_xlsx_bytes(book, &ops).map_err(|e| e.to_string())?;
    let report = verify_xlsx_edit(book, &e.bytes, &e.scope);
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    Ok(e.bytes)
}

fn edit(book: &[u8], change: Value) -> Vec<u8> {
    try_edit(book, change).unwrap()
}

fn sheet_xml(book: &[u8]) -> String {
    Package::open(book.to_vec())
        .unwrap()
        .read_str(PART)
        .unwrap()
}

/// The blocks of the sheet itself, as a view has them.
fn formats(book: &[u8]) -> Vec<ConditionalFormat> {
    let wb = ViewWorkbook::from_bytes(book.to_vec()).unwrap();
    wb.sheet("S").unwrap().conditional_formats().to_vec()
}

/// `range priority` of each rule, in the order in which they count.
fn order(book: &[u8]) -> Vec<String> {
    let all = formats(book);
    let mut rules: Vec<_> = (all.iter())
        .flat_map(|b| b.rules.iter().map(|r| (r.priority, b.sqref.clone())))
        .collect();
    rules.sort();
    rules.into_iter().map(|(p, r)| format!("{r} {p}")).collect()
}

fn formula(b: &ConditionalFormat) -> String {
    match &b.rules[0].kind {
        CfKind::Expression { formula } => formula.clone(),
        k => panic!("{k:?}"),
    }
}

#[test]
fn a_new_rule_counts_first_and_shares_a_look() {
    let book = book();
    let add = |range: &str| {
        json!({ "change": "add", "range": range,
            "rule": { "type": "cellIs", "operator": "between", "formulas": ["1", "=$B$1+2"] },
            "style": { "fill": "FFC7CE", "fontColor": "9C0006", "bold": true }, "stopIfTrue": true })
    };
    let one = edit(&book, add("a2:$A$4 C1"));
    assert_eq!(order(&one), ["A2:A4 C1 1", "A1:A6 2", "B1:B6 3", "C1:C6 4"]);
    let all = formats(&one);
    let new = &all[3].rules[0];
    assert!(new.supported && new.stop_if_true);
    let two = edit(&one, add("B2"));
    let again = formats(&two)[4].rules[0].dxf_id;
    assert_eq!(again, new.dxf_id, "the same look is stored once");
}

#[test]
fn every_kind_is_read_back_as_it_was_written() {
    let book = book();
    let points = |n: usize| {
        let at = |i: usize| json!({ "kind": "percent", "val": (i * 100 / n).to_string(), "gte": i != 1 });
        (0..n).map(at).collect::<Vec<_>>()
    };
    let scale = |cfvos: Value, colors: usize, set: &str| {
        let color = json!({ "rgb": 0xFF0000FFu32, "theme": null, "indexed": null, "tint": 0.0 });
        json!({ "cfvos": cfvos, "colors": vec![color; colors], "iconSet": set, "reverse": false,
            "showValue": true, "length": [10, 90] })
    };
    let ends = json!([{ "kind": "min", "val": "", "gte": true }, { "kind": "max", "val": "", "gte": true }]);
    let none = "3TrafficLights1";
    let mut kinds = vec![
        json!({ "type": "expression", "formula": "$A1>2" }),
        json!({ "type": "blanks", "blank": true }),
        json!({ "type": "blanks", "blank": false }),
        json!({ "type": "errors", "error": true }),
        json!({ "type": "errors", "error": false }),
        json!({ "type": "duplicates", "unique": false }),
        json!({ "type": "duplicates", "unique": true }),
        json!({ "type": "top10", "rank": 5, "percent": true, "bottom": true }),
        json!({ "type": "top10", "rank": 10, "percent": false, "bottom": false }),
        json!({ "type": "aboveAverage", "above": false, "equal": true, "std_dev": 0 }),
        json!({ "type": "aboveAverage", "above": true, "equal": false, "std_dev": 2 }),
        json!({ "type": "colorScale", "scale": scale(json!(points(3)), 3, none) }),
        json!({ "type": "dataBar", "scale": scale(ends, 1, none) }),
        json!({ "type": "iconSet", "scale": scale(json!(points(4)), 0, "4Rating") }),
    ];
    for operator in ["containsText", "notContains", "beginsWith", "endsWith"] {
        kinds.push(json!({ "type": "text", "operator": operator, "text": "a \"b\" <c>" }));
    }
    for period in [
        "yesterday",
        "today",
        "tomorrow",
        "last7Days",
        "lastWeek",
        "thisWeek",
        "nextWeek",
        "lastMonth",
        "thisMonth",
        "nextMonth",
    ] {
        kinds.push(json!({ "type": "timePeriod", "period": period }));
    }
    for kind in kinds {
        let change =
            json!({ "change": "add", "range": "B2:C5", "rule": kind, "style": { "italic": true } });
        let out = edit(&book, change);
        let all = formats(&out);
        let new = &all.last().unwrap().rules[0];
        assert_eq!(serde_json::to_value(&new.kind).unwrap(), kind);
        assert!(new.supported, "{kind}");
        let paints = ["colorScale", "dataBar", "iconSet"].contains(&kind["type"].as_str().unwrap());
        assert_eq!(new.dxf_id.is_none(), paints, "{kind}");
    }
}

#[test]
fn another_range_moves_the_formulas_and_the_newer_half() {
    let book = book();
    let at = |block: usize| json!({ "block": block, "rule": 0 });
    let out = edit(
        &book,
        json!({ "change": "set", "at": at(0), "range": "A3:A6" }),
    );
    let all = formats(&out);
    assert_eq!(
        (all[0].sqref.as_str(), formula(&all[0]).as_str()),
        ("A3:A6", "A3>$B3")
    );
    assert_eq!(all[0].rules[0].priority, 1);

    let out = edit(
        &book,
        json!({ "change": "set", "at": at(1), "range": "B2:B4" }),
    );
    let xml = sheet_xml(&out);
    assert!(xml.contains("<xm:sqref>B2:B4</xm:sqref>"), "{xml}");
    assert_eq!(formats(&out)[1].sqref, "B2:B4");
}

#[test]
fn another_test_keeps_place_and_look() {
    let book = book();
    let at = json!({ "block": 2, "rule": 0 });
    let kind = json!({ "type": "text", "operator": "beginsWith", "text": "x" });
    let out = edit(
        &book,
        json!({ "change": "set", "at": at, "rule": kind, "stopIfTrue": true }),
    );
    let (old, new) = (formats(&book), formats(&out));
    let (old, new) = (&old[2].rules[0], &new[2].rules[0]);
    assert_eq!((new.priority, new.dxf_id), (old.priority, old.dxf_id));
    assert!(new.stop_if_true);
    assert!(sheet_xml(&out).contains("LEFT(C1,LEN(\"x\"))=\"x\""));
    // A data bar has no look to keep, and its newer half would draw it still.
    let at = json!({ "block": 1, "rule": 0 });
    let dup = json!({ "type": "duplicates", "unique": false });
    assert!(try_edit(&book, json!({ "change": "set", "at": at, "rule": dup })).is_err());
    let change = json!({ "change": "set", "at": at, "rule": dup, "style": { "bold": true } });
    let xml = sheet_xml(&edit(&book, change));
    assert!(!xml.contains("x14:cfRule"), "{xml}");
}

#[test]
fn deleting_and_clearing_take_both_halves() {
    let book = book();
    let out = edit(
        &book,
        json!({ "change": "delete", "at": { "block": 1, "rule": 0 } }),
    );
    assert_eq!(order(&out).len(), 2);
    assert!(!sheet_xml(&out).contains("conditionalFormattings"));

    let out = edit(&book, json!({ "change": "clear", "range": "A1:B2" }));
    let all = formats(&out);
    let ranges: Vec<_> = all.iter().map(|b| b.sqref.as_str()).collect();
    assert_eq!(ranges, ["A3:A6", "B3:B6", "C1:C6"]);
    assert_eq!(formula(&all[0]), "A3>$B3");
    assert!(sheet_xml(&out).contains("<xm:sqref>B3:B6</xm:sqref>"));

    let out = edit(&book, json!({ "change": "clear" }));
    assert!(!sheet_xml(&out).contains("onditionalFormatting"));
    assert!(sheet_xml(&out).contains("<row "), "the cells stay");
    assert!(try_edit(&out, json!({ "change": "clear" })).is_err());
    assert!(try_edit(&book, json!({ "change": "clear", "range": "E1:F9" })).is_err());
}

#[test]
fn the_order_names_each_rule_once() {
    let book = book();
    let places = |all: &[usize]| -> Vec<Value> {
        all.iter()
            .map(|b| json!({ "block": b, "rule": 0 }))
            .collect()
    };
    let out = edit(
        &book,
        json!({ "change": "order", "order": places(&[2, 0, 1]) }),
    );
    assert_eq!(order(&out), ["C1:C6 1", "A1:A6 2", "B1:B6 3"]);
    for wrong in [&[0, 1][..], &[0, 1, 1], &[0, 1, 2, 3]] {
        assert!(try_edit(&book, json!({ "change": "order", "order": places(wrong) })).is_err());
    }
}

#[test]
fn what_makes_no_rule_is_refused() {
    let book = book();
    let add = |kind: Value| json!({ "change": "add", "range": "A1:A3", "rule": kind, "style": {} });
    for kind in [
        json!({ "type": "cellIs", "operator": "between", "formulas": ["1"] }),
        json!({ "type": "cellIs", "operator": "beginsWith", "formulas": ["1"] }),
        json!({ "type": "expression", "formula": " " }),
        json!({ "type": "text", "operator": "containsText", "text": "" }),
        json!({ "type": "timePeriod", "period": "someday" }),
        json!({ "type": "top10", "rank": 0, "percent": false, "bottom": false }),
        json!({ "type": "other", "rule_type": "x" }),
    ] {
        assert!(try_edit(&book, add(kind.clone())).is_err(), "{kind}");
    }
    let gone = json!({ "change": "delete", "at": { "block": 0, "rule": 1 } });
    assert!(try_edit(&book, gone).is_err());
    let rule = json!({ "type": "duplicates", "unique": false });
    let nowhere = json!({ "change": "add", "range": "", "rule": rule, "style": {} });
    assert!(try_edit(&book, nowhere).is_err());
}
