//! Owner format on slides (P3 format bar): run splitting and merging, schema order of the
//! written children, paragraph format, refusals, the readout, the gate and byte identity of
//! everything else.

use serde_json::json;

use super::*;
use crate::edit_pptx::edit_pptx_bytes;
use crate::gate_pptx::verify_pptx_edit;
use crate::pptx::apply::Inputs;
use crate::pptx::ops::parse_ops;
use crate::pptx::test_support::{changed, part_text};

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const B: &str = r#" b="1""#;
const I: &str = r#" i="1""#;

/// A one-slide deck whose first shape's paragraphs are `paras` (raw `a:p` XML); deck and shape id.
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
    format!(
        "<a:p>{}</a:p>",
        runs.iter().map(|(p, t)| run(p, t)).collect::<String>()
    )
}

/// Formats, checks the gate and that only the slide part changed; returns the new bytes.
fn fmt(input: &[u8], id: u32, para: usize, from: usize, to: usize, c: FormatChange) -> Vec<u8> {
    let done = format_paragraph(input, 1, id, para, from, to, &c)
        .unwrap_or_else(|e| panic!("refused: {e:?}"));
    let g = verify_pptx_edit(input, &done.bytes, &done.scope);
    assert!(g.ok, "gate: {:?}", g.problems);
    assert_eq!(
        changed(input, &done.bytes),
        vec!["ppt/slides/slide1.xml".to_string()]
    );
    crate::verifier::xml::parse(part_text(&done.bytes, "ppt/slides/slide1.xml").as_bytes())
        .expect("well-formed");
    done.bytes
}

fn bold() -> FormatChange {
    FormatChange {
        bold: Some(true),
        ..Default::default()
    }
}

/// Paragraph `n` of the shape as XML text (to compare byte for byte).
fn para_xml(bytes: &[u8], id: u32, n: usize) -> String {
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
    let mut s = String::new();
    crate::verifier::xml::write_el(p, &mut s);
    s
}

/// (rPr XML, text) of each run of paragraph `n`.
fn runs_of(bytes: &[u8], id: u32, n: usize) -> Vec<(String, String)> {
    let xml = para_xml(bytes, id, n);
    let doc = crate::verifier::xml::parse(format!("<root {NS}>{xml}</root>").as_bytes()).unwrap();
    let out = doc
        .root
        .els()
        .next()
        .unwrap()
        .els()
        .filter(|e| e.local() == "r")
        .map(|r| {
            let mut s = String::new();
            if let Some(p) = r.child("rPr") {
                crate::verifier::xml::write_el(p, &mut s);
            }
            (s, r.child("t").unwrap().text())
        })
        .collect();
    out
}

