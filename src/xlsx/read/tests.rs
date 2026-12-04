use crate::verifier::package::Package;
use rust_xlsxwriter::{Format, Workbook as Writer};

use super::*;

const DATE: u32 = 1; // yyyy-mm-dd
const DURATION: u32 = 2; // [h]:mm
const DECIMAL: u32 = 3; // #,##0.00

/// A one-sheet book whose styles hold the formats above, with `rows` as the sheet's
/// `<sheetData>` content and `sst` (the `<si>` items) as its shared strings.
fn book(rows: &str, sst: &str, date1904: bool) -> Vec<u8> {
    let mut wb = Writer::new();
    let ws = wb.add_worksheet();
    let formats = ["yyyy-mm-dd", "[h]:mm", "#,##0.00"];
    for (c, code) in formats.iter().enumerate() {
        let f = Format::new().set_num_format(*code);
        ws.write_number_with_format(0, c as u16, 1.0, &f).unwrap();
    }
    ws.write_string(1, 0, "x").unwrap();
    let mut p = Package::open(wb.save_to_buffer().unwrap()).unwrap();
    p.write(
        "xl/worksheets/sheet1.xml",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{rows}</sheetData></worksheet>"#
        )
        .into_bytes(),
    );
    p.write(
        "xl/sharedStrings.xml",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{sst}</sst>"#
        )
        .into_bytes(),
    );
    if date1904 {
        let xml = String::from_utf8(p.read("xl/workbook.xml").unwrap()).unwrap();
        let xml = xml.replacen("<workbookPr", r#"<workbookPr date1904="1""#, 1);
        p.write("xl/workbook.xml", xml.into_bytes());
    }
    p.save().unwrap()
}

fn sheet(rows: &str, sst: &str, date1904: bool, formulas: Formulas) -> Sheet {
    let wb = Workbook::from_bytes(book(rows, sst, date1904)).unwrap();
    assert_eq!(wb.date1904(), date1904);
    wb.sheet_at(0, formulas).unwrap()
}

fn value_at<'a>(s: &'a Sheet, row: u32, col: u32) -> Value<'a> {
    s.cell(row, col).map(|c| c.value).unwrap_or(Value::Empty)
}

#[test]
fn each_stored_value_kind() {
    let rows = r#"<row r="1"><c r="A1"><v>12.5</v></c><c r="B1" t="s"><v>0</v></c><c r="C1" t="b"><v>1</v></c><c r="D1" t="b"><v>0</v></c><c r="E1" t="e"><v>#DIV/0!</v></c><c r="F1" t="e"><v>#N/A</v></c><c r="G1" t="str"><f>"a"&amp;"b"</f><v>ab</v></c><c r="H1" s="3"/><c r="I1" t="d"><v>2024-02-29T00:00:00</v></c></row>"#;
    let s = sheet(rows, "<si><t>Hà Nội</t></si>", false, Formulas::Cached);
    assert_eq!(value_at(&s, 0, 0), Value::Number(12.5));
    assert_eq!(value_at(&s, 0, 1), Value::Text("Hà Nội"));
    assert_eq!(value_at(&s, 0, 2), Value::Bool(true));
    assert_eq!(value_at(&s, 0, 3), Value::Bool(false));
    assert_eq!(value_at(&s, 0, 4), Value::Error("#DIV/0!"));
    assert_eq!(value_at(&s, 0, 5), Value::Error("#N/A"));
    let g = s.cell(0, 6).unwrap();
    assert_eq!(g.value, Value::Text("ab"));
    assert_eq!(g.formula.as_deref(), Some("\"a\"&\"b\""));
    assert_eq!(g.source, Source::Stored);
    let h = s.cell(0, 7).unwrap();
    assert_eq!((h.value, h.style), (Value::Empty, DECIMAL));
    assert_eq!(value_at(&s, 0, 8), Value::Text("2024-02-29T00:00:00"));
    assert_eq!(s.cells().count(), 9);
    // H1 holds only a style; I1 still ends the value extent.
    let d = s.dimensions().unwrap();
    assert_eq!(
        (d.first_row, d.first_col, d.last_row, d.last_col),
        (0, 0, 0, 8)
    );
}

