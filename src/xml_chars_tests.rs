//! Every way text gets into a file, with a character XML cannot hold in the middle of a word:
//! the written parts hold none, parse, and keep the rest of the text.

use serde_json::{json, Value};

use super::{allowed, clean, lines, lines_at, sheet_text};
use crate::docx::test_support as word;
use crate::pptx::test_support as deck;
use crate::verifier::wellformed::{self, is_xml_part};
use crate::verifier::xml::{self, El};
use crate::xlsx::test_support as book;

/// Text as a paste may bring it.
const DIRTY: &str = "Do\u{1}anh \u{fffe}t\u{2}hu\u{ffff}";
const CLEAN: &str = "Doanh thu";

/// A strict reader that is not ours reads every XML part of the package, and so does the check of
/// the gates.
pub(super) fn sound(package: &[u8]) {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).unwrap();
        let name = f.name().unwrap().to_string();
        let mut data = Vec::new();
        std::io::Read::read_to_end(&mut f, &mut data).unwrap();
        if name.ends_with(".xlsx") {
            sound(&data);
        }
        if !is_xml_part(&name) {
            continue;
        }
        let text = String::from_utf8(data).unwrap();
        if let Err(e) = roxmltree::Document::parse(&text) {
            panic!("{name}: {e}");
        }
        wellformed::check(text.as_bytes()).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

/// The reader [`sound`] trusts does refuse such a character, as it is and by its number.
#[test]
fn the_strict_reader_sees_them() {
    for bad in [
        "<a>\u{1}</a>",
        "<a>&#1;</a>",
        "<a b='\u{fffe}'/>",
        "<a b='&#xFFFF;'/>",
    ] {
        assert!(roxmltree::Document::parse(bad).is_err(), "{bad:?}");
        assert!(wellformed::check(bad.as_bytes()).is_err(), "{bad:?}");
    }
}

#[test]
fn only_what_xml_cannot_hold_is_left_out() {
    let kept = "a\tb\nc d \u{7f}\u{85}\u{fffd}\u{1f600}\u{200b} é";
    assert!(matches!(clean(kept), std::borrow::Cow::Borrowed(t) if t == kept));
    assert!(matches!(sheet_text(kept), std::borrow::Cow::Borrowed(t) if t == kept));
    assert_eq!(clean(DIRTY), CLEAN);
    assert_eq!(
        sheet_text("a\u{1}b\u{1f}\u{ffff}"),
        "a_x0001_b_x001F__xFFFF_"
    );
    // XML can hold a carriage return, but a cell loses it unless it is written so.
    assert_eq!(clean("a\r\nb"), "a\r\nb");
    assert_eq!(sheet_text("a\r\nb"), "a_x000D_\nb");
    for c in (0..0x20u32).chain([0xfffe, 0xffff]) {
        let c = char::from_u32(c).unwrap();
        assert_eq!(allowed(c), matches!(c, '\t' | '\n' | '\r'), "{c:?}");
    }
}

/// The page cleans what it sends with the same list (`writableText`), so its text and its places
/// in it are those of the file.
#[test]
fn the_page_leaves_out_the_same() {
    let list: Value =
        serde_json::from_str(include_str!("../tests/fixtures/typed_text_cases.json")).unwrap();
    let mut seen = Vec::new();
    for case in list["cases"].as_array().unwrap() {
        let units = |key: &str, line_break: u16| -> Vec<u16> {
            let hex = case[key].as_str().unwrap().split_whitespace();
            hex.map(|u| match u {
                "br" => line_break,
                u => u16::from_str_radix(u, 16).unwrap(),
            })
            .collect()
        };
        let kept = |line_break| String::from_utf16(&units("kept", line_break)).unwrap();
        let sent = units("text", 0);
        let json: String = sent.iter().map(|u| format!("\\u{u:04x}")).collect();
        let arrived = serde_json::from_str::<String>(&format!("\"{json}\""));
        let Ok(text) = String::from_utf16(&sent) else {
            // Half an emoji: the whole command is refused, so the page has to leave it out.
            assert!(arrived.is_err(), "{case}");
            assert_eq!(lines(&kept(0xA)), kept(0xA), "{case}");
            continue;
        };
        assert_eq!(arrived.unwrap(), text, "{case}");
        assert_eq!(lines(&text), kept(0xA), "{case}");
        assert_eq!(clean(&text), kept(0x20), "{case}");
        let slide = crate::pptx::para_edit::check_text(&text).unwrap();
        assert_eq!(slide, kept(0xB).replace('\r', "\n"), "{case}");

        // The page counts UTF-16 units, the engine characters.
        let place = |i: usize, units: &[u16]| {
            let at = case["caret"][i].as_u64().unwrap() as usize;
            String::from_utf16(&units[..at]).unwrap().chars().count()
        };
        let after = place(1, &units("kept", 0xA));
        assert_eq!(lines_at(&text, place(0, &sent)), after, "{case}");
        seen.extend(text.chars());
    }
    for c in (0..0x20u32).chain([0xfffe, 0xffff]) {
        let c = char::from_u32(c).unwrap();
        assert!(seen.contains(&c), "{c:?} is not in the list");
    }
}

