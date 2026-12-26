//! The splice of cell formats against the engine's edit: the same package, with the sheet
//! compared as a tree (every cell, row, merge and element around them, whatever the
//! whitespace), and the full gate's word on the spliced one.

use serde_json::{json, Value};

use super::{Why, MAX_CELLS};
use crate::edit::{edit_styles_bytes, edit_xlsx_bytes, Styled, STYLES_REFUSED};
use crate::gate::{verify_xlsx_edit, GateReport};
use crate::gate_cells::ser;
use crate::verifier::package::Package;
use crate::verifier::xml;
use crate::xlsx::cell_patch::tests::{long_book, Extra};
use crate::xlsx::format::{border_ops, number_code, BorderPreset, NumberPreset};
use crate::xlsx::ops::{parse_ops, Op};
use crate::xlsx::test_support::{cell, model, part_text, parts};
use crate::xlsx::view::CellRange;

pub(crate) const SHEET: &str = "xl/worksheets/sheet1.xml";
const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

const HEAD: &str = concat!(
    r#"<dimension ref="A1:L24"/><sheetViews><sheetView workbookViewId="0"/></sheetViews>"#,
    r#"<sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="14" "#,
    r#"customWidth="1"/><col min="11" max="12" width="10" style="3" customWidth="1"/></cols>"#
);
const TAIL: &str = concat!(
    r#"<mergeCells count="2"><mergeCell ref="A20:C21"/><mergeCell ref="E20:F20"/></mergeCells>"#,
    r#"<conditionalFormatting sqref="C2:C8"><cfRule type="cellIs" dxfId="0" priority="1" "#,
    r#"operator="greaterThan"><formula>50</formula></cfRule></conditionalFormatting>"#,
    r#"<dataValidations count="1"><dataValidation type="whole" sqref="D2:D8">"#,
    r#"<formula1>0</formula1><formula2>900</formula2></dataValidation></dataValidations>"#,
    r#"<pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/>"#
);

