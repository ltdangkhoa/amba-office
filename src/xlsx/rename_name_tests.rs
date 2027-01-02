//! Another name for a defined name (`rename_defined_name`).

use rust_xlsxwriter::{
    Chart, ConditionalFormatFormula, DataValidation, Format, Formula, Workbook as Writer,
};
use serde_json::json;

use crate::xlsx::names::with_fixed_references;
use crate::xlsx::style_patch::tests::with_part;
use crate::xlsx::test_support::*;
use crate::xlsx::view::ViewWorkbook;

const ONE: &str = "xl/worksheets/sheet1.xml";
const TWO: &str = "xl/worksheets/sheet2.xml";

/// `Data`: numbers in A1:A3, formulas over `Rate`, a conditional format, a validation and a chart; `Other` has
/// a `Rate` of its own.
fn book() -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    for r in 0..3u32 {
        s.write_number(r, 0, f64::from(r + 1)).unwrap();
    }
    let f = |t: &str, v: &str| Formula::new(t).set_result(v);
    s.write_formula(0, 1, f("=A1*Rate", "10")).unwrap();
    s.write_formula(1, 1, f("=\"Rate\"&RATE&MyRate&Other!Rate", "7"))
        .unwrap();
    s.write_formula(2, 1, f("=RATE(12,-100,1000)+1", "5"))
        .unwrap();
    s.write_formula(3, 1, f("=_xlfn.LET(_xlpm.x,Rate,_xlpm.x+1)", "11"))
        .unwrap();
    let cf = ConditionalFormatFormula::new()
        .set_rule("=$A1>Rate")
        .set_format(Format::new().set_bold());
    s.add_conditional_format(0, 0, 2, 0, &cf).unwrap();
    let dv = DataValidation::new().allow_custom("=A1<Rate".into());
    s.add_data_validation(0, 3, 2, 3, &dv).unwrap();
    let mut chart = Chart::new_column();
    chart.add_series().set_values("=Data!$A$1:$A$3");
    s.insert_chart(5, 5, &chart).unwrap();
    let o = wb.add_worksheet().set_name("Other").unwrap();
    o.write_formula(0, 0, f("=Rate+Data!A1", "3")).unwrap();
    wb.define_name("Rate", "=Data!$A$1").unwrap();
    wb.define_name("Other!Rate", "=Other!$C$1").unwrap();
    wb.define_name("Twice", "=Rate*2").unwrap();
    // Values that count as calculated.
    let bytes = with_part(&wb.save_to_buffer().unwrap(), "xl/workbook.xml", |xml| {
        xml.replace("124519", "191029")
    });
    let chart = "xl/charts/chart1.xml";
    with_part(&bytes, chart, |xml| {
        xml.replace("Data!$A$1:$A$3", "[0]!Rate")
    })
}

fn rename(bytes: &[u8], op: serde_json::Value) -> Result<Vec<u8>, String> {
    try_run(bytes, json!([op]))?;
    let (out, report) = run(bytes, json!([op]));
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    Ok(out.bytes)
}

#[test]
fn every_formula_that_uses_the_name_follows_and_no_value_changes() {
    let out = rename(
        &book(),
        json!({"op": "rename_defined_name", "name": "rate", "to": "Tỷ_lệ"}),
    )
    .unwrap();
    let m = model(&out);
    assert_eq!(formula(&m, "Data", "B1"), "A1*Tỷ_lệ");
    assert_eq!(
        formula(&m, "Data", "B2"),
        "\"Rate\"&Tỷ_lệ&MyRate&Other!Rate"
    );
    assert!(
        formula(&m, "Data", "B3").starts_with("RATE(12"),
        "the function stays"
    );
    assert!(part_text(&out, ONE).contains("_xlpm.x,Tỷ_lệ,"));
    assert_eq!(formula(&m, "Other", "A1"), "Rate+Data!A1", "its own name");
    let sheet = part_text(&out, ONE);
    assert!(
        sheet.contains("$A1&gt;Tỷ_lệ") && sheet.contains("A1&lt;Tỷ_lệ"),
        "{sheet}"
    );
    for (at, v) in [("B1", "10"), ("B2", "7"), ("B3", "5"), ("B4", "11")] {
        assert_eq!(saved_value(&out, ONE, at), v, "{at}");
    }
    assert!(part_text(&out, "xl/charts/chart1.xml").contains("[0]!Tỷ_lệ"));
    let names = part_text(&out, "xl/workbook.xml");
    assert!(names.contains(">Tỷ_lệ*2<"), "{names}");
    assert_eq!(names.matches("name=\"Rate\"").count(), 1);
}

