//! Format bar commands (TASK-861): border presets, number presets and steps, built-in cell
//! styles, strikethrough, automatic colour and no fill, and the readout of a cell.

use serde_json::json;

use super::*;
use crate::numfmt::{FormatOptions, Value};
use crate::xlsx::style_table::StyleTable;
use crate::xlsx::test_support::{run, small_book};

fn area(a1: &str) -> CellRange {
    CellRange::parse(a1).unwrap()
}

fn table(bytes: &[u8]) -> StyleTable {
    StyleTable::from_xlsx(bytes, Locale::EnUs).unwrap()
}

fn view(bytes: &[u8]) -> ViewWorkbook {
    ViewWorkbook::from_bytes(bytes.to_vec()).unwrap()
}

fn style_at(bytes: &[u8], sheet: &str, row: u32, col: u32) -> CellFormat {
    cell_format(&view(bytes), sheet, row, col, Locale::EnUs).unwrap()
}

fn apply(bytes: &[u8], ops: Vec<Op>) -> Vec<u8> {
    let edited = crate::edit::edit_xlsx_bytes(bytes, &ops).unwrap();
    let gate = crate::gate::verify_xlsx_edit(bytes, &edited.bytes, &edited.scope);
    assert!(gate.ok, "gate: {:#?}", gate.problems);
    edited.bytes
}

fn border_of(bytes: &[u8], sheet: &str, row: u32, col: u32) -> [BorderStyle; 4] {
    let v = view(bytes);
    let s = v.sheet(sheet).unwrap();
    let xf = s.cell(row, col).map(|c| c.style).unwrap_or(0);
    let b = table(bytes).style(xf).border;
    [b.top.style, b.bottom.style, b.left.style, b.right.style]
}

#[test]
fn outside_border_draws_only_the_outline_and_keeps_inner_lines() {
    let book = small_book();
    let out = apply(
        &book,
        border_ops("Data", area("B2:C4"), BorderPreset::Outside, None),
    );
    use BorderStyle::{None as N, Thin as T};
    assert_eq!(border_of(&out, "Data", 1, 1), [T, N, T, N]); // B2: top + left
    assert_eq!(border_of(&out, "Data", 3, 2), [N, T, N, T]); // C4: bottom + right
    assert_eq!(border_of(&out, "Data", 2, 1), [N, N, T, N]); // B3: left only
                                                             // A bottom line added later keeps the outline's other sides.
    let out = apply(
        &out,
        border_ops("Data", area("B4"), BorderPreset::Bottom, Some("FF0000")),
    );
    assert_eq!(border_of(&out, "Data", 3, 1), [N, T, T, N]);
    let thick = apply(
        &book,
        border_ops("Data", area("B2:C4"), BorderPreset::ThickOutside, None),
    );
    assert_eq!(border_of(&thick, "Data", 1, 2)[0], BorderStyle::Medium);
    let all = apply(
        &book,
        border_ops("Data", area("B2:C4"), BorderPreset::All, None),
    );
    assert_eq!(border_of(&all, "Data", 2, 2), [T, T, T, T]);
    let none = apply(
        &all,
        border_ops("Data", area("B2:C4"), BorderPreset::None, None),
    );
    assert_eq!(border_of(&none, "Data", 2, 2), [N, N, N, N]);
}

#[test]
fn accounting_format_puts_negatives_in_parentheses_and_zero_as_a_dash() {
    let opts = |locale| FormatOptions {
        date1904: false,
        locale,
    };
    let acc = NumFormat::parse(number_code(NumberPreset::Accounting));
    assert_eq!(
        acc.format(Value::Number(-1234567.0), &opts(Locale::EnUs))
            .text,
        "(1,234,567)"
    );
    assert_eq!(
        acc.format(Value::Number(1234567.4), &opts(Locale::EnUs))
            .text,
        "1,234,567"
    );
    assert_eq!(
        acc.format(Value::Number(0.0), &opts(Locale::EnUs)).text,
        "-"
    );
    assert_eq!(
        acc.format(Value::Number(-1234567.0), &opts(Locale::ViVn))
            .text,
        "(1.234.567)"
    );
    let acc2 = NumFormat::parse(number_code(NumberPreset::Accounting2));
    assert_eq!(
        acc2.format(Value::Number(-1500.5), &opts(Locale::ViVn))
            .text,
        "(1.500,50)"
    );
    assert_eq!(
        number_kind(number_code(NumberPreset::Accounting)),
        "accounting"
    );
    assert_eq!(number_kind(number_code(NumberPreset::Date)), "date");
    assert_eq!(number_kind("0.0%"), "percent");
    assert_eq!(number_kind("@"), "text");
    assert_eq!(number_kind("General"), "general");
    assert_eq!(number_kind("#,##0.00"), "number");
}