/// The breaks of other programs keep two words apart.
#[test]
fn a_break_becomes_a_line_or_a_space() {
    let text = "Doanh thu\u{b}Quý 1\u{c}\u{1}Quý 2";
    assert_eq!(clean(text), "Doanh thu Quý 1 Quý 2");
    assert_eq!(lines(text), "Doanh thu\nQuý 1\nQuý 2");
    // Before and after the character that goes.
    assert_eq!(
        [9, 10, 16, 17].map(|at| lines_at(text, at)),
        [9, 10, 16, 16]
    );
    assert_eq!(lines_at("ab", 9), 9);
}

#[test]
fn half_a_character_is_refused_before_it_gets_here() {
    // The page sends its text as JSON, where a lone surrogate is an escape.
    for half in [r#""a\ud83d""#, r#""a\ude00b""#] {
        assert!(serde_json::from_str::<String>(half).is_err());
        assert!(serde_json::from_str::<Value>(half).is_err());
    }
}

#[test]
fn the_writer_leaves_them_out_of_text_and_attributes() {
    let root = El::new("a")
        .with_attr("b", "x\u{1}y\n\t\r\u{fffe}")
        .with_text("p\u{0}q\n\t\r\u{ffff}<");
    let mut out = String::new();
    xml::write_el(&root, &mut out);
    assert_eq!(out, "<a b=\"xy&#10;&#9;&#13;\">pq\n\t\r&lt;</a>");
}

#[test]
fn a_cell_keeps_them_in_the_way_of_the_format() {
    let ops = json!([{ "op": "set_cells", "sheet": "Data", "cells": [
        { "ref": "A2", "value": DIRTY },
        { "ref": "B2", "formula": "=\"x\u{1}y\"&A3" }
    ] }]);
    let (out, _) = book::run(&book::small_book(), ops.clone());
    sound(&out.bytes);
    let sst = book::part_text(&out.bytes, "xl/sharedStrings.xml");
    assert!(
        sst.contains("Do_x0001_anh _xFFFE_t_x0002_hu_xFFFF_"),
        "{sst}"
    );
    let m = book::model(&out.bytes);
    assert_eq!(book::formula(&m, "Data", "B2"), "\"xy\"&A3");
    // A reader, and so the page, has the text as it was typed.
    let wb = crate::xlsx::read::Workbook::from_bytes(out.bytes).unwrap();
    let s = wb
        .sheet("Data", crate::xlsx::read::Formulas::Cached)
        .unwrap();
    let c = s.cell(1, 0).unwrap();
    assert!(matches!(&c.value, crate::xlsx::read::Value::Text(t) if *t == DIRTY));

    // The splice into the sheet's text writes the same, and its gate takes it. (It leaves a sheet
    // that another one reads to the engine, so not the book above.)
    let input = crate::xlsx::cell_patch::tests::long_book(3, &Default::default());
    let (out, _) = book::run(&input, ops.clone());
    let sst = book::part_text(&out.bytes, "xl/sharedStrings.xml");
    assert!(sst.contains("Do_x0001_anh _xFFFE_t"), "{sst}");
    let ops = crate::xlsx::ops::parse_ops(&ops).unwrap();
    let fast = crate::xlsx::cell_patch::edit_cells_fast(&input, &ops)
        .unwrap()
        .expect("the splice takes this batch");
    sound(&fast.bytes);
    assert_eq!(book::part_text(&fast.bytes, "xl/sharedStrings.xml"), sst);
    let gate = crate::gate_cells::verify_cell_patch(
        &input,
        &fast.bytes,
        &fast.patch.part,
        &fast.patch.orig_xml,
        &fast.patch.xml,
        &ops,
        &fast.patch.recalculated,
    );
    assert!(gate.ok, "{:?}", gate.problems);
}