#[test]
fn a_name_of_a_sheet_is_renamed_only_where_it_is_meant() {
    let op = json!({"op": "rename_defined_name", "name": "Rate", "to": "Own", "sheet": "Other"});
    let out = rename(&book(), op).unwrap();
    let m = model(&out);
    assert_eq!(formula(&m, "Other", "A1"), "Own+Data!A1");
    assert_eq!(formula(&m, "Data", "B1"), "A1*Rate");
    assert_eq!(formula(&m, "Data", "B2"), "\"Rate\"&RATE&MyRate&Other!Own");
    assert_eq!(saved_value(&out, TWO, "A1"), "3");
}

#[test]
fn what_cannot_be_a_name_or_is_taken_is_refused() {
    let try_to = |to: &str| {
        rename(
            &book(),
            json!({"op": "rename_defined_name", "name": "Rate", "to": to}),
        )
    };
    for bad in [
        "A1",
        "R1C1",
        "r2",
        "RC",
        "1st",
        "a b",
        "",
        "Twice",
        "_xlnm.Print_Area",
    ] {
        assert!(try_to(bad).is_err(), "{bad}");
    }
    assert!(try_to("RATE").is_ok(), "other letters of the same name");
    let gone = rename(
        &book(),
        json!({"op": "rename_defined_name", "name": "Nope", "to": "X_1"}),
    );
    assert!(gone.is_err());
}

#[test]
fn references_of_a_name_get_their_sheet_and_dollar_signs() {
    let fix = |f: &str| with_fixed_references(f, "It's");
    for (typed, stored) in [
        ("A1", "'It''s'!$A$1"),
        ("a1:$B2", "'It''s'!$A$1:$B$2"),
        ("B:c", "'It''s'!$B:$C"),
        ("2:3", "'It''s'!$2:$3"),
        ("Data!A1:B2+A3", "Data!$A$1:$B$2+'It''s'!$A$3"),
        (
            "SUM('a b'!C4,LOG10(5),\"A1\")",
            "SUM('a b'!$C$4,LOG10(5),\"A1\")",
        ),
        ("Sales[Qty]*1.5", "Sales[Qty]*1.5"),
        ("Rate*2", "Rate*2"),
        ("[1]Data!B1", "[1]Data!$B$1"),
        ("#REF!+A1", "#REF!+'It''s'!$A$1"),
    ] {
        assert_eq!(fix(typed), stored, "{typed}");
    }
}

#[test]
fn a_name_tells_the_cells_it_stands_for() {
    let mut wb = Writer::new();
    wb.add_worksheet().set_name("It's").unwrap();
    for (n, t) in [
        ("Cell", "='It''s'!$B$2"),
        ("Block", "='it''s'!$A$1:$C$3"),
        ("Cols", "='It''s'!$B:$C"),
        ("Rows", "='It''s'!$2:$4"),
        ("Loose", "='It''s'!B2"),
        ("Value", "=0.1"),
        ("Lost", "=Gone!$A$1"),
    ] {
        wb.define_name(n, t).unwrap();
    }
    let view = ViewWorkbook::from_bytes(wb.save_to_buffer().unwrap()).unwrap();
    let got = |n: &str| {
        let name = view.defined_names().iter().find(|d| d.name == n).unwrap();
        view.named_cells(name)
            .map(|(s, r)| format!("{s}!{}", r.to_a1()))
    };
    assert_eq!(got("Cell").unwrap(), "It's!B2");
    assert_eq!(got("Block").unwrap(), "It's!A1:C3");
    assert_eq!(got("Cols").unwrap(), "It's!B1:C1048576");
    assert_eq!(got("Rows").unwrap(), "It's!A2:XFD4");
    for n in ["Loose", "Value", "Lost"] {
        assert_eq!(got(n), None, "{n}");
    }
}
