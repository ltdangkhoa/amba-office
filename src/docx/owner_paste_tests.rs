//! Multi-line paste (WH-8): first line joins, further lines are paragraphs with the caret
//! paragraph's properties, a selection is replaced, rich runs keep bold/italic/underline.

use super::*;
use crate::docx::test_support::{changed, mini, part_text};
use crate::gate_docx::verify_docx_edit;
use crate::verifier::xml::El;

const LIST: &str = r#"<w:pPr><w:pStyle w:val="ListBullet"/><w:numPr><w:ilvl w:val="1"/><w:numId w:val="2"/></w:numPr></w:pPr>"#;

fn para(ppr: &str, runs: &[(&str, &str)]) -> String {
    let inner: String = runs
        .iter()
        .map(|(p, t)| format!(r#"<w:r>{p}<w:t xml:space="preserve">{t}</w:t></w:r>"#))
        .collect();
    format!("<w:p>{ppr}{inner}</w:p>")
}

fn plain(text: &str) -> Vec<PasteRun> {
    vec![PasteRun {
        text: text.into(),
        ..Default::default()
    }]
}

fn caret(para: u32, text: &str, at: usize) -> Span {
    Span {
        from: para,
        from_text: text.into(),
        from_offset: at,
        to: para,
        to_text: text.into(),
        to_offset: at,
    }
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

fn texts(bytes: &[u8]) -> Vec<String> {
    let fonts = crate::text::FontLibrary::bundled();
    crate::docx_layout::layout_docx(bytes, &fonts, &Default::default())
        .unwrap()
        .texts
}

fn props(p: &El) -> Vec<String> {
    p.els()
        .filter(|e| e.local() == "r")
        .map(|r| {
            let rpr = r
                .child("rPr")
                .map(|x| x.els().map(|e| e.local().to_string()).collect::<Vec<_>>())
                .unwrap_or_default();
            format!(
                "{}:{}",
                rpr.join("+"),
                r.els()
                    .filter(|e| e.local() == "t")
                    .map(|t| t.text())
                    .collect::<String>()
            )
        })
        .collect()
}

#[test]
fn first_line_joins_and_the_rest_are_paragraphs_with_the_list_properties() {
    let input = mini(&format!(
        "{}{}",
        para(LIST, &[("", "Hello world")]),
        para("", &[("", "Next")])
    ));
    let lines = vec![plain("A"), plain("B"), plain("C")];
    let done = paste_paragraphs(&input, &caret(0, "Hello world", 5), &lines).unwrap();
    assert_eq!(done.paragraphs, 3);
    assert_eq!(
        texts(&done.edited.bytes),
        vec!["HelloA", "B", "C world", "Next"]
    );
    let ps = paragraphs(&gate(&input, &done.edited));
    // Every new paragraph is a list item at the same level.
    for p in &ps[..3] {
        let mut s = String::new();
        crate::verifier::xml::write_el(p.child("pPr").unwrap(), &mut s);
        assert!(
            s.contains(r#"w:ilvl w:val="1""#) && s.contains("numId"),
            "{s}"
        );
    }
}

#[test]
fn a_leading_empty_line_starts_new_paragraphs_at_the_end_of_the_text() {
    let input = mini(&para("", &[("", "Hôm nay")]));
    let lines = vec![plain(""), plain("Dòng một"), plain("Dòng hai")];
    let done = paste_paragraphs(&input, &caret(0, "Hôm nay", 7), &lines).unwrap();
    assert_eq!(
        texts(&done.edited.bytes),
        vec!["Hôm nay", "Dòng một", "Dòng hai"]
    );
    gate(&input, &done.edited);
}

#[test]
fn a_selection_is_replaced_inside_one_paragraph_and_across_paragraphs() {
    let input = mini(&format!(
        "{}{}{}",
        para("", &[("", "abcdef")]),
        para("", &[("", "ghi")]),
        para("", &[("", "jkl")])
    ));
    let inside = Span {
        to_offset: 4,
        ..caret(0, "abcdef", 2)
    };
    let lines = vec![plain("X"), plain("Y")];
    let one = paste_paragraphs(&input, &inside, &lines).unwrap();
    assert_eq!(texts(&one.edited.bytes), vec!["abX", "Yef", "ghi", "jkl"]);
    gate(&input, &one.edited);
    let across = Span {
        from: 0,
        from_text: "abcdef".into(),
        from_offset: 3,
        to: 1,
        to_text: "ghi".into(),
        to_offset: 1,
    };
    let many = paste_paragraphs(&input, &across, &lines).unwrap();
    assert_eq!(texts(&many.edited.bytes), vec!["abcX", "Yhi", "jkl"]);
    gate(&input, &many.edited);
}

#[test]
fn tabs_are_kept_and_rich_runs_keep_bold_only_where_pasted() {
    let input = mini(&para("", &[("", "ab")]));
    let lines = vec![
        vec![PasteRun {
            text: "x\ty".into(),
            ..Default::default()
        }],
        vec![
            PasteRun {
                text: "bold".into(),
                bold: true,
                ..Default::default()
            },
            PasteRun {
                text: " plain".into(),
                ..Default::default()
            },
        ],
    ];
    let done = paste_paragraphs(&input, &caret(0, "ab", 1), &lines).unwrap();
    assert_eq!(texts(&done.edited.bytes), vec!["ax\ty", "bold plainb"]);
    let ps = paragraphs(&gate(&input, &done.edited));
    assert_eq!(props(&ps[1]), vec!["b+bCs:bold", ":\u{20}plain", ":b"]);
}

#[test]
fn refused_where_typing_is_refused_and_over_the_line_cap() {
    let input = mini(&para("", &[("", "ab")]));
    let one = paste_paragraphs(&input, &caret(0, "ab", 1), &[plain("x")]);
    assert!(matches!(
        one,
        Err(ParaError::Refused(ParaRefusal::Unsupported(_)))
    ));
    let many: Vec<Vec<PasteRun>> = (0..=MAX_PASTE_LINES).map(|_| plain("x")).collect();
    assert!(matches!(
        paste_paragraphs(&input, &caret(0, "ab", 1), &many),
        Err(ParaError::Refused(ParaRefusal::Unsupported(_)))
    ));
    // The viewer read other text than the file has: refused, nothing written.
    assert!(paste_paragraphs(&input, &caret(0, "zz", 1), &[plain("x"), plain("y")]).is_err());
}