#[test]
fn notes_links_and_charts_of_a_sheet() {
    let (out, _) = book::run(
        &book::small_book(),
        json!([
            { "op": "set_comment", "sheet": "Data", "cell": "B3", "text": DIRTY, "author": "L\u{1}an" },
            { "op": "set_hyperlink", "sheet": "Data", "cell": "A2", "url": "https://example.org/a", "tooltip": DIRTY },
            { "op": "add_chart", "sheet": "Data", "title": DIRTY, "anchor": "J2", "series": [{ "name": DIRTY, "values": "Data!$B$2:$B$5" }] }
        ]),
    );
    let (out, _) = book::run(
        &out.bytes,
        json!([{ "op": "reply_comment", "sheet": "Data", "cell": "B3", "text": DIRTY, "at": "2026-12-10T09:00:00.00" }]),
    );
    sound(&out.bytes);
    let all: String = book::parts(&out.bytes)
        .iter()
        .filter(|(name, _)| is_xml_part(name))
        .map(|(_, data)| String::from_utf8_lossy(data).into_owned())
        .collect();
    for want in [
        format!("tooltip=\"{CLEAN}\""),
        format!("<a:t>{CLEAN}</a:t>"),
        format!("<c:v>{CLEAN}</c:v>"),
        "<author>Lan</author>".to_string(),
    ] {
        assert!(all.contains(&want), "{want}");
    }
    let nothing =
        json!([{ "op": "reply_comment", "sheet": "Data", "cell": "B3", "text": "\u{1}" }]);
    assert!(book::try_run(&out.bytes, nothing).is_err());
}

/// The name is cleaned before anything uses it, so every part names the sheet the same way.
#[test]
fn a_sheet_name_is_cleaned_before_it_is_used() {
    let (new, renamed) = ("Qu\u{1}ý\u{b}1", "Kh\u{fffe}ối");
    let ops = json!([
        { "op": "rename_sheet", "from": "Sheet1", "to": renamed },
        { "op": "add_sheet", "name": new },
        { "op": "set_cells", "sheet": new, "cells": [{ "ref": "A1", "formula": "=SUM('Khối'!A1:A3)" }] },
        { "op": "copy_sheet", "from": renamed, "name": "B\u{2}ản" }
    ]);
    let (out, _) = book::run(&book::tabs_book(), ops.clone());
    sound(&out.bytes);
    let m = book::model(&out.bytes);
    let names: Vec<&str> = m.sheets.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Khối", "Sheet2", "Sheet3", "Quý 1", "Bản"]);
    let wb = crate::xlsx::read::Workbook::from_bytes(out.bytes.clone()).unwrap();
    let s = wb
        .sheet("Quý 1", crate::xlsx::read::Formulas::Cached)
        .unwrap();
    let sum = &s.cell(0, 0).unwrap().value;
    assert!(
        matches!(sum, crate::xlsx::read::Value::Number(n) if *n == 60.0),
        "{sum:?}"
    );
    assert!(book::formula(&m, "Sheet2", "A1").contains("Khối"));
    // Where the write is said to land, too.
    let ops = crate::xlsx::ops::parse_ops(&ops).unwrap();
    let said = format!("{:?}", crate::activity::intent_xlsx(&ops));
    assert!(said.contains("Quý 1") && !said.contains("\\u{"), "{said}");

    // Not parsed from JSON: an app builds the operations itself.
    let ops = [crate::xlsx::ops::Op::AddSheet { name: new.into() }];
    let out = crate::edit::edit_xlsx_bytes(&book::tabs_book(), &ops).unwrap();
    assert!(book::part_text(&out.bytes, "xl/workbook.xml").contains("\"Quý 1\""));

    // What is left is a name like any other: taken, or none.
    for name in ["Sheet\u{1}2", "\u{1}"] {
        let add = json!([{ "op": "add_sheet", "name": name }]);
        assert!(book::try_run(&book::tabs_book(), add).is_err());
    }
}