#[test]
fn style_only_cells_do_not_widen_the_dimensions() {
    let rows = r#"<row r="2"><c r="B2"><v>1</v></c><c r="F9" s="3"/></row>"#;
    let s = sheet(rows, "", false, Formulas::Cached);
    let d = s.dimensions().unwrap();
    assert_eq!(
        (d.first_row, d.first_col, d.last_row, d.last_col),
        (1, 1, 1, 1)
    );
    let u = s.used_range().unwrap();
    assert_eq!((u.last_row, u.last_col), (8, 5));
}

#[test]
fn numbers_in_date_and_duration_formats_are_dates() {
    let rows = format!(
        r#"<row r="1"><c r="A1" s="{DATE}"><v>45000.5</v></c><c r="B1" s="{DURATION}"><v>1.25</v></c><c r="C1" s="{DECIMAL}"><v>1234.5</v></c></row>"#
    );
    let s = sheet(&rows, "", false, Formulas::Cached);
    let a = s.cell(0, 0).unwrap();
    let Value::DateTime(d) = a.value else {
        panic!("{:?}", a.value)
    };
    assert_eq!(d.serial_1900(), 45000.5);
    assert_eq!(d.to_naive().unwrap().to_string(), "2023-03-15 12:00:00");
    assert_eq!(s.display_text(&a), "2023-03-15");
    assert!(matches!(value_at(&s, 0, 1), Value::DateTime(_)));
    let c = s.cell(0, 2).unwrap();
    assert_eq!(c.value, Value::Number(1234.5));
    assert_eq!(s.display_text(&c), "1,234.50");
}

#[test]
fn dates_in_the_1904_system() {
    let rows = format!(
        r#"<row r="1"><c r="A1" s="{DATE}"><v>0</v></c><c r="B1" s="{DATE}"><v>43538</v></c></row>"#
    );
    let s = sheet(&rows, "", true, Formulas::Cached);
    let Value::DateTime(epoch) = value_at(&s, 0, 0) else {
        panic!()
    };
    assert!(epoch.date1904);
    assert_eq!(epoch.serial_1900(), 1462.0);
    assert_eq!(epoch.to_naive().unwrap().to_string(), "1904-01-01 00:00:00");
    let b = s.cell(0, 1).unwrap();
    let Value::DateTime(d) = b.value else {
        panic!()
    };
    // The same day as serial 45000 in the 1900 system.
    assert_eq!(d.to_naive().unwrap().date().to_string(), "2023-03-15");
    assert_eq!(s.display_text(&b), "2023-03-15");
}

#[test]
fn the_1900_systems_fictitious_days_have_no_calendar_date() {
    let at = |serial| {
        ExcelDateTime {
            serial,
            date1904: false,
        }
        .to_naive()
    };
    assert_eq!(at(0.0), None);
    assert_eq!(at(60.0), None);
    assert_eq!(at(-1.0), None);
    assert_eq!(at(59.0).unwrap().to_string(), "1900-02-28 00:00:00");
    assert_eq!(at(61.0).unwrap().to_string(), "1900-03-01 00:00:00");
}

#[test]
fn rich_text_and_phonetic_runs_flatten_to_the_shown_text() {
    let sst = r#"<si><r><t xml:space="preserve">Tổng </t></r><r><rPr><b/></rPr><t>cộng</t></r><rPh sb="0" eb="2"><t>ソウ</t></rPh><phoneticPr fontId="1"/></si><si><t>東京</t><rPh sb="0" eb="2"><t>トウキョウ</t></rPh></si>"#;
    let rows = r#"<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row>"#;
    let s = sheet(rows, sst, false, Formulas::Cached);
    assert_eq!(value_at(&s, 0, 0), Value::Text("Tổng cộng"));
    assert_eq!(value_at(&s, 0, 1), Value::Text("東京"));
}

