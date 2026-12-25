//! Files that hold a character XML cannot hold already, in several parts, as other programs left
//! them: every format opens, shows its text, and can be edited and saved. A part the edit does not
//! touch keeps its bytes, the character included.

use serde_json::{json, Value};

use super::tests::with;
use crate::docx::test_support as word;
use crate::pptx::test_support as deck;
use crate::text::FontLibrary;
use crate::xlsx::cell_patch::tests::long_book;
use crate::xlsx::ops::parse_ops;
use crate::xlsx::read::{Formulas, Workbook};
use crate::xlsx::test_support as book;

fn set(sheet: &str, cell: &str, value: &str) -> Value {
    json!([{ "op": "set_cells", "sheet": sheet, "cells": [{ "ref": cell, "value": value }] }])
}

/// The text of a cell as a reader has it, without the character in question.
fn shown(xlsx: &[u8], sheet: &str, row: u32, col: u32) -> String {
    let wb = Workbook::from_bytes(xlsx.to_vec()).unwrap();
    let s = wb.sheet(sheet, Formulas::Cached).unwrap();
    let cell = s.cell(row, col).expect("cell");
    let crate::xlsx::read::Value::Text(text) = &cell.value else {
        panic!("no text");
    };
    text.replace('\u{1}', "")
}

#[test]
fn an_xlsx() {
    let app = "docProps/app.xml";
    let bad = with(
        &book::small_book(),
        "xl/sharedStrings.xml",
        "Item 1",
        "It\u{1}em 1",
    );
    let bad = with(&bad, app, "Microsoft Excel", "Micro\u{1}soft Excel");
    assert_eq!(shown(&bad, "Data", 1, 0), "Item 1");

    let ops = set("Data", "A3", "new");
    let (out, _) = book::run(&bad, ops.clone());
    let changed = book::changed_parts(&bad, &out.bytes);
    assert!(!changed.contains(&app.to_string()), "{changed:?}");
    assert_eq!(shown(&out.bytes, "Data", 1, 0), "Item 1");
    assert_eq!(shown(&out.bytes, "Data", 2, 0), "new");

    // The splice, which keeps the rest of the parts it writes too. (It leaves a sheet that
    // another one reads to the engine, so not the book above.)
    let good = long_book(3, &Default::default());
    let bad = with(&good, "xl/sharedStrings.xml", "KH-002", "KH\u{1}-002");
    assert_eq!(shown(&bad, "Data", 1, 1), "KH-002");
    let ops = parse_ops(&set("Data", "C3", "new")).unwrap();
    let fast = crate::xlsx::cell_patch::edit_cells_fast(&bad, &ops)
        .unwrap()
        .expect("the splice takes this batch");
    let gate = crate::gate_cells::verify_cell_patch(
        &bad,
        &fast.bytes,
        &fast.patch.part,
        &fast.patch.orig_xml,
        &fast.patch.xml,
        &ops,
        &fast.patch.recalculated,
    );
    assert!(gate.ok, "{:?}", gate.problems);
    assert!(crate::verifier::wellformed::check(&fast.patch.xml).is_ok());
    assert_eq!(shown(&fast.bytes, "Data", 1, 1), "KH-002");
    assert_eq!(shown(&fast.bytes, "Data", 2, 2), "new");
}

/// In the row that is written, and in the name of the sheet.
#[test]
fn an_xlsx_with_one_in_the_row_and_the_name() {
    let cells = json!([{ "ref": "A2", "value": "Item" }, { "ref": "F3", "value": "beside" }]);
    let ops = json!([{ "op": "set_cells", "sheet": "Sheet3", "cells": cells }]);
    let (made, _) = book::run(&book::tabs_book(), ops);
    let sst = "xl/sharedStrings.xml";
    let bad = with(&made.bytes, sst, "beside", "be\u{1}side");
    let bad = with(
        &bad,
        "xl/workbook.xml",
        "name=\"Sheet3\"",
        "name=\"She\u{1}et3\"",
    );
    let bad = with(&bad, "xl/workbook.xml", "Sheet3!", "'She\u{1}et3'!");
    let name = Workbook::from_bytes(bad.clone()).unwrap().sheet_names()[2].clone();
    // The name as a page has it from the file, and as someone types it.
    for sheet in [name.as_str(), "Sheet3"] {
        let (out, _) = book::run(&bad, set(sheet, "A3", "new"));
        let m = book::model(&out.bytes);
        assert_eq!(book::value(&m, "Sheet3", "A3"), "new");
        assert_eq!(book::value(&m, "Sheet3", "F3"), "beside");
    }
}

