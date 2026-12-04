//! Lists from the page view: bullets and numbering created in a file with no numbering part,
//! levels, the markers the layout draws at the right indent, and splits keeping the list.

use super::*;
use crate::display::Item;
use crate::docx::owner_format::read_format;
use crate::docx::para_split::split_paragraph;
use crate::docx::test_support::{changed, mini, part_text, parts};
use crate::docx_layout::{layout_docx, LayoutOptions};
use crate::gate_docx::verify_docx_edit;
use crate::text::FontLibrary;

fn para(text: &str) -> String {
    format!(r#"<w:p><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#)
}

fn span(from: u32, texts: &[&str]) -> Span {
    let to = from + texts.len() as u32 - 1;
    Span {
        from,
        from_text: texts[0].into(),
        from_offset: 0,
        to,
        to_text: texts[texts.len() - 1].into(),
        to_offset: texts[texts.len() - 1].chars().count(),
    }
}

/// `mini` without its numbering part (relationship and content type removed too).
fn plain(body: &str) -> Vec<u8> {
    use std::io::Write;
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut buf);
    for (n, c) in parts(&mini(body)) {
        if n == "word/numbering.xml" {
            continue;
        }
        let mut text = String::from_utf8_lossy(&c).to_string();
        if n == "word/_rels/document.xml.rels" {
            text = text.replace(r#"<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/numbering" Target="numbering.xml"/>"#, "");
        }
        if n == "[Content_Types].xml" {
            text = text.replace(r#"<Override PartName="/word/numbering.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml"/>"#, "");
        }
        z.start_file(n.as_str(), zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(text.as_bytes()).unwrap();
    }
    z.finish().unwrap();
    buf.into_inner()
}

/// `bytes` with part `name` replaced.
fn with_part(bytes: &[u8], name: &str, xml: &str) -> Vec<u8> {
    use std::io::Write;
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut buf);
    for (n, c) in parts(bytes) {
        z.start_file(n.as_str(), zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(if n == name { xml.as_bytes() } else { &c })
            .unwrap();
    }
    z.finish().unwrap();
    buf.into_inner()
}

/// Runs `action`, checks the gate, returns the new bytes.
fn edit(input: &[u8], s: &Span, action: ListAction) -> Vec<u8> {
    let e = list_edit(input, s, action)
        .unwrap_or_else(|e| panic!("list: {e:?}"))
        .edited;
    let g = verify_docx_edit(input, &e.bytes, &e.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    e.bytes
}

fn refusal(input: &[u8], s: &Span, action: ListAction) -> ParaRefusal {
    match list_edit(input, s, action) {
        Err(ParaError::Refused(r)) => r,
        Err(e) => panic!("not refused: {e:?}"),
        Ok(_) => panic!("not refused"),
    }
}

fn doc_xml(bytes: &[u8]) -> String {
    part_text(bytes, "word/document.xml")
}

/// (text, x) of the glyph runs of page 1.
fn drawn(bytes: &[u8]) -> Vec<(String, f32)> {
    let d = layout_docx(bytes, &FontLibrary::bundled(), &LayoutOptions::default()).expect("layout");
    d.pages[0]
        .list
        .items
        .iter()
        .filter_map(|i| {
            if let Item::Glyphs(g) = i {
                Some((g.text.clone(), g.x))
            } else {
                None
            }
        })
        .collect()
}

fn x_of(runs: &[(String, f32)], text: &str) -> f32 {
    runs.iter()
        .find(|r| r.0 == text)
        .unwrap_or_else(|| panic!("{text} not drawn in {runs:?}"))
        .1
}

#[test]
fn a_file_without_numbering_gets_the_part_its_relationship_and_content_type() {
    let doc = plain(&para("Một"));
    assert!(!parts(&doc).contains_key("word/numbering.xml"));
    let s = span(0, &["Một"]);
    let out = edit(&doc, &s, ListAction::Bullet);
    let mut c = changed(&doc, &out);
    c.sort();
    assert_eq!(
        c,
        vec![
            "[Content_Types].xml",
            "word/_rels/document.xml.rels",
            "word/document.xml",
            "word/numbering.xml"
        ]
    );
    assert!(part_text(&out, "word/_rels/document.xml.rels").contains(r#"Target="numbering.xml""#));
    assert!(part_text(&out, "[Content_Types].xml").contains(r#"PartName="/word/numbering.xml""#));
    let num = part_text(&out, "word/numbering.xml");
    assert_eq!(num.matches("<w:lvl ").count(), 9, "{num}");
    for ch in ["•", "◦", "▪"] {
        assert_eq!(
            num.matches(&format!(r#"<w:lvlText w:val="{ch}"/>"#))
                .count(),
            3,
            "{num}"
        );
    }
    assert!(num.find("<w:abstractNum ").unwrap() < num.find("<w:num ").unwrap());
    assert!(
        doc_xml(&out).contains(r#"<w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr>"#),
        "{}",
        doc_xml(&out)
    );
    // The gate-checked file opens again, and the list reads back.
    let r = read_format(&out, &s).unwrap();
    assert_eq!((r.list.as_deref(), r.list_level), (Some("bullet"), Some(0)));
    // Toggling again takes the paragraph out of the list.
    let off = edit(&out, &s, ListAction::Bullet);
    assert!(!doc_xml(&off).contains("numPr"));
}

#[test]
fn numbering_is_added_beside_a_bullet_only_definition() {
    let numbering = r#"<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>"#;
    let doc = with_part(&mini(&para("Một")), "word/numbering.xml", numbering);
    let out = edit(&doc, &span(0, &["Một"]), ListAction::Number);
    let num = part_text(&out, "word/numbering.xml");
    assert!(
        num.contains(r#"w:abstractNumId="1""#) && num.contains(r#"<w:num w:numId="2">"#),
        "{num}"
    );
    assert!(
        num.find(r#"w:abstractNumId="1""#).unwrap() < num.find(r#"<w:num w:numId="1">"#).unwrap(),
        "abstractNum before num: {num}"
    );
    assert!(doc_xml(&out).contains(r#"<w:numId w:val="2"/>"#));
    // The document's own bullet list is reused as it is.
    let again = edit(&doc, &span(0, &["Một"]), ListAction::Bullet);
    assert!(doc_xml(&again).contains(r#"<w:numId w:val="1"/>"#));
    assert_eq!(changed(&doc, &again), vec!["word/document.xml".to_string()]);
}

#[test]
fn levels_move_one_step_keep_the_num_id_and_stop_at_both_ends() {
    let doc = plain(&format!("{}{}{}", para("Một"), para("Hai"), para("Ba")));
    let all = span(0, &["Một", "Hai", "Ba"]);
    let list = edit(&doc, &all, ListAction::Number);
    // Only the second paragraph goes one level in.
    let one = span(1, &["Hai"]);
    let deeper = edit(&list, &one, ListAction::Indent);
    let x = doc_xml(&deeper);
    assert!(
        x.contains(r#"<w:ilvl w:val="1"/><w:numId w:val="1"/>"#),
        "{x}"
    );
    assert_eq!(x.matches(r#"<w:ilvl w:val="0"/>"#).count(), 2);
    assert_eq!(read_format(&deeper, &one).unwrap().list_level, Some(1));
    // A mixed selection reads no common level.
    assert_eq!(read_format(&deeper, &all).unwrap().list_level, None);
    let back = edit(&deeper, &one, ListAction::Outdent);
    assert_eq!(doc_xml(&back), doc_xml(&list));
    assert_eq!(
        refusal(&list, &one, ListAction::Outdent),
        ParaRefusal::NoChange
    );
    // Down to level 8 and no further.
    let mut cur = list.clone();
    for _ in 0..8 {
        cur = edit(&cur, &one, ListAction::Indent);
    }
    assert_eq!(read_format(&cur, &one).unwrap().list_level, Some(8));
    assert_eq!(
        refusal(&cur, &one, ListAction::Indent),
        ParaRefusal::NoChange
    );
    // Outside a list there is nothing to move.
    assert_eq!(
        refusal(&doc, &one, ListAction::Indent),
        ParaRefusal::NoChange
    );
    // Clear takes the whole selection out of the list.
    assert!(!doc_xml(&edit(&list, &all, ListAction::Clear)).contains("numPr"));
}

#[test]
fn the_layout_draws_the_markers_at_each_level_s_indent() {
    let bullets = edit(
        &plain(&format!("{}{}{}", para("Một"), para("Hai"), para("Ba"))),
        &span(0, &["Một", "Hai", "Ba"]),
        ListAction::Bullet,
    );
    let l1 = edit(&bullets, &span(1, &["Hai"]), ListAction::Indent);
    let l2 = edit(&l1, &span(2, &["Ba"]), ListAction::Indent);
    let l2 = edit(&l2, &span(2, &["Ba"]), ListAction::Indent);
    let runs = drawn(&l2);
    let margin = 72.0;
    // Level n: text at 36 pt × (n + 1), marker one hanging indent (18 pt) before it.
    for (marker, text, n) in [("•", "Một", 0.0), ("◦", "Hai", 1.0), ("▪", "Ba", 2.0)] {
        let (m, t) = (x_of(&runs, marker), x_of(&runs, text));
        assert!(
            (m - (margin + 36.0 * (n + 1.0) - 18.0)).abs() < 0.6,
            "{marker}: {m}"
        );
        assert!((t - (margin + 36.0 * (n + 1.0))).abs() < 0.6, "{text}: {t}");
    }
    let numbered = edit(
        &plain(&format!("{}{}{}", para("Một"), para("Hai"), para("Ba"))),
        &span(0, &["Một", "Hai", "Ba"]),
        ListAction::Number,
    );
    let n1 = edit(&numbered, &span(1, &["Hai"]), ListAction::Indent);
    let n2 = edit(&n1, &span(2, &["Ba"]), ListAction::Indent);
    let n2 = edit(&n2, &span(2, &["Ba"]), ListAction::Indent);
    let runs = drawn(&n2);
    for m in ["1.", "a.", "i."] {
        assert!(runs.iter().any(|r| r.0 == m), "{m} not drawn in {runs:?}");
    }
    assert!(x_of(&runs, "a.") > x_of(&runs, "1.") && x_of(&runs, "i.") > x_of(&runs, "a."));
}

#[test]
fn a_split_paragraph_stays_in_the_list() {
    let doc = plain(&para("Một hai"));
    let list = edit(&doc, &span(0, &["Một hai"]), ListAction::Bullet);
    let deeper = edit(&list, &span(0, &["Một hai"]), ListAction::Indent);
    let e = split_paragraph(&deeper, 0, "Một hai", 4).unwrap();
    let x = doc_xml(&e.edited.bytes);
    assert_eq!(
        x.matches(r#"<w:numPr><w:ilvl w:val="1"/><w:numId w:val="1"/></w:numPr>"#)
            .count(),
        2,
        "{x}"
    );
}

#[test]
fn a_numbered_list_continues_the_one_above_and_restarts_after_a_gap() {
    let body = ["Một", "Hai", "Ba", "Bốn"].map(para).concat();
    let doc = mini(&body);
    let ab = span(0, &["Một", "Hai"]);
    let first = edit(&doc, &ab, ListAction::Number);
    // The mini's numbered definition (numId 2) starts again through a new num on it.
    let num = part_text(&first, "word/numbering.xml");
    assert!(
        num.contains(r#"<w:num w:numId="3"><w:abstractNumId w:val="1"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="1"/></w:lvlOverride></w:num>"#),
        "{num}"
    );
    assert_eq!(
        doc_xml(&first).matches(r#"<w:numId w:val="3"/>"#).count(),
        2
    );
    // Next to that list a third item continues it: same numId, no new num.
    let third = edit(&first, &span(2, &["Ba"]), ListAction::Number);
    assert_eq!(
        doc_xml(&third).matches(r#"<w:numId w:val="3"/>"#).count(),
        3
    );
    assert_eq!(
        changed(&first, &third),
        vec!["word/document.xml".to_string()]
    );
    // After a gap (Ba is not a list) the list restarts at 1.
    let gap = edit(&first, &span(3, &["Bốn"]), ListAction::Number);
    assert!(
        doc_xml(&gap).contains(r#"<w:numId w:val="4"/>"#),
        "{}",
        doc_xml(&gap)
    );
    assert!(part_text(&gap, "word/numbering.xml").contains(r#"<w:num w:numId="4">"#));
    // The layout counts 1. 2. then 1. again (a file with a numbering part of ours).
    let own = edit(&plain(&body), &ab, ListAction::Number);
    let own = edit(&own, &span(3, &["Bốn"]), ListAction::Number);
    let runs = drawn(&own);
    assert_eq!(runs.iter().filter(|r| r.0 == "1.").count(), 2, "{runs:?}");
    assert_eq!(runs.iter().filter(|r| r.0 == "2.").count(), 1, "{runs:?}");
}
