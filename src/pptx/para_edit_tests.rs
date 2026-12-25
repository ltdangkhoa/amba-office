//! Owner text edits on slides (P3b-A): diff to runs, formatting kept, Vietnamese graphemes,
//! deletion across runs, paragraph split, refusals, gate and XML well-formedness.

use serde_json::json;

use super::*;
use crate::edit_pptx::edit_pptx_bytes;
use crate::gate_pptx::verify_pptx_edit;
use crate::pptx::apply::Inputs;
use crate::pptx::ops::parse_ops;
use crate::pptx::test_support::{changed, part_text};

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;

/// A one-slide deck (slide 1, title and content) whose first shape's paragraphs are `paras`
/// (raw `a:p` XML); the shape's id and the deck bytes.
fn deck(paras: &str) -> (Vec<u8>, u32) {
    let template = crate::pptx::neutral::template_bytes().unwrap();
    let ops = parse_ops(
        &json!([{ "op": "add_slide", "layout": "Title and Content", "title": "T", "body": ["b"] }]),
    )
    .unwrap();
    let base = edit_pptx_bytes(&template, &ops, &Inputs::default(), true)
        .unwrap()
        .bytes;
    let mut d = Deck::open(base).unwrap();
    let part = d.slide(1).unwrap().part;
    let frag = crate::verifier::xml::parse(format!("<root {NS}>{paras}</root>").as_bytes())
        .unwrap()
        .root;
    let root = &mut d.doc(&part).unwrap().root;
    let tree = sp_tree_mut(root).unwrap();
    let sp = tree.els_mut().find(|e| e.local() == "sp").unwrap();
    let id = crate::pptx::shapes::shape_id(sp).unwrap();
    let tx = sp.child_mut("txBody").unwrap();
    tx.children
        .retain(|n| !matches!(n, Node::El(e) if e.local() == "p"));
    tx.children.extend(frag.children);
    d.touch(&part);
    (d.save().unwrap(), id)
}