#[test]
fn decimals_step_every_section_and_leave_text_and_dates() {
    assert_eq!(step_decimals("General", 1), "0.0");
    assert_eq!(step_decimals("0", 1), "0.0");
    assert_eq!(step_decimals("#,##0.00", 1), "#,##0.000");
    assert_eq!(step_decimals("#,##0.00", -1), "#,##0.0");
    assert_eq!(step_decimals("#,##0.0", -1), "#,##0");
    assert_eq!(step_decimals("#,##0", -1), "#,##0");
    assert_eq!(step_decimals("0%", 1), "0.0%");
    assert_eq!(
        step_decimals(r#"#,##0;(#,##0);"-""#, 1),
        r#"#,##0.0;(#,##0.0);"-""#
    );
    assert_eq!(
        step_decimals(r#"#,##0.00;(#,##0.00);"-""#, -1),
        r#"#,##0.0;(#,##0.0);"-""#
    );
    assert_eq!(
        step_decimals("_(* #,##0_);_(* (#,##0)", 1),
        "_(* #,##0.0_);_(* (#,##0.0)"
    );
    assert_eq!(step_decimals("dd/mm/yyyy", 1), "dd/mm/yyyy");
    assert_eq!(step_decimals("@", 1), "@");
    assert_eq!(with_thousands("0.00"), "#,##0.00");
    assert_eq!(with_thousands("General"), "#,##0");
    assert_eq!(with_thousands("#,##0"), "#,##0");
}

#[test]
fn strike_auto_colour_and_no_fill_round_trip() {
    let book = small_book();
    let (e, _) = run(
        &book,
        json!([{"op": "set_format", "sheet": "Data", "range": "A2", "style": {"strike": true, "font_color": "FF0000", "fill": "FFFF00"}}]),
    );
    let f = style_at(&e.bytes, "Data", 1, 0);
    assert!(f.strike);
    assert_eq!(f.font_color.as_deref(), Some("FF0000"));
    assert_eq!(f.fill.as_deref(), Some("FFFF00"));
    let (e, _) = run(
        &e.bytes,
        json!([{"op": "set_format", "sheet": "Data", "range": "A2", "style": {"strike": false, "font_color": "auto", "fill": "none"}}]),
    );
    let f = style_at(&e.bytes, "Data", 1, 0);
    assert!(!f.strike);
    assert_eq!(f.font_color, None);
    assert_eq!(f.fill, None);
}

#[test]
fn cell_styles_link_to_the_workbook_style_or_fall_back_to_excel_defaults() {
    // rust_xlsxwriter writes only `Normal`: Good is applied from Excel's defaults.
    let book = small_book();
    let choices = style_choices(&table(&book));
    assert!(choices
        .iter()
        .any(|c| c.name == "Good" && c.fill.as_deref() == Some("C6EFCE")));
    let good = builtin_style("Good").unwrap();
    let out = apply(
        &book,
        vec![Op::SetFormat {
            sheet: "Data".into(),
            range: "B2:B3".into(),
            style: Some(good),
            style_from: None,
        }],
    );
    let f = style_at(&out, "Data", 1, 1);
    assert_eq!(f.fill.as_deref(), Some("C6EFCE"));
    assert_eq!(f.font_color.as_deref(), Some("006100"));
    // `Normal` through the workbook's own style puts the default format back.
    let (e, _) = run(
        &out,
        json!([{"op": "set_format", "sheet": "Data", "range": "B2", "style": {"cell_style": "Normal"}}]),
    );
    let f = style_at(&e.bytes, "Data", 1, 1);
    assert_eq!(f.fill, None);
    assert_eq!(f.cell_style, None);
}

#[test]
fn a_workbook_cell_style_is_linked_through_xf_id() {
    let mut wb = rust_xlsxwriter::Workbook::new();
    wb.add_worksheet()
        .set_name("S")
        .unwrap()
        .write_number(0, 0, 5.0)
        .unwrap();
    let bytes = wb.save_to_buffer().unwrap();
    // Add a custom "Ghi chú" cell style (green fill) to styles.xml.
    let mut pkg = crate::verifier::package::Package::open(bytes).unwrap();
    let xml = pkg.read_str("xl/styles.xml").unwrap();
    let xml = xml
        .replacen("<fills count=\"2\">", "<fills count=\"3\">", 1)
        .replacen("</fills>", "<fill><patternFill patternType=\"solid\"><fgColor rgb=\"FF00B050\"/><bgColor indexed=\"64\"/></patternFill></fill></fills>", 1)
        .replacen("<cellStyleXfs count=\"1\">", "<cellStyleXfs count=\"2\">", 1)
        .replacen("</cellStyleXfs>", "<xf numFmtId=\"0\" fontId=\"0\" fillId=\"2\" borderId=\"0\"/></cellStyleXfs>", 1)
        .replacen("<cellStyles count=\"1\">", "<cellStyles count=\"2\">", 1)
        .replacen("</cellStyles>", "<cellStyle name=\"Ghi chú\" xfId=\"1\"/></cellStyles>", 1);
    pkg.write("xl/styles.xml", xml.into_bytes());
    let bytes = pkg.save().unwrap();
    let choices = style_choices(&table(&bytes));
    assert!(
        choices
            .iter()
            .any(|c| c.name == "Ghi chú" && !c.builtin && c.fill.as_deref() == Some("00B050")),
        "{choices:?}"
    );
    let (e, _) = run(
        &bytes,
        json!([{"op": "set_format", "sheet": "S", "range": "A1", "style": {"cell_style": "Ghi chú"}}]),
    );
    let f = style_at(&e.bytes, "S", 0, 0);
    assert_eq!(f.fill.as_deref(), Some("00B050"));
    assert_eq!(f.cell_style.as_deref(), Some("Ghi chú"));
    assert!(crate::xlsx::test_support::try_run(
        &bytes,
        json!([{"op": "set_format", "sheet": "S", "range": "A1", "style": {"cell_style": "Nope"}}])
    )
    .is_err());
}

#[test]
fn readout_names_merge_number_kind_and_alignment() {
    let book = small_book();
    let f = style_at(&book, "Data", 7, 1);
    assert_eq!(f.merged, Some(area("A8:C8")));
    let f = style_at(&book, "Data", 1, 2);
    assert_eq!(f.num_format, "#,##0.00");
    assert_eq!(f.number_kind, "number");
    assert!(style_at(&book, "Data", 0, 0).bold);
    let (e, _) = run(
        &book,
        json!([{"op": "set_format", "sheet": "Data", "range": "C2", "style": {"align": "center", "valign": "top", "wrap": true, "underline": true}}]),
    );
    let f = style_at(&e.bytes, "Data", 1, 2);
    assert_eq!(
        (f.h_align, f.v_align, f.wrap, f.underline),
        (HAlign::Center, VAlign::Top, true, true)
    );
}

fn styles_xml(bytes: &[u8]) -> String {
    crate::xlsx::test_support::part_text(bytes, "xl/styles.xml")
}

fn set_cell_style(bytes: &[u8], range: &str, name: &str) -> Vec<u8> {
    run(
        bytes,
        json!([{"op": "set_format", "sheet": "Data", "range": range, "style": {"cell_style": name}}]),
    )
    .0
    .bytes
}

#[test]
fn a_builtin_cell_style_is_added_to_the_workbook_on_first_use() {
    // rust_xlsxwriter writes only `Normal`.
    let book = small_book();
    assert!(!styles_xml(&book).contains(r#"name="Total""#));
    for (name, id) in [
        ("Good", 26),
        ("bad", 27),
        ("Neutral", 28),
        ("Total", 25),
        ("Heading 1", 16),
        ("Title", 15),
    ] {
        let out = set_cell_style(&book, "B2", name);
        let xml = styles_xml(&out);
        let canonical = BUILTIN_STYLES
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .unwrap()
            .0;
        let entry = format!(r#"<cellStyle name="{canonical}" xfId="1" builtinId="{id}"/>"#);
        assert!(xml.contains(&entry), "{name}: {xml}");
        assert_eq!(
            style_at(&out, "Data", 1, 1).cell_style.as_deref(),
            Some(canonical)
        );
        let t = table(&out);
        let n = t.named.iter().find(|n| n.name == canonical).unwrap();
        assert_eq!((n.builtin_id, n.xf_id), (Some(id), 1));
    }
    let out = set_cell_style(&book, "B2", "Good");
    let f = style_at(&out, "Data", 1, 1);
    assert_eq!(
        (f.fill.as_deref(), f.font_color.as_deref()),
        (Some("C6EFCE"), Some("006100"))
    );
    // The style entry carries font and fill, not number format, border, alignment, protection.
    let xml = styles_xml(&out);
    assert!(
        xml.contains(
            r#"applyNumberFormat="0" applyBorder="0" applyAlignment="0" applyProtection="0"/>"#
        ),
        "{xml}"
    );
    let out = set_cell_style(&book, "B2", "Total");
    let f = style_at(&out, "Data", 1, 1);
    assert!(f.bold);
    assert_eq!(f.fill, None);
}

#[test]
fn a_second_use_reuses_the_added_style() {
    let once = set_cell_style(&small_book(), "B2", "Good");
    let twice = set_cell_style(&once, "B3:C4", "good");
    let xml = styles_xml(&twice);
    assert_eq!(xml.matches(r#"name="Good""#).count(), 1, "{xml}");
    assert_eq!(table(&twice).named.len(), table(&once).named.len());
    let v = view(&twice);
    let s = v.sheet("Data").unwrap();
    assert_eq!(s.cell(1, 1).map(|c| c.style), s.cell(2, 1).map(|c| c.style));
    assert_eq!(
        style_at(&twice, "Data", 3, 2).cell_style.as_deref(),
        Some("Good")
    );
}

#[test]
fn a_workbook_that_defines_a_builtin_style_keeps_its_own() {
    let mut pkg = crate::verifier::package::Package::open(small_book()).unwrap();
    let xml = pkg.read_str("xl/styles.xml").unwrap();
    // The workbook's own "Good": an orange fill.
    let xml = xml
        .replacen("<fills count=\"2\">", "<fills count=\"3\">", 1)
        .replacen("</fills>", "<fill><patternFill patternType=\"solid\"><fgColor rgb=\"FFFFC000\"/><bgColor indexed=\"64\"/></patternFill></fill></fills>", 1)
        .replacen("<cellStyleXfs count=\"1\">", "<cellStyleXfs count=\"2\">", 1)
        .replacen("</cellStyleXfs>", "<xf numFmtId=\"0\" fontId=\"0\" fillId=\"2\" borderId=\"0\"/></cellStyleXfs>", 1)
        .replacen("<cellStyles count=\"1\">", "<cellStyles count=\"2\">", 1)
        .replacen("</cellStyles>", "<cellStyle name=\"Good\" xfId=\"1\" builtinId=\"26\"/></cellStyles>", 1);
    pkg.write("xl/styles.xml", xml.into_bytes());
    let book = pkg.save().unwrap();
    let out = set_cell_style(&book, "B2", "Good");
    let xml = styles_xml(&out);
    assert_eq!(xml.matches(r#"builtinId="26""#).count(), 1, "{xml}");
    let f = style_at(&out, "Data", 1, 1);
    assert_eq!(f.fill.as_deref(), Some("FFC000"));
    assert_eq!(f.cell_style.as_deref(), Some("Good"));
}

#[test]
fn an_unknown_cell_style_is_still_refused() {
    let err = crate::xlsx::test_support::try_run(
        &small_book(),
        json!([{"op": "set_format", "sheet": "Data", "range": "B2", "style": {"cell_style": "Ghi chú"}}]),
    )
    .err()
    .unwrap();
    assert!(err.contains("no cell style named 'Ghi chú'"), "{err}");
}

#[test]
fn preview_formats_the_cell_with_a_typed_code_and_samples_an_empty_cell() {
    let book = small_book();
    let v = view(&book);
    let show = |row, col, code: &str, locale| {
        preview_number_format(&v, "Data", row, col, code, locale).unwrap()
    };
    // C2 holds 2.5.
    let c2 = show(1, 2, "#,##0.00", Locale::EnUs);
    assert_eq!((c2.text.as_str(), c2.sample), ("2.50", false));
    assert_eq!(show(1, 2, "#,##0.00", Locale::ViVn).text, "2,50");
    assert_eq!(show(1, 2, "#,##0\\ \"₫\"", Locale::EnUs).text, "3 ₫");
    assert_eq!(show(1, 2, "0%", Locale::EnUs).text, "250%");
    // B2 holds 10; a text cell takes the text section.
    assert_eq!(show(1, 1, "dd/mm/yyyy", Locale::EnUs).text, "10/01/1900");
    assert_eq!(show(1, 0, "#,##0", Locale::EnUs).text, "Item 1");
    // An empty cell shows the sample number.
    let empty = show(20, 20, "#,##0", Locale::EnUs);
    assert_eq!((empty.text.as_str(), empty.sample), ("1,234,568", true));
}
