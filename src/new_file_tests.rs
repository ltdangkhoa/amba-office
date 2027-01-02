use serde_json::json;

use super::*;
use crate::verifier::{checks::package_issues, package::read_all};

fn sound(bytes: &[u8]) {
    let parts = read_all(bytes).unwrap();
    assert_eq!(package_issues(&parts), Vec::<String>::new());
    for (name, part) in &parts {
        let text = String::from_utf8_lossy(part).to_lowercase();
        let own = text.replace("amba-office", "");
        let props = name.starts_with("docProps/") || name.starts_with("xl/");
        assert!(!props || !own.contains("amba"), "{name}");
    }
    assert!(String::from_utf8_lossy(&parts[APP]).contains(">amba-office</Application>"));
}

#[test]
fn a_new_workbook_is_edited() {
    use crate::xlsx::view::ViewWorkbook;
    let book = workbook("Thu & chi").unwrap();
    sound(&book);
    let ops = json!([{"op": "set_cells", "sheet": "Thu & chi", "cells": [
        {"ref": "A1", "value": "Tiền"}, {"ref": "A2", "value": 2}, {"ref": "A3", "formula": "=A2*21"}]},
        {"op": "set_format", "sheet": "Thu & chi", "range": "A1", "style": {"bold": true}}]);
    let ops = crate::xlsx::ops::parse_ops(&ops).unwrap();
    let edited = crate::edit::edit_xlsx_bytes(&book, &ops).unwrap();
    let gate = crate::gate::verify_xlsx_edit(&book, &edited.bytes, &edited.scope);
    assert!(gate.ok, "{:?}", gate.problems);
    let view = ViewWorkbook::from_bytes(edited.bytes).unwrap();
    assert_eq!(view.sheets()[0].name, "Thu & chi");
    let sheet = view.sheet("Thu & chi").unwrap();
    let total = sheet.scan_values(2..3, 0..1).next().unwrap().value;
    assert_eq!(total, crate::xlsx::view::CellValue::Number(42.0));

    assert!(workbook("a/b").is_err());
    assert!(workbook(&"x".repeat(32)).is_err());
}

#[test]
fn a_new_document_has_one_page_to_type_on() {
    use crate::docx_layout::{layout_docx, LayoutOptions};
    let doc = document().unwrap();
    sound(&doc);
    let types = &read_all(&doc).unwrap()["[Content_Types].xml"];
    assert!(!String::from_utf8_lossy(types).contains("template"));
    let fonts = crate::text::FontLibrary::bundled();
    let pages = layout_docx(&doc, &fonts, &LayoutOptions::default()).unwrap();
    assert_eq!(pages.pages.len(), 1);
}

#[test]
fn a_new_deck_has_a_title_slide() {
    use crate::pptx_layout::{layout_pptx, SlideOptions};
    let made = deck().unwrap();
    sound(&made);
    let types = &read_all(&made).unwrap()["[Content_Types].xml"];
    assert!(!String::from_utf8_lossy(types).contains("template"));
    let fonts = crate::text::FontLibrary::bundled();
    let slides = layout_pptx(&made, &fonts, &SlideOptions::default()).unwrap();
    assert_eq!(slides.slides.len(), 1);
    let slide = crate::pptx::test_support::part_text(&made, "ppt/slides/slide1.xml");
    assert!(slide.contains(r#"type="ctrTitle""#) && slide.contains(r#"type="subTitle""#));
}
