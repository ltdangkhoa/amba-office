//! Defined names as they are typed and shown.

use rust_xlsxwriter::{Table, Workbook};
use serde_json::{json, Value};

use super::*;
use crate::test_store::{refusal, Desk};

fn desk() -> Desk {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    s.write(0, 0, 1).unwrap();
    let t = Table::new().set_name("Sales");
    s.add_table(4, 0, 6, 1, &t).unwrap();
    wb.add_worksheet().set_name("Q 1").unwrap();
    wb.define_name("Rate", "=0.1").unwrap();
    wb.define_name("'Q 1'!Rate", "='Q 1'!$B$2").unwrap();
    wb.define_name("Word", "=\"a b\"").unwrap();
    wb.define_name("Sum", "=SUM(Data!$A$1:$A$3)").unwrap();
    wb.define_name("Qtys", "=Sales[Column1]").unwrap();
    Desk::new("a.xlsx", wb.save_to_buffer().unwrap())
}

fn plan(change: Value) -> Result<String, SessionError> {
    let change = serde_json::from_value(change).unwrap();
    let ops = names_ops(&desk().view(), change, Locale::ViVn)?;
    Ok(serde_json::to_string(&ops.iter().map(|o| format!("{o:?}")).collect::<Vec<_>>()).unwrap())
}

fn add(name: &str, refers_to: &str) -> Result<String, SessionError> {
    let op = names_ops(
        &desk().view(),
        NameChange::Add {
            name: name.into(),
            sheet: None,
            refers_to: refers_to.into(),
            on: "Q 1".into(),
        },
        Locale::ViVn,
    )?;
    match op.into_iter().next() {
        Some(Op::SetDefinedName { refers_to, .. }) => Ok(refers_to),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_names_are_listed_with_what_they_stand_for() {
    let all = names(&desk().view(), Locale::ViVn).unwrap();
    let rows: Vec<String> = all
        .iter()
        .map(|n| {
            let t = n.target.as_ref();
            let t = t.map(|t| format!(" -> {} {}", t.sheet, t.range));
            let on = n.sheet.clone().unwrap_or_default();
            format!("{}|{on}|{}{}", n.name, n.refers_to, t.unwrap_or_default())
        })
        .collect();
    assert_eq!(
        rows,
        [
            "Qtys||=Sales[Column1] -> Data A6:A7",
            "Rate||=0,1",
            "Rate|Q 1|='Q 1'!$B$2 -> Q 1 B2",
            "Sum||=SUM(Data!$A$1:$A$3)",
            "Word||=\"a b\"",
        ]
    );
}

#[test]
fn what_is_typed_is_stored_for_every_cell() {
    for (typed, stored) in [
        ("=B2", "'Q 1'!$B$2"),
        ("b2:C4", "'Q 1'!$B$2:$C$4"),
        ("=Data!A1:B2", "Data!$A$1:$B$2"),
        ("0,5", "0.5"),
        ("=0,5", "0.5"),
        ("xin chào", "\"xin chào\""),
        ("=SUM(A1;Rate)", "SUM('Q 1'!$A$1,Rate)"),
        ("=Sales[Column1]", "Sales[Column1]"),
    ] {
        assert_eq!(add("New", typed).unwrap(), stored, "{typed}");
    }
    assert_eq!(refusal(add("New", " = ")).0, "name_empty");
    assert_eq!(refusal(add("New", "=SUM(A1")).0, "bad_formula");
}

#[test]
fn a_name_has_to_be_one_and_free() {
    for bad in ["A1", "R1C1", "a b", "", "1x"] {
        assert_eq!(refusal(add(bad, "1")).0, "name_bad", "{bad}");
    }
    for taken in ["rate", "SALES"] {
        assert_eq!(refusal(add(taken, "1")).0, "name_taken", "{taken}");
    }
    let edit = |to: &str, refers: &str| {
        plan(
            json!({ "change": "edit", "name": "rate", "to": to, "refersTo": refers, "on": "Data" }),
        )
    };
    assert_eq!(refusal(edit("Word", "=0,1")).0, "name_taken");
    assert_eq!(refusal(edit("Rate", "=0,1")).0, "no_change");
    assert!(edit("RATE", "=0,1").unwrap().contains("RenameDefinedName"));
    let both = edit("Tax", "=0,2").unwrap();
    assert!(
        both.contains("RenameDefinedName") && both.contains("SetDefinedName"),
        "{both}"
    );
    let gone = plan(json!({ "change": "delete", "name": "Rate", "sheet": "Data" }));
    assert_eq!(refusal(gone).0, "no_name");
    assert!(plan(json!({ "change": "delete", "name": "RATE", "sheet": "Q 1" })).is_ok());
}
