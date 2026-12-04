//! Activity targets: xlsx and pptx intent per op family, batch shifts and renames, the cap,
//! applied targets from real engine runs, and the JSON shape.

use serde_json::{json, Value};

use super::ranges::{self, Axis, Rect};
use super::xlsx::num_format_class;
use super::*;

fn xops(v: Value) -> Vec<crate::xlsx::ops::Op> {
    crate::xlsx::ops::parse_ops(&v).unwrap_or_else(|e| panic!("{e}"))
}

fn pops(v: Value) -> Vec<crate::pptx::ops::Op> {
    crate::pptx::ops::parse_ops(&v).unwrap_or_else(|e| panic!("{e}"))
}

fn x(v: Value) -> TargetSet {
    intent_xlsx(&xops(v))
}

/// (key, sheet, ranges) of each target, for compact asserts.
fn brief(s: &TargetSet) -> Vec<(String, String, Vec<String>)> {
    s.targets
        .iter()
        .map(|t| {
            (
                serde_json::to_value(t.summary.key)
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_string(),
                t.sheet.clone().unwrap_or_default(),
                t.ranges.clone(),
            )
        })
        .collect()
}

fn b(key: &str, sheet: &str, ranges: &[&str]) -> (String, String, Vec<String>) {
    (
        key.into(),
        sheet.into(),
        ranges.iter().map(|r| r.to_string()).collect(),
    )
}

#[test]
fn a1_ranges_normalise() {
    let n = |s: &str| ranges::parse(s).map(|r| r.a1());
    assert_eq!(n("$d$40:b5").as_deref(), Some("B5:D40"));
    assert_eq!(n("b5").as_deref(), Some("B5"));
    assert_eq!(n("C:C").as_deref(), Some("C:C"));
    assert_eq!(n("$E:c").as_deref(), Some("C:E"));
    assert_eq!(n("5:5").as_deref(), Some("5:5"));
    assert_eq!(n("9:5").as_deref(), Some("5:9"));
    assert_eq!(n("A1:XFD1048576").as_deref(), Some("1:1048576"));
    assert_eq!(n("Sheet1!A1"), None);
    assert_eq!(n("XFE1"), None);
    assert_eq!(ranges::normalize_list("a1:b2 $D$4"), vec!["A1:B2", "D4"]);
}

#[test]
fn shifts_move_grow_and_delete() {
    let r = Rect::new(5, 2, 10, 4); // B5:D10
    assert_eq!(r.shift(Axis::Row, 3, 2, true).unwrap().a1(), "B7:D12");
    assert_eq!(r.shift(Axis::Row, 8, 2, true).unwrap().a1(), "B5:D12");
    assert_eq!(r.shift(Axis::Row, 11, 2, true).unwrap().a1(), "B5:D10");
    assert_eq!(r.shift(Axis::Row, 1, 2, false).unwrap().a1(), "B3:D8");
    assert_eq!(r.shift(Axis::Row, 4, 4, false).unwrap().a1(), "B4:D6");
    assert_eq!(r.shift(Axis::Row, 5, 6, false), None);
    assert_eq!(r.shift(Axis::Col, 3, 1, false).unwrap().a1(), "B5:C10");
    assert_eq!(
        Rect::cols(3, 3).shift(Axis::Row, 1, 5, true).unwrap().a1(),
        "C:C"
    );
}

#[test]
fn compress_builds_rectangles() {
    let cells = [(1, 1), (1, 2), (2, 1), (2, 2), (3, 1), (5, 3)];
    let rs: Vec<String> = ranges::compress(cells).iter().map(Rect::a1).collect();
    assert_eq!(rs, vec!["A1:B2", "A3", "C5"]);
}