#[test]
fn inline_strings_with_runs_and_escapes() {
    let rows = r#"<row r="1"><c r="A1" t="inlineStr"><is><t>plain</t></is></c><c r="B1" t="inlineStr"><is><r><t>Đơn </t></r><r><rPr><i/></rPr><t>giá</t></r></is></c><c r="C1" t="inlineStr"><is><t>a_x000D_b</t></is></c></row>"#;
    let s = sheet(rows, "", false, Formulas::Cached);
    assert_eq!(value_at(&s, 0, 0), Value::Text("plain"));
    assert_eq!(value_at(&s, 0, 1), Value::Text("Đơn giá"));
    assert_eq!(value_at(&s, 0, 2), Value::Text("a\rb"));
}

#[test]
fn shared_formulas_expand_per_member() {
    let rows = r#"<row r="1"><c r="A1"><v>1</v></c><c r="B1"><f t="shared" ref="B1:B3" si="0">A1*2</f><v>2</v></c></row><row r="2"><c r="A2"><v>2</v></c><c r="B2"><f t="shared" si="0"/><v>4</v></c></row><row r="3"><c r="A3"><v>3</v></c><c r="B3"><f t="shared" si="0"/><v>6</v></c></row>"#;
    let s = sheet(rows, "", false, Formulas::Cached);
    let b3 = s.cell(2, 1).unwrap();
    assert_eq!(b3.formula.as_deref(), Some("A3*2"));
    assert_eq!(b3.value, Value::Number(6.0));
    let formulas: Vec<_> = s
        .cells()
        .filter_map(|c| c.formula.map(|f| f.into_owned()))
        .collect();
    assert_eq!(formulas, ["A1*2", "A2*2", "A3*2"]);
}

#[test]
fn uncached_formulas_read_empty_unless_evaluation_is_asked_for() {
    let rows = format!(
        r#"<row r="1"><c r="A1"><v>20</v></c><c r="B1"><v>3</v></c><c r="C1"><f>A1*B1</f></c><c r="D1" s="{DATE}"><f>A1+45000</f></c><c r="E1"><f>A1/0</f></c></row>"#
    );
    let cached = sheet(&rows, "", false, Formulas::Cached);
    assert_eq!(cached.uncached_formula_count(), 3);
    let c1 = cached.cell(0, 2).unwrap();
    assert_eq!((c1.value, c1.source), (Value::Empty, Source::Uncached));
    assert_eq!(c1.formula.as_deref(), Some("A1*B1"));

    let wb = Workbook::from_bytes(book(&rows, "", false)).unwrap();
    let evaluated = wb.sheet_at(0, Formulas::Evaluated).unwrap();
    let c1 = evaluated.cell(0, 2).unwrap();
    assert_eq!(
        (c1.value, c1.source),
        (Value::Number(60.0), Source::Evaluated)
    );
    assert!(matches!(value_at(&evaluated, 0, 3), Value::DateTime(_)));
    assert_eq!(value_at(&evaluated, 0, 4), Value::Error("#DIV/0!"));
    // The iterator agrees with the lookup, and stored cells stay stored.
    let all: Vec<_> = evaluated.cells().collect();
    assert_eq!(all[2], c1);
    assert_eq!(all[0].source, Source::Stored);
    // A cached read after an evaluated one still reports the file's content.
    let again = wb.sheet_at(0, Formulas::Cached).unwrap();
    assert_eq!(again.cell(0, 2).unwrap().source, Source::Uncached);
    assert_eq!(again.cells().nth(2).unwrap().value, Value::Empty);
}

#[test]
fn sheets_by_name_and_missing_ones() {
    let wb = Workbook::from_bytes(book("", "", false)).unwrap();
    assert_eq!(wb.sheet_names(), ["Sheet1"]);
    assert!(wb
        .sheet("Sheet1", Formulas::Cached)
        .unwrap()
        .dimensions()
        .is_none());
    assert!(wb.sheet("Nope", Formulas::Cached).is_err());
    assert!(wb.sheet_at(3, Formulas::Cached).is_err());
}