#[test]
fn an_ods_cell_leaves_them_out() {
    let input = crate::ods::test_writer::sample_book();
    let ops: Vec<crate::xlsx::ops::Op> = serde_json::from_value(json!([
        { "op": "set_cells", "sheet": "Sổ", "cells": [
            { "cell": "A1", "value": DIRTY },
            { "cell": "B1", "value": "a \u{fffe} b" },
            { "cell": "C3", "value": "\u{1}" }
        ] }
    ]))
    .unwrap();
    let out = crate::edit::edit_ods_bytes(&input, &ops).unwrap_or_else(|e| panic!("{e}"));
    sound(&out.bytes);
    let content = book::part_text(&out.bytes, "content.xml");
    assert!(content.contains(CLEAN), "{content}");
}

#[cfg(feature = "legacy")]
#[test]
fn an_xls_cell_keeps_them() {
    let input = crate::xls::test_writer::sample_book();
    let ops: Vec<crate::xlsx::ops::Op> = serde_json::from_value(
        json!([{ "op": "set_cells", "sheet": "Sổ", "cells": [{ "ref": "A3", "value": DIRTY }] }]),
    )
    .unwrap();
    let out = crate::edit::edit_xls_bytes(&input, &ops).unwrap_or_else(|e| panic!("{e}"));
    let twin = crate::xls::convert(&out.bytes).unwrap().xlsx;
    sound(&twin);
    let sst = book::part_text(&twin, "xl/sharedStrings.xml");
    assert!(sst.contains("Do_x0001_anh "), "{sst}");
}

#[test]
fn paragraphs_cells_headers_and_links_of_a_document() {
    let input = word::mini(
        r#"<w:p><w:r><w:t>One</w:t></w:r></w:p><w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:tcPr/><w:p><w:r><w:t>Cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p><w:r><w:t>Two</w:t></w:r></w:p>"#,
    );
    let out = word::run(
        &input,
        json!([
            { "op": "set_text", "block": 1, "text": DIRTY },
            { "op": "set_cell", "table": 1, "row": 1, "col": 1, "text": DIRTY },
            { "op": "replace_text", "find": "Two", "replace": DIRTY },
            { "op": "set_header", "text": DIRTY },
            { "op": "insert_blocks", "blocks": [{ "runs": [{ "text": DIRTY, "link": "https://example.org/a" }] }] }
        ]),
    );
    sound(&out.bytes);
    let body = word::part_text(&out.bytes, "word/document.xml");
    assert_eq!(body.matches(CLEAN).count(), 4, "{body}");
    let header = word::parts(&out.bytes)
        .into_iter()
        .any(|(n, d)| n.contains("header") && String::from_utf8_lossy(&d).contains(CLEAN));
    assert!(header);
}

#[test]
fn a_comment_of_a_document() {
    use crate::docx::owner_comment::{add_comment, Byline};
    use crate::docx::owner_format::Span;
    let input = word::mini("<w:p><w:r><w:t>Hello world</w:t></w:r></w:p>");
    let at = Span {
        from: 0,
        from_text: "Hello world".into(),
        from_offset: 0,
        to: 0,
        to_text: "Hello world".into(),
        to_offset: 5,
    };
    let by = Byline {
        author: "An",
        date: "2026-12-23T10:00:00Z",
    };
    let out = add_comment(&input, &at, DIRTY, &by).unwrap();
    sound(&out.edited.bytes);
    let comments = word::part_text(&out.edited.bytes, "word/comments.xml");
    assert!(comments.contains(CLEAN), "{comments}");
    assert!(add_comment(&input, &at, "\u{1}", &by).is_err());
}