#[test]
fn number_formats_are_classified() {
    assert_eq!(
        num_format_class(r#"_(* #,##0_);_(* (#,##0);_(* "-"??_);_(@_)"#),
        "accounting"
    );
    assert_eq!(num_format_class("#,##0.00"), "number");
    assert_eq!(num_format_class("0.0%"), "percent");
    assert_eq!(num_format_class("dd/mm/yyyy"), "date");
    assert_eq!(num_format_class(r#"#,##0 "₫""#), "currency");
    assert_eq!(num_format_class("[$$-409]#,##0.00"), "currency");
    assert_eq!(num_format_class("@"), "text");
    assert_eq!(num_format_class("General"), "general");
}

#[test]
fn cell_writes_and_formats() {
    let s = x(json!([
        {"op": "set_cells", "sheet": "Data", "cells": [
            {"ref": "B2", "value": 1}, {"ref": "C2", "value": 2}, {"ref": "B3", "formula": "=B2*2"}
        ]},
        {"op": "set_range", "sheet": "Data", "start": "E5", "rows": [[1, 2, null], [3]]},
        {"op": "clear_cells", "sheet": "Data", "range": "h1:h9"},
        {"op": "set_format", "sheet": "Data", "range": "B2:C3", "style": {"bold": true, "num_format": "0%"}},
        {"op": "copy_format", "sheet": "Data", "from": "A1", "to": "A2:A9"},
    ]));
    assert_eq!(
        brief(&s),
        vec![
            b("fill_cells", "Data", &["B2:C2", "B3"]),
            b("fill_cells", "Data", &["E5:G6"]),
            b("clear_cells", "Data", &["H1:H9"]),
            b("format_cells", "Data", &["B2:C3"]),
            b("format_cells", "Data", &["A2:A9"]),
        ]
    );
    assert_eq!(s.targets[0].summary.args["n"], 3);
    assert_eq!(s.targets[0].summary.args["formulas"], 1);
    assert_eq!(s.targets[1].summary.args["n"], 3);
    assert_eq!(
        s.targets[3].summary.args["kinds"],
        json!(["bold", "numFormat"])
    );
    assert_eq!(s.targets[3].summary.args["numFormat"], "percent");
    assert_eq!(s.targets[4].summary.args["from"], "A1");
}

#[test]
fn styled_set_cells_adds_a_format_target() {
    let s = x(
        json!([{"op": "set_cells", "sheet": "S", "cells": [{"ref": "A1", "value": 1}],
        "style": {"fill": "FFFF00"}}]),
    );
    assert_eq!(
        brief(&s),
        vec![
            b("fill_cells", "S", &["A1"]),
            b("format_cells", "S", &["A1"])
        ]
    );
    assert_eq!(s.targets[1].summary.args["kinds"], json!(["fill"]));
}

#[test]
fn structure_ops() {
    let s = x(json!([
        {"op": "insert_rows", "sheet": "S", "before": 5, "count": 2},
        {"op": "delete_rows", "sheet": "S", "from": 20},
        {"op": "insert_cols", "sheet": "S", "before": "C", "count": 3},
        {"op": "delete_cols", "sheet": "S", "from": "AA"},
        {"op": "merge_cells", "sheet": "S", "range": "A1:C1"},
        {"op": "unmerge_cells", "sheet": "S", "range": "A3:C3"},
    ]));
    assert_eq!(
        brief(&s),
        vec![
            b("insert_rows", "S", &["5:6"]),
            b("delete_rows", "S", &["20:20"]),
            b("insert_cols", "S", &["C:E"]),
            b("delete_cols", "S", &["AA:AA"]),
            b("merge_cells", "S", &["A1:C1"]),
            b("unmerge_cells", "S", &["A3:C3"]),
        ]
    );
    assert_eq!(
        s.targets[0].summary.args,
        json_map(json!({"at": 5, "n": 2}))
    );
    assert_eq!(
        s.targets[2].summary.args,
        json_map(json!({"at": "C", "n": 3}))
    );
}

fn json_map(v: Value) -> std::collections::BTreeMap<String, Value> {
    serde_json::from_value(v).unwrap()
}

#[test]
fn sheet_ops() {
    let s = x(json!([
        {"op": "add_sheet", "name": "New"},
        {"op": "copy_sheet", "from": "Data", "name": "Data (2)"},
        {"op": "move_sheet", "name": "New", "to": 0},
        {"op": "set_sheet_hidden", "name": "Data (2)", "hidden": true},
        {"op": "set_tab_color", "name": "Data", "color": "FF0000"},
        {"op": "delete_sheet", "name": "Old"},
    ]));
    let keys: Vec<String> = brief(&s)
        .into_iter()
        .map(|t| format!("{}@{}", t.0, t.1))
        .collect();
    assert_eq!(
        keys,
        vec![
            "add_sheet@New",
            "copy_sheet@Data (2)",
            "move_sheet@New",
            "hide_sheet@Data (2)",
            "tab_color@Data",
            "delete_sheet@Old"
        ]
    );
    assert_eq!(s.targets[2].summary.args["position"], 1);
}

#[test]
fn objects_and_sizes() {
    // Row-height maps have number keys, which the tagged JSON form does not parse into.
    let rows = crate::xlsx::ops::Op::SetRowHeight {
        sheet: "S".into(),
        rows: [(3, Some(20.0)), (4, None)].into_iter().collect(),
    };
    let mut ops = xops(json!([
        {"op": "set_col_width", "sheet": "S", "cols": {"B": 12, "C": 14, "F": 9}},
        {"op": "set_page_setup", "sheet": "S", "setup": {"orientation": "landscape"}},
        {"op": "add_conditional_format", "sheet": "S", "range": "B2:B9 D2:D9", "type": "data_bar"},
        {"op": "set_cf_range", "sheet": "S", "from": "B2:B9", "to": "B2:B20"},
        {"op": "add_data_validation", "sheet": "S", "range": "E2:E9", "type": "list", "values": ["a", "b"]},
        {"op": "set_defined_name", "name": "Prices", "refers_to": "='Bảng giá'!$C$2:$C$13"},
        {"op": "delete_defined_name", "name": "Old", "sheet": "S"},
        {"op": "add_table", "sheet": "S", "range": "A1:D5", "name": "T1"},
        {"op": "resize_table", "table": "T1", "ref": "A1:D9"},
        {"op": "add_chart", "sheet": "S", "type": "line", "title": "Sales", "anchor": "H2",
         "series": [{"values": "'S'!$B$2:$B$9"}]},
        {"op": "add_chart", "sheet": "S", "anchor": "A20", "size": [4, 10],
         "series": [{"values": "'S'!$B$2:$B$9"}]},
    ]));
    ops.insert(1, rows);
    let s = intent_xlsx(&ops);
    assert_eq!(
        brief(&s),
        vec![
            b("col_width", "S", &["B:C", "F:F"]),
            b("row_height", "S", &["3:4"]),
            b("page_setup", "S", &[]),
            b("conditional_format", "S", &["B2:B9", "D2:D9"]),
            b("conditional_format", "S", &["B2:B9", "B2:B20"]),
            b("data_validation", "S", &["E2:E9"]),
            b("defined_name", "Bảng giá", &["C2:C13"]),
            b("defined_name", "S", &[]),
            b("table", "S", &["A1:D5"]),
            b("table", "", &["A1:D9"]),
            b("chart", "S", &["H2:O16"]),
            b("chart", "S", &["A20:D29"]),
        ]
    );
    assert_eq!(s.targets[3].summary.args["type"], "data_bar");
    assert_eq!(s.targets[9].summary.args["action"], "resize");
    assert_eq!(s.targets[10].summary.args["title"], "Sales");
}

#[test]
fn later_inserts_and_deletes_move_earlier_targets() {
    let s = x(json!([
        {"op": "set_cells", "sheet": "S", "cells": [{"ref": "B10", "value": 1}]},
        {"op": "set_format", "sheet": "S", "range": "A2:A3", "style": {"bold": true}},
        {"op": "insert_rows", "sheet": "S", "before": 5, "count": 3},
        {"op": "insert_cols", "sheet": "S", "before": "A"},
        {"op": "set_cells", "sheet": "Other", "cells": [{"ref": "B10", "value": 1}]},
    ]));
    assert_eq!(
        brief(&s),
        vec![
            b("fill_cells", "S", &["C13"]),
            b("format_cells", "S", &["B2:B3"]),
            b("insert_rows", "S", &["5:7"]),
            b("insert_cols", "S", &["A:A"]),
            b("fill_cells", "Other", &["B10"]),
        ]
    );
    // A cell written and then deleted leaves nothing to show.
    let s = x(json!([
        {"op": "set_cells", "sheet": "S", "cells": [{"ref": "B10", "value": 1}]},
        {"op": "delete_rows", "sheet": "S", "from": 10},
    ]));
    assert_eq!(brief(&s), vec![b("delete_rows", "S", &["10:10"])]);
}

#[test]
fn append_rows_after_a_range_inserts_and_shifts() {
    let s = x(json!([
        {"op": "set_cells", "sheet": "S", "cells": [{"ref": "A30", "value": "note"}]},
        {"op": "insert_rows", "sheet": "S", "before": 2},
        {"op": "append_rows", "sheet": "S", "after_last_row_of": "A1:D21",
         "rows": [["x", 1], ["y", 2]]},
    ]));
    assert_eq!(
        brief(&s),
        vec![
            b("fill_cells", "S", &["A33"]),
            b("insert_rows", "S", &["2:2"]),
            b("append_rows", "S", &["A22:D23"]),
        ]
    );
    assert_eq!(s.targets[2].summary.args["n"], 2);
    // `used`: the place is in the file, so earlier ranges on the sheet become the sheet.
    let s = x(json!([
        {"op": "set_cells", "sheet": "S", "cells": [{"ref": "A30", "value": "note"}]},
        {"op": "set_cells", "sheet": "T", "cells": [{"ref": "A30", "value": "note"}]},
        {"op": "append_rows", "sheet": "S", "rows": [["x"]]},
    ]));
    assert_eq!(
        brief(&s),
        vec![
            b("fill_cells", "S", &[]),
            b("fill_cells", "T", &["A30"]),
            b("append_rows", "S", &[]),
        ]
    );
    assert_eq!(s.targets[2].summary.args["block"], "used");
}

#[test]
fn renames_and_deletes_follow_the_batch() {
    let s = x(json!([
        {"op": "set_cells", "sheet": "Data", "cells": [{"ref": "A1", "value": 1}]},
        {"op": "rename_sheet", "from": "data", "to": "Sales"},
        {"op": "set_cells", "sheet": "SALES", "cells": [{"ref": "B1", "value": 1}]},
        {"op": "set_cells", "sheet": "Tmp", "cells": [{"ref": "A1", "value": 1}]},
        {"op": "delete_sheet", "name": "tmp"},
    ]));
    assert_eq!(
        brief(&s),
        vec![
            b("fill_cells", "Sales", &["A1"]),
            b("rename_sheet", "Sales", &[]),
            b("fill_cells", "Sales", &["B1"]),
            b("delete_sheet", "Tmp", &[]),
        ]
    );
    assert_eq!(
        s.targets[1].summary.args,
        json_map(json!({"from": "Data", "to": "Sales"}))
    );
}

#[test]
fn consecutive_edits_merge_and_many_ranges_collapse() {
    let cells: Vec<Value> = (1..=40)
        .map(|r| json!({"op": "set_cells", "sheet": "S", "cells": [{"ref": format!("B{}", r * 2), "value": r}]}))
        .collect();
    let s = x(Value::Array(cells));
    assert_eq!(brief(&s), vec![b("fill_cells", "S", &["B2:B80"])]);
    assert_eq!(s.targets[0].summary.args["n"], 40);
    assert!(s.collapsed);
    // Duplicates are dropped.
    let s = x(json!([
        {"op": "add_sheet", "name": "A"}, {"op": "set_sheet_hidden", "name": "A", "hidden": true},
        {"op": "set_sheet_hidden", "name": "A", "hidden": true},
    ]));
    assert_eq!(s.targets.len(), 2);
    assert!(!s.collapsed);
}

#[test]
fn many_targets_fold_per_sheet_then_overflow() {
    // Alternating keys on one sheet: nothing merges, the cap folds the sheet into one target.
    let mut ops = vec![];
    for r in 1..=15 {
        ops.push(json!({"op": "set_cells", "sheet": "S", "cells": [{"ref": format!("A{r}"), "value": 1}]}));
        ops.push(json!({"op": "set_format", "sheet": "S", "range": format!("C{r}"), "style": {"bold": true}}));
    }
    ops.push(json!({"op": "set_cells", "sheet": "T", "cells": [{"ref": "A1", "value": 1}]}));
    let s = x(Value::Array(ops));
    assert!(s.collapsed);
    assert_eq!(
        brief(&s),
        vec![
            b("more_edits", "S", &["A1:C15"]),
            b("fill_cells", "T", &["A1"])
        ]
    );
    assert_eq!(s.targets[0].summary.args["n"], 30);
    assert_eq!(
        s.targets[0].summary.args["keys"],
        json!(["fill_cells", "format_cells"])
    );
    // More sheets than the cap: the rest is one trailing more_edits target.
    let ops: Vec<Value> = (1..=30)
        .map(|i| json!({"op": "add_sheet", "name": format!("S{i}")}))
        .collect();
    let s = x(Value::Array(ops));
    assert_eq!(s.targets.len(), TargetSet::MAX_TARGETS);
    let last = s.targets.last().unwrap();
    assert_eq!(last.summary.key, SummaryKey::MoreEdits);
    assert_eq!(last.summary.args["n"], 11);
    assert!(last.sheet.is_none());
}

#[test]
fn whole_file_target() {
    let s = whole_file(FileKind::Xlsx);
    assert_eq!(
        serde_json::to_value(&s).unwrap(),
        json!({"targets": [{"kind": "xlsx", "sheet": null, "ranges": [], "paragraphs": null,
            "slides": [], "shapes": [], "wholeFile": true,
            "summary": {"key": "whole_file", "args": {}}}], "collapsed": false})
    );
    assert_eq!(FileKind::from_extension("XLSM"), FileKind::Xlsx);
    assert_eq!(FileKind::from_extension("dotx"), FileKind::Docx);
    assert_eq!(FileKind::from_extension("potx"), FileKind::Pptx);
    assert_eq!(FileKind::from_extension("pdf"), FileKind::Other);
}

#[test]
fn json_shape_of_a_fill_plus_accounting_format() {
    let rows: Vec<Value> = (0..12).map(|i| json!([i, i * 2, i * 3])).collect();
    let s = x(json!([
        {"op": "set_range", "sheet": "CĐKT", "start": "B5", "rows": rows},
        {"op": "set_format", "sheet": "CĐKT", "range": "B5:D40",
         "style": {"num_format": "_(* #,##0_);_(* (#,##0);_(* \"-\"??_);_(@_)"}},
    ]));
    let v = serde_json::to_value(&s).unwrap();
    assert_eq!(
        v,
        json!({"targets": [
            {"kind": "xlsx", "sheet": "CĐKT", "ranges": ["B5:D16"], "paragraphs": null,
             "slides": [], "shapes": [], "wholeFile": false,
             "summary": {"key": "fill_cells", "args": {"n": 36}}},
            {"kind": "xlsx", "sheet": "CĐKT", "ranges": ["B5:D40"], "paragraphs": null,
             "slides": [], "shapes": [], "wholeFile": false,
             "summary": {"key": "format_cells", "args": {"kinds": ["numFormat"], "numFormat": "accounting"}}}
        ], "collapsed": false})
    );
    let back: TargetSet = serde_json::from_value(v).unwrap();
    assert_eq!(back, s);
}

#[test]
fn applied_xlsx_reports_written_cells_and_structure() {
    use crate::xlsx::test_support::{run, small_book};
    let (e, _) = run(
        &small_book(),
        json!([
            {"op": "set_cells", "sheet": "Data", "cells": [{"ref": "B2", "value": 11}, {"ref": "B3", "value": 12}]},
            {"op": "insert_rows", "sheet": "Data", "before": 2},
            {"op": "merge_cells", "sheet": "Data", "range": "F1:G1"},
            {"op": "add_sheet", "name": "Extra"},
            {"op": "rename_sheet", "from": "Extra", "to": "More"},
        ]),
    );
    let s = applied_xlsx(&e.scope);
    let br = brief(&s);
    assert!(br.contains(&b("insert_rows", "Data", &["2:2"])), "{br:?}");
    assert!(br.contains(&b("add_sheet", "More", &[])), "{br:?}");
    let cells = s
        .targets
        .iter()
        .find(|t| t.summary.key == SummaryKey::ChangedCells && t.sheet.as_deref() == Some("Data"))
        .expect("changed cells");
    // B2:B3 moved down by the inserted row; recalculated formulas may add more cells.
    assert!(
        cells.ranges.iter().any(|r| r.starts_with("B3")),
        "{:?}",
        cells.ranges
    );
    let objs = s
        .targets
        .iter()
        .find(|t| t.summary.key == SummaryKey::ChangedObjects)
        .expect("objects");
    assert!(objs.summary.args["objects"]
        .as_array()
        .unwrap()
        .contains(&json!("merges")));
}

#[test]
fn pptx_intent_per_op_family() {
    let s = intent_pptx(&pops(json!([
        {"op": "set_text", "slide": 1, "placeholder": "title", "text": "Hi"},
        {"op": "replace_text", "find": "2025", "replace": "2026"},
        {"op": "set_notes", "slide": 2, "text": "n"},
        {"op": "delete_shape", "slide": 2, "shape_id": 7},
        {"op": "set_table", "slide": 3, "rows": [["a"]]},
        {"op": "set_chart_data", "slide": 3, "shape_name": "Chart 1", "categories": ["a"]},
        {"op": "set_data_labels", "slide": 3, "chart": 1, "show_value": true},
        {"op": "add_chart", "slide": 4, "categories": ["a"], "series": [{"values": [1]}]},
        {"op": "set_picture", "slide": 4, "shape_id": 3, "image": "a.png"},
        {"op": "add_picture", "slide": 4, "image": "b.png"},
        {"op": "add_table", "slide": 5, "rows": [["a", "b"]]},
        {"op": "add_table_rows", "slide": 5, "rows": [["c"]]},
        {"op": "delete_table_rows", "slide": 5, "from": 2},
    ])));
    let got: Vec<(String, Vec<u32>, usize)> = s
        .targets
        .iter()
        .map(|t| {
            (
                serde_json::to_value(t.summary.key)
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_string(),
                t.slides.clone(),
                t.shapes.len(),
            )
        })
        .collect();
    let want: Vec<(&str, Vec<u32>, usize)> = vec![
        ("set_text", vec![1], 1),
        ("replace_text", vec![], 0),
        ("set_notes", vec![2], 0),
        ("delete_shape", vec![2], 1),
        ("edit_table", vec![3], 0),
        ("chart_data", vec![3], 1),
        ("chart_labels", vec![3], 0),
        ("chart", vec![4], 0),
        ("picture", vec![4], 1),
        ("picture", vec![4], 0),
        ("table", vec![5], 0),
        ("add_table_rows", vec![5], 0),
        ("delete_table_rows", vec![5], 0),
    ];
    let want: Vec<(String, Vec<u32>, usize)> = want
        .into_iter()
        .map(|(k, s, n)| (k.to_string(), s, n))
        .collect();
    assert_eq!(got, want);
    assert_eq!(
        serde_json::to_value(&s.targets[0].shapes[0]).unwrap(),
        json!({"id": null, "name": null, "placeholder": "title", "placeholderIdx": null})
    );
}

#[test]
fn pptx_slide_structure_renumbers_earlier_targets() {
    let s = intent_pptx(&pops(json!([
        {"op": "set_notes", "slide": 2, "text": "a"},
        {"op": "set_notes", "slide": 5, "text": "b"},
        {"op": "set_notes", "slide": 4, "text": "c"},
        {"op": "add_slide", "layout": "Title Only", "position": 1, "title": "Agenda"},
        {"op": "delete_slide", "slide": 5},
        {"op": "move_slide", "slide": 6, "to": 1},
        {"op": "duplicate_slide", "slide": 3},
        {"op": "add_slide", "layout": 2},
    ])));
    let slides: Vec<(SummaryKey, Vec<u32>)> = s
        .targets
        .iter()
        .map(|t| (t.summary.key, t.slides.clone()))
        .collect();
    // The three notes targets merge into one ([2, 5, 4]); then add at 1 → [3, 6, 5],
    // delete 5 → [3, 5], move 6 → 1 → [4, 6], duplicate 3 to 4 → [5, 7]. Markers of earlier
    // structural ops move on too.
    assert_eq!(
        slides,
        vec![
            (SummaryKey::SetNotes, vec![5, 7]),
            (SummaryKey::AddSlide, vec![2]),
            (SummaryKey::DeleteSlide, vec![7]),
            (SummaryKey::MoveSlide, vec![1]),
            (SummaryKey::DuplicateSlide, vec![4]),
            (SummaryKey::AddSlide, vec![]),
        ]
    );
    assert_eq!(s.targets[1].summary.args["title"], "Agenda");
    assert_eq!(s.targets[5].summary.args["position"], "end");
}

#[test]
fn pptx_add_slide_json() {
    let s = intent_pptx(&pops(json!([
        {"op": "add_slide", "layout": "Title and Content", "position": 3, "title": "Kết quả Q3"}
    ])));
    assert_eq!(
        serde_json::to_value(&s).unwrap(),
        json!({"targets": [{"kind": "pptx", "sheet": null, "ranges": [], "paragraphs": null,
            "slides": [3], "shapes": [], "wholeFile": false,
            "summary": {"key": "add_slide", "args": {"layout": "Title and Content", "title": "Kết quả Q3"}}}],
            "collapsed": false})
    );
}

#[test]
fn applied_pptx_from_a_real_edit() {
    use crate::pptx::test_support::{fixture, run};
    let input = fixture("deck_filled.pptx");
    let before = pptx_slide_ids(&input).unwrap();
    let e = run(
        &input,
        json!([
            {"op": "set_notes", "slide": 1, "text": "speaker"},
            {"op": "add_slide", "layout": 1, "position": 1, "title": "New"},
        ]),
    );
    let after = pptx_slide_ids(&e.bytes).unwrap();
    assert_eq!(after.len(), before.len() + 1);
    let s = applied_pptx(&e.scope, &after);
    let keys: Vec<(SummaryKey, Vec<u32>)> = s
        .targets
        .iter()
        .map(|t| (t.summary.key, t.slides.clone()))
        .collect();
    assert!(keys.contains(&(SummaryKey::AddSlide, vec![1])), "{keys:?}");
    assert!(keys.contains(&(SummaryKey::SetNotes, vec![2])), "{keys:?}");
}
