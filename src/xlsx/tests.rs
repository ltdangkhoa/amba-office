//! Engine A op tests: cells, formats, objects. Structural ops: `tests_structure.rs`.

use serde_json::json;

use super::test_support::*;

#[test]
fn set_cells_keeps_formats_and_leaves_other_parts_byte_identical() {
    let input = as_saved(small_book());
    let (out, gate) = run(
        &input,
        json!([{ "op": "set_cells", "sheet": "Data", "cells": [
            { "ref": "B2", "value": 12 },
            { "ref": "C3", "value": 3.75 },
            { "ref": "A10", "value": "Ghi chú: đã kiểm tra" },
            { "ref": "B10", "value": true },
            { "ref": "C10", "date": "2026-07-15" },
            { "ref": "D10", "formula": "=SUM(D2:D5)" }
        ] }]),
    );
    let (o, m) = (model(&input), model(&out.bytes));
    assert_eq!(value(&m, "Data", "B2"), "12");
    assert_eq!(
        cell(&m, "Data", "C3").unwrap().style,
        cell(&o, "Data", "C3").unwrap().style,
        "price keeps #,##0.00"
    );
    assert_eq!(value(&m, "Data", "A10"), "Ghi chú: đã kiểm tra");
    assert_eq!(value(&m, "Data", "C10"), "46218");
    assert_eq!(formula(&m, "Data", "D10"), "SUM(D2:D5)");
    let changed = changed_parts(&input, &out.bytes);
    for p in &changed {
        assert!(
            [
                "xl/worksheets/sheet1.xml",
                "xl/worksheets/sheet2.xml",
                "xl/sharedStrings.xml",
                "xl/workbook.xml"
            ]
            .contains(&p.as_str()),
            "unexpected part changed: {p} (all: {changed:?})"
        );
    }
    assert!(gate.parts_identical >= gate.parts_total - 4);
    // Summary references Data, so its cached totals follow (sheets 3 and 4 do not).
    let summary = part_text(&out.bytes, "xl/worksheets/sheet2.xml");
    assert!(
        summary.contains("<f>SUM(Data!B2:B5)</f><v>102</v>"),
        "{summary}"
    );
    // Cached values: D2 = 12 * 2.5 and the new D10 total are computed (ADR-054 evaluator).
    let sheet = part_text(&out.bytes, "xl/worksheets/sheet1.xml");
    assert!(
        sheet.contains(r#"<c r="D2" s="#) && sheet.contains("<f>B2*C2</f><v>30</v>"),
        "{sheet}"
    );
    assert!(out.recalc.updated >= 2);
    assert!(part_text(&out.bytes, "xl/workbook.xml").contains(r#"fullCalcOnLoad="1""#));
}

#[test]
fn set_cells_writes_an_error_value() {
    let input = small_book();
    let cells = json!([
        { "ref": "A10", "value": "#N/A", "error": true },
        { "ref": "A11", "value": "#N/A" },
        { "ref": "A12", "formula": "ISNA(A10)" },
        { "ref": "A13", "formula": "ISNA(A11)" }
    ]);
    let (out, _) = run(
        &input,
        json!([{ "op": "set_cells", "sheet": "Data", "cells": cells }]),
    );
    let xml = part_text(&out.bytes, "xl/worksheets/sheet1.xml");
    assert!(xml.contains(r#"<c r="A10" t="e"><v>#N/A</v></c>"#), "{xml}");
    assert!(xml.contains(r#"<c r="A11" t="s">"#), "{xml}");
    let saved = |at| saved_value(&out.bytes, "xl/worksheets/sheet1.xml", at);
    // TRUE and FALSE.
    assert_eq!([saved("A12"), saved("A13")], ["1", "0"]);
    let bad = json!([{ "op": "set_cells", "sheet": "Data",
        "cells": [{ "ref": "A10", "value": "no error", "error": true }] }]);
    assert!(try_run(&input, bad).is_err());
}

#[test]
fn set_cells_keeps_flagged_text_that_starts_with_equals() {
    let out = try_run(&small_book(), json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "B2", "value": "=SUM(A1)", "text": true }] }])).unwrap();
    let m = model(&out.bytes);
    let c = cell(&m, "Data", "B2").unwrap();
    assert!(c.formula.is_none(), "{c:?}");
}

#[test]
fn set_cells_rejects_ambiguous_input() {
    let input = small_book();
    let e = try_run(&input, json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "B2", "value": "=1+1" }] }])).err().unwrap();
    assert!(e.contains("put formulas in \"formula\""), "{e}");
    let e = try_run(
        &input,
        json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "B2" }] }]),
    )
    .err()
    .unwrap();
    assert!(e.contains("value, formula or date"), "{e}");
    let e = try_run(&input, json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "B2", "formula": "SUM(B1:B3" }] }])).err().unwrap();
    assert!(e.contains("invalid"), "{e}");
    let e = try_run(
        &input,
        json!([{ "op": "set_cells", "sheet": "Nope", "cells": [{ "ref": "B2", "value": 1 }] }]),
    )
    .err()
    .unwrap();
    assert!(e.contains("no sheet named 'Nope'"), "{e}");
}