#[test]
fn a_new_document_and_its_properties() {
    let source = format!("# {DIRTY}\n\n[{DIRTY}](https://example.org/a)\n");
    let out = crate::markdown::markdown_docx(&source, &Default::default()).unwrap();
    sound(&out);
    let out = crate::core_props::stamp_author(&out, "L\u{1}an")
        .unwrap()
        .expect("changed");
    sound(&out);
    assert!(word::part_text(&out, "docProps/core.xml").contains(">Lan</"));
}

#[test]
fn slides_tables_and_notes_of_a_deck() {
    let out = deck::run(
        &deck::fixture("deck_filled.pptx"),
        json!([
            { "op": "set_text", "slide": 1, "placeholder": "title", "text": DIRTY },
            { "op": "set_notes", "slide": 1, "text": format!("{DIRTY}\nsecond") },
            { "op": "add_table", "slide": 2, "rows": [[DIRTY, "b"]], "x": 100, "y": 400, "cx": 400, "cy": 200 }
        ]),
    );
    sound(&out.bytes);
    let holding: Vec<String> = deck::parts(&out.bytes)
        .into_iter()
        .filter(|(_, d)| String::from_utf8_lossy(d).contains(CLEAN))
        .map(|(n, _)| n)
        .collect();
    assert!(holding.iter().any(|n| n.starts_with("ppt/notesSlides/")));
    let slides = holding.iter().filter(|n| n.starts_with("ppt/slides/"));
    assert_eq!(slides.count(), 2, "{holding:?}");
}

/// Typed notes are compared with those of the file: a character that is left out is no change of
/// the text around it, and a page break is a line break.
#[test]
fn notes_typed_over_notes() {
    let notes = |file: &[u8], text: &str| {
        let ops = json!([{ "op": "set_notes", "slide": 1, "text": text }]);
        deck::run(file, ops).bytes
    };
    let file = notes(&deck::fixture("deck_filled.pptx"), "One two");
    let out = notes(&file, "One\u{1} two\u{c}three");
    sound(&out);
    let holds = |s: &str| {
        deck::parts(&out).into_iter().any(|(n, d)| {
            n.starts_with("ppt/notesSlides/") && String::from_utf8_lossy(&d).contains(s)
        })
    };
    assert!(holds(">One two<"));
    assert!(holds("<a:br"));
    assert!(holds(">three<"));
}

/// The chart's part and its workbook have to say the same, or the gate refuses the write.
#[test]
fn charts_of_a_deck() {
    let out = deck::run(
        &deck::fixture("deck_filled.pptx"),
        json!([
            { "op": "set_chart_data", "slide": 4, "categories": [DIRTY, "Q2"], "series": [{ "name": DIRTY, "values": [1, 2] }], "remove_other_series": true, "title": DIRTY },
            { "op": "add_chart", "slide": 2, "title": DIRTY, "categories": [DIRTY, "y"], "series": [{ "name": DIRTY, "values": [1, 2] }], "x": 600, "y": 100, "cx": 400, "cy": 300 }
        ]),
    );
    sound(&out.bytes);
}

/// Text pasted from another program keeps its lines apart, whatever it lands in.
#[test]
fn two_words_never_run_together() {
    let text = "Doanh thu\u{b}Quý 1";
    let out = deck::run(
        &deck::fixture("deck_filled.pptx"),
        json!([{ "op": "set_text", "slide": 1, "placeholder": "title", "text": text }]),
    );
    sound(&out.bytes);
    let slide = deck::part_text(&out.bytes, "ppt/slides/slide1.xml");
    let (a, b) = (slide.find("Doanh thu<"), slide.find(">Quý 1<"));
    let (a, b) = (a.expect("first line"), b.expect("second line"));
    assert!(slide[a..b].contains("<a:br"), "{}", &slide[a..b]);

    let input = word::mini("<w:p><w:r><w:t>One</w:t></w:r></w:p>");
    let out = word::run(
        &input,
        json!([{ "op": "set_text", "block": 1, "text": text }]),
    );
    sound(&out.bytes);
    let body = word::part_text(&out.bytes, "word/document.xml");
    assert!(!body.contains("thuQuý"), "{body}");

    let input = crate::ods::test_writer::sample_book();
    let ops = json!([{ "op": "set_cells", "sheet": "Data", "cells": [
        { "cell": "A1", "value": text }, { "cell": "A2", "value": "a\r\nb" }
    ] }]);
    let ops = crate::xlsx::ops::parse_ops(&ops).unwrap();
    let out = crate::edit::edit_ods_bytes(&input, &ops).unwrap_or_else(|e| panic!("{e}"));
    sound(&out.bytes);
    let content = book::part_text(&out.bytes, "content.xml");
    assert!(
        content.contains("<text:p>Doanh thu</text:p><text:p>Quý 1</text:p>"),
        "{content}"
    );
}

