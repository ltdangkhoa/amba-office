//! Paragraph split and merge (TASK-824): formatting kept, properties inherited, refusals,
//! layout order, gate.

use super::*;
use crate::docx::test_support::{changed, mini, part_text};
use crate::gate_docx::verify_docx_edit;

const B: &str = "<w:rPr><w:b/></w:rPr>";
const I: &str = "<w:rPr><w:i/></w:rPr>";
const LIST: &str = r#"<w:pPr><w:pStyle w:val="ListBullet"/><w:numPr><w:ilvl w:val="0"/><w:numId w:val="2"/></w:numPr><w:ind w:left="720"/></w:pPr>"#;

fn run(rpr: &str, text: &str) -> String {
    format!(r#"<w:r>{rpr}<w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

fn para(ppr: &str, runs: &[(&str, &str)]) -> String {
    let inner: String = runs.iter().map(|(p, t)| run(p, t)).collect();
    format!("<w:p>{ppr}{inner}</w:p>")
}

fn gate(input: &[u8], e: &crate::edit_docx::DocEdited) -> String {
    let g = verify_docx_edit(input, &e.bytes, &e.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    assert_eq!(
        changed(input, &e.bytes),
        vec!["word/document.xml".to_string()]
    );
    part_text(&e.bytes, "word/document.xml")
}

fn paragraphs(xml: &str) -> Vec<El> {
    let doc = crate::verifier::xml::parse(xml.as_bytes()).unwrap();
    let body = doc.root.child("body").unwrap();
    body.els().filter(|e| e.local() == "p").cloned().collect()
}

/// Runs of a paragraph as (property names, text).
fn runs(p: &El) -> Vec<(String, String)> {
    p.els()
        .filter(|e| e.local() == "r")
        .map(|r| {
            let props = r
                .child("rPr")
                .map(|x| {
                    x.els()
                        .map(|e| e.local().to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .unwrap_or_default();
            (
                props,
                r.els()
                    .filter(|e| e.local() == "t")
                    .map(|t| t.text())
                    .collect(),
            )
        })
        .collect()
}

fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

fn texts(bytes: &[u8]) -> Vec<String> {
    let fonts = crate::text::FontLibrary::bundled();
    crate::docx_layout::layout_docx(bytes, &fonts, &Default::default())
        .unwrap()
        .texts
}

fn refusal<T>(r: Result<T, ParaError>) -> ParaRefusal {
    match r {
        Err(ParaError::Refused(r)) => r,
        Err(ParaError::Failed(m)) => panic!("failed instead of refused: {m}"),
        Ok(_) => panic!("not refused"),
    }
}

#[test]
fn split_inside_a_run_keeps_formatting_and_inherits_the_properties() {
    let input = mini(&format!(
        "{}{}",
        para(LIST, &[(B, "Hello "), (I, "world")]),
        para("", &[("", "Next")])
    ));
    let done = split_paragraph(&input, 0, "Hello world", 8).unwrap();
    assert_eq!(
        (done.first.as_str(), done.second.as_str()),
        ("Hello wo", "rld")
    );
    let xml = gate(&input, &done.edited);
    let ps = paragraphs(&xml);
    assert_eq!(ps.len(), 3);
    assert_eq!(runs(&ps[0]), pairs(&[("b", "Hello "), ("i", "wo")]));
    assert_eq!(runs(&ps[1]), pairs(&[("i", "rld")]));
    // Style, numbering and indents go with the new paragraph.
    let ppr = |p: &El| {
        let mut s = String::new();
        crate::verifier::xml::write_el(p.child("pPr").unwrap(), &mut s);
        s
    };
    assert_eq!(ppr(&ps[0]), ppr(&ps[1]));
    assert!(ppr(&ps[1]).contains("numId"));
    assert_eq!(texts(&done.edited.bytes), vec!["Hello wo", "rld", "Next"]);
}

#[test]
fn split_at_the_ends_and_at_a_run_boundary() {
    let input = mini(&para("", &[(B, "AB"), (I, "CD")]));
    let mid = split_paragraph(&input, 0, "ABCD", 2).unwrap();
    let ps = paragraphs(&gate(&input, &mid.edited));
    assert_eq!(runs(&ps[0]), pairs(&[("b", "AB")]));
    assert_eq!(runs(&ps[1]), pairs(&[("i", "CD")]));
    let start = split_paragraph(&input, 0, "ABCD", 0).unwrap();
    assert_eq!(texts(&start.edited.bytes), vec!["", "ABCD"]);
    gate(&input, &start.edited);
    // At the end the new empty paragraph's mark takes the last run's formatting.
    let end = split_paragraph(&input, 0, "ABCD", 4).unwrap();
    let ps = paragraphs(&gate(&input, &end.edited));
    assert_eq!(runs(&ps[0]), pairs(&[("b", "AB"), ("i", "CD")]));
    assert!(runs(&ps[1]).is_empty());
    assert!(ps[1]
        .child("pPr")
        .and_then(|p| p.child("rPr"))
        .and_then(|r| r.child("i"))
        .is_some());
    // Typing there then uses it.
    let typed = crate::docx::para_edit::edit_paragraph_text(&end.edited.bytes, 1, "", "x").unwrap();
    assert_eq!(
        runs(&paragraphs(&part_text(&typed.edited.bytes, "word/document.xml"))[1]),
        pairs(&[("i", "x")])
    );
}

#[test]
fn split_and_merge_in_vietnamese_never_cut_a_letter() {
    let nfd = "Tie\u{0302}\u{0301}ng Vie\u{0323}\u{0302}t";
    // The view reads NFC: "Tiếng Việt" has no place inside a letter, and the split keeps the file's text.
    let nfc = "Tiếng Việt";
    let input = mini(&para("", &[("", nfd)]));
    let done = split_paragraph(&input, 0, nfc, 4).unwrap();
    assert_eq!(done.first, "Tiến");
    assert_eq!(done.second, "g Việt");
    let xml = part_text(&done.edited.bytes, "word/document.xml");
    assert!(
        xml.contains("Tie\u{0302}\u{0301}n") && xml.contains("g Vie\u{0323}\u{0302}t"),
        "{xml}"
    );
    let back = merge_paragraphs(&done.edited.bytes, 0, &done.first, &done.second).unwrap();
    assert_eq!(back.text, nfc);
    assert_eq!(back.junction, 4);
    gate(&done.edited.bytes, &back.edited);
}

#[test]
fn merge_keeps_both_runs_formatting_and_the_first_properties() {
    let input = mini(&format!(
        "{}{}{}",
        para(LIST, &[(B, "One ")]),
        para("", &[(I, "two")]),
        para("", &[("", "Three")])
    ));
    let done = merge_paragraphs(&input, 0, "One ", "two").unwrap();
    assert_eq!((done.text.as_str(), done.junction), ("One two", 4));
    let ps = paragraphs(&gate(&input, &done.edited));
    assert_eq!(ps.len(), 2);
    assert_eq!(runs(&ps[0]), pairs(&[("b", "One "), ("i", "two")]));
    assert!(ps[0].child("pPr").unwrap().child("numPr").is_some());
    assert_eq!(texts(&done.edited.bytes), vec!["One two", "Three"]);
}

#[test]
fn split_and_merge_in_a_table_cell() {
    let cell = |ps: &str| format!("<w:tc>{ps}</w:tc>");
    let body = format!(
        "{}<w:tbl><w:tblGrid><w:gridCol w:w=\"2000\"/><w:gridCol w:w=\"2000\"/></w:tblGrid><w:tr>{}{}</w:tr></w:tbl>",
        para("", &[("", "Before")]),
        cell(&para("", &[(B, "Cell one")])),
        cell(&para("", &[("", "Two")])),
    );
    let input = mini(&body);
    let done = split_paragraph(&input, 1, "Cell one", 4).unwrap();
    gate(&input, &done.edited);
    assert_eq!(
        texts(&done.edited.bytes),
        vec!["Before", "Cell", " one", "Two"]
    );
    let back = merge_paragraphs(&done.edited.bytes, 1, "Cell", " one").unwrap();
    gate(&done.edited.bytes, &back.edited);
    assert_eq!(texts(&back.edited.bytes), vec!["Before", "Cell one", "Two"]);
    // Paragraphs of two different cells, or a body paragraph and a cell, never merge.
    assert_eq!(
        refusal(merge_paragraphs(&input, 1, "Cell one", "Two")),
        ParaRefusal::Unsupported("")
    );
    assert_eq!(
        refusal(merge_paragraphs(&input, 0, "Before", "Cell one")),
        ParaRefusal::Unsupported("")
    );
}

#[test]
fn refusals_change_nothing() {
    let field = r#"<w:p><w:r><w:t xml:space="preserve">Page </w:t></w:r><w:fldSimple w:instr="PAGE"><w:r><w:t>12</w:t></w:r></w:fldSimple></w:p>"#;
    let link = format!(
        r#"<w:p>{}<w:hyperlink w:anchor="top">{}</w:hyperlink></w:p>"#,
        run("", "See "),
        run("", "site")
    );
    let sect = r#"<w:p><w:pPr><w:sectPr/></w:pPr><w:r><w:t>End</w:t></w:r></w:p>"#;
    let input = mini(&format!("{field}{link}{sect}{}", para("", &[("", "Last")])));
    // Inside a field's result: refused; before it and a join: fine.
    assert_eq!(
        refusal(split_paragraph(&input, 0, "Page 12", 6)),
        ParaRefusal::Field
    );
    gate(
        &input,
        &split_paragraph(&input, 0, "Page 12", 2).unwrap().edited,
    );
    gate(
        &input,
        &merge_paragraphs(&input, 0, "Page 12", "See site")
            .unwrap()
            .edited,
    );
    // Inside a link: two links; at its start the cut is before it.
    let ok = split_paragraph(&input, 1, "See site", 6).unwrap();
    let xml = gate(&input, &ok.edited);
    assert_eq!(xml.matches(r#"w:anchor="top""#).count(), 2, "{xml}");
    let ok = split_paragraph(&input, 1, "See site", 4).unwrap();
    gate(&input, &ok.edited);
    // A section's last paragraph joins the next one: the sections become one.
    let m = merge_paragraphs(&input, 2, "End", "Last").unwrap();
    gate(&input, &m.edited);
    assert_eq!(texts(&m.edited.bytes)[2], "EndLast");
    assert_eq!(
        refusal(split_paragraph(&input, 9, "", 0)),
        ParaRefusal::NotFound
    );
    assert_eq!(
        refusal(merge_paragraphs(&input, 3, "Last", "")),
        ParaRefusal::NotFound
    );
    assert_eq!(
        refusal(split_paragraph(&input, 3, "Other", 1)),
        ParaRefusal::Unsupported("")
    );
}

#[test]
fn a_section_end_splits_with_the_mark_on_the_second_half() {
    let input = mini(&format!(
        r#"<w:p w14:paraId="1A2B3C4D" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml"><w:pPr><w:jc w:val="center"/><w:sectPr><w:cols w:num="2"/></w:sectPr></w:pPr>{}</w:p>{}"#,
        run(B, "AB"),
        para("", &[("", "C")])
    ));
    let done = split_paragraph(&input, 0, "AB", 1).unwrap();
    assert_eq!((done.first.as_str(), done.second.as_str()), ("A", "B"));
    let xml = gate(&input, &done.edited);
    let ps = paragraphs(&xml);
    assert_eq!(ps.len(), 3);
    let sect = |p: &El| p.child("pPr").and_then(|x| x.child("sectPr")).is_some();
    let jc = |p: &El| p.child("pPr").and_then(|x| x.child("jc")).is_some();
    assert!(!sect(&ps[0]) && sect(&ps[1]) && !sect(&ps[2]));
    assert!(jc(&ps[0]) && jc(&ps[1]));
    // The element keeps its paragraph id where the section mark is.
    assert!(ps[1].attrs.iter().any(|(k, _)| k.ends_with("paraId")));
    assert!(!ps[0].attrs.iter().any(|(k, _)| k.ends_with("paraId")));
    assert_eq!(runs(&ps[0]), pairs(&[("b", "A")]));
    assert_eq!(runs(&ps[1]), pairs(&[("b", "B")]));
    assert_eq!(texts(&done.edited.bytes), vec!["A", "B", "C"]);
    // Enter at either end too.
    for at in [0, 2] {
        let e = split_paragraph(&input, 0, "AB", at).unwrap();
        let ps = paragraphs(&gate(&input, &e.edited));
        assert!(!sect(&ps[0]) && sect(&ps[1]));
    }
    // The join undoes it: the section mark stays on the joined paragraph.
    let back = merge_paragraphs(&done.edited.bytes, 0, "A", "B").unwrap();
    assert_eq!((back.text.as_str(), back.junction), ("AB", 1));
    let ps = paragraphs(&gate(&done.edited.bytes, &back.edited));
    assert_eq!(ps.len(), 2);
    assert!(sect(&ps[0]) && jc(&ps[0]));
    assert_eq!(runs(&ps[0]), pairs(&[("b", "A"), ("b", "B")]));
    // Joining the section's last paragraph with the next: the text moves into the next
    // paragraph, which keeps its own properties, and the section mark goes with the first.
    let m = merge_paragraphs(&input, 0, "AB", "C").unwrap();
    let ps = paragraphs(&gate(&input, &m.edited));
    assert_eq!(ps.len(), 1);
    assert!(!sect(&ps[0]) && !jc(&ps[0]));
    assert_eq!(runs(&ps[0]), pairs(&[("b", "AB"), ("", "C")]));
}

// ─── Multi-column sections (TASK-829) ───

const COL_BREAK: &str = r#"<w:p><w:r><w:t>Before</w:t></w:r><w:r><w:br w:type="column"/></w:r><w:r><w:t>After</w:t></w:r></w:p>"#;

/// One column, then a continuous two-column section holding plain paragraphs, a paragraph
/// with a column break and the section's last paragraph, then one column again.
fn two_columns() -> Vec<u8> {
    let one = r#"<w:p><w:pPr><w:sectPr><w:type w:val="continuous"/></w:sectPr></w:pPr><w:r><w:t>Intro</w:t></w:r></w:p>"#;
    let end = r#"<w:p><w:pPr><w:sectPr><w:cols w:num="2" w:space="720"/><w:type w:val="continuous"/></w:sectPr></w:pPr><w:r><w:t>Section end</w:t></w:r></w:p>"#;
    mini(&format!(
        "{one}{}{}{COL_BREAK}{end}{}",
        para("", &[(B, "Left "), ("", "column")]),
        para("", &[("", "Second")]),
        para("", &[("", "Outro")])
    ))
}

/// Run content of paragraph `p`: texts, and other items by name.
fn items(p: &El) -> String {
    p.els()
        .filter(|r| r.local() == "r")
        .flat_map(|r| {
            r.els()
                .filter(|x| x.local() != "rPr")
                .map(|x| {
                    if x.local() == "t" {
                        x.text()
                    } else {
                        x.local().to_string()
                    }
                })
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>()
        .join("|")
}

#[test]
fn paragraphs_of_a_two_column_section_split_and_merge() {
    let input = two_columns();
    assert_eq!(
        texts(&input),
        vec![
            "Intro",
            "Left column",
            "Second",
            "BeforeAfter",
            "Section end",
            "Outro"
        ]
    );
    let done = split_paragraph(&input, 1, "Left column", 5).unwrap();
    gate(&input, &done.edited);
    assert_eq!(
        texts(&done.edited.bytes)[1..3],
        ["Left ".to_string(), "column".to_string()]
    );
    let merged = merge_paragraphs(&input, 1, "Left column", "Second").unwrap();
    gate(&input, &merged.edited);
    assert_eq!(texts(&merged.edited.bytes)[1], "Left columnSecond");
    // The paragraph with the column break joins its neighbours too; the break stays.
    let merged = merge_paragraphs(&input, 2, "Second", "BeforeAfter").unwrap();
    let xml = gate(&input, &merged.edited);
    assert_eq!(merged.text, "SecondBeforeAfter");
    assert_eq!(items(&paragraphs(&xml)[2]), "Second|Before|br|After");
    // The section's last paragraph splits and joins its previous one; its section break
    // stays on the last paragraph of the section.
    let done = split_paragraph(&input, 4, "Section end", 3).unwrap();
    let xml = gate(&input, &done.edited);
    assert_eq!(
        texts(&done.edited.bytes)[4..7],
        [
            "Sec".to_string(),
            "tion end".to_string(),
            "Outro".to_string()
        ]
    );
    let ps = paragraphs(&xml);
    let cols = |p: &El| {
        p.child("pPr")
            .and_then(|x| x.child("sectPr"))
            .is_some_and(|s| s.child("cols").is_some())
    };
    assert!(!cols(&ps[4]) && cols(&ps[5]));
    let merged = merge_paragraphs(&input, 3, "BeforeAfter", "Section end").unwrap();
    let ps = paragraphs(&gate(&input, &merged.edited));
    assert!(cols(&ps[3]));
    assert_eq!(texts(&merged.edited.bytes)[3], "BeforeAfterSection end");
    // Joined with the next section's first paragraph, the two sections become one.
    let m = merge_paragraphs(&input, 4, "Section end", "Outro").unwrap();
    let ps = paragraphs(&gate(&input, &m.edited));
    assert!(!cols(&ps[4]));
    assert_eq!(texts(&m.edited.bytes)[4], "Section endOutro");
}

#[test]
fn a_column_break_stays_where_it_is() {
    use crate::docx::para_edit::{check_paragraph, edit_paragraph_text};
    let input = two_columns();
    assert_eq!(
        check_paragraph(&input, 3, "BeforeAfter").unwrap().text,
        "BeforeAfter"
    );
    // Typed at the end of the first column: before the break.
    let e = edit_paragraph_text(&input, 3, "BeforeAfter", "Before!After").unwrap();
    let xml = gate(&input, &e.edited);
    assert_eq!(items(&paragraphs(&xml)[3]), "Before|!|br|After");
    assert_eq!(texts(&e.edited.bytes)[3], "Before!After");
    // Deleting next to the break keeps it; deleting across it is refused.
    for next in ["BeforAfter", "Beforefter"] {
        let e = edit_paragraph_text(&input, 3, "BeforeAfter", next).unwrap();
        let xml = gate(&input, &e.edited);
        assert!(items(&paragraphs(&xml)[3]).contains("|br|"), "{next}");
        assert_eq!(texts(&e.edited.bytes)[3], next);
    }
    assert_eq!(
        refusal(edit_paragraph_text(&input, 3, "BeforeAfter", "Beforfter")),
        ParaRefusal::Unsupported("")
    );
    // Split at the break: it opens the second paragraph.
    let s = split_paragraph(&input, 3, "BeforeAfter", 6).unwrap();
    let xml = gate(&input, &s.edited);
    assert_eq!((s.first.as_str(), s.second.as_str()), ("Before", "After"));
    assert_eq!(items(&paragraphs(&xml)[4]), "br|After");
    assert_eq!(
        texts(&s.edited.bytes)[3..5],
        ["Before".to_string(), "After".to_string()]
    );
    // A line break (no type) is a line feed of the text: typed around, and a `\n` added is a
    // new `w:br` (F-w-edit WE3: the undo of a removed soft break writes it back).
    let lf = mini(r#"<w:p><w:r><w:t>Te</w:t><w:br/><w:t>xt</w:t></w:r></w:p>"#);
    assert_eq!(check_paragraph(&lf, 0, "Te\nxt").unwrap().text, "Te\nxt");
    let e = edit_paragraph_text(&lf, 0, "Te\nxt", "Te!\nxt").unwrap();
    gate(&lf, &e.edited);
    assert_eq!(texts(&e.edited.bytes)[0], "Te!\nxt");
    let e = edit_paragraph_text(&lf, 0, "Te\nxt", "Te\n\nxt").unwrap();
    gate(&lf, &e.edited);
    assert_eq!(texts(&e.edited.bytes)[0], "Te\n\nxt");
}

#[test]
fn a_link_inside_a_smart_tag_splits_at_every_place() {
    let input = mini(&format!(
        r#"<w:p>{}<w:smartTag w:uri="u" w:element="e"><w:hyperlink w:anchor="a">{}{}</w:hyperlink></w:smartTag>{}</w:p>"#,
        run("", "A"),
        run("", "li"),
        run("", "nk"),
        run("", "B")
    ));
    for at in 0..=6 {
        let s = split_paragraph(&input, 0, "AlinkB", at).unwrap();
        let xml = gate(&input, &s.edited);
        let t = texts(&s.edited.bytes);
        assert_eq!(format!("{}{}", t[0], t[1]), "AlinkB", "at {at}");
        // Inside the link: two smart tags, each holding a part of the link.
        if (2..=4).contains(&at) {
            assert_eq!(xml.matches("<w:smartTag").count(), 2, "at {at}");
            assert_eq!(xml.matches("<w:hyperlink").count(), 2, "at {at}");
        }
    }
}

#[test]
fn enter_in_the_middle_entry_of_a_table_of_contents() {
    // bao-cao-tai-chinh p2 (F-w-edit WE3): the TOC field begins in the first entry and ends
    // after the last; Enter in the middle entry, inside its link.
    let entry = |k: u32, text: &str, head: &str, tail: &str| {
        format!(
            r#"<w:p><w:pPr><w:pStyle w:val="TOC1"/><w:tabs><w:tab w:val="right" w:leader="dot" w:pos="9020"/></w:tabs></w:pPr>{head}<w:hyperlink w:anchor="_Toc{k}" w:history="1"><w:r><w:t>{text}</w:t></w:r><w:r><w:tab/></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGEREF _Toc{k} \h </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:hyperlink>{tail}</w:p>"#
        )
    };
    let begin = r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-3" \h \z \u </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>"#;
    let end = r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#;
    let input = mini(&format!(
        "{}{}{}<w:p><w:r><w:t>After</w:t></w:r></w:p>",
        entry(1, "Tổng quan", begin, ""),
        entry(2, "Kết quả kinh doanh", "", ""),
        entry(3, "Bảng cân đối", "", end)
    ));
    let before = texts(&input);
    let done = split_paragraph(&input, 1, "Kết quả kinh doanh\t1", 9).unwrap();
    gate(&input, &done.edited);
    let after = texts(&done.edited.bytes);
    assert_eq!(after.len(), before.len() + 1);
    assert_eq!(
        (after[1].as_str(), after[2].as_str()),
        ("Kết quả k", "inh doanh\t1")
    );
    assert_eq!(after[3], before[2]);
}

#[test]
fn typed_text_and_its_split_are_one_edit_with_the_two_step_bytes() {
    let input = mini(&format!(
        "{}{}",
        para(LIST, &[(B, "Hello "), (I, "world")]),
        para("", &[("", "Next")])
    ));
    // The owner typed "big " before "world", then pressed Enter after "big".
    let one =
        split_paragraph_typed(&input, 0, "Hello world", "Hello big world", Some(10), 9).unwrap();
    assert_eq!(
        (one.first.as_str(), one.second.as_str()),
        ("Hello big", " world")
    );
    gate(&input, &one.edited);
    let typed = crate::docx::para_edit::edit_paragraph_text_at(
        &input,
        0,
        "Hello world",
        "Hello big world",
        Some(10),
    )
    .unwrap();
    let two = split_paragraph(&typed.edited.bytes, 0, "Hello big world", 9).unwrap();
    assert_eq!(
        part_text(&one.edited.bytes, "word/document.xml"),
        part_text(&two.edited.bytes, "word/document.xml")
    );
    // Nothing typed: a plain split.
    let plain = split_paragraph_typed(&input, 0, "Hello world", "Hello world", None, 8).unwrap();
    let split = split_paragraph(&input, 0, "Hello world", 8).unwrap();
    assert_eq!(plain.edited.bytes, split.edited.bytes);
    // A stale read is refused.
    assert!(split_paragraph_typed(&input, 0, "Hello there", "Hello there!", None, 5).is_err());
}
