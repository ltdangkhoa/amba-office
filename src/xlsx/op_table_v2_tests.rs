use super::*;

fn no_query(_: &Map<String, Value>) -> Result<Vec<Vec<Value>>, String> {
    Ok(vec![vec![json!("a")], vec![json!(1)]])
}

#[test]
fn old_op_names_are_aliases() {
    let ops = json!([
        {"op": "add_sheet", "name": "S"},
        {"op": "set_format", "sheet": "S", "range": "A1", "style": {"bold": true}},
        {"op": "merge_cells", "sheet": "S", "range": "A1:B1"},
        {"op": "add_data_validation", "sheet": "S", "range": "A2", "type": "list", "values": ["x"]},
        {"op": "set_defined_name", "name": "N", "refers_to": "=S!$A$1"},
        {"op": "set_cells", "sheet": "S", "cells": [{"ref": "A1", "value": 1}, {"ref": "A2", "formula": "A1*2"}]},
        {"op": "copy_format", "sheet": "S", "from": "A1", "to": "A2:A3"},
        {"op": "export_table", "sheet": "S", "table": "recon_matched"}
    ]);
    let mut seen = String::new();
    let mut q = |m: &Map<String, Value>| {
        seen = m["sql"].as_str().unwrap().to_string();
        no_query(m)
    };
    let (engine, normalized) = parse(&ops, &mut q).unwrap();
    assert_eq!(engine.len(), 8);
    let names: Vec<&str> = normalized
        .iter()
        .map(|o| o["op"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "create_sheet",
            "set_style",
            "merge",
            "add_validation",
            "set_name",
            "set_cells",
            "copy_style",
            "write_query"
        ]
    );
    assert_eq!(seen, "SELECT * FROM \"recon_matched\"");
    assert!(
        matches!(&engine[5], Op::SetCells { cells, .. } if cells[1].formula.as_deref() == Some("=A1*2"))
    );
}

#[test]
fn invalid_cells_and_queries_are_op_errors() {
    let Err(Ok(i)) = parse(
        &json!([{"op": "set_cells", "sheet": "S", "cells": {}}]),
        &mut no_query,
    ) else {
        panic!()
    };
    assert!(i[0].message.contains("at least one cell"));
    let mut failing =
        |_: &Map<String, Value>| Err::<Vec<Vec<Value>>, _>("sql: no such table: x".to_string());
    let Err(Ok(i)) = parse(
        &json!([{"op": "write_query", "sheet": "S", "sql": "SELECT * FROM x"}]),
        &mut failing,
    ) else {
        panic!()
    };
    assert_eq!(
        (i[0].index, i[0].message.as_str()),
        (0, "sql: no such table: x")
    );
    let Err(Err(batch)) = parse(&json!([]), &mut no_query) else {
        panic!()
    };
    assert!(batch.contains("1–500"));
}
