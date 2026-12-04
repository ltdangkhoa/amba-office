//! Paragraph indents and numbering kinds from the Word page view (WIL1): `w:ind` written as
//! Word writes it, the layout's first-line offset, the five list kinds created once and reused,
//! levels kept, refusals, and the gate on every edit.

use crate::display::Item;
use crate::docx::list_kinds::NumberKind;
use crate::docx::owner_format::{format_span, read_format, FormatChange, Span};
use crate::docx::owner_list::{list_edit, ListAction};
use crate::docx::test_support::{mini, part_text};
use crate::docx_layout::{layout_docx, LayoutOptions};
use crate::gate_docx::verify_docx_edit;
use crate::text::FontLibrary;

fn para(ppr: &str, text: &str) -> String {
    format!(r#"<w:p>{ppr}<w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#)
}

fn caret(i: u32, text: &str) -> Span {
    Span {
        from: i,
        from_text: text.into(),
        from_offset: 0,
        to: i,
        to_text: text.into(),
        to_offset: 0,
    }
}

fn apply(input: &[u8], s: &Span, c: FormatChange) -> Vec<u8> {
    let e = format_span(input, s, &c)
        .unwrap_or_else(|e| panic!("format: {e:?}"))
        .edited;
    let g = verify_docx_edit(input, &e.bytes, &e.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    e.bytes
}

fn ind_of(bytes: &[u8]) -> String {
    let x = part_text(bytes, "word/document.xml");
    match x.find("<w:ind ") {
        Some(a) => x[a..a + x[a..].find("/>").unwrap() + 2].to_string(),
        None => String::new(),
    }
}

fn first(v: i64) -> FormatChange {
    FormatChange {
        first_line: Some(v),
        ..Default::default()
    }
}

fn kind(k: NumberKind) -> FormatChange {
    FormatChange {
        list: Some("number".into()),
        number_kind: Some(k),
        ..Default::default()
    }
}

/// The x of the first glyph run of page 1.
fn first_x(bytes: &[u8]) -> f32 {
    let d = layout_docx(bytes, &FontLibrary::bundled(), &LayoutOptions::default()).expect("layout");
    d.pages[0]
        .list
        .items
        .iter()
        .find_map(|i| match i {
            Item::Glyphs(g) => Some(g.x),
            _ => None,
        })
        .expect("glyphs")
}

#[test]
fn a_first_line_indent_is_written_in_twips_and_laid_out() {
    let doc = mini(&para("", "Kính gửi"));
    let s = caret(0, "Kính gửi");
    let out = apply(&doc, &s, first(720));
    assert_eq!(ind_of(&out), r#"<w:ind w:firstLine="720"/>"#);
    assert!((first_x(&out) - first_x(&doc) - 36.0).abs() < 0.01);
    assert_eq!(read_format(&out, &s).unwrap().indent_first, Some(36.0));
}

#[test]
fn hanging_replaces_first_line_and_keeps_word_attribute_order() {
    let doc = mini(&para(
        r#"<w:pPr><w:ind w:firstLineChars="200" w:firstLine="720"/></w:pPr>"#,
        "Điều 1",
    ));
    let s = caret(0, "Điều 1");
    let c = FormatChange {
        left_indent: Some(1440),
        right_indent: Some(360),
        first_line: Some(-720),
        ..Default::default()
    };
    let out = apply(&doc, &s, c);
    assert_eq!(
        ind_of(&out),
        r#"<w:ind w:left="1440" w:right="360" w:hanging="720"/>"#
    );
    let r = read_format(&out, &s).unwrap();
    assert_eq!(
        (r.indent_left, r.indent_right, r.indent_first),
        (Some(72.0), Some(18.0), Some(-36.0))
    );
}

#[test]
fn no_special_indent_drops_it_unless_the_style_indents() {
    let doc = mini(&para(r#"<w:pPr><w:ind w:hanging="360"/></w:pPr>"#, "Một"));
    let out = apply(&doc, &caret(0, "Một"), first(0));
    assert!(!part_text(&out, "word/document.xml").contains("<w:ind"));
    // A list paragraph keeps an explicit zero over its level's hanging indent.
    let listed = apply(&doc, &caret(0, "Một"), kind(NumberKind::Decimal));
    let out = apply(&listed, &caret(0, "Một"), first(0));
    assert_eq!(ind_of(&out), r#"<w:ind w:firstLine="0"/>"#);
}

#[test]
fn indents_beyond_word_limits_are_refused() {
    let doc = mini(&para("", "Một"));
    assert!(format_span(&doc, &caret(0, "Một"), &first(40_000)).is_err());
    let both = FormatChange {
        indent: Some(1),
        left_indent: Some(720),
        ..Default::default()
    };
    assert!(format_span(&doc, &caret(0, "Một"), &both).is_err());
}

#[test]
fn each_list_kind_is_created_once_and_reads_back() {
    let texts = ["Một", "Hai", "Ba"];
    let body: String = texts.iter().map(|t| para("", t)).collect();
    let mut doc = mini(&body);
    for k in [
        NumberKind::Decimal,
        NumberKind::Legal,
        NumberKind::LetterParen,
        NumberKind::RomanParen,
        NumberKind::UpperRoman,
    ] {
        let before = part_text(&doc, "word/numbering.xml")
            .matches("<w:abstractNum ")
            .count();
        doc = apply(&doc, &caret(0, "Một"), kind(k));
        doc = apply(&doc, &caret(2, "Ba"), kind(k));
        let num = part_text(&doc, "word/numbering.xml");
        assert_eq!(
            num.matches("<w:abstractNum ").count(),
            before + 1,
            "{k:?}: {num}"
        );
        assert_eq!(
            read_format(&doc, &caret(0, "Một")).unwrap().number_kind,
            Some(k)
        );
        assert_eq!(
            read_format(&doc, &caret(2, "Ba")).unwrap().number_kind,
            Some(k)
        );
    }
    let num = part_text(&doc, "word/numbering.xml");
    for text in ["%1.%2.%3.", "%1)", "upperRoman"] {
        assert!(num.contains(text), "{text}: {num}");
    }
}

#[test]
fn a_kind_on_a_list_item_keeps_its_level_and_tab_still_moves_it() {
    let doc = mini(&para("", "Khoản"));
    let s = caret(0, "Khoản");
    let legal = apply(&doc, &s, kind(NumberKind::Legal));
    let e = list_edit(&legal, &s, ListAction::Indent).unwrap().edited;
    assert!(verify_docx_edit(&legal, &e.bytes, &e.scope, None).ok);
    let r = read_format(&e.bytes, &s).unwrap();
    assert_eq!(
        (r.list_level, r.number_kind),
        (Some(1), Some(NumberKind::Legal))
    );
    let letters = apply(&e.bytes, &s, kind(NumberKind::LetterParen));
    let r = read_format(&letters, &s).unwrap();
    assert_eq!(
        (r.list_level, r.number_kind),
        (Some(1), Some(NumberKind::LetterParen))
    );
    // The same kind again changes nothing.
    assert!(format_span(&letters, &s, &kind(NumberKind::LetterParen)).is_err());
}
