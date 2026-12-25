//! Formats inside a text (a red word) through typing, replacing and copying.

use amba_office::edit::edit_xlsx_bytes;
use amba_office::verifier::package::Package;
use amba_office::xlsx::ops::{parse_ops, Op};
use amba_office::xlsx::replace::Options;
use rust_xlsxwriter::{Format, Workbook};

use super::*;
use crate::plan_paste::{plan_paste, Paste, PasteCell};
use crate::plan_replace::{plan_replace, ReplaceAsk};

const SST: &str = "xl/sharedStrings.xml";

/// `Data`: A1 `Red apple, red pear` with its first word bold, A2 a plain text.
fn book() -> Vec<u8> {
    let mut book = Workbook::new();
    let s = book.add_worksheet().set_name("Data").unwrap();
    let (bold, plain) = (Format::new().set_bold(), Format::new());
    let parts = [(&bold, "Red"), (&plain, " apple, red pear")];
    s.write_rich_string(0, 0, &parts).unwrap();
    s.write_string(1, 0, "Plain").unwrap();
    book.save_to_buffer().unwrap()
}

/// The shared string of cell (`row`, `col`) after `ops`, as XML, and how many strings there are.
fn after(ops: &[Op], row: u32, col: u32) -> (String, usize) {
    let out = edit_xlsx_bytes(&book(), ops).unwrap().bytes;
    let wb = ViewWorkbook::from_bytes(out.clone()).unwrap();
    let mut p = Package::open(out).unwrap();
    let xml = String::from_utf8(p.read(SST).unwrap()).unwrap();
    let items: Vec<&str> = xml.split("<si>").skip(1).collect();
    let s = wb.sheet("Data").unwrap();
    let text = match s.cell(row, col).unwrap().value {
        CellValue::Text(t) => t.to_string(),
        other => format!("{other:?}"),
    };
    let item = match s.rich_text(row, col) {
        Some((i, _)) => items[i as usize].to_string(),
        None => format!("plain: {text}"),
    };
    (item, items.len())
}

fn type_in(row: u32, col: u32, value: &str) -> Vec<Op> {
    let wb = ViewWorkbook::from_bytes(book()).unwrap();
    let s = wb.sheet("Data").unwrap();
    let edits = [CellEdit::new(row, col, value)];
    let typed = typed(&wb, &s, "Data", &edits, Locale::EnUs).unwrap();
    parse_ops(&Value::Array(typed.ops)).unwrap()
}

#[test]
fn typing_in_a_text_keeps_the_formats_of_the_rest() {
    let (item, _) = after(&type_in(0, 0, "Red apples, red pear"), 0, 0);
    assert!(item.contains("<b/>") && item.contains(">Red</t>"), "{item}");
    assert!(item.contains("> apples, red pear</t>"), "{item}");
    // Another text, a number, and a plain cell.
    for (row, value) in [(0, "Something"), (1, "Plain text")] {
        let (item, _) = after(&type_in(row, 0, value), row, 0);
        assert_eq!(item, format!("plain: {value}"));
    }
    assert_eq!(after(&type_in(0, 0, "12"), 0, 0).0, "plain: Number(12.0)");
}

#[test]
fn a_replace_keeps_the_formats_of_the_rest() {
    let options = Options::default();
    let wb = ViewWorkbook::from_bytes(book()).unwrap();
    let ask = ReplaceAsk {
        sheet: "Data",
        find: "red",
        with: "Green",
        options: &options,
        cell: None,
    };
    let plan = plan_replace(&wb, &ask, Locale::EnUs).unwrap();
    let (item, _) = after(&plan.ops, 0, 0);
    // Both matches: the bold one stays bold, the other one plain.
    assert!(
        item.contains("<b/>") && item.contains(">Green</t>"),
        "{item}"
    );
    assert!(item.contains("> apple, Green pear</t>"), "{item}");
}

#[test]
fn a_copy_takes_the_formats_along_and_adds_no_string() {
    let wb = ViewWorkbook::from_bytes(book()).unwrap();
    let cell = |value: &str| PasteCell {
        row: 4,
        col: 2,
        value: value.into(),
        raw: None,
        style: None,
        style_from: Some("Data!A1".into()),
        from: None,
        numbers: None,
    };
    let paste = |value: &str, values_only: bool| {
        let cells = [cell(value)];
        let p = Paste::new("Data", &cells, Locale::EnUs).with_values_only(values_only);
        after(&plan_paste(&wb, &p).unwrap().ops, 4, 2)
    };
    let (item, strings) = paste("Red apple, red pear", false);
    assert!(item.contains("<b/>"), "{item}");
    assert_eq!(strings, 2);
    // Values only; and a file that has another text there by now.
    assert_eq!(
        paste("Red apple, red pear", true).0,
        "plain: Red apple, red pear"
    );
    assert_eq!(paste("Red apple", false).0, "plain: Red apple");
}
