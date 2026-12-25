//! Sheet changes as operations, and the codes and texts of their refusals, which apps show and
//! choose messages by.

use std::path::Path;

use amba_office::xlsx::test_support::tabs_book;
use serde_json::json;

use super::*;
use crate::test_store::{refusal, Desk};

fn view() -> ViewWorkbook {
    ViewWorkbook::from_bytes(tabs_book()).unwrap()
}

fn changes(v: serde_json::Value) -> Vec<SheetOp> {
    serde_json::from_value(v).unwrap()
}

fn plan(file: &str, v: serde_json::Value) -> Result<SheetsPlan, SessionError> {
    plan_sheets(&view(), Path::new(file), &changes(v))
}

/// Sheet1, Sheet2 and Sheet3, after some changes in one call that build on each other.
#[test]
fn changes_are_applied_in_one_write_and_undone_in_one_step() {
    let d = Desk::new("a.xlsx", tabs_book());
    let ops = changes(json!([
        { "kind": "add", "after": "Sheet1" },
        { "kind": "duplicate", "sheet": "Sheet1" },
        { "kind": "rename", "sheet": "Sheet4", "to": "New" },
        { "kind": "move", "sheet": "New", "to": 99 },
        { "kind": "hide", "sheet": "Sheet3" },
        { "kind": "delete", "sheet": "Sheet1" },
        { "kind": "tabColor", "sheet": "Sheet2", "color": "1A7F37" },
    ]));
    let plan = plan_sheets(&d.view(), &d.path, &ops).unwrap();
    assert_eq!(plan.active.as_deref(), Some("Sheet1 (2)"));
    let saved = d.apply_and_undo(&plan.ops);
    let tabs: Vec<_> = saved
        .sheets()
        .iter()
        .map(|s| (s.name.as_str(), s.state == SheetState::Visible))
        .collect();
    assert_eq!(
        tabs,
        [
            ("Sheet1 (2)", true),
            ("Sheet2", true),
            ("Sheet3", false),
            ("New", true)
        ]
    );
}

#[test]
fn a_new_sheet_in_an_xls_goes_to_the_end() {
    let to = |file| match &plan(file, json!([{ "kind": "add", "after": "Sheet1" }]))
        .unwrap()
        .ops[..]
    {
        [Op::AddSheet { name }, Op::MoveSheet { name: moved, to }] => {
            assert_eq!((name.as_str(), moved), ("Sheet4", name));
            *to
        }
        ops => panic!("{ops:?}"),
    };
    assert_eq!((to("a.xlsx"), to("a.XLS")), (1, 3));
}

#[test]
fn the_shown_sheet_is_a_visible_one() {
    let plan = plan("a.xlsx", json!([{ "kind": "hide", "sheet": "Sheet3" }])).unwrap();
    assert_eq!(plan.active_among(&["Sheet1", "Sheet2"]), "Sheet2");
    assert_eq!(plan.active_among(&["Sheet1"]), "Sheet1");
    assert_eq!(plan.active_among(&[]), "");
}

/// A name with a character no file can hold is planned, written and shown again without it.
#[test]
fn a_new_name_is_cleaned_before_it_is_planned() {
    let d = Desk::new("a.xlsx", tabs_book());
    let ops = changes(json!([
        { "kind": "rename", "sheet": "Sheet1", "to": "N\u{1}ew" },
        { "kind": "duplicate", "sheet": "New" },
        { "kind": "add", "after": "New", "name": "Qu\u{fffe}ý\u{b}1" },
    ]));
    let plan = plan_sheets(&d.view(), &d.path, &ops).unwrap();
    assert_eq!(plan.active.as_deref(), Some("Quý 1"));
    let names = d.apply_and_undo(&plan.ops).sheet_names();
    assert_eq!(names, ["New", "Quý 1", "New (2)", "Sheet2", "Sheet3"]);
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    assert_eq!(plan.active_among(&names), "Quý 1");
    // The view of a file that has one in a name already.
    assert_eq!(plan.active_among(&["New", "Qu\u{1}ý 1"]), "Qu\u{1}ý 1");
}

#[test]
fn a_copy_is_numbered_and_keeps_within_31_characters() {
    let tabs = Tabs(vec![
        ("A (2)".into(), true),
        ("abcdefghijklmnopqrstuvwxyz12345".into(), true),
    ]);
    assert_eq!(tabs.copy_name("A (2)"), "A (3)");
    let long = tabs.copy_name("abcdefghijklmnopqrstuvwxyz12345");
    assert_eq!(long, "abcdefghijklmnopqrstuvwxyz1 (2)");
}

#[test]
fn deleting_counts_the_references_it_breaks() {
    let count = |file: &str, bytes: &[u8], sheet| {
        ref_errors_if_deleted(Path::new(file), bytes.to_vec(), sheet)
    };
    assert_eq!(count("a.xlsx", &tabs_book(), "Sheet1").unwrap(), 4);
    let (code, text) = refusal(count("a.xls", b"no workbook", "Sheet1"));
    assert_eq!(code, "xls_not_biff8");
    assert!(text.starts_with("xls_not_biff8: "), "{text}");
    let (code, text) = refusal(count("a.xlsb", b"no workbook", "Sheet1"));
    assert_eq!(code, "xlsb_not_xlsb");
    assert!(text.starts_with("xlsb_not_xlsb: "), "{text}");
    assert_eq!(refusal(count("a.xlsx", &tabs_book(), "None")).0, "edit");
}

#[test]
fn refusals_have_their_code_and_text() {
    let no_sheet = ("no_sheet", "no sheet named None");
    let count = ("sheet_changes", "1 to 20 sheet changes per call");
    let hide = |s: &str| json!({ "kind": "hide", "sheet": s });
    for (v, want) in [
        (json!([]), count),
        (json!(vec![json!({ "kind": "add" }); 21]), count),
        (json!([{ "kind": "add", "after": "None" }]), no_sheet),
        (
            json!([{ "kind": "rename", "sheet": "None", "to": "x" }]),
            no_sheet,
        ),
        (json!([{ "kind": "delete", "sheet": "None" }]), no_sheet),
        (json!([{ "kind": "duplicate", "sheet": "None" }]), no_sheet),
        (
            json!([{ "kind": "move", "sheet": "None", "to": 0 }]),
            no_sheet,
        ),
        (json!([hide("None")]), no_sheet),
        (json!([{ "kind": "unhide", "sheet": "None" }]), no_sheet),
        (json!([{ "kind": "tabColor", "sheet": "None" }]), no_sheet),
        (
            json!([hide("Sheet1"), hide("Sheet2"), hide("Sheet3")]),
            ("only_visible_sheet", "cannot hide the only visible sheet"),
        ),
        (
            json!([hide("Sheet1"), hide("Sheet2"), { "kind": "delete", "sheet": "Sheet3" }]),
            ("only_visible_sheet", "cannot delete the only visible sheet"),
        ),
    ] {
        let (code, text) = refusal(plan("a.xlsx", v.clone()));
        assert_eq!((code.as_str(), text.as_str()), want, "{v}");
    }
}