#[test]
fn null_clears_contents_and_clear_cells_keeps_formats() {
    let input = small_book();
    let (out, _) = run(
        &input,
        json!([
            { "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "B2", "value": null }] },
            { "op": "clear_cells", "sheet": "Data", "range": "C3:D4" }
        ]),
    );
    let (o, m) = (model(&input), model(&out.bytes));
    assert!(cell(&m, "Data", "B2").is_none());
    let c3 = cell(&m, "Data", "C3").expect("formatted blank cell kept");
    assert_eq!(c3.value, "");
    assert_eq!(c3.style, cell(&o, "Data", "C3").unwrap().style);
    assert!(cell(&m, "Data", "D4").unwrap().formula.is_none());
}

#[test]
fn styles_are_derived_and_reused_never_modified() {
    let input = small_book();
    let (out, _) = run(
        &input,
        json!([
            { "op": "set_cells", "sheet": "Data", "style": { "bold": true, "fill": "FFF2CC", "num_format": "0.0%" },
              "cells": [{ "ref": "E2", "value": 0.25 }, { "ref": "E3", "value": 0.5 }] },
            { "op": "set_format", "sheet": "Data", "range": "E4:E5", "style_from": "E2" },
            { "op": "set_cells", "sheet": "Summary", "cells": [{ "ref": "C1", "value": 1, "style_from": "Data!C2" }] }
        ]),
    );
    let m = model(&out.bytes);
    let e2 = &cell(&m, "Data", "E2").unwrap().style;
    assert!(e2.contains("0.0%") && e2.contains("FFF2CC"), "{e2}");
    assert_eq!(
        &cell(&m, "Data", "E3").unwrap().style,
        e2,
        "one derived format for both cells"
    );
    assert_eq!(&cell(&m, "Data", "E5").unwrap().style, e2);
    assert_eq!(
        cell(&m, "Summary", "C1").unwrap().style,
        cell(&m, "Data", "C2").unwrap().style
    );
    let (before, after) = (
        part_text(&input, "xl/styles.xml"),
        part_text(&out.bytes, "xl/styles.xml"),
    );
    let xfs = |s: &str| s.matches("<xf ").count();
    assert_eq!(
        xfs(&after),
        xfs(&before) + 1,
        "exactly one new cell format appended"
    );
    // Running the same format twice reuses it.
    let (again, _) = run(
        &out.bytes,
        json!([{ "op": "set_format", "sheet": "Data", "range": "F2", "style": { "bold": true, "fill": "FFF2CC", "num_format": "0.0%" } }]),
    );
    assert_eq!(xfs(&part_text(&again.bytes, "xl/styles.xml")), xfs(&after));
}

#[test]
fn copy_format_tiles_a_row_pattern() {
    let input = small_book();
    let (out, _) = run(
        &input,
        json!([{ "op": "copy_format", "sheet": "Data", "from": "A2:D2", "to": "A11:D13" }]),
    );
    let m = model(&out.bytes);
    for r in 11..=13 {
        assert_eq!(
            cell(&m, "Data", &format!("C{r}")).unwrap().style,
            cell(&m, "Data", "C2").unwrap().style
        );
    }
}

#[test]
fn conditional_formats_validation_merges_widths_and_names() {
    let input = small_book();
    let (out, _) = run(
        &input,
        json!([
            { "op": "add_conditional_format", "sheet": "Data", "range": "D2:D5", "type": "cell", "operator": "lessThan", "value": 30, "fill": "FFC7CE", "font_color": "9C0006" },
            { "op": "add_conditional_format", "sheet": "Data", "range": "A2:D5", "type": "expression", "formula": "=$D2>50", "bold": true },
            { "op": "add_conditional_format", "sheet": "Data", "range": "B2:B5", "type": "color_scale", "colors": ["F8696B", "63BE7B"] },
            { "op": "add_conditional_format", "sheet": "Data", "range": "C2:C5", "type": "data_bar" },
            { "op": "set_cf_range", "sheet": "Data", "from": "B2:B5", "to": "B2:B9" },
            { "op": "add_data_validation", "sheet": "Summary", "range": "D1:D10", "type": "list", "values": ["Hà Nội", "東京", "Seoul"] },
            { "op": "add_data_validation", "sheet": "Summary", "range": "E1:E10", "type": "whole", "min": 0, "max": 100, "error": "0–100" },
            { "op": "merge_cells", "sheet": "Summary", "range": "A5:C5" },
            { "op": "unmerge_cells", "sheet": "Data", "range": "A8:C8" },
            { "op": "set_col_width", "sheet": "Summary", "cols": { "A": 22, "C": 9.5 } },
            { "op": "set_defined_name", "name": "Qty_Total", "refers_to": "=Summary!$B$1" },
            { "op": "delete_defined_name", "name": "Rate" }
        ]),
    );
    let m = model(&out.bytes);
    let data = m.sheet("Data").unwrap();
    assert_eq!(data.cond_formats.len(), 5, "{:?}", data.cond_formats);
    assert!(
        data.cond_formats.iter().any(|c| c.starts_with("B2:B9 ")),
        "{:?}",
        data.cond_formats
    );
    assert!(data.merges.is_empty());
    let summary = m.sheet("Summary").unwrap();
    assert_eq!(summary.validations.len(), 2);
    assert!(
        summary.validations[0].contains("Hà Nội,東京,Seoul"),
        "{:?}",
        summary.validations
    );
    assert!(summary.merges.contains("A5:C5"));
    assert_eq!(
        summary.col_widths.get(&0).map(String::as_str),
        Some("22.00")
    );
    assert_eq!(
        m.defined_names.get("Qty_Total").map(String::as_str),
        Some("Summary!$B$1")
    );
    assert!(!m.defined_names.contains_key("Rate"));
    let e = try_run(
        &input,
        json!([{ "op": "merge_cells", "sheet": "Data", "range": "B8:D9" }]),
    )
    .err()
    .unwrap();
    assert!(e.contains("overlaps"), "{e}");
}

#[test]
fn charts_are_added_to_an_existing_drawing() {
    let input = corpus("kpi_charts.xlsx");
    let (out, _) = run(
        &input,
        json!([{ "op": "add_chart", "sheet": "Data", "type": "line", "title": "Doanh thu theo tháng", "anchor": "J20", "size": [8, 14],
                 "series": [{ "name": "Data!$B$1", "categories": "Data!$A$2:$A$13", "values": "Data!$B$2:$B$13" }] }]),
    );
    let (o, m) = (model(&input), model(&out.bytes));
    assert_eq!(
        m.sheet("Data").unwrap().charts.len(),
        o.sheet("Data").unwrap().charts.len() + 1
    );
    let sheet = part_text(&out.bytes, "xl/worksheets/sheet1.xml");
    assert_eq!(
        sheet.matches("<drawing ").count(),
        1,
        "one <drawing> per worksheet"
    );
    let e = try_run(&input, json!([{ "op": "add_chart", "sheet": "Data", "anchor": "J2", "series": [{ "values": "B2:B13" }] }])).err().unwrap();
    assert!(e.contains("sheet-qualified"), "{e}");
}

#[test]
fn a_new_chart_on_a_sheet_without_drawing_creates_one() {
    let input = small_book();
    let (out, _) = run(
        &input,
        json!([{ "op": "add_chart", "sheet": "Summary", "type": "pie", "title": "Mix", "anchor": "D2",
                 "series": [{ "categories": "Data!$A$2:$A$5", "values": "Data!$B$2:$B$5" }] }]),
    );
    let m = model(&out.bytes);
    assert_eq!(m.sheet("Summary").unwrap().charts.len(), 1);
    assert_eq!(
        m.sheet("Summary").unwrap().charts[0].types,
        vec!["pieChart"]
    );
}

#[test]
fn resize_table_moves_the_pivot_source_with_it() {
    let input = corpus("sales_ledger.xlsx");
    let (out, _) = run(
        &input,
        json!([
            { "op": "set_cells", "sheet": "Ledger", "cells": [{ "ref": "A203", "date": "2026-08-01" }] },
            { "op": "resize_table", "table": "SalesTbl", "ref": "A1:F203" }
        ]),
    );
    let m = model(&out.bytes);
    assert!(
        m.sheet("Ledger").unwrap().tables[0].starts_with("SalesTbl ref=A1:F203"),
        "{:?}",
        m.sheet("Ledger").unwrap().tables
    );
    assert!(
        m.pivot_caches[0].contains("src=Ledger!A1:F202"),
        "{:?}",
        m.pivot_caches
    );
    assert!(
        part_text(&out.bytes, "xl/pivotCache/pivotCacheDefinition1.xml")
            .contains(r#"refreshOnLoad="1""#)
    );
    let e = try_run(
        &input,
        json!([{ "op": "resize_table", "table": "SalesTbl", "ref": "A2:F203" }]),
    )
    .err()
    .unwrap();
    assert!(e.contains("must keep its header row on row 1"), "{e}");
}

#[test]
fn shared_formula_master_overwrite_keeps_members() {
    let input = corpus("sales_ledger.xlsx");
    let o = model(&input);
    let (out, _) = run(
        &input,
        json!([{ "op": "set_cells", "sheet": "Ledger", "cells": [{ "ref": "H2", "value": 0 }] }]),
    );
    let m = model(&out.bytes);
    assert_eq!(value(&m, "Ledger", "H2"), "0");
    for r in [3, 100, 201] {
        let at = format!("H{r}");
        assert_eq!(formula(&m, "Ledger", &at), formula(&o, "Ledger", &at));
    }
}

#[test]
fn array_formula_cells_cannot_be_split() {
    let input = corpus("sales_ledger.xlsx");
    let e = try_run(
        &input,
        json!([{ "op": "set_cells", "sheet": "Analysis", "cells": [{ "ref": "B5", "value": 1 }] }]),
    )
    .err()
    .unwrap();
    assert!(e.contains("array formula"), "{e}");
}

#[test]
fn inspect_summarises_structure_and_previews_cells() {
    let mut wb = super::Workbook::open(corpus("sales_ledger.xlsx")).unwrap();
    let v = wb.inspect(Some(("Ledger", "F1:I3"))).unwrap();
    assert_eq!(v["sheets"][0]["name"], "Ledger");
    assert_eq!(v["tables"][0]["name"], "SalesTbl");
    assert_eq!(v["pivot_caches"][0]["source_ref"], "A1:F201");
    let runs = v["formulas"]["runs"].as_array().unwrap();
    assert!(
        runs.iter()
            .any(|r| r["range"] == "H2:H201" && r["first_formula"] == "=F2*Tax_Rate"),
        "{runs:?}"
    );
    assert!(v["defined_names"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n["name"] == "Tax_Rate"));
    let cells = v["cells"]["cells"].as_array().unwrap();
    assert!(
        cells
            .iter()
            .any(|c| c["ref"] == "I3" && c["formula"] == "=I2+F3"),
        "{cells:?}"
    );
    let text = serde_json::to_string(&v).unwrap();
    assert!(text.len() < 40_000, "bounded output ({} bytes)", text.len());
}