#[test]
fn bold_in_the_middle_of_a_run_splits_it_in_three() {
    let (input, id) = deck(&para(&[("", "Doanh thu quý")]));
    let out = fmt(&input, id, 0, 6, 9, bold());
    let runs = runs_of(&out, id, 0);
    assert_eq!(
        runs.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(),
        ["Doanh ", "thu", " quý"]
    );
    assert!(
        runs[1].0.contains(r#"b="1""#) && !runs[0].0.contains("b=") && !runs[2].0.contains("b=")
    );
    assert!(
        runs.iter().all(|r| r.0.contains(r#"lang="en-US""#)),
        "other properties kept"
    );
}

#[test]
fn offsets_count_characters_not_bytes() {
    let (input, id) = deck(&para(&[("", "Tiếng Việt")]));
    let out = fmt(&input, id, 0, 6, 10, bold());
    let runs = runs_of(&out, id, 0);
    assert_eq!(
        runs.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(),
        ["Tiếng ", "Việt"]
    );
}

#[test]
fn formatting_merges_identical_neighbours() {
    let (input, id) = deck(&para(&[("", "ab"), (B, "cd"), ("", "ef")]));
    let out = fmt(&input, id, 0, 0, 2, bold());
    assert_eq!(
        runs_of(&out, id, 0).len(),
        2,
        "ab and cd merge: {:?}",
        runs_of(&out, id, 0)
    );
    let out = fmt(&out, id, 0, 4, 6, bold());
    let runs = runs_of(&out, id, 0);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].1, "abcdef");
}

#[test]
fn untouched_runs_and_paragraphs_stay_byte_identical() {
    let (input, id) = deck(&format!(
        "{}{}",
        para(&[("", "one "), (I, "two")]),
        para(&[("", "second")])
    ));
    let before_second = para_xml(&input, id, 1);
    let before_first = runs_of(&input, id, 0);
    let out = fmt(
        &input,
        id,
        0,
        4,
        7,
        FormatChange {
            size: Some(4000),
            ..Default::default()
        },
    );
    assert_eq!(para_xml(&out, id, 1), before_second);
    assert_eq!(runs_of(&out, id, 0)[0], before_first[0]);
}

#[test]
fn flags_size_colour_and_font_are_written_in_schema_order() {
    let (input, id) = deck(&para(&[("", "text")]));
    let c = FormatChange {
        italic: Some(true),
        underline: Some(true),
        strike: Some(true),
        size: Some(4000),
        color: Some("#ff0000".into()),
        font: Some("Arial".into()),
        ..Default::default()
    };
    let out = fmt(&input, id, 0, 0, 4, c);
    let rpr = &runs_of(&out, id, 0)[0].0;
    for want in [
        r#"i="1""#,
        r#"u="sng""#,
        r#"strike="sngStrike""#,
        r#"sz="4000""#,
    ] {
        assert!(rpr.contains(want), "{want} in {rpr}");
    }
    let fill = rpr
        .find("<a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill>")
        .expect("fill");
    let latin = rpr.find("<a:latin typeface=\"Arial\"/>").expect("latin");
    let ea = rpr.find("<a:ea ").expect("ea");
    let cs = rpr.find("<a:cs ").expect("cs");
    assert!(fill < latin && latin < ea && ea < cs, "{rpr}");
}

#[test]
fn colour_and_font_replace_existing_ones() {
    let (input, id) = deck(
        r#"<a:p><a:r><a:rPr lang="en-US"><a:ln w="9525"/><a:gradFill/><a:latin typeface="Times"/><a:hlinkClick r:id="rId9" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"/></a:rPr><a:t>x</a:t></a:r></a:p>"#,
    );
    let changed = FormatChange {
        color: Some("00ff00".into()),
        font: Some("Calibri".into()),
        ..Default::default()
    };
    let done = format_paragraph(&input, 1, id, 0, 0, 1, &changed).unwrap();
    let rpr = &runs_of(&done.bytes, id, 0)[0].0;
    assert!(!rpr.contains("gradFill") && !rpr.contains("Times"), "{rpr}");
    let pos = |s: &str| rpr.find(s).unwrap_or_else(|| panic!("{s} in {rpr}"));
    assert!(
        pos("<a:ln") < pos("<a:solidFill")
            && pos("<a:solidFill") < pos("<a:latin")
            && pos("<a:cs ") < pos("<a:hlinkClick"),
        "{rpr}"
    );
}

#[test]
fn a_caret_in_a_word_formats_that_word_and_an_empty_paragraph_its_end_properties() {
    let (input, id) = deck(&para(&[("", "Doanh thu"), (I, " quý")]));
    let out = fmt(&input, id, 0, 3, 3, bold());
    let runs = runs_of(&out, id, 0);
    assert_eq!(
        runs.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(),
        ["Doanh", " thu", " quý"]
    );
    assert!(runs[0].0.contains(r#"b="1""#) && !runs[1].0.contains("b="));
    assert!(runs[2].0.contains(r#"i="1""#));

    let (input, id) = deck("<a:p><a:endParaRPr lang=\"en-US\"/></a:p>");
    let out = fmt(&input, id, 0, 0, 0, bold());
    assert!(
        para_xml(&out, id, 0).contains(r#"<a:endParaRPr lang="en-US" b="1"/>"#),
        "{}",
        para_xml(&out, id, 0)
    );
}

#[test]
fn a_line_break_takes_the_format() {
    let (input, id) = deck(
        r#"<a:p><a:r><a:rPr lang="en-US"/><a:t>a</a:t></a:r><a:br><a:rPr lang="en-US"/></a:br><a:r><a:rPr lang="en-US"/><a:t>b</a:t></a:r></a:p>"#,
    );
    let out = fmt(&input, id, 0, 0, 3, bold());
    let x = para_xml(&out, id, 0);
    assert_eq!(x.matches(r#"b="1""#).count(), 3, "{x}");
}

#[test]
fn paragraph_alignment_level_and_bullets() {
    let (input, id) = deck(&para(&[("", "x")]));
    let out = fmt(
        &input,
        id,
        0,
        0,
        0,
        FormatChange {
            align: Some("center".into()),
            level: Some(2),
            ..Default::default()
        },
    );
    let x = para_xml(&out, id, 0);
    assert!(x.contains(r#"<a:pPr algn="ctr" lvl="2"/>"#), "{x}");
    let out = fmt(
        &out,
        id,
        0,
        0,
        0,
        FormatChange {
            level: Some(0),
            align: Some("justify".into()),
            ..Default::default()
        },
    );
    assert!(para_xml(&out, id, 0).contains(r#"<a:pPr algn="just"/>"#));

    let on = fmt(
        &out,
        id,
        0,
        0,
        0,
        FormatChange {
            bullet: Some(true),
            ..Default::default()
        },
    );
    let x = para_xml(&on, id, 0);
    assert!(
        x.contains("<a:buFont typeface=\"Arial\"/><a:buChar char=\"\u{2022}\"/>")
            && x.contains(r#"marL="342900""#)
            && x.contains(r#"indent="-342900""#),
        "{x}"
    );
    let off = fmt(
        &on,
        id,
        0,
        0,
        0,
        FormatChange {
            bullet: Some(false),
            ..Default::default()
        },
    );
    let x = para_xml(&off, id, 0);
    assert!(
        x.contains("<a:buNone/>") && !x.contains("buChar") && !x.contains("buFont"),
        "{x}"
    );
    // Off then on again drops the zero indent the off wrote (a bullet needs its hanging indent).
    let back = fmt(
        &off,
        id,
        0,
        0,
        0,
        FormatChange {
            bullet: Some(true),
            ..Default::default()
        },
    );
    let x = para_xml(&back, id, 0);
    assert!(
        x.contains("<a:buChar")
            && !x.contains("<a:buNone")
            && !x.contains(r#"marL="0""#)
            && x.contains(r#"marL="342900""#),
        "{x}"
    );
    // Turning on twice is no change.
    let again = format_paragraph(
        &on,
        1,
        id,
        0,
        0,
        0,
        &FormatChange {
            bullet: Some(true),
            ..Default::default()
        },
    );
    assert!(matches!(
        again,
        Err(ParaError::Refused(ParaRefusal::NoChange))
    ));
}

#[test]
fn ppr_children_keep_their_order_when_bullets_are_added() {
    let (input, id) = deck(
        r#"<a:p><a:pPr><a:lnSpc><a:spcPct val="90000"/></a:lnSpc><a:tabLst/></a:pPr><a:r><a:rPr lang="en-US"/><a:t>x</a:t></a:r></a:p>"#,
    );
    let out = fmt(
        &input,
        id,
        0,
        0,
        0,
        FormatChange {
            bullet: Some(true),
            ..Default::default()
        },
    );
    let x = para_xml(&out, id, 0);
    let pos = |s: &str| x.find(s).unwrap_or_else(|| panic!("{s} in {x}"));
    assert!(
        pos("<a:lnSpc") < pos("<a:buFont") && pos("<a:buChar") < pos("<a:tabLst"),
        "{x}"
    );
}

#[test]
fn refusals_write_nothing() {
    let (input, id) = deck(&format!(
        "{}{}",
        para(&[(B, "x")]),
        r#"<a:p><a:fld id="{1}" type="slidenum"><a:t>1</a:t></a:fld></a:p>"#
    ));
    let code = |c: FormatChange, para: usize| match format_paragraph(&input, 1, id, para, 0, 1, &c)
    {
        Err(ParaError::Refused(r)) => r.code(),
        other => panic!("not refused: {:?}", other.map(|_| ())),
    };
    assert_eq!(code(bold(), 0), "noChange");
    assert_eq!(code(FormatChange::default(), 0), "noChange");
    assert_eq!(
        code(
            FormatChange {
                size: Some(50),
                ..Default::default()
            },
            0
        ),
        "format"
    );
    assert_eq!(
        code(
            FormatChange {
                color: Some("red".into()),
                ..Default::default()
            },
            0
        ),
        "format"
    );
    assert_eq!(
        code(
            FormatChange {
                font: Some(" ".into()),
                ..Default::default()
            },
            0
        ),
        "format"
    );
    assert_eq!(
        code(
            FormatChange {
                align: Some("middle".into()),
                ..Default::default()
            },
            0
        ),
        "format"
    );
    assert_eq!(
        code(
            FormatChange {
                level: Some(9),
                ..Default::default()
            },
            0
        ),
        "format"
    );
    // A field paragraph formats (F-p-fmt): the field takes the format whole.
    assert!(format_paragraph(&input, 1, id, 1, 0, 1, &bold()).is_ok());
    assert_eq!(code(bold(), 5), "notFound");
}

#[test]
fn readout_reads_the_caret_a_selection_and_mixed_as_none() {
    let (input, id) = deck(&para(&[(B, "bold "), (r#" b="0" sz="2400" i="1""#, "big")]));
    let at = |from, to| read_format(&input, 1, id, 0, from, to).unwrap();
    let caret = at(2, 2);
    assert_eq!((caret.bold, caret.italic), (Some(true), Some(false)));
    let second = at(6, 8);
    assert_eq!(
        (second.bold, second.italic, second.size),
        (Some(false), Some(true), Some(24.0))
    );
    let mixed = at(0, 8);
    assert_eq!((mixed.bold, mixed.italic, mixed.size), (None, None, None));
    assert_eq!(mixed.underline, Some(false));
    assert_eq!(
        (mixed.align.as_deref(), mixed.level),
        (Some("left"), Some(0))
    );
    // The caret at the start reads the first character.
    assert_eq!(at(0, 0).bold, Some(true));
}

#[test]
fn readout_follows_what_the_format_wrote() {
    let (input, id) = deck(&para(&[(r#" b="0""#, "abcdef")]));
    let c = FormatChange {
        size: Some(4000),
        color: Some("FF0000".into()),
        font: Some("Arial".into()),
        align: Some("right".into()),
        bullet: Some(true),
        level: Some(1),
        ..Default::default()
    };
    let out = fmt(&input, id, 0, 0, 6, c);
    let r = read_format(&out, 1, id, 0, 1, 3).unwrap();
    assert_eq!(
        (r.size, r.color.as_deref(), r.font.as_deref()),
        (Some(40.0), Some("FF0000"), Some("Arial"))
    );
    assert_eq!(
        (r.align.as_deref(), r.bullet, r.level),
        (Some("right"), Some(true), Some(1))
    );
    let part = fmt(&input, id, 0, 0, 3, bold());
    assert_eq!(read_format(&part, 1, id, 0, 0, 6).unwrap().bold, None);
}

#[test]
fn readout_resolves_styles_the_deck_inherits() {
    // A run with no explicit properties: size and font come from the master and the theme.
    let (input, id) = deck(&para(&[("", "Title")]));
    let r = read_format(&input, 1, id, 0, 0, 0).unwrap();
    assert!(r.size.is_some(), "size resolved: {r:?}");
    assert!(r.font.is_some(), "font resolved through the theme: {r:?}");
}

#[test]
fn readout_resolves_the_neutral_templates_title_and_body() {
    let template = crate::pptx::neutral::template_bytes().unwrap();
    let ops = parse_ops(
        &json!([{ "op": "add_slide", "layout": "Title and Content", "title": "T", "body": ["b"] }]),
    )
    .unwrap();
    let base = edit_pptx_bytes(&template, &ops, &Inputs::default(), true)
        .unwrap()
        .bytes;
    let mut d = Deck::open(base.clone()).unwrap();
    let part = d.slide(1).unwrap().part;
    let root = &d.doc(&part).unwrap().root;
    let ids: Vec<u32> = sp_tree(root)
        .unwrap()
        .els()
        .filter(|e| e.local() == "sp")
        .filter_map(crate::pptx::shapes::shape_id)
        .collect();
    let title = read_format(&base, 1, ids[0], 0, 0, 0).unwrap();
    assert_eq!(
        (title.bold, title.size, title.bullet),
        (Some(true), Some(36.0), Some(false)),
        "{title:?}"
    );
    assert_eq!(title.color.as_deref(), Some("0F172A"));
    let body = read_format(&base, 1, ids[1], 0, 0, 0).unwrap();
    assert_eq!(
        (body.bold, body.size, body.bullet),
        (Some(false), Some(20.0), Some(true)),
        "{body:?}"
    );
}

fn cs(t: &str) -> Vec<char> {
    t.chars().collect()
}

#[test]
fn word_range_is_the_word_a_caret_is_strictly_inside() {
    let t = cs("Doanh thu, quý 3-2024");
    assert_eq!(word_range(&t, 3), Some((0, 5)));
    assert_eq!(word_range(&t, 7), Some((6, 9)));
    assert_eq!(word_range(&t, 12), Some((11, 14)));
    assert_eq!(word_range(&t, 13), Some((11, 14)));
    // The hyphen breaks the number.
    assert_eq!(word_range(&t, 16), None);
    assert_eq!(word_range(&t, 17), None);
    assert_eq!(word_range(&t, 18), Some((17, 21)));
}

#[test]
fn word_range_is_none_at_edges_in_white_space_and_on_punctuation() {
    let t = cs("ab cd, ef");
    for caret in [0, 2, 3, 5, 6, 7, 9, 20] {
        assert_eq!(word_range(&t, caret), None, "caret {caret}");
    }
    assert_eq!(word_range(&cs(""), 0), None);
    assert_eq!(word_range(&t, 1), Some((0, 2)));
}

#[test]
fn word_range_keeps_combining_marks_in_the_word() {
    // "Viet" with e + U+0323 + U+0302 (NFD).
    let t = cs("Vie\u{0323}\u{0302}t x");
    assert_eq!(word_range(&t, 2), Some((0, 6)));
    assert_eq!(word_range(&t, 4), Some((0, 6)));
}

#[test]
fn a_caret_at_a_word_edge_or_in_white_space_writes_nothing() {
    let (input, id) = deck(&para(&[("", "ab cd")]));
    for caret in [0, 2, 3, 5] {
        let r = format_paragraph(&input, 1, id, 0, caret, caret, &bold());
        assert!(
            matches!(r, Err(ParaError::Refused(ParaRefusal::NoChange))),
            "caret {caret}"
        );
    }
}

#[test]
fn a_caret_word_split_leaves_the_neighbour_runs_alone() {
    let (input, id) = deck(&para(&[("", "ab "), (B, "cd"), ("", " ef")]));
    let out = fmt(&input, id, 0, 1, 1, bold());
    let runs = runs_of(&out, id, 0);
    assert_eq!(
        runs.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(),
        ["ab", " ", "cd", " ef"]
    );
    assert!(runs[0].0.contains(r#"b="1""#) && !runs[1].0.contains("b="));
    // The word "cd" is bold already: nothing to write.
    assert!(format_paragraph(&input, 1, id, 0, 4, 4, &bold()).is_err());
}

#[test]
fn readout_names_the_theme_fonts_and_marks_theme_references() {
    // The neutral template's title and body use +mj-lt and +mn-lt through the master.
    let (input, id) = deck(&para(&[("", "Title")]));
    let r = read_format(&input, 1, id, 0, 0, 0).unwrap();
    assert!(r.theme_font.is_some(), "{r:?}");
    assert!(r.theme_major.is_some() && r.theme_minor.is_some(), "{r:?}");
    let want = if r.theme_font.as_deref() == Some("major") {
        &r.theme_major
    } else {
        &r.theme_minor
    };
    assert_eq!(&r.font, want, "the readout shows the real family");
}

#[test]
fn a_theme_reference_on_a_run_reads_as_the_theme_family() {
    let (input, id) = deck(&para(&[("", "x")]));
    let out = fmt(
        &input,
        id,
        0,
        0,
        1,
        FormatChange {
            font: Some("Georgia".into()),
            ..Default::default()
        },
    );
    let r = read_format(&out, 1, id, 0, 0, 1).unwrap();
    assert_eq!(
        (r.font.as_deref(), r.theme_font.as_deref()),
        (Some("Georgia"), None)
    );
    let mj = para_xml(&out, id, 0).replace("Georgia", "+mj-lt");
    let (input, id) = deck(&mj);
    let r = read_format(&input, 1, id, 0, 0, 1).unwrap();
    assert_eq!(r.theme_font.as_deref(), Some("major"), "{r:?}");
    assert_eq!(r.font, r.theme_major, "{r:?}");
}

#[test]
fn the_level_change_reads_back_and_keeps_the_text() {
    let (input, id) = deck(&para(&[("", "Cấp")]));
    let up = FormatChange {
        level: Some(1),
        ..Default::default()
    };
    let out = fmt(&input, id, 0, 0, 0, up);
    assert_eq!(read_format(&out, 1, id, 0, 0, 0).unwrap().level, Some(1));
    assert!(para_xml(&out, id, 0).contains(r#"lvl="1""#));
    let down = FormatChange {
        level: Some(0),
        ..Default::default()
    };
    let back = fmt(&out, id, 0, 0, 0, down);
    assert_eq!(read_format(&back, 1, id, 0, 0, 0).unwrap().level, Some(0));
    assert!(!para_xml(&back, id, 0).contains("lvl="));
}

// ─── Table cells, group children and fields (F-p-fmt) ───

fn cell_target(id: u32, r: usize, c: usize) -> Target {
    Target {
        slide: 1,
        shape_id: id,
        cell: Some((r, c)),
        para: 0,
    }
}

#[test]
fn the_format_bar_works_in_table_cells_and_group_children() {
    let template = crate::pptx::neutral::template_bytes().unwrap();
    let ops = parse_ops(&json!([
        { "op": "add_slide", "layout": "Title Only", "title": "T" },
        { "op": "add_table", "slide": 1, "rows": [["Khu vực", "Doanh thu"], ["Miền Bắc", 3.1]] }
    ]))
    .unwrap();
    let input = edit_pptx_bytes(&template, &ops, &Inputs::default(), true)
        .unwrap()
        .bytes;
    let mut d = Deck::open(input).unwrap();
    let part = d.slide(1).unwrap().part;
    let root = &mut d.doc(&part).unwrap().root;
    let fid = {
        let frame = sp_tree(root)
            .unwrap()
            .els()
            .find(|e| e.local() == "graphicFrame")
            .unwrap();
        crate::pptx::shapes::shape_id(frame).unwrap()
    };
    let grp = format!(
        r#"<p:grpSp {NS}><p:nvGrpSpPr><p:cNvPr id="90" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="91" name="A"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{}</p:txBody></p:sp></p:grpSp>"#,
        para(&[("", "Nhận đơn hàng")])
    );
    let g = crate::verifier::xml::parse(grp.as_bytes()).unwrap().root;
    sp_tree_mut(root).unwrap().children.push(Node::El(g));
    d.touch(&part);
    let input = d.save().unwrap();

    // Bold on a selection in a cell; the other cells are not touched.
    let t = cell_target(fid, 1, 0);
    let done = format_paragraph_at(&input, &t, 0, 4, &bold()).unwrap();
    assert!(verify_pptx_edit(&input, &done.bytes, &done.scope).ok);
    assert_eq!(
        read_format_at(&done.bytes, &t, 0, 4).unwrap().bold,
        Some(true)
    );
    assert_eq!(
        read_format_at(&done.bytes, &t, 5, 8).unwrap().bold,
        Some(false)
    );
    assert_eq!(
        read_format_at(&done.bytes, &cell_target(fid, 0, 0), 0, 3)
            .unwrap()
            .bold,
        Some(false)
    );
    assert_eq!(
        crate::pptx::para_edit::paragraph_text_at(&done.bytes, &t).unwrap(),
        "Miền Bắc"
    );
    // Size and alignment in a cell; a repeat is no change.
    let big = FormatChange {
        size: Some(2400),
        align: Some("center".into()),
        ..Default::default()
    };
    let c01 = cell_target(fid, 0, 1);
    let done = format_paragraph_at(&done.bytes, &c01, 0, 5, &big).unwrap();
    let r = read_format_at(&done.bytes, &c01, 0, 5).unwrap();
    assert_eq!((r.size, r.align.as_deref()), (Some(24.0), Some("center")));
    assert!(matches!(
        format_paragraph_at(&done.bytes, &c01, 0, 5, &big),
        Err(ParaError::Refused(ParaRefusal::NoChange))
    ));
    // Without a cell a frame stays refused; a cell out of range is not found.
    assert!(matches!(
        format_paragraph(&done.bytes, 1, fid, 0, 0, 2, &bold()),
        Err(ParaError::Refused(ParaRefusal::Frame))
    ));
    assert!(matches!(
        format_paragraph_at(&done.bytes, &cell_target(fid, 9, 9), 0, 2, &bold()),
        Err(ParaError::Refused(ParaRefusal::NotFound))
    ));

    // A group child by its own id.
    let done = format_paragraph(&done.bytes, 1, 91, 0, 0, 3, &bold()).unwrap();
    assert_eq!(
        read_format(&done.bytes, 1, 91, 0, 0, 3).unwrap().bold,
        Some(true)
    );
    assert_eq!(
        read_format(&done.bytes, 1, 91, 0, 4, 7).unwrap().bold,
        Some(false)
    );
}

#[test]
fn a_field_takes_the_format_whole_and_stays_a_field() {
    let num = r#"<a:p><a:r><a:rPr lang="en-US"/><a:t>Trang </a:t></a:r><a:fld id="{B6F15528-21DE-4FAA-801E-634DDDAF4B2C}" type="slidenum"><a:rPr lang="en-US"/><a:t>7</a:t></a:fld></a:p>"#;
    let (input, id) = deck(num);
    // The slide number reads as "1" (one character): "Trang 1" is 7 characters.
    let out = fmt(&input, id, 0, 0, 7, bold());
    let xml = para_xml(&out, id, 0);
    assert!(xml.contains(r#"type="slidenum""#), "{xml}");
    assert_eq!(xml.matches(r#"b="1""#).count(), 2, "{xml}");
    assert_eq!(read_format(&out, 1, id, 0, 0, 7).unwrap().bold, Some(true));
    // A selection that ends inside the text before the field leaves the field alone.
    let part = fmt(&input, id, 0, 0, 3, bold());
    assert_eq!(para_xml(&part, id, 0).matches(r#"b="1""#).count(), 1);
    // Only the field selected: the text before it is untouched.
    let only = fmt(&input, id, 0, 6, 7, bold());
    let runs = runs_of(&only, id, 0);
    assert!(!runs[0].0.contains("b=\"1\""), "{runs:?}");
    assert!(para_xml(&only, id, 0).contains("<a:fld"));
    // The readout of a caret after a field does not refuse.
    assert!(read_format(&input, 1, id, 0, 7, 7).is_ok());
}

/// F-p-levels: a title is bold by inheritance, so the caret toggle (what the format bar sends
/// for a bold word) writes an explicit `b="0"` on that word only; the readout follows.
#[test]
fn a_caret_in_a_title_word_writes_bold_off_on_that_word_only() {
    let (input, id) = deck(&para(&[("", "Doanh thu quý")]));
    assert_eq!(
        read_format(&input, 1, id, 0, 3, 3).unwrap().bold,
        Some(true)
    );
    let off = FormatChange {
        bold: Some(false),
        ..Default::default()
    };
    let out = fmt(&input, id, 0, 0, 5, off);
    let runs = runs_of(&out, id, 0);
    assert_eq!(
        runs.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(),
        ["Doanh", " thu quý"]
    );
    assert!(runs[0].0.contains(r#"b="0""#), "{runs:?}");
    assert!(!runs[1].0.contains("b="), "{runs:?}");
    assert_eq!(read_format(&out, 1, id, 0, 3, 3).unwrap().bold, Some(false));
    assert_eq!(read_format(&out, 1, id, 0, 8, 8).unwrap().bold, Some(true));
}

#[test]
fn bold_over_a_line_break_and_mixed_runs_toggles_on_then_off() {
    let (input, id) = deck(
        r#"<a:p><a:r><a:rPr lang="vi-VN" b="1"/><a:t>Địa chỉ:</a:t></a:r><a:br/><a:r><a:rPr lang="vi-VN" b="0"/><a:t>12 Huệ</a:t></a:r><a:br/><a:r><a:rPr lang="vi-VN" b="0"/><a:t>Thành phố</a:t></a:r></a:p>"#,
    );
    let total = 8 + 1 + 6 + 1 + 9;
    let seen = read_format(&input, 1, id, 0, 0, total).unwrap();
    assert_eq!(seen.bold, None, "mixed reads as none");
    let on = fmt(&input, id, 0, 0, total, bold());
    let x = para_xml(&on, id, 0);
    assert_eq!(x.matches(r#"b="1""#).count(), 5, "{x}");
    assert_eq!(
        read_format(&on, 1, id, 0, 0, total).unwrap().bold,
        Some(true)
    );
    let unbold = FormatChange {
        bold: Some(false),
        ..Default::default()
    };
    let off = fmt(&on, id, 0, 0, total, unbold);
    assert_eq!(para_xml(&off, id, 0).matches(r#"b="0""#).count(), 5);
}

#[test]
fn bold_over_breaks_and_runs_without_a_bold_flag_sets_every_run() {
    let (input, id) = deck(
        r#"<a:p><a:r><a:rPr lang="vi-VN" b="1" dirty="0"/><a:t>Địa chỉ:</a:t></a:r><a:br><a:rPr lang="vi-VN"/></a:br><a:r><a:rPr lang="vi-VN" dirty="0"/><a:t>12 Huệ</a:t></a:r><a:br><a:rPr lang="vi-VN"/></a:br><a:r><a:rPr lang="vi-VN" dirty="0"/><a:t>Thành phố</a:t></a:r></a:p>"#,
    );
    let total = 8 + 1 + 6 + 1 + 9;
    let on = fmt(&input, id, 0, 0, total, bold());
    assert_eq!(para_xml(&on, id, 0).matches(r#"b="1""#).count(), 5);
}