/// A cell copied with its Windows line end shows the same as the one it came from.
#[test]
fn a_carriage_return_stays_in_a_cell() {
    let cells = json!([{ "ref": "A2", "value": "a\r\nb" }]);
    let ops = json!([{ "op": "set_cells", "sheet": "Data", "cells": cells }]);
    let (out, _) = book::run(&book::small_book(), ops);
    sound(&out.bytes);
    let sst = book::part_text(&out.bytes, "xl/sharedStrings.xml");
    assert!(sst.contains("a_x000D_\nb"), "{sst}");
    let wb = crate::xlsx::read::Workbook::from_bytes(out.bytes).unwrap();
    let s = wb
        .sheet("Data", crate::xlsx::read::Formulas::Cached)
        .unwrap();
    let c = s.cell(1, 0).unwrap();
    assert!(matches!(&c.value, crate::xlsx::read::Value::Text(t) if *t == "a\r\nb"));
}

/// An address loses the character and stays an address.
#[test]
fn a_link_address() {
    let url = "https://example.org/\u{1}a\u{fffe}\u{b}b";
    assert_eq!(
        crate::docx::media::check_url(url).unwrap(),
        "https://example.org/ab"
    );
    let ops = json!([{ "op": "set_hyperlink", "sheet": "Data", "cell": "A2", "url": url }]);
    let (out, _) = book::run(&book::small_book(), ops);
    sound(&out.bytes);
    let rels = book::part_text(&out.bytes, "xl/worksheets/_rels/sheet1.xml.rels");
    assert!(rels.contains("\"https://example.org/ab\""), "{rels}");
}

/// What the editors of a page send: the text comes back as it was written, and the caret and the
/// place of a split count in that text.
#[test]
fn text_typed_in_a_paragraph() {
    use crate::docx::{owner_paste, para_edit, para_replace, para_split};
    let input = word::mini("<w:p><w:r><w:t>One two</w:t></w:r></w:p>");
    let gate = |e: &crate::edit_docx::DocEdited| {
        let g = crate::gate_docx::verify_docx_edit(&input, &e.bytes, &e.scope, None);
        assert!(g.ok, "{:?}", g.problems);
        sound(&e.bytes);
        word::part_text(&e.bytes, "word/document.xml")
    };

    let typed = "One\u{1} new\u{fffe} two";
    let e = para_edit::edit_paragraph_text_at(&input, 0, "One two", typed, Some(9)).unwrap();
    assert_eq!(
        (e.previous.as_str(), e.text.as_str()),
        ("One two", "One new two")
    );
    gate(&e.edited);
    // The next keys, from a page that kept what it sent.
    let next = format!("{typed}!");
    let e = para_edit::edit_paragraph_text_at(&e.edited.bytes, 0, typed, &next, None).unwrap();
    assert_eq!(
        (e.previous.as_str(), e.text.as_str()),
        ("One new two", "One new two!")
    );
    // Undo and redo with the texts that came back.
    let u = para_edit::edit_paragraph_text(&e.edited.bytes, 0, &e.text, &e.previous).unwrap();
    assert_eq!(u.text, "One new two");
    let r = para_edit::edit_paragraph_text(&u.edited.bytes, 0, &u.text, &u.previous).unwrap();
    assert_eq!(r.text, "One new two!");

    let e = para_edit::edit_paragraph_text(&input, 0, "One two", "One\u{b}two").unwrap();
    assert_eq!(e.text, "One\ntwo");
    assert!(gate(&e.edited).contains("<w:br/>"));

    let s = para_split::split_paragraph_typed(&input, 0, "One two", typed, Some(9), 9).unwrap();
    assert_eq!((s.first.as_str(), s.second.as_str()), ("One new", " two"));
    gate(&s.edited);

    let find = [para_replace::ParaMatches {
        index: 0,
        expected: "One two".into(),
        ranges: vec![(0, 3), (4, 7)],
    }];
    let (e, _) = para_replace::replace_matches(&input, &find, "a\u{1}b\u{b}c").unwrap();
    let body = gate(&e.expect("replaced"));
    assert_eq!(body.matches("ab c").count(), 2, "{body}");

    let at = crate::docx::owner_format::Span {
        from: 0,
        from_text: "One two".into(),
        from_offset: 3,
        to: 0,
        to_text: "One two".into(),
        to_offset: 3,
    };
    let line = |text: &str| {
        vec![owner_paste::PasteRun {
            text: text.into(),
            bold: true,
            ..Default::default()
        }]
    };
    let pasted = [line("\u{1}x\u{ffff}"), line("y\u{2}")];
    let e = owner_paste::paste_paragraphs(&input, &at, &pasted).unwrap();
    let body = gate(&e.edited);
    assert!(body.contains(">x<") && body.contains(">y<"), "{body}");
}