#[test]
fn an_ods() {
    use crate::ods::test_writer::{package, sample_book, styles};
    let style =
        r#"<style:style style:name="Kh" style:display-name="Kh" style:family="table-cell"/>"#;
    let good = sample_book();
    let entry =
        r#"<manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>"#;
    let manifest = book::part_text(&good, "META-INF/manifest.xml").replace(
        entry,
        &format!("{entry}{}", entry.replace("content.xml", "styles.xml")),
    );
    let mime = "application/vnd.oasis.opendocument.spreadsheet";
    let content = book::part_text(&good, "content.xml").replace("xin chào", "xin ch\u{1}ào");
    let styles = styles(&style.replace("name=\"Kh\" style:f", "name=\"K\u{1}h\" style:f"));
    let bad = package(&[
        ("mimetype", mime),
        ("META-INF/manifest.xml", &manifest),
        ("content.xml", &content),
        ("styles.xml", &styles),
    ]);
    let xlsx = |ods: &[u8]| {
        crate::ods::convert(ods)
            .unwrap_or_else(|e| panic!("{e}"))
            .xlsx
    };
    assert_eq!(shown(&xlsx(&bad), "Sổ", 0, 0), "xin chào");
    let ops = parse_ops(&set("Data", "A2", "mới")).unwrap();
    let out = crate::edit::edit_ods_bytes(&bad, &ops).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(book::part_text(&out.bytes, "styles.xml"), styles);
    assert_eq!(shown(&xlsx(&out.bytes), "Sổ", 0, 0), "xin chào");
    assert_eq!(shown(&xlsx(&out.bytes), "Data", 1, 0), "mới");
}

#[test]
fn a_docx() {
    let p = |t: &str| format!("<w:p><w:r><w:t>{t}</w:t></w:r></w:p>");
    let bad = word::mini_hf(
        &format!("{}{}", p("One"), p("T\u{1}wo")),
        &p("He\u{1}ad"),
        &p("Fo&#1;ot"),
    );
    let fonts = FontLibrary::bundled();
    let pages = crate::docx_layout::layout_docx(&bad, &fonts, &Default::default()).unwrap();
    assert_eq!(pages.pages.len(), 1);
    let out = word::run(
        &bad,
        json!([{ "op": "set_text", "block": 1, "text": "Uno" }]),
    );
    assert_eq!(word::changed(&bad, &out.bytes), ["word/document.xml"]);
    let body = word::part_text(&out.bytes, "word/document.xml");
    assert!(body.contains(">Uno<") && body.contains(">Two<"), "{body}");

    // The paragraph itself, with the text the page was given.
    let e = crate::docx::para_edit::edit_paragraph_text(&bad, 1, "Two", "Two!").unwrap();
    let g = crate::gate_docx::verify_docx_edit(&bad, &e.edited.bytes, &e.edited.scope, None);
    assert!(g.ok, "{:?}", g.problems);
    assert_eq!(e.text, "Two!");
}

#[test]
fn a_pptx() {
    let input = deck::fixture("deck_filled.pptx");
    let (one, two) = ("ppt/slides/slide1.xml", "ppt/slides/slide2.xml");
    let bad = with(&input, one, "the Board", "the Bo\u{1}ard");
    let bad = with(&bad, two, "Highlights", "High&#1;lights");
    let bad = with(
        &bad,
        "ppt/notesSlides/notesSlide1.xml",
        "headline",
        "head\u{1}line",
    );
    let fonts = FontLibrary::bundled();
    let laid = crate::pptx_layout::layout_pptx(&bad, &fonts, &Default::default()).unwrap();
    assert_eq!(laid.slides.len(), 4);
    let ops = json!([{ "op": "set_text", "slide": 1, "placeholder": "title", "text": "Uno" }]);
    let out = deck::run(&bad, ops);
    assert_eq!(deck::changed(&bad, &out.bytes), [one]);
    let slide = deck::part_text(&out.bytes, one);
    assert!(
        slide.contains(">Uno<") && slide.contains(">the Board<"),
        "{slide}"
    );
}

#[cfg(feature = "legacy")]
mod binary {
    use super::*;
    use crate::cfb::{Compound, Limits, Writer};
    use crate::xml_chars::tests::sound;

    /// `file` with the third letter of `word` (UTF-16) turned into U+0001 in one stream.
    fn struck(file: &[u8], stream: &str, word: &str) -> Vec<u8> {
        let source = Compound::open(file, &Limits::default()).unwrap();
        let mut data = source.stream(stream).unwrap();
        let word: Vec<u8> = word.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let at = data
            .windows(word.len())
            .position(|w| w == word)
            .expect("the word is in the stream");
        data[at + 4..at + 6].copy_from_slice(&[1, 0]);
        let mut w = Writer::copy_of(&source).unwrap();
        w.replace(stream, data);
        w.finish().unwrap()
    }

    #[test]
    fn an_xls() {
        use crate::xls::test_writer::{label_sst, number, sheet, sst, standard_globals, xls};
        let mut globals = standard_globals();
        globals.push(sst(&["T\u{1}ổng", "Gh\u{1}i"]));
        let bad = xls(
            &globals,
            &[
                sheet("Sổ", vec![label_sst(0, 0, 15, 0), number(0, 1, 15, 2.5)]),
                sheet("Data", vec![label_sst(0, 0, 15, 1)]),
            ],
        );
        let xlsx = |xls: &[u8]| {
            crate::xls::convert(xls)
                .unwrap_or_else(|e| panic!("{e}"))
                .xlsx
        };
        sound(&xlsx(&bad));
        assert_eq!(shown(&xlsx(&bad), "Sổ", 0, 0), "Tổng");
        let ops = parse_ops(&set("Sổ", "A3", "mới")).unwrap();
        let out = crate::edit::edit_xls_bytes(&bad, &ops).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(shown(&xlsx(&out.bytes), "Sổ", 0, 0), "Tổng");
        assert_eq!(shown(&xlsx(&out.bytes), "Sổ", 2, 0), "mới");
        assert_eq!(shown(&xlsx(&out.bytes), "Data", 0, 0), "Ghi");
    }