/// Rows with a date, a shared string, numbers, a sum and a shared formula; row 5 also has a
/// boolean and an error, row 6 formatted blanks, row 9 a row format, row 10 a formula giving
/// text, row 11 an array formula, rows 20 and 21 a merge. Rows 13 and 15 to 19 are missing.
fn rows() -> String {
    let mut x = String::from(r#"<row r="1" spans="1:12"><c r="B1" t="s"><v>0</v></c></row>"#);
    for r in 2..=12u32 {
        let (c, d) = (i64::from(r) * 10, i64::from(r) * 7 - 40);
        let row = match r {
            9 => r#" spans="1:12" s="3" customFormat="1" ht="24" customHeight="1""#,
            _ if r % 2 == 0 => r#" spans="1:12""#,
            _ => "",
        };
        x.push_str(&format!(
            r#"<row r="{r}"{row}><c r="A{r}" s="1"><v>{}</v></c><c r="B{r}" t="s"><v>{r}</v></c><c r="C{r}" s="2"><v>{c}</v></c><c r="D{r}"><v>{d}</v></c><c r="E{r}" s="2"><f>SUM(C{r}:D{r})</f><v>{}</v></c>"#,
            46_000 + r,
            c + d
        ));
        if r <= 8 {
            let f = if r == 2 {
                r#"<f t="shared" ref="F2:F8" si="0">E2*2</f>"#
            } else {
                r#"<f t="shared" si="0"/>"#
            };
            x.push_str(&format!(r#"<c r="F{r}">{f}<v>{}</v></c>"#, 2 * (c + d)));
        }
        x.push_str(match r {
            5 => r#"<c r="G5" t="b"><v>1</v></c><c r="H5" t="e"><v>#N/A</v></c>"#,
            6 => r#"<c r="G6" s="3"/><c r="H6" s="3"/><c r="J6" s="4"/>"#,
            10 => r#"<c r="G10" t="str"><f>D10&amp;" units"</f><v>30 units</v></c>"#,
            11 => r#"<c r="G11"><f t="array" ref="G11">SUM(C2:C4*2)</f><v>180</v></c>"#,
            12 => {
                r#"<c r="G12" t="inlineStr"><is><r><t xml:space="preserve"> rich </t></r></is></c>"#
            }
            _ => "",
        });
        x.push_str("</row>");
    }
    x.push_str(r#"<row r="14" ht="30" customHeight="1"><c r="D14"/></row>"#);
    x.push_str(r#"<row r="20"><c r="A20" s="4" t="s"><v>3</v></c><c r="B20" s="4"/><c r="C20" s="4"/><c r="E20"><v>1</v></c><c r="F20"/></row>"#);
    x.push_str(r#"<row r="21"><c r="A21" s="4"/><c r="B21" s="4"/><c r="C21" s="4"/></row>"#);
    x.push_str(r#"<row r="24"><c r="L24" s="3"><v>9</v></c></row>"#);
    x
}

fn sheet(head: &str, rows: &str, tail: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="{MAIN}">{head}<sheetData>{rows}</sheetData>{tail}</worksheet>"#
    )
}

/// `book` with `f` applied to the text of `part`.
pub(crate) fn with_part(book: &[u8], part: &str, f: impl Fn(String) -> String) -> Vec<u8> {
    let mut p = Package::open(book.to_vec()).unwrap();
    let text = f(p.read_str(part).unwrap());
    p.write(part, text.into_bytes());
    p.save().unwrap()
}

/// The sheet `Data` of [`rows`], and `Other` with a formula on it.
pub(crate) fn book() -> Vec<u8> {
    book_of(HEAD, &rows(), TAIL)
}

fn book_of(head: &str, rows: &str, tail: &str) -> Vec<u8> {
    let other = r#"<row r="1"><c r="A1"><f>Data!C2+1</f><v>21</v></c></row>"#;
    let extra = Extra {
        other: Some(other.into()),
        calc_chain: true,
        ..Default::default()
    };
    let base = with_part(&long_book(3, &extra), SHEET, |_| sheet(head, rows, tail));
    with_part(&base, "xl/styles.xml", |s| {
        s.replace(
            r#"<fills count="2">"#,
            r#"<fills count="3">"#,
        )
        .replace(
            "</fills>",
            r#"<fill><patternFill patternType="solid"><fgColor rgb="FFFFFF00"/></patternFill></fill></fills>"#,
        )
        .replace(
            r#"<cellXfs count="3">"#,
            r#"<cellXfs count="5">"#,
        )
        .replace(
            "</cellXfs>",
            r#"<xf fillId="2" applyFill="1"/><xf applyAlignment="1" applyProtection="1"><alignment horizontal="right" wrapText="1"/><protection locked="0"/></xf></cellXfs><dxfs count="1"><dxf><font><b/></font></dxf></dxfs>"#,
        )
    })
}

pub(crate) fn ops(v: Value) -> Vec<Op> {
    parse_ops(&v).unwrap()
}

pub(crate) fn styled(range: &str, style: Value) -> Vec<Op> {
    ops(json!([{ "op": "set_format", "sheet": "Data", "range": range, "style": style }]))
}

fn changed(g: &GateReport) -> Vec<String> {
    let cells = g.changed_cells.iter();
    let mut out: Vec<String> = cells.map(|c| format!("{c:?}")).collect();
    out.sort();
    out
}

/// `fast` is what the engine writes for `ops`, and the full gate lets it through with the
/// engine's scope.
fn check_same(input: &[u8], ops: &[Op], fast: &Styled, what: &str) {
    let full = edit_xlsx_bytes(input, ops).unwrap();
    let (a, b) = (parts(&full.bytes), parts(&fast.edited.bytes));
    let names = |p: &std::collections::BTreeMap<String, Vec<u8>>| -> Vec<String> {
        p.keys().cloned().collect()
    };
    assert_eq!(names(&a), names(&b), "{what}: parts");
    for (name, bytes) in a.iter().filter(|(n, _)| *n != SHEET) {
        assert!(*bytes == b[name], "{what}: {name} differs");
    }
    let tree = |b: &[u8]| ser(&xml::parse(b).unwrap().root);
    let (x, y) = (tree(&a[SHEET]), tree(&b[SHEET]));
    if x != y {
        let i = x.bytes().zip(y.bytes()).take_while(|(p, q)| p == q).count();
        let around = |s: &str| {
            String::from_utf8_lossy(&s.as_bytes()[i.saturating_sub(120)..(i + 160).min(s.len())])
                .into_owned()
        };
        panic!(
            "{what}: at {i}\nengine: {}\nfast:   {}",
            around(&x),
            around(&y)
        );
    }
    assert_eq!(full.applied, fast.edited.applied, "{what}");
    let gate = verify_xlsx_edit(input, &fast.edited.bytes, &full.scope);
    assert!(gate.ok, "{what}: full gate: {:?}", gate.problems);
    assert_eq!(changed(&gate), changed(&fast.gate), "{what}: changed cells");
    let sorted = |g: &GateReport| {
        let mut p = g.parts_changed.clone();
        p.sort();
        p
    };
    let (mut of_full, of_fast) = (sorted(&gate), sorted(&fast.gate));
    if !of_full.iter().any(|p| p == SHEET) {
        // Only for a sheet the batch left as it was, which the scoped gate names all the same.
        let (old, new) = (
            part_text(input, SHEET),
            part_text(&fast.edited.bytes, SHEET),
        );
        assert!(old == new, "{what}: the full gate missed the sheet");
        of_full.push(SHEET.into());
        of_full.sort();
    }
    assert_eq!(of_full, of_fast, "{what}: changed parts");
}

/// The splice takes `ops` and gives what the engine gives.
fn same_as_engine(input: &[u8], ops: &[Op], what: &str) -> Styled {
    let fast = edit_styles_bytes(input, ops).unwrap_or_else(|why| panic!("{what}: slow: {why}"));
    check_same(input, ops, &fast, what);
    fast
}

fn why(input: &[u8], ops: &[Op]) -> Why {
    match edit_styles_bytes(input, ops) {
        Ok(_) => panic!("the splice took it"),
        Err(why) => why,
    }
}

/// The cells of `Data` as (address, start tag and content).
fn cell_text(bytes: &[u8], at: &str) -> Option<String> {
    let x = part_text(bytes, SHEET);
    let start = x.find(&format!(r#"<c r="{at}""#))?;
    let rest = &x[start..];
    let tag = rest.find('>').unwrap() + 1;
    let end = if rest[..tag].ends_with("/>") {
        tag
    } else {
        rest.find("</c>").unwrap() + 4
    };
    Some(rest[..end].to_string())
}

/// Every button of the format bar, on every kind of cell.
#[test]
fn every_format_equals_the_engine() {
    let input = book();
    let mut styles = vec![
        json!({ "bold": true }),
        json!({ "bold": false }),
        json!({ "italic": true }),
        json!({ "underline": true }),
        json!({ "strike": true }),
        json!({ "font": "Arial", "size": 14.0 }),
        json!({ "font_color": "C00000" }),
        json!({ "fill": "FFF2CC" }),
        json!({ "align": "center" }),
        json!({ "valign": "top" }),
        json!({ "wrap": true }),
        json!({ "wrap": false }),
        json!({ "cell_style": "Good" }),
        json!({ "replace": true }),
        json!({ "replace": true, "italic": true, "num_format": "0.000" }),
    ];
    for preset in [
        NumberPreset::General,
        NumberPreset::Number,
        NumberPreset::Accounting,
        NumberPreset::Accounting2,
        NumberPreset::Percent,
        NumberPreset::Date,
        NumberPreset::Text,
    ] {
        styles.push(json!({ "num_format": number_code(preset) }));
    }
    // Every cell there is; rows with a format, a height or nothing; past the end of the sheet;
    // one formula; part of a merge.
    for range in ["A1:L24", "K9:N16", "N30:P31", "F2", "B20:D20"] {
        for style in &styles {
            let what = format!("{range} {style}");
            let made = same_as_engine(&input, &styled(range, style.clone()), &what);
            assert!(!made.merges_changed);
        }
    }
}

#[test]
fn every_border_equals_the_engine() {
    let input = book();
    let area = CellRange {
        first_row: 3,
        first_col: 1,
        last_row: 14,
        last_col: 7,
    };
    for preset in [
        BorderPreset::All,
        BorderPreset::Outside,
        BorderPreset::ThickOutside,
        BorderPreset::None,
        BorderPreset::Top,
        BorderPreset::Bottom,
        BorderPreset::Left,
        BorderPreset::Right,
    ] {
        let ops = border_ops("Data", area, preset, Some("336699"));
        same_as_engine(&input, &ops, &format!("{preset:?}"));
    }
}

#[test]
fn copied_and_borrowed_formats_equal_the_engine() {
    let input = book();
    for (what, v) in [
        (
            "one cell",
            json!([{ "op": "copy_format", "sheet": "Data", "from": "G6", "to": "A2:E8" }]),
        ),
        (
            "a pattern",
            json!([{ "op": "copy_format", "sheet": "Data", "from": "A2:C4", "to": "H8:M19" }]),
        ),
        (
            "from the first row",
            json!([{ "op": "copy_format", "sheet": "Data", "from": "A1:C6", "to": "A24:C40" }]),
        ),
        (
            "a longer source",
            json!([{ "op": "copy_format", "sheet": "Data", "from": "A2:A23", "to": "D3:D4" }]),
        ),
        (
            "from no cell",
            json!([{ "op": "copy_format", "sheet": "Data", "from": "Z50", "to": "A2:C2" }]),
        ),
        (
            "style_from",
            json!([{ "op": "set_format", "sheet": "Data", "range": "D2:D16", "style_from": "J6" }]),
        ),
        (
            "style_from and a style",
            json!([{ "op": "set_format", "sheet": "Data", "range": "D2:D16", "style_from": "a2", "style": { "bold": true } }]),
        ),
        (
            "a format by its number",
            json!([{ "op": "set_format", "sheet": "Data", "range": "D2", "style_from": "#4" }]),
        ),
        (
            "then copied on",
            json!([
                { "op": "set_format", "sheet": "Data", "range": "A2:B3", "style": { "bold": true } },
                { "op": "copy_format", "sheet": "Data", "from": "A2:B3", "to": "C10:F16" }
            ]),
        ),
    ] {
        same_as_engine(&input, &ops(v), what);
    }
}

/// Cells that borrow a format between cells that keep their own: each gets the format it gets
/// when it is written alone.
#[test]
fn borrowed_and_own_formats_in_one_batch() {
    let input = book();
    let cells = [
        ("A2", None),
        ("C2", Some("J6")),
        ("D2", None),
        ("J6", None),
        ("A3", Some("G6")),
        ("B3", Some("#2")),
        ("C3", None),
        ("N9", None),
        ("G6", Some("A2")),
        ("A4", None),
    ];
    let written = |cells: &[(&str, Option<&str>)], style: &Value| {
        let cells: Vec<Value> = cells
            .iter()
            .map(|(at, from)| match from {
                Some(f) => json!({ "ref": at, "value": 1, "style_from": f }),
                None => json!({ "ref": at, "value": 1 }),
            })
            .collect();
        let mut op = json!({ "op": "set_cells", "sheet": "Data", "cells": cells });
        if !style.is_null() {
            op["style"] = style.clone();
        }
        model(&edit_xlsx_bytes(&input, &ops(json!([op]))).unwrap().bytes)
    };
    for style in [
        json!({ "bold": true }),
        json!({ "replace": true, "italic": true }),
        Value::Null,
    ] {
        let batch = written(&cells, &style);
        for one in &cells {
            let alone = written(std::slice::from_ref(one), &style);
            let format = |m| cell(m, "Data", one.0).unwrap().style.clone();
            assert_eq!(format(&batch), format(&alone), "{style}: {}", one.0);
        }
    }
}

/// Empty cells behind a merged range count for the changes only with their borders, in both
/// gates; what is behind one before or after differs when merges come and go.
#[test]
fn changes_behind_merges_are_reported_like_the_full_gate_does() {
    let input = book();
    let line = json!({ "border": { "top": { "style": "thin" } } });
    let set = |r: &str, style: &Value| json!({ "op": "set_format", "sheet": "Data", "range": r, "style": style });
    let merge = json!({ "op": "merge_cells", "sheet": "Data", "range": "H14:J16" });
    let part = json!({ "op": "unmerge_cells", "sheet": "Data", "range": "A20:C21" });
    let bold = json!({ "bold": true });
    for (what, v, count) in [
        ("borders", json!([set("H14:J16", &line), merge]), 9),
        ("no borders", json!([set("H14:J16", &bold), merge]), 1),
        (
            "borders behind an old one",
            json!([set("A20:C21", &line)]),
            5,
        ),
        (
            "no borders behind an old one",
            json!([set("A20:C21", &bold)]),
            0,
        ),
        ("what a merge hid", json!([part, set("A20", &bold)]), 5),
    ] {
        let made = same_as_engine(&input, &ops(v), what);
        assert_eq!(made.gate.changed_cells.len(), count, "{what}");
    }
}

#[test]
fn merges_equal_the_engine() {
    let merge = |r: &str| json!({ "op": "merge_cells", "sheet": "Data", "range": r });
    let part = |r: &str| json!({ "op": "unmerge_cells", "sheet": "Data", "range": r });
    let centre = json!({ "op": "set_format", "sheet": "Data", "range": "H14:J16", "style": { "align": "center" } });
    let input = book();
    for (what, v) in [
        ("one more", json!([merge("H14:J16"), centre])),
        ("one less", json!([part("A20:C21")])),
        ("none left", json!([part("A20:C21"), part("E20:F20")])),
        ("larger", json!([part("E20:F20"), merge("E20:G22")])),
        (
            "undone in the batch",
            json!([merge("H2:I2"), part("H2:I2")]),
        ),
        ("lower case", json!([merge("h2:i3")])),
    ] {
        let made = same_as_engine(&input, &ops(v), what);
        assert_eq!(made.merges_changed, what != "undone in the batch", "{what}");
    }
    // The first merge of a sheet, before each element that may follow it, or at the end.
    let from = |cut: &str| TAIL.find(cut).map_or("", |i| &TAIL[i..]);
    for next in ["<conditional", "<dataVal", "<pageMargins", "none"] {
        let input = book_of(HEAD, &rows(), from(next));
        same_as_engine(&input, &ops(json!([merge("H14:J16")])), next);
    }
    let protect = format!(r#"<sheetProtection sheet="1"/>{}"#, from("<pageMargins"));
    let input = book_of(HEAD, &rows(), &protect);
    same_as_engine(
        &input,
        &ops(json!([merge("H14:J16")])),
        "after a protection",
    );
}

/// `spans` go away in the rows of the formatted cells and nowhere else.
#[test]
fn spans_are_left_out_like_the_engine_does() {
    let input = book();
    let made = same_as_engine(&input, &styled("N4:O5", json!({ "bold": true })), "spans");
    let x = part_text(&made.edited.bytes, SHEET);
    assert!(x.contains(r#"<row r="2" spans="1:12">"#));
    assert!(x.contains(r#"<row r="4"><c r="A4""#));
    let input = with_part(&input, SHEET, |s| s.replace(r#" spans="1:12""#, ""));
    let made = same_as_engine(
        &input,
        &styled("N4:O5", json!({ "bold": true })),
        "no spans",
    );
    assert!(!part_text(&made.edited.bytes, SHEET).contains("spans"));
}

/// Empty cells outside the used area widen `<dimension>`; a sheet without one gets none.
#[test]
fn the_dimension_names_the_cells_like_the_engine_does() {
    let bold = |r: &str| styled(r, json!({ "bold": true }));
    let of = |made: &Styled| {
        let x = part_text(&made.edited.bytes, SHEET);
        let i = x.find("<dimension ref=\"").map(|i| i + 16);
        i.map(|i| x[i..].split('"').next().unwrap().to_string())
    };
    let made = same_as_engine(&book(), &bold("N30:P31"), "outside");
    assert_eq!(of(&made).as_deref(), Some("A1:P31"));
    let made = same_as_engine(&book(), &bold("C4"), "inside");
    assert_eq!(of(&made).as_deref(), Some("A1:L24"));
    // One that was wrong is put right, as the engine does.
    let wrong = with_part(&book(), SHEET, |s| s.replace("A1:L24", "A1"));
    let made = same_as_engine(&wrong, &bold("C4"), "wrong before");
    assert_eq!(of(&made).as_deref(), Some("A1:L24"));
    let none = with_part(&book(), SHEET, |s| {
        s.replace(r#"<dimension ref="A1:L24"/>"#, "")
    });
    assert_eq!(of(&same_as_engine(&none, &bold("N30:P31"), "none")), None);
}

/// The bytes of a formatted cell's content are the file's own, however it writes them.
#[test]
fn the_content_of_a_cell_is_copied() {
    let input = with_part(&book(), SHEET, |s| {
        s.replace(
            r#"<c r="C4" s="2"><v>40</v></c>"#,
            r#"<c  r="C4"  s="2" ><v >40.0</v ></c>"#,
        )
    });
    let made = edit_styles_bytes(&input, &styled("C4:D4", json!({ "bold": true }))).unwrap();
    let c = cell_text(&made.edited.bytes, "C4").unwrap();
    assert!(c.ends_with("><v >40.0</v ></c>"), "{c}");
}

/// `CELL` is not a function the evaluator knows, so a format it would read changes nothing in
/// the engine's edit either: both keep the cached value.
#[test]
fn a_formula_that_reads_a_format_keeps_its_value_in_both() {
    let input = with_part(&book(), SHEET, |s| {
        s.replace(
            r#"<c r="G5" t="b"><v>1</v></c>"#,
            r#"<c r="G5" t="str"><f>CELL("format",C5)</f><v>,0</v></c>"#,
        )
        .replace(
            r#"<c r="D14"/>"#,
            r#"<c r="D14"><f>CELL("color",C5)+CELL("width",C5)</f><v>14</v></c>"#,
        )
    });
    let to = json!({ "num_format": "0.00;[Red]-0.00" });
    let made = same_as_engine(&input, &styled("C5", to), "CELL");
    let kept = cell_text(&made.edited.bytes, "G5").unwrap();
    assert!(kept.contains("<v>,0</v>"), "{kept}");
}

/// A volatile formula keeps its last value; the workbook asks to be calculated on opening.
#[test]
fn a_volatile_formula_is_not_calculated() {
    let input = with_part(&book(), SHEET, |s| {
        s.replace(
            r#"<c r="D14"/>"#,
            r#"<c r="D14"><f>RAND()</f><v>0.25</v></c>"#,
        )
    });
    let made = edit_styles_bytes(&input, &styled("D14", json!({ "bold": true }))).unwrap();
    let kept = cell_text(&made.edited.bytes, "D14").unwrap();
    assert!(kept.ends_with("<f>RAND()</f><v>0.25</v></c>"), "{kept}");
    let workbook = part_text(&made.edited.bytes, "xl/workbook.xml");
    assert!(workbook.contains(r#"fullCalcOnLoad="1""#));
}

/// Turning bold on and off a hundred times leaves the styles as large as after the first.
#[test]
fn formats_are_used_again() {
    let styles = |b: &[u8]| part_text(b, "xl/styles.xml");
    let (mut fast, mut full) = (book(), book());
    let mut first = 0;
    for i in 0..100 {
        let ops = styled("A2:E8", json!({ "bold": i % 2 == 0 }));
        fast = edit_styles_bytes(&fast, &ops).unwrap().edited.bytes;
        full = edit_xlsx_bytes(&full, &ops).unwrap().bytes;
        if i == 1 {
            first = styles(&fast).len();
        }
    }
    assert_eq!(styles(&fast), styles(&full));
    assert_eq!(styles(&fast).len(), first);
}

/// Each reason to leave the edit to the engine.
#[test]
fn what_the_splice_does_not_take() {
    let bold = json!({ "bold": true });
    let set = |r: &str| json!({ "op": "set_format", "sheet": "Data", "range": r, "style": { "bold": true } });
    let input = book();
    let of = |v: Value| why(&input, &ops(v));
    assert_eq!(
        of(
            json!([set("A2"), { "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "A2", "value": 1 }] }])
        ),
        "not only formats and merges"
    );
    let other =
        json!({ "op": "set_format", "sheet": "Other", "range": "A1", "style": { "bold": true } });
    assert_eq!(of(json!([set("A2"), other])), "more than one sheet");
    for r in ["B:C", "3:4"] {
        assert_eq!(of(json!([set(r)])), "whole rows or columns");
    }
    for (from, to) in [("B:B", "D:D"), ("A2", "D:D")] {
        let copy = json!({ "op": "copy_format", "sheet": "Data", "from": from, "to": to });
        assert_eq!(of(json!([copy])), "whole rows or columns");
    }
    let copy = json!({ "op": "copy_format", "sheet": "Data", "from": "A1:A24", "to": "D1:D24" });
    assert_eq!(of(json!([copy])), "a copied format covers whole columns");
    let over = format!("A1:A{}", MAX_CELLS + 1);
    assert_eq!(of(json!([set(&over)])), "too many cells");
    let half = MAX_CELLS / 2 + 1;
    let two = json!([set(&format!("A1:A{half}")), set(&format!("C1:C{half}"))]);
    assert_eq!(of(two), "too many cells");
    let from =
        json!({ "op": "set_format", "sheet": "Data", "range": "A2", "style_from": "Other!A1" });
    assert_eq!(of(json!([from])), "the format comes from another sheet");
    let missing = json!({ "op": "set_format", "sheet": "None", "range": "A2", "style": bold });
    assert_eq!(of(json!([missing])), "no such sheet");
    // The engine words what is wrong with the ops themselves.
    let merge = json!({ "op": "merge_cells", "sheet": "Data", "range": "B20:D22" });
    assert_eq!(of(json!([merge])), "the engine refuses the ops");

    let ops = styled("A2:C14", bold);
    let changed = |f: &dyn Fn(String) -> String| why(&with_part(&input, SHEET, f), &ops);
    let uncached = r#"<c r="D14"><f>1+1</f></c>"#;
    assert_eq!(
        changed(&|s| s.replace(r#"<c r="D14"/>"#, uncached)),
        "a formula has no cached value"
    );
    assert_eq!(
        changed(&|s| s.replace("<v>180</v>", "<v></v>")),
        "a formula has no cached value"
    );
    let elsewhere = with_part(&input, "xl/worksheets/sheet2.xml", |s| {
        s.replace("<v>21</v>", "")
    });
    assert_eq!(why(&elsewhere, &ops), "a formula has no cached value");
    assert_eq!(
        changed(&|s| s.replace(r#"<row r="24">"#, r#"<row r="4">"#)),
        "the rows cannot be read in order"
    );
    assert_eq!(
        changed(&|s| s.replace(r#"<row r="14""#, r#"<row r="13"/><row r="14""#)),
        "a formatted cell is in an empty row element"
    );
    let order = |s: String| s.replace(r#"<c r="A4" s="1">"#, r#"<c r="M4" s="1">"#);
    assert_eq!(changed(&order), "the cells of a row are out of order");
    assert_eq!(
        changed(&|s| s.replace("<pageMargins", "<!-- note --><pageMargins")),
        "comments in the sheet"
    );
    assert_eq!(
        changed(&|s| s.replace(r#"<c r="C4""#, r#"<!-- note --><c r="C4""#)),
        "comments in the sheet"
    );
    let empty = |s: String| {
        let (a, b) = (
            s.find("<sheetData>").unwrap(),
            s.find("</sheetData>").unwrap(),
        );
        format!("{}<sheetData/>{}", &s[..a], &s[b + 12..])
    };
    assert_eq!(changed(&empty), "the sheet is empty");
    let prefixed = |s: String| {
        s.replace("<worksheet xmlns=", "<x:worksheet xmlns:x=")
            .replace("</worksheet>", "</x:worksheet>")
    };
    assert_eq!(changed(&prefixed), "the sheet's elements have a prefix");
}

/// A result the gate refuses is not used, and says so.
#[test]
fn a_refused_result_is_dropped() {
    let ops = styled("A2:C4", json!({ "bold": true }));
    let made = crate::edit::edit_styles_with(&book(), &ops, None, |out| {
        out.patch.xml.truncate(out.patch.xml.len() - 1);
    });
    assert_eq!(made.err(), Some(STYLES_REFUSED));
}

/// The numbers of a generator that always gives the same ones.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }

    fn area(&mut self, rows: u64, cols: u64) -> CellRange {
        let (r, c) = (self.below(26) as u32, self.below(15) as u32);
        CellRange {
            first_row: r,
            first_col: c,
            last_row: r + self.below(rows) as u32,
            last_col: c + self.below(cols) as u32,
        }
    }

    fn style(&mut self) -> Value {
        let on = self.below(2) == 0;
        match self.below(14) {
            0 | 1 => json!({ "bold": on }),
            2 => json!({ "italic": on }),
            3 => json!({ "underline": on, "strike": !on }),
            4 => json!({ "size": 8.0 + self.below(10) as f64 }),
            5 => json!({ "font_color": if on { "FF0000" } else { "00AA00" } }),
            6 => json!({ "fill": if on { "FFF2CC" } else { "FFFF00" } }),
            7 => json!({ "num_format": if on { "#,##0.00" } else { "0.0%" } }),
            8 => json!({ "num_format": if on { "dd/mm/yyyy" } else { "@" } }),
            9 => json!({ "align": if on { "center" } else { "left" } }),
            10 => json!({ "wrap": on, "valign": "top" }),
            11 => json!({ "replace": true }),
            12 => json!({ "cell_style": if on { "Good" } else { "Total" } }),
            _ => json!({ "border": { "top": { "style": "thin" } } }),
        }
    }

    fn action(&mut self) -> Vec<Op> {
        let a1 = |a: CellRange| a.to_a1();
        match self.below(10) {
            0..=4 => {
                let area = self.area(8, 6);
                styled(&a1(area), self.style())
            }
            5 | 6 => {
                let preset = [BorderPreset::All, BorderPreset::Outside, BorderPreset::None];
                let area = self.area(6, 5);
                border_ops("Data", area, preset[self.below(3) as usize], None)
            }
            7 | 8 => {
                let (from, to) = (self.area(3, 3), self.area(8, 6));
                ops(
                    json!([{ "op": "copy_format", "sheet": "Data", "from": a1(from), "to": a1(to) }]),
                )
            }
            _ => {
                let mut area = self.area(3, 3);
                area.last_col += 1;
                let (op, range) = match self.below(3) {
                    0 => ("unmerge_cells", "A20:C21".to_string()),
                    _ => ("merge_cells", a1(area)),
                };
                ops(json!([{ "op": op, "sheet": "Data", "range": range }]))
            }
        }
    }
}

/// 500 batches of one to three actions. The only ones the splice leaves are those the engine
/// refuses too.
#[test]
fn random_batches_equal_the_engine() {
    let input = book();
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    let (mut taken, mut refused) = (0, 0);
    for i in 0..500 {
        let mut ops = Vec::new();
        for _ in 0..=rng.below(3) {
            ops.extend(rng.action());
        }
        match edit_styles_bytes(&input, &ops) {
            Ok(fast) => {
                check_same(&input, &ops, &fast, &format!("case {i}: {ops:?}"));
                taken += 1;
            }
            Err(why) => {
                assert_eq!(why, "the engine refuses the ops", "case {i}: {ops:?}");
                assert!(edit_xlsx_bytes(&input, &ops).is_err(), "case {i}: {ops:?}");
                refused += 1;
            }
        }
    }
    println!("random batches: {taken} spliced, {refused} refused by the engine too");
    assert_eq!(taken + refused, 500);
    assert!(refused < 50, "{refused} batches the engine refuses");
}
