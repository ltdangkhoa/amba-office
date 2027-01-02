//! Shapes and controls with a link to a cell follow the edits of the sheets.

use rust_xlsxwriter::{Formula, Shape, Workbook as Writer};
use serde_json::{json, Value};

use crate::verifier::package::Package;
use crate::xlsx::test_support::*;

const SHAPES: &str = "xl/drawings/drawing1.xml";
const CONTROL: &str = "xl/ctrlProps/ctrlProp1.xml";
const OLD_SHAPES: &str = "xl/drawings/vmlDrawing9.vml";
const RELS: &str = "xl/worksheets/_rels/sheet2.xml.rels";

/// `Data` with numbers in A1:A9. `View` has a shape that shows Data!A5, one for its own B5, one without a link,
/// and a control that writes Data!A6 and lists Data!A1:A9.
fn book() -> Vec<u8> {
    let mut wb = Writer::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    for r in 0..9u32 {
        s.write_number(r, 0, f64::from(r + 1)).unwrap();
    }
    let v = wb.add_worksheet().set_name("View").unwrap();
    let link = |f: &str| {
        Shape::textbox()
            .set_text("5")
            .set_text_link(Formula::new(f))
    };
    v.insert_shape(1, 1, &link("=Data!$A$5")).unwrap();
    v.insert_shape(8, 1, &link("=$B$5")).unwrap();
    v.insert_shape(15, 1, &Shape::textbox().set_text("none"))
        .unwrap();
    let mut p = Package::open(wb.save_to_buffer().unwrap()).unwrap();
    let of = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let rel = |id: &str, kind: &str, to: &str| {
        format!(r#"<Relationship Id="{id}" Type="{of}/{kind}" Target="../{to}"/>"#)
    };
    let more = rel("rId8", "ctrlProp", "ctrlProps/ctrlProp1.xml")
        + &rel("rId9", "vmlDrawing", "drawings/vmlDrawing9.vml");
    let rels = p.read_str(RELS).unwrap();
    let rels = rels.replace("</Relationships>", &format!("{more}</Relationships>"));
    p.write(RELS, rels.into_bytes());
    let types = p.read_str("[Content_Types].xml").unwrap();
    let vml = "application/vnd.openxmlformats-officedocument.vmlDrawing";
    let control = "application/vnd.ms-excel.controlproperties+xml";
    let more = format!(
        r#"<Default Extension="vml" ContentType="{vml}"/><Override PartName="/{CONTROL}" ContentType="{control}"/></Types>"#
    );
    p.write(
        "[Content_Types].xml",
        types.replace("</Types>", &more).into_bytes(),
    );
    let text = r#"<formControlPr xmlns="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" objectType="Drop" fmlaLink="Data!$A$6" fmlaRange="Data!$A$1:$A$9"/>"#;
    p.write(CONTROL, text.into());
    let text = r#"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:x="urn:schemas-microsoft-com:office:excel"><v:shape id="s1"><x:ClientData ObjectType="Drop"><x:FmlaLink>Data!$A$6</x:FmlaLink></x:ClientData></v:shape></xml>"#;
    p.write(OLD_SHAPES, text.into());
    p.save().unwrap()
}

/// The links of the shapes, of the control and of its older shape after the edit.
fn links(op: Value) -> (Vec<String>, String, String) {
    let (out, report) = run(&book(), json!([op]));
    assert!(report.problems.is_empty(), "{op}: {:?}", report.problems);
    (
        shape_links(&part_text(&out.bytes, SHAPES)),
        part_text(&out.bytes, CONTROL),
        part_text(&out.bytes, OLD_SHAPES),
    )
}

fn shape_links(xml: &str) -> Vec<String> {
    let of = |t: &str| t.split('"').next().unwrap().to_string();
    let all = xml.split("textlink=\"").skip(1).map(of);
    all.filter(|t| !t.is_empty()).collect()
}

#[test]
fn a_link_follows_its_cell_and_its_sheet() {
    assert_eq!(shape_links(&part_text(&book(), SHAPES)).len(), 2);
    let insert = json!({"op": "insert_rows", "sheet": "Data", "before": 3, "count": 2});
    let (shapes, control, old) = links(insert);
    assert_eq!(shapes, ["Data!$A$7", "$B$5"]);
    assert!(
        control.contains(r#"fmlaLink="Data!$A$8""#)
            && control.contains(r#"fmlaRange="Data!$A$1:$A$11""#),
        "{control}"
    );
    assert!(old.contains(">Data!$A$8<"), "{old}");

    let (shapes, control, old) =
        links(json!({"op": "rename_sheet", "from": "Data", "to": "Year 1"}));
    assert_eq!(shapes, ["'Year 1'!$A$5", "$B$5"]);
    assert!(control.contains("'Year 1'!$A$6") && old.contains("'Year 1'!$A$6"));

    let own = json!({"op": "insert_cols", "sheet": "View", "before": "A", "count": 1});
    assert_eq!(links(own).0, ["Data!$A$5", "$C$5"]);

    let gone = json!({"op": "delete_rows", "sheet": "Data", "from": 5, "count": 1});
    assert_eq!(links(gone).0, ["#REF!", "$B$5"]);
}

#[test]
fn a_copied_sheet_shows_its_own_cells() {
    let op = json!([{"op": "copy_sheet", "from": "View", "name": "Copy"}]);
    let (out, report) = run(&book(), op);
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let copy = part_text(&out.bytes, "xl/drawings/drawing2.xml");
    assert_eq!(shape_links(&copy), ["Data!$A$5", "$B$5"]);
}

#[test]
fn a_renamed_name_is_followed_by_links_too() {
    let mut p = Package::open(book()).unwrap();
    let names =
        r#"</sheets><definedNames><definedName name="Pick">Data!$A$6</definedName></definedNames>"#;
    for (part, from, to) in [
        ("xl/workbook.xml", "</sheets>", names),
        (SHAPES, "Data!$A$5", "Pick"),
        (CONTROL, "Data!$A$6", "Pick"),
        (OLD_SHAPES, "Data!$A$6", "Pick"),
    ] {
        let text = p.read_str(part).unwrap().replace(from, to);
        p.write(part, text.into_bytes());
    }
    let op = json!([{"op": "rename_defined_name", "name": "Pick", "to": "Choice"}]);
    let (out, report) = run(&p.save().unwrap(), op);
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert_eq!(shape_links(&part_text(&out.bytes, SHAPES))[0], "Choice");
    assert!(part_text(&out.bytes, CONTROL).contains(r#"fmlaLink="Choice""#));
    assert!(part_text(&out.bytes, OLD_SHAPES).contains(">Choice<"));
}