#[test]
fn text_typed_on_a_slide() {
    use crate::pptx::{new_text, para_edit};
    let input = deck::fixture("deck_filled.pptx");
    let spec = new_text::NewTextShape::TextBox {
        x: 1_000_000,
        y: 1_000_000,
        cx: 3_000_000,
        cy: 600_000,
    };
    let made = new_text::create_text_shape(&input, 1, &spec, DIRTY).unwrap();
    assert_eq!(made.text, CLEAN);
    sound(&made.bytes);
    let typed = "a\u{c}b\u{1}\u{fffe}c";
    let e = para_edit::edit_paragraph_text(&made.bytes, 1, made.shape_id, 0, typed).unwrap();
    assert_eq!((e.previous.as_str(), e.text.as_str()), (CLEAN, "a\u{b}bc"));
    sound(&e.bytes);
}

/// The gates refuse a file a writer that does not ask the rule would make.
#[test]
fn the_gates_refuse_a_part_that_got_one() {
    let input = book::small_book();
    let ops =
        json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "A3", "value": "new" }] }]);
    let (out, _) = book::run(&input, ops);
    for bad in ["n\u{1}ew", "n&#1;ew"] {
        let bad = with(&out.bytes, "xl/sharedStrings.xml", "new", bad);
        let gate = crate::gate::verify_xlsx_edit(&input, &bad, &out.scope);
        assert!(!gate.ok);
    }
    let input = word::mini("<w:p><w:r><w:t>One</w:t></w:r></w:p>");
    let out = word::run(
        &input,
        json!([{ "op": "set_text", "block": 1, "text": "Uno" }]),
    );
    let bad = with(&out.bytes, "word/document.xml", "Uno", "U\u{1}no");
    let gate = crate::gate_docx::verify_docx_edit(&input, &bad, &out.scope, None);
    assert!(!gate.ok);
    let input = deck::fixture("deck_filled.pptx");
    let ops = json!([{ "op": "set_text", "slide": 1, "placeholder": "title", "text": "Uno" }]);
    let out = deck::run(&input, ops);
    let bad = with(&out.bytes, "ppt/slides/slide1.xml", "Uno", "U&#x1;no");
    assert!(!crate::gate_pptx::verify_pptx_edit(&input, &bad, &out.scope).ok);
}

/// `package` with `from` replaced by `to` in one part.
pub(super) fn with(package: &[u8], part: &str, from: &str, to: &str) -> Vec<u8> {
    use std::io::Write;
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut buf);
    let o = zip::write::SimpleFileOptions::default();
    for (name, data) in book::parts(package) {
        z.start_file(name.as_str(), o).unwrap();
        if name == part {
            let text = String::from_utf8(data).unwrap();
            assert!(text.contains(from), "{text}");
            z.write_all(text.replacen(from, to, 1).as_bytes()).unwrap();
        } else {
            z.write_all(&data).unwrap();
        }
    }
    z.finish().unwrap();
    buf.into_inner()
}