fn run(rpr: &str, text: &str) -> String {
    format!(r#"<a:r><a:rPr lang="en-US"{rpr}/><a:t>{text}</a:t></a:r>"#)
}

fn para(runs: &[(&str, &str)]) -> String {
    let inner: String = runs.iter().map(|(p, t)| run(p, t)).collect();
    format!("<a:p>{inner}</a:p>")
}

const B: &str = r#" b="1""#;
const I: &str = r#" i="1""#;

/// Edits and checks the gate passes and only the slide part changed.
fn edit(input: &[u8], id: u32, para: usize, new: &str) -> ParaEdited {
    let done =
        edit_paragraph_text(input, 1, id, para, new).unwrap_or_else(|e| panic!("refused: {e:?}"));
    let g = verify_pptx_edit(input, &done.bytes, &done.scope);
    assert!(g.ok, "gate: {:?}", g.problems);
    assert_eq!(
        changed(input, &done.bytes),
        vec!["ppt/slides/slide1.xml".to_string()]
    );
    let xml = part_text(&done.bytes, "ppt/slides/slide1.xml");
    crate::verifier::xml::parse(xml.as_bytes()).expect("well-formed");
    done
}

fn refused(input: &[u8], id: u32, para: usize, new: &str) -> ParaRefusal {
    match edit_paragraph_text(input, 1, id, para, new) {
        Err(ParaError::Refused(r)) => r,
        Err(ParaError::Failed(m)) => panic!("failed instead of refused: {m}"),
        Ok(_) => panic!("edit was not refused"),
    }
}

/// Paragraph `n` of the shape as (a:rPr attribute string, text); breaks are ("br", "").
fn runs_of(bytes: &[u8], id: u32, n: usize) -> Vec<(String, String)> {
    let mut d = Deck::open(bytes.to_vec()).unwrap();
    let part = d.slide(1).unwrap().part;
    let root = &d.doc(&part).unwrap().root;
    let sp = sp_tree(root)
        .unwrap()
        .els()
        .find(|e| crate::pptx::shapes::shape_id(e) == Some(id))
        .unwrap();
    let p = sp
        .child("txBody")
        .unwrap()
        .els()
        .filter(|e| e.local() == "p")
        .nth(n)
        .unwrap();
    p.els()
        .filter(|e| matches!(e.local(), "r" | "br"))
        .map(|e| match e.local() {
            "br" => ("br".to_string(), String::new()),
            _ => {
                let props = e
                    .child("rPr")
                    .map(|r| {
                        r.attrs
                            .iter()
                            .filter(|(k, _)| k != "lang")
                            .map(|(k, v)| format!("{k}={v}"))
                            .collect::<Vec<_>>()
                            .join(",")
                    })
                    .unwrap_or_default();
                (props, e.child("t").unwrap().text())
            }
        })
        .collect()
}

fn count_paras(bytes: &[u8], id: u32) -> usize {
    let mut d = Deck::open(bytes.to_vec()).unwrap();
    let part = d.slide(1).unwrap().part;
    let root = &d.doc(&part).unwrap().root;
    let sp = sp_tree(root)
        .unwrap()
        .els()
        .find(|e| crate::pptx::shapes::shape_id(e) == Some(id))
        .unwrap();
    sp.child("txBody")
        .unwrap()
        .els()
        .filter(|e| e.local() == "p")
        .count()
}

fn r(props: &str, text: &str) -> (String, String) {
    (props.to_string(), text.to_string())
}

#[test]
fn plain_replace_keeps_the_run_and_its_properties() {
    let (input, id) = deck(&para(&[(B, "Doanh thu quý III")]));
    let done = edit(&input, id, 0, "Doanh thu quý IV");
    assert_eq!(done.previous, "Doanh thu quý III");
    assert_eq!(done.paragraphs, 1);
    assert_eq!(
        runs_of(&done.bytes, id, 0),
        vec![r("b=1", "Doanh thu quý IV")]
    );
    assert_eq!(
        paragraph_text(&done.bytes, 1, id, 0).unwrap(),
        "Doanh thu quý IV"
    );
}

#[test]
fn typed_text_inherits_the_run_at_the_caret_and_untouched_runs_stay() {
    let (input, id) = deck(&para(&[(B, "Bold "), (I, "italic")]));
    // Typing at the end of "Bold " inherits bold; the italic run is untouched.
    let done = edit(&input, id, 0, "Bold er italic");
    assert_eq!(
        runs_of(&done.bytes, id, 0),
        vec![r("b=1", "Bold er "), r("i=1", "italic")]
    );
    // Typing at the very start takes the first run's properties.
    let done = edit(&input, id, 0, ">Bold italic");
    assert_eq!(
        runs_of(&done.bytes, id, 0),
        vec![r("b=1", ">Bold "), r("i=1", "italic")]
    );
}

#[test]
fn vietnamese_edits_never_split_a_letter_with_its_marks() {
    // Decomposed (NFD) "Tiê\u{301}ng Việt": ê + combining acute is one grapheme.
    let nfd = "Tie\u{302}\u{301}ng Vie\u{323}\u{302}t";
    let (input, id) = deck(&para(&[(B, nfd)]));
    // Replacing ế by é differs after the shared "e" and "\u{302}"; the diff must back off to
    // the grapheme start so no combining mark is orphaned.
    let new = "Tie\u{302}\u{300}ng Vie\u{323}\u{302}t";
    let done = edit(&input, id, 0, new);
    assert_eq!(runs_of(&done.bytes, id, 0), vec![r("b=1", new)]);
    // NFC text: "Tiếng Việt" -> "Tiếng Việt Nam".
    let (input, id) = deck(&para(&[(B, "Tiếng Việt")]));
    let done = edit(&input, id, 0, "Tiếng Việt Nam");
    assert_eq!(
        runs_of(&done.bytes, id, 0),
        vec![r("b=1", "Tiếng Việt Nam")]
    );
    let done = edit(&input, id, 0, "Tiếng Việ");
    assert_eq!(runs_of(&done.bytes, id, 0), vec![r("b=1", "Tiếng Việ")]);
    let done = edit(&input, id, 0, "Tiếng Viết");
    assert_eq!(runs_of(&done.bytes, id, 0), vec![r("b=1", "Tiếng Viết")]);
}

#[test]
fn an_edit_spanning_two_runs_trims_both_and_drops_an_emptied_run() {
    let (input, id) = deck(&para(&[(B, "Hello "), (I, "big "), ("", "world")]));
    // "lo big wo" removed: the bold run keeps "Hel", the italic run is gone, "rld" stays plain.
    let done = edit(&input, id, 0, "Helrld");
    assert_eq!(
        runs_of(&done.bytes, id, 0),
        vec![r("b=1", "Hel"), r("", "rld")]
    );
    // Replacement across runs takes the first replaced character's run (italic here).
    let done = edit(&input, id, 0, "Hello XXrld");
    assert_eq!(
        runs_of(&done.bytes, id, 0),
        vec![r("b=1", "Hello "), r("i=1", "XX"), r("", "rld")]
    );
}

#[test]
fn a_newline_splits_the_paragraph_with_the_same_properties() {
    let xml = r#"<a:p><a:pPr lvl="1"><a:buChar char="-"/></a:pPr><a:r><a:rPr lang="en-US" b="1"/><a:t>Hello world</a:t></a:r><a:endParaRPr lang="en-US" sz="2000"/></a:p><a:p><a:r><a:rPr lang="en-US"/><a:t>second</a:t></a:r></a:p>"#;
    let (input, id) = deck(xml);
    let done = edit(&input, id, 0, "Hello\nworld");
    assert_eq!(done.paragraphs, 2);
    assert_eq!(count_paras(&done.bytes, id), 3);
    assert_eq!(runs_of(&done.bytes, id, 0), vec![r("b=1", "Hello")]);
    assert_eq!(runs_of(&done.bytes, id, 1), vec![r("b=1", "world")]);
    assert_eq!(runs_of(&done.bytes, id, 2), vec![r("", "second")]);
    let slide = part_text(&done.bytes, "ppt/slides/slide1.xml");
    assert_eq!(
        slide.matches(r#"<a:pPr lvl="1">"#).count(),
        2,
        "both halves keep pPr"
    );
    assert_eq!(
        slide.matches("endParaRPr").count(),
        2,
        "both halves keep endParaRPr"
    );
    // A break in the middle of a run's text, then joined back.
    let back = edit(&done.bytes, id, 0, "Hello world");
    assert_eq!(back.paragraphs, 1);
}

#[test]
fn line_breaks_read_and_write_as_vertical_tab() {
    let xml = r#"<a:p><a:r><a:rPr lang="en-US" b="1"/><a:t>Line one</a:t></a:r><a:br><a:rPr lang="en-US" b="1"/></a:br><a:r><a:rPr lang="en-US"/><a:t>two</a:t></a:r></a:p>"#;
    let (input, id) = deck(xml);
    assert_eq!(
        paragraph_text(&input, 1, id, 0).unwrap(),
        "Line one\u{b}two"
    );
    let done = edit(&input, id, 0, "Line one\u{b}two!");
    assert_eq!(
        runs_of(&done.bytes, id, 0),
        vec![r("b=1", "Line one"), r("br", ""), r("", "two!")]
    );
    let done = edit(&input, id, 0, "Line oneX\u{b}two");
    assert_eq!(runs_of(&done.bytes, id, 0)[0], r("b=1", "Line oneX"));
}

#[test]
fn an_empty_paragraph_takes_the_end_paragraph_properties() {
    let (input, id) = deck(r#"<a:p><a:endParaRPr lang="en-US" sz="3200" dirty="0"/></a:p>"#);
    let done = edit(&input, id, 0, "Mới");
    assert_eq!(runs_of(&done.bytes, id, 0), vec![r("sz=3200", "Mới")]);
    assert!(
        part_text(&done.bytes, "ppt/slides/slide1.xml").contains("endParaRPr"),
        "endParaRPr is kept"
    );
}

#[test]
fn refuses_cutting_a_field_math_and_unsupported_content() {
    let fld = r#"<a:p><a:r><a:rPr lang="vi-VN"/><a:t>Ngày: </a:t></a:r><a:fld id="{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}" type="datetime1"><a:rPr lang="vi-VN"/><a:t>20/11/2026</a:t></a:fld></a:p>"#;
    let (input, id) = deck(fld);
    assert_eq!(
        paragraph_text(&input, 1, id, 0).unwrap(),
        "Ngày: 20/11/2026"
    );
    assert_eq!(
        refused(&input, id, 0, "Ngày: 20/12/2026"),
        ParaRefusal::Field
    );
    assert_eq!(
        refused(&input, id, 0, "Ngày: 20/11/202"),
        ParaRefusal::Field
    );
    let math = r#"<a:p><a:r><a14:m xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"><m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"/></a14:m></a:r></a:p>"#;
    let (input, id) = deck(math);
    assert!(matches!(
        edit_paragraph_text(&input, 1, id, 0, "x"),
        Err(ParaError::Refused(
            ParaRefusal::Unsupported | ParaRefusal::Math
        ))
    ));
}

#[test]
fn refuses_frames_missing_targets_bad_text_and_no_change() {
    let (input, id) = deck(&para(&[("", "abc")]));
    assert_eq!(refused(&input, id, 0, "abc"), ParaRefusal::NoChange);
    assert_eq!(
        refused(&input, id, 0, "a\u{7}bc\u{ffff}"),
        ParaRefusal::NoChange
    );
    assert_eq!(
        refused(&input, id, 0, &"x".repeat(MAX_PARA_CHARS + 1)),
        ParaRefusal::BadText
    );
    assert_eq!(refused(&input, id, 5, "x"), ParaRefusal::NotFound);
    assert_eq!(refused(&input, 9999, 0, "x"), ParaRefusal::NotFound);
    assert!(matches!(
        edit_paragraph_text(&input, 7, id, 0, "x"),
        Err(ParaError::Refused(ParaRefusal::NotFound))
    ));
    assert!(matches!(
        edit_paragraph_text(&input, 0, id, 0, "x"),
        Err(ParaError::Refused(ParaRefusal::NotFound))
    ));

    // A table frame.
    let ops =
        parse_ops(&json!([{ "op": "add_table", "slide": 1, "rows": [["A", "B"], ["1", "2"]] }]))
            .unwrap();
    let with_table = edit_pptx_bytes(&input, &ops, &Inputs::default(), false)
        .unwrap()
        .bytes;
    let mut d = Deck::open(with_table.clone()).unwrap();
    let part = d.slide(1).unwrap().part;
    let root = &d.doc(&part).unwrap().root;
    let frame = sp_tree(root)
        .unwrap()
        .els()
        .find(|e| e.local() == "graphicFrame")
        .unwrap();
    let fid = crate::pptx::shapes::shape_id(frame).unwrap();
    assert_eq!(refused(&with_table, fid, 0, "x"), ParaRefusal::Frame);
}

#[test]
fn newlines_are_normalised_and_the_result_reports_the_paragraph_count() {
    let (input, id) = deck(&para(&[("", "a")]));
    let done = edit(&input, id, 0, "a\r\nb\rc");
    assert_eq!(done.text, "a\nb\nc");
    assert_eq!(done.paragraphs, 3);
    assert_eq!(count_paras(&done.bytes, id), 3);
}

/// One write with a letter at the start and one at the end: what lies between keeps its format.
#[test]
fn two_changes_in_one_write_keep_the_format_between_them() {
    let (input, id) = deck(&para(&[("", "Report "), (B, "2026"), ("", " Q3")]));
    let done = edit(&input, id, 0, "xReport 2026 Q3x");
    assert_eq!(
        runs_of(&done.bytes, id, 0),
        vec![r("", "xReport "), r("b=1", "2026"), r("", " Q3x")]
    );
    // Each takes the format of its own place, and a paragraph break may be one of them.
    let (input, id) = deck(&para(&[(B, "Doanh thu"), ("", " năm nay "), (I, "tăng")]));
    let done = edit(&input, id, 0, "Doanh thu\nnăm nay đã tăng mạnh");
    assert_eq!(done.paragraphs, 2);
    assert_eq!(runs_of(&done.bytes, id, 0), vec![r("b=1", "Doanh thu")]);
    assert_eq!(
        runs_of(&done.bytes, id, 1),
        vec![r("", "năm nay đã "), r("i=1", "tăng mạnh")]
    );
}

/// Text typed over a selection is one change, whatever letters it shares with the old text.
#[test]
fn text_typed_over_a_selection_takes_one_format() {
    let (input, id) = deck(&para(&[(B, "The old plan"), ("", " of the team")]));
    let done = edit(&input, id, 0, "A new idea for that group");
    assert_eq!(
        runs_of(&done.bytes, id, 0),
        vec![r("b=1", "A new idea for that group")]
    );
}

// ─── Fields as atoms, joins, table cells and group children (F-p-fix) ───

const DATE: &str = r#"<a:fld id="{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}" type="datetime1"><a:rPr lang="vi-VN" b="1"/><a:t>20/11/2026</a:t></a:fld>"#;

fn field_para() -> String {
    format!(r#"<a:p><a:pPr algn="r"/>{}{DATE}</a:p>"#, run("", "Ngày: "))
}

fn has_date(bytes: &[u8]) -> bool {
    part_text(bytes, "ppt/slides/slide1.xml").contains("type=\"datetime1\"")
}

#[test]
fn typing_around_a_field_keeps_it_whole() {
    let (input, id) = deck(&field_para());
    // After the field, before it, and "2" before "20/11" (a diff inside the field, slid out).
    for new in [
        "Ngày: 20/11/2026 x",
        "Ngày: x20/11/2026",
        "Ngày: 220/11/2026",
        "Ngày lập: 20/11/2026",
    ] {
        let done = edit(&input, id, 0, new);
        assert!(has_date(&done.bytes), "{new}: field kept");
        assert_eq!(paragraph_text(&done.bytes, 1, id, 0).unwrap(), new);
    }
    // Enter right before the field: the field moves to the new paragraph whole.
    let done = edit(&input, id, 0, "Ngày: \n20/11/2026");
    assert_eq!(done.paragraphs, 2);
    assert_eq!(paragraph_text(&done.bytes, 1, id, 1).unwrap(), "20/11/2026");
    // A deletion over the whole field removes it.
    let done = edit(&input, id, 0, "Ngày: ");
    assert!(!has_date(&done.bytes));
}

#[test]
fn a_field_between_two_changes_is_kept() {
    let (input, id) = deck(&field_para());
    let done = edit(&input, id, 0, "xNgày: 20/11/2026 y");
    assert!(has_date(&done.bytes));
    assert_eq!(
        paragraph_text(&done.bytes, 1, id, 0).unwrap(),
        "xNgày: 20/11/2026 y"
    );
    // One of the changes is inside the date: the text is what was typed, no longer a field.
    let done = edit(&input, id, 0, "xNgày: 20/12/2026 y");
    assert!(!has_date(&done.bytes));
    assert_eq!(
        paragraph_text(&done.bytes, 1, id, 0).unwrap(),
        "xNgày: 20/12/2026 y"
    );
}

#[test]
fn a_slide_number_between_two_rewritten_words_is_kept() {
    let num = format!(
        r#"<a:p>{}<a:fld id="{{B6F15528-21DE-4FAA-801E-634DDDAF4B2C}}" type="slidenum"><a:rPr lang="en-US"/><a:t>7</a:t></a:fld>{}</a:p>"#,
        run("", "Slide "),
        run(B, " overview")
    );
    let (input, id) = deck(&num);
    let done = edit(&input, id, 0, "Trang 1 tổng quan");
    assert!(part_text(&done.bytes, "ppt/slides/slide1.xml").contains("type=\"slidenum\""));
    assert_eq!(
        runs_of(&done.bytes, id, 0),
        vec![r("", "Trang "), r("b=1", " tổng quan")]
    );
}

#[test]
fn a_slide_number_field_reads_as_the_slide_number() {
    let num = r#"<a:p><a:r><a:rPr lang="en-US"/><a:t>Trang </a:t></a:r><a:fld id="{B6F15528-21DE-4FAA-801E-634DDDAF4B2C}" type="slidenum"><a:rPr lang="en-US"/><a:t>7</a:t></a:fld></a:p>"#;
    let (input, id) = deck(num);
    assert_eq!(paragraph_text(&input, 1, id, 0).unwrap(), "Trang 1");
    let done = edit(&input, id, 0, "Trang 1 / 9");
    assert!(part_text(&done.bytes, "ppt/slides/slide1.xml").contains("type=\"slidenum\""));
    assert_eq!(
        paragraph_text(&done.bytes, 1, id, 0).unwrap(),
        "Trang 1 / 9"
    );
}

fn join(input: &[u8], t: &Target) -> ParaEdited {
    let done = crate::pptx::para_atoms::join_paragraphs(input, t)
        .unwrap_or_else(|e| panic!("refused: {e:?}"));
    let g = verify_pptx_edit(input, &done.bytes, &done.scope);
    assert!(g.ok, "gate: {:?}", g.problems);
    done
}

#[test]
fn join_keeps_runs_formatting_and_the_first_paragraph_properties() {
    let paras = format!(
        r#"<a:p><a:pPr lvl="1"/>{}<a:endParaRPr lang="vi-VN" sz="2000"/></a:p><a:p><a:pPr lvl="0" algn="ctr"/>{}{}</a:p>{}"#,
        run(B, "Doanh thu "),
        run(I, "quý IV"),
        DATE,
        para(&[("", "Ba")])
    );
    let (input, id) = deck(&paras);
    let done = join(&input, &Target::shape(1, id, 0));
    assert_eq!(done.previous, "Doanh thu ");
    assert_eq!(done.text, "Doanh thu quý IV20/11/2026");
    assert_eq!(count_paras(&done.bytes, id), 2);
    assert_eq!(
        runs_of(&done.bytes, id, 0),
        vec![r("b=1", "Doanh thu "), r("i=1", "quý IV")]
    );
    let xml = part_text(&done.bytes, "ppt/slides/slide1.xml");
    assert!(xml.contains(r#"<a:pPr lvl="1"/>"#) && !xml.contains("algn=\"ctr\""));
    assert!(has_date(&done.bytes), "the field moves with its paragraph");
    // endParaRPr stays last in the joined paragraph.
    let p0 = &xml[xml.find("<a:pPr lvl=\"1\"/>").unwrap()..];
    let p0 = &p0[..p0.find("</a:p>").unwrap()];
    assert!(p0.trim_end().ends_with("sz=\"2000\"/>"), "{p0}");
    // The last paragraph has nothing to join.
    assert!(matches!(
        crate::pptx::para_atoms::join_paragraphs(&input, &Target::shape(1, id, 2)),
        Err(ParaError::Refused(ParaRefusal::NotFound))
    ));
    let again = join(&done.bytes, &Target::shape(1, id, 0));
    assert_eq!(count_paras(&again.bytes, id), 1);
    assert_eq!(again.text, "Doanh thu quý IV20/11/2026Ba");
}

#[test]
fn table_cells_and_group_children_take_text() {
    let template = crate::pptx::neutral::template_bytes().unwrap();
    let ops = parse_ops(&json!([
        { "op": "add_slide", "layout": "Title Only", "title": "T" },
        { "op": "add_table", "slide": 1, "rows": [["Khu vực", "Doanh thu"], ["Miền Bắc", 3.1]] }
    ]))
    .unwrap();
    let input = edit_pptx_bytes(&template, &ops, &Inputs::default(), true)
        .unwrap()
        .bytes;
    let mut d = Deck::open(input.clone()).unwrap();
    let part = d.slide(1).unwrap().part;
    let root = &d.doc(&part).unwrap().root;
    let frame = sp_tree(root)
        .unwrap()
        .els()
        .find(|e| e.local() == "graphicFrame")
        .unwrap();
    let fid = crate::pptx::shapes::shape_id(frame).unwrap();
    let cell = |r, c| Target {
        slide: 1,
        shape_id: fid,
        cell: Some((r, c)),
        para: 0,
    };
    assert_eq!(paragraph_text_at(&input, &cell(1, 0)).unwrap(), "Miền Bắc");
    let done = edit_text_at(&input, &cell(1, 0), "Miền Bắc Bộ").unwrap();
    assert!(verify_pptx_edit(&input, &done.bytes, &done.scope).ok);
    assert_eq!(
        paragraph_text_at(&done.bytes, &cell(1, 0)).unwrap(),
        "Miền Bắc Bộ"
    );
    assert_eq!(
        paragraph_text_at(&done.bytes, &cell(0, 0)).unwrap(),
        "Khu vực"
    );
    // Enter in a cell, then the join back.
    let split = edit_text_at(&done.bytes, &cell(0, 1), "Doanh\nthu").unwrap();
    assert_eq!(split.paragraphs, 2);
    let back = crate::pptx::para_atoms::join_paragraphs(&split.bytes, &cell(0, 1)).unwrap();
    assert_eq!(
        paragraph_text_at(&back.bytes, &cell(0, 1)).unwrap(),
        "Doanhthu"
    );
    assert!(matches!(
        edit_text_at(&input, &cell(5, 0), "x"),
        Err(ParaError::Refused(ParaRefusal::NotFound))
    ));
    // Without a cell a frame stays refused.
    assert!(matches!(
        edit_paragraph_text(&input, 1, fid, 0, "x"),
        Err(ParaError::Refused(ParaRefusal::Frame))
    ));

    // A group child is addressed by its own id.
    let grp = format!(
        r#"<p:grpSp {NS}><p:nvGrpSpPr><p:cNvPr id="90" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="91" name="A"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{}</p:txBody></p:sp></p:grpSp>"#,
        para(&[(B, "Nhận đơn hàng")])
    );
    let mut d = Deck::open(input).unwrap();
    let root = &mut d.doc(&part).unwrap().root;
    let g = crate::verifier::xml::parse(grp.as_bytes()).unwrap().root;
    sp_tree_mut(root).unwrap().children.push(Node::El(g));
    d.touch(&part);
    let input = d.save().unwrap();
    let done = edit_paragraph_text(&input, 1, 91, 0, "Nhận đơn hàng mới").unwrap();
    assert!(verify_pptx_edit(&input, &done.bytes, &done.scope).ok);
    assert_eq!(
        paragraph_text(&done.bytes, 1, 91, 0).unwrap(),
        "Nhận đơn hàng mới"
    );
}

#[test]
fn every_refusal_is_found_by_its_code() {
    /// All of them in turn. A new one does not compile until it has its place here.
    fn after(r: ParaRefusal) -> Option<ParaRefusal> {
        use ParaRefusal::*;
        match r {
            NotFound => Some(Frame),
            Frame => Some(NoText),
            NoText => Some(Field),
            Field => Some(Math),
            Math => Some(Unsupported),
            Unsupported => Some(BadText),
            BadText => Some(NoChange),
            NoChange => Some(BadFormat),
            BadFormat => None,
        }
    }
    for r in std::iter::successors(Some(ParaRefusal::NotFound), |r| after(*r)) {
        assert_eq!(ParaRefusal::from_code(r.code()), Some(r));
    }
    for other in ["", "edit", "notfound", "ppt_shape_unsupported"] {
        assert_eq!(ParaRefusal::from_code(other), None, "{other}");
    }
}
