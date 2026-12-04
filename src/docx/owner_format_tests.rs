//! The format bar's engine side (TASK-862): runs split at the selection's edges with their
//! other properties kept, paragraph marks, paragraph properties and styles, lists, the
//! readout with mixed values, refusals, and the gate.

use super::*;
use crate::docx::test_support::{changed, mini, part_text};
use crate::gate_docx::verify_docx_edit;

const B: &str = "<w:rPr><w:b/></w:rPr>";
const BIG: &str = r#"<w:rPr><w:i/><w:sz w:val="28"/></w:rPr>"#;

fn run(rpr: &str, text: &str) -> String {
    format!(r#"<w:r>{rpr}<w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

fn para(ppr: &str, runs: &[(&str, &str)]) -> String {
    let inner: String = runs.iter().map(|(p, t)| run(p, t)).collect();
    format!("<w:p>{ppr}{inner}</w:p>")
}

fn span(
    from: u32,
    from_text: &str,
    from_offset: usize,
    to: u32,
    to_text: &str,
    to_offset: usize,
) -> Span {
    Span {
        from,
        from_text: from_text.into(),
        from_offset,
        to,
        to_text: to_text.into(),
        to_offset,
    }
}

/// `bytes` with part `name` replaced.
fn with_part(bytes: &[u8], name: &str, xml: &str) -> Vec<u8> {
    use std::io::Write;
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut buf);
    for (n, c) in crate::docx::test_support::parts(bytes) {
        z.start_file(n.as_str(), zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(if n == name { xml.as_bytes() } else { &c })
            .unwrap();
    }
    z.finish().unwrap();
    buf.into_inner()
}

fn change(json: &str) -> FormatChange {
    serde_json::from_str(json).unwrap()
}

/// Formats and checks the gate; the document part after.
fn apply(input: &[u8], s: &Span, c: &str) -> (Vec<u8>, String) {
    let e = format_span(input, s, &change(c))
        .unwrap_or_else(|e| panic!("format: {e:?}"))
        .edited;
    let g = verify_docx_edit(input, &e.bytes, &e.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    assert_eq!(
        changed(input, &e.bytes),
        vec!["word/document.xml".to_string()]
    );
    let xml = part_text(&e.bytes, "word/document.xml");
    (e.bytes, xml)
}

fn refusal(input: &[u8], s: &Span, c: &str) -> ParaRefusal {
    match format_span(input, s, &change(c)) {
        Err(ParaError::Refused(r)) => r,
        Err(e) => panic!("not refused: {e:?}"),
        Ok(_) => panic!("not refused"),
    }
}

#[test]
fn bold_inside_a_run_splits_it_and_keeps_its_properties() {
    let doc = mini(&para("", &[(BIG, "Thuyết minh báo cáo")]));
    let (_, xml) = apply(
        &doc,
        &span(0, "Thuyết minh báo cáo", 7, 0, "Thuyết minh báo cáo", 11),
        r#"{"bold":true}"#,
    );
    assert!(xml.contains(r#"<w:r><w:rPr><w:i/><w:sz w:val="28"/></w:rPr><w:t xml:space="preserve">Thuyết </w:t></w:r>"#), "{xml}");
    assert!(xml.contains(r#"<w:r><w:rPr><w:b/><w:bCs/><w:i/><w:sz w:val="28"/></w:rPr><w:t xml:space="preserve">minh</w:t></w:r>"#), "{xml}");
    assert!(
        xml.contains(
            r#"<w:rPr><w:i/><w:sz w:val="28"/></w:rPr><w:t xml:space="preserve"> báo cáo</w:t>"#
        ),
        "{xml}"
    );
}

#[test]
fn a_selection_across_paragraphs_formats_each_part_and_the_marks_inside() {
    let doc = mini(&format!(
        "{}{}{}",
        para("", &[("", "Một hai")]),
        para("", &[(B, "Ba")]),
        para("", &[("", "Bốn năm")])
    ));
    let (_, xml) = apply(
        &doc,
        &span(0, "Một hai", 4, 2, "Bốn năm", 3),
        r#"{"italic":true,"color":"C00000"}"#,
    );
    // First paragraph: only "hai"; its mark is inside the selection.
    assert!(
        xml.contains(r#"<w:t xml:space="preserve">Một </w:t>"#),
        "{xml}"
    );
    assert!(xml.contains(r#"<w:rPr><w:i/><w:iCs/><w:color w:val="C00000"/></w:rPr><w:t xml:space="preserve">hai</w:t>"#), "{xml}");
    // Middle paragraph whole, bold kept.
    assert!(xml.contains(r#"<w:rPr><w:b/><w:i/><w:iCs/><w:color w:val="C00000"/></w:rPr><w:t xml:space="preserve">Ba</w:t>"#), "{xml}");
    // Last: "Bốn" only, its mark not selected.
    assert!(
        xml.contains(r#"<w:t xml:space="preserve">Bốn</w:t>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<w:t xml:space="preserve"> năm</w:t>"#),
        "{xml}"
    );
    assert_eq!(xml.matches("<w:pPr><w:rPr>").count(), 2, "{xml}");
}

#[test]
fn the_readout_is_mixed_where_the_selection_differs() {
    let doc = mini(&para("", &[(B, "Đậm"), ("", " thường")]));
    let all = read_format(&doc, &span(0, "", 0, 0, "", 10)).unwrap();
    assert_eq!(all.bold, None);
    assert_eq!(all.italic, Some(false));
    assert_eq!(all.font.as_deref(), Some("Times New Roman"));
    assert_eq!(all.size, Some(10.0));
    assert_eq!(all.color.as_deref(), Some("auto"));
    assert_eq!(all.highlight.as_deref(), Some("none"));
    assert_eq!(all.align.as_deref(), Some("left"));
    assert_eq!(all.style.as_deref(), Some("Normal"));
    assert_eq!(all.list.as_deref(), Some("none"));
    assert!(all.can_bullet && all.can_number);
    // The caret reads the character before it.
    let at = read_format(&doc, &span(0, "", 2, 0, "", 2)).unwrap();
    assert_eq!(at.bold, Some(true));
    let after = read_format(&doc, &span(0, "", 5, 0, "", 5)).unwrap();
    assert_eq!(after.bold, Some(false));
    // Built-in styles first (those the file lacks too, under Word's id), the names kept for
    // the client to translate.
    let ids: Vec<_> = all
        .styles
        .iter()
        .map(|s| (s.id.as_str(), s.builtin.as_deref()))
        .collect();
    assert_eq!(
        ids[..6],
        [
            ("Normal", Some("normal")),
            ("Title", Some("title")),
            ("Heading1", Some("heading1")),
            ("Heading2", Some("heading2")),
            ("Heading3", Some("heading3")),
            ("Caption", Some("caption")),
        ]
    );
}

#[test]
fn the_readout_follows_the_style_and_direct_formatting() {
    let styled = r#"<w:pPr><w:pStyle w:val="Heading1"/><w:jc w:val="center"/><w:spacing w:before="240" w:line="360" w:lineRule="auto"/></w:pPr>"#;
    let doc = mini(&para(
        styled,
        &[(
            r#"<w:rPr><w:highlight w:val="yellow"/><w:color w:val="FF0000"/></w:rPr>"#,
            "Chương",
        )],
    ));
    let r = read_format(&doc, &span(0, "", 0, 0, "", 6)).unwrap();
    assert_eq!(r.style.as_deref(), Some("Heading1"));
    assert_eq!(r.align.as_deref(), Some("center"));
    assert_eq!(r.line, Some(1.5));
    assert_eq!(r.space_before, Some(12.0));
    assert_eq!(r.highlight.as_deref(), Some("FFFF00"));
    assert_eq!(r.color.as_deref(), Some("FF0000"));
}

#[test]
fn highlight_uses_word_colours_or_shading_and_none_clears_both() {
    let doc = mini(&para("", &[("", "Tô màu")]));
    let s = span(0, "Tô màu", 0, 0, "Tô màu", 6);
    let (yellow, xml) = apply(&doc, &s, r#"{"highlight":"ffff00"}"#);
    assert!(xml.contains(r#"<w:highlight w:val="yellow"/>"#), "{xml}");
    let (other, xml) = apply(&yellow, &s, r#"{"highlight":"FBE5D6"}"#);
    assert!(
        xml.contains(r#"<w:shd w:val="clear" w:color="auto" w:fill="FBE5D6"/>"#)
            && !xml.contains("w:highlight"),
        "{xml}"
    );
    assert_eq!(
        read_format(&other, &s).unwrap().highlight.as_deref(),
        Some("FBE5D6")
    );
    let (_, xml) = apply(
        &other,
        &s,
        r#"{"highlight":"none","strike":true,"color":"auto"}"#,
    );
    assert!(
        !xml.contains("w:shd")
            && xml.contains("<w:strike/>")
            && xml.contains(r#"<w:color w:val="auto"/>"#),
        "{xml}"
    );
}

#[test]
fn paragraph_actions_cover_every_paragraph_touched() {
    let doc = mini(&format!(
        "{}{}{}",
        para("", &[("", "A")]),
        para("", &[("", "B")]),
        para("", &[("", "C")])
    ));
    // Ends at the start of the third paragraph: it is not included.
    let s = span(0, "A", 0, 2, "C", 0);
    let (_, xml) = apply(&doc, &s, r#"{"align":"justify","line":1.5,"spaceAfter":6}"#);
    assert_eq!(xml.matches(r#"<w:jc w:val="both"/>"#).count(), 2, "{xml}");
    assert_eq!(
        xml.matches(r#"<w:spacing w:after="120" w:line="360" w:lineRule="auto"/>"#)
            .count(),
        2,
        "{xml}"
    );
}

#[test]
fn styles_indents_and_lists() {
    let doc = mini(&para("", &[("", "Mục 1")]));
    let s = span(0, "Mục 1", 0, 0, "Mục 1", 0);
    let (h1, xml) = apply(&doc, &s, r#"{"style":"heading 1"}"#);
    assert!(xml.contains(r#"<w:pStyle w:val="Heading1"/>"#), "{xml}");
    let (normal, xml) = apply(&h1, &s, r#"{"style":"Normal"}"#);
    assert!(!xml.contains("pStyle"), "{xml}");
    let (ind, xml) = apply(&normal, &s, r#"{"indent":1}"#);
    assert!(xml.contains(r#"<w:ind w:left="720"/>"#), "{xml}");
    let (ind2, _) = apply(&ind, &s, r#"{"indent":1}"#);
    assert_eq!(read_format(&ind2, &s).unwrap().indent_left, Some(72.0));
    let (_, xml) = apply(&ind2, &s, r#"{"indent":-1}"#);
    assert!(xml.contains(r#"<w:ind w:left="720"/>"#), "{xml}");
    assert_eq!(
        refusal(&normal, &s, r#"{"indent":-1}"#),
        ParaRefusal::NoChange
    );
    // Bullets on (the document's bullet list), then off again.
    let (bul, xml) = apply(&normal, &s, r#"{"list":"bullet"}"#);
    assert!(
        xml.contains(r#"<w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr>"#),
        "{xml}"
    );
    assert_eq!(
        read_format(&bul, &s).unwrap().list.as_deref(),
        Some("bullet")
    );
    // A numbered list starting here restarts at 1 through a new num (numbering.xml changes too).
    let num = format_span(&bul, &s, &change(r#"{"list":"number"}"#))
        .unwrap()
        .edited
        .bytes;
    assert_eq!(
        read_format(&num, &s).unwrap().list.as_deref(),
        Some("number")
    );
    let (_, xml) = apply(&num, &s, r#"{"list":"number"}"#);
    assert!(!xml.contains("numPr"), "{xml}");
    // A list style's own numbering is switched off with numId 0.
    let styled = mini(&para(
        r#"<w:pPr><w:pStyle w:val="ListBullet"/></w:pPr>"#,
        &[("", "Mục 1")],
    ));
    let (_, xml) = apply(&styled, &s, r#"{"list":"bullet"}"#);
    assert!(
        xml.contains(r#"<w:numPr><w:numId w:val="0"/></w:numPr>"#),
        "{xml}"
    );
    assert!(format_span(&doc, &s, &change(r#"{"style":"Không có"}"#)).is_err());
}

#[test]
fn an_empty_paragraph_at_the_caret_formats_its_mark() {
    let doc = mini(&format!("{}<w:p/>", para("", &[("", "A")])));
    let s = span(1, "", 0, 1, "", 0);
    let (bytes, xml) = apply(&doc, &s, r#"{"bold":true}"#);
    assert!(
        xml.contains(r#"<w:p><w:pPr><w:rPr><w:b/><w:bCs/></w:rPr></w:pPr></w:p>"#),
        "{xml}"
    );
    assert_eq!(read_format(&bytes, &s).unwrap().bold, Some(true));
    // A caret inside text formats nothing.
    assert_eq!(
        refusal(&doc, &span(0, "A", 1, 0, "A", 1), r#"{"bold":true}"#),
        ParaRefusal::NoChange
    );
}

#[test]
fn what_typing_refuses_is_refused() {
    let field = r#"<w:p><w:r><w:t xml:space="preserve">Trang </w:t></w:r><w:fldSimple w:instr="PAGE"><w:r><w:t>1</w:t></w:r></w:fldSimple></w:p>"#;
    let tracked = r#"<w:p><w:ins w:id="1" w:author="A"><w:r><w:t>mới</w:t></w:r></w:ins></w:p>"#;
    let doc = mini(&format!("{}{field}{tracked}", para("", &[("", "Đầu")])));
    // A field in the selection is formatted with it (typing goes around fields).
    apply(
        &doc,
        &span(0, "Đầu", 0, 1, "Trang 1", 2),
        r#"{"bold":true}"#,
    );
    // Tracked text is not formatted; its paragraph is (WT1, `para_tracked_tests`).
    assert_eq!(
        refusal(&doc, &span(2, "mới", 0, 2, "mới", 3), r#"{"bold":true}"#),
        ParaRefusal::TrackedInside
    );
    apply(
        &doc,
        &span(2, "mới", 0, 2, "mới", 3),
        r#"{"align":"center"}"#,
    );
    // The viewer's text no longer matches the file's.
    assert_eq!(
        refusal(&doc, &span(0, "Cũ", 0, 0, "Cũ", 2), r#"{"bold":true}"#),
        ParaRefusal::Unsupported("")
    );
    assert_eq!(
        refusal(&doc, &span(9, "", 0, 9, "", 0), r#"{"bold":true}"#),
        ParaRefusal::NotFound
    );
    // No numbered list anywhere in the document.
    let bullets_only = with_part(
        &doc,
        "word/numbering.xml",
        r#"<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>"#,
    );
    // The missing numbered list is added next to the bullets (owner_list).
    let made = format_span(
        &bullets_only,
        &span(0, "Đầu", 0, 0, "Đầu", 0),
        &change(r#"{"list":"number"}"#),
    )
    .unwrap()
    .edited
    .bytes;
    assert_eq!(
        read_format(&made, &span(0, "", 0, 0, "", 0))
            .unwrap()
            .list
            .as_deref(),
        Some("number")
    );
}

#[test]
fn a_table_cell_paragraph_is_formatted_in_place() {
    let cell = |t: &str| {
        format!(
            "<w:tc><w:tcPr><w:tcW w:w=\"2000\" w:type=\"dxa\"/></w:tcPr>{}</w:tc>",
            para("", &[("", t)])
        )
    };
    let doc = mini(&format!("{}<w:tbl><w:tblGrid><w:gridCol w:w=\"2000\"/><w:gridCol w:w=\"2000\"/></w:tblGrid><w:tr>{}{}</w:tr></w:tbl>", para("", &[("", "Bảng")]), cell("Chỉ tiêu"), cell("Số tiền")));
    let (_, xml) = apply(
        &doc,
        &span(2, "Số tiền", 0, 2, "Số tiền", 7),
        r#"{"align":"right","bold":true}"#,
    );
    assert!(
        xml.contains(r#"<w:p><w:pPr><w:jc w:val="right"/><w:rPr><w:b/><w:bCs/></w:rPr></w:pPr>"#)
            || xml.contains(r#"<w:jc w:val="right"/>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<w:rPr><w:b/><w:bCs/></w:rPr><w:t xml:space="preserve">Số tiền</w:t>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<w:t xml:space="preserve">Chỉ tiêu</w:t></w:r></w:p></w:tc>"#),
        "{xml}"
    );
}

#[test]
fn bold_then_unbold_of_a_whole_paragraph_gives_back_its_bytes() {
    // WB-fix: ⌘B twice on the same selection is a round trip, as in Word (the toggle turned
    // off is removed, not written as off, where the styles leave it off).
    let body = |xml: &str| xml[xml.find("<w:body>").unwrap()..].to_string();
    let text = "Một đoạn văn bản";
    let big = r#"<w:rPr><w:sz w:val="28"/></w:rPr>"#;
    let doc = mini(&para("", &[("", text), (big, " to")]));
    let all = format!("{text} to");
    let all = span(0, &all, 0, 0, &all, all.chars().count());
    for c in ["bold", "italic", "underline", "strike"] {
        let (on, _) = apply(&doc, &all, &format!(r#"{{"{c}":true}}"#));
        let (_, xml) = apply(&on, &all, &format!(r#"{{"{c}":false}}"#));
        assert_eq!(
            body(&xml),
            body(&part_text(&doc, "word/document.xml")),
            "{c}"
        );
    }
    // A paragraph whose style is bold keeps an explicit "not bold".
    let styled = with_part(
        &mini(&para(
            r#"<w:pPr><w:pStyle w:val="Strong"/></w:pPr>"#,
            &[("", text)],
        )),
        "word/styles.xml",
        r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:style w:type="paragraph" w:styleId="Strong"><w:name w:val="Strong"/><w:rPr><w:b/></w:rPr></w:style></w:styles>"#,
    );
    let one = span(0, text, 0, 0, text, text.chars().count());
    let (_, xml) = apply(&styled, &one, r#"{"bold":false}"#);
    assert!(xml.contains(r#"<w:b w:val="0"/>"#), "{xml}");
}

#[test]
fn a_caret_format_then_typing_formats_only_the_typed_text() {
    // W3's caret-only format: typed after a bold word, the text is bold (the run before the
    // caret), then the pending "not bold" is written over just the typed range.
    let doc = mini(&para("", &[(B, "đậm"), ("", " tiếp")]));
    let typed = crate::docx::para_edit::edit_paragraph_text_at(
        &doc,
        0,
        "đậm tiếp",
        "đậm xyz tiếp",
        Some(7),
    )
    .unwrap()
    .edited
    .bytes;
    let t = "đậm xyz tiếp";
    let (_, xml) = apply(&typed, &span(0, t, 3, 0, t, 7), r#"{"bold":false}"#);
    assert!(
        xml.contains(r#"<w:t xml:space="preserve">đậm</w:t>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<w:r><w:t xml:space="preserve"> xyz</w:t></w:r>"#),
        "{xml}"
    );
}