    #[test]
    fn an_xlsb() {
        use crate::xlsb::test_writer as tw;
        let bad = tw::package(
            &tw::workbook_part(&tw::sample_book()),
            &tw::styles_part(&tw::sample_styles()),
            Some(&tw::sst_part(&[
                "Do\u{1}anh thu",
                "Tổng cộng",
                "Gh\u{1}i chú",
            ])),
            &[
                tw::sheet_part(&tw::sample_sheet1()),
                tw::sheet_part(&tw::sample_sheet2()),
            ],
        );
        let xlsx = |b: &[u8]| {
            crate::xlsb::convert(b)
                .unwrap_or_else(|e| panic!("{e}"))
                .xlsx
        };
        sound(&xlsx(&bad));
        assert_eq!(shown(&xlsx(&bad), "Doanh thu", 0, 0), "Doanh thu");
        let ops = parse_ops(&set("Chi tiết", "A4", "mới")).unwrap();
        let out = crate::edit::edit_xlsb_bytes(&bad, &ops).unwrap_or_else(|e| panic!("{e}"));
        let changed = book::changed_parts(&bad, &out.bytes);
        let first = "xl/worksheets/sheet1.bin".to_string();
        assert!(!changed.contains(&first), "{changed:?}");
        assert_eq!(shown(&xlsx(&out.bytes), "Doanh thu", 0, 0), "Doanh thu");
        assert_eq!(shown(&xlsx(&out.bytes), "Chi tiết", 1, 0), "Ghi chú");
        assert_eq!(shown(&xlsx(&out.bytes), "Chi tiết", 3, 0), "mới");
    }

    #[test]
    fn a_doc() {
        use crate::doc::test_writer::{sample, Pieces};
        let bad = struck(&sample(Pieces::Unicode), "WordDocument", "Chi tiết");
        let bad = struck(&bad, "WordDocument", "Báo cáo quý");
        let docx = |doc: &[u8]| {
            crate::doc::convert(doc)
                .unwrap_or_else(|e| panic!("{e}"))
                .docx
        };
        sound(&docx(&bad));
        let fonts = FontLibrary::bundled();
        crate::docx_layout::layout_docx(&docx(&bad), &fonts, &Default::default()).unwrap();
        let ops = json!([{ "op": "set_text", "block": 3, "text": "Uno" }]);
        let apply = |twin: &[u8]| {
            let ops = crate::docx::ops::parse_ops(&ops)?;
            crate::edit_docx::edit_docx_bytes(twin, &ops, false, None, false)
        };
        let out = crate::edit_docx::edit_doc_with(&bad, apply, |_| {});
        let out = out.unwrap_or_else(|e| panic!("{e}"));
        let body = word::part_text(&docx(&out.bytes), "word/document.xml");
        assert!(
            body.contains("Uno") && body.contains("trong quý."),
            "{body}"
        );
        // The letter that was struck is gone, and a run ends where it was.
        assert!(!body.contains("Báo") && body.contains(">Bá<"), "{body}");
        assert!(body.contains("> cáo quý<"), "{body}");
    }

    #[test]
    fn a_ppt() {
        let input = crate::ppt::test_writer::sample(false);
        let bad = struck(&input, "PowerPoint Document", "Trang chủ");
        let pptx = |ppt: &[u8]| {
            crate::ppt::convert(ppt)
                .unwrap_or_else(|e| panic!("{e}"))
                .pptx
        };
        sound(&pptx(&bad));
        let fonts = FontLibrary::bundled();
        let deck = crate::pptx_layout::layout_pptx(&pptx(&bad), &fonts, &Default::default());
        assert_eq!(deck.unwrap().slides.len(), 3);
        let ops = json!([{ "op": "set_text", "slide": 1, "placeholder": "title", "text": "Uno" }]);
        let apply = |twin: &[u8]| {
            let ops = crate::pptx::ops::parse_ops(&ops)?;
            let e =
                crate::edit_pptx::edit_with(twin, &ops, &Default::default(), false, |_| Ok(()))?;
            Ok((e.bytes, e.scope))
        };
        let out = crate::edit_pptx::edit_ppt_with(&bad, apply, |_| {});
        let out = out.unwrap_or_else(|e| panic!("{e}"));
        let all: String = deck::parts(&pptx(&out.bytes))
            .into_iter()
            .filter(|(n, _)| n.starts_with("ppt/slides/slide"))
            .map(|(_, d)| String::from_utf8_lossy(&d).into_owned())
            .collect();
        assert!(all.contains("Uno") && all.contains("ng chủ"), "{all}");
    }
}
