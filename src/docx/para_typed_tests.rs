//! What typed text would write, against what the edits write.

use super::*;
use crate::docx::owner_format::style_sheet;
use crate::docx::para_delete::{delete_break, delete_range};
use crate::docx::para_edit::{edit_paragraph_text_at, LayoutText};
use crate::docx::para_split::split_paragraph_typed;
use crate::docx::test_support::mini;

/// The paragraphs of a document, as XML.
fn written(bytes: &[u8]) -> Vec<String> {
    let mut doc = Document::open(bytes.to_vec()).unwrap();
    let body = doc.body().unwrap();
    let paras = body.els().filter(|e| e.local() == "p");
    paras.map(|p| format!("{p:?}")).collect()
}

fn typed(bytes: &[u8], first: u32, t: &Typing<'_>) -> Result<Vec<String>, ParaError> {
    let mut doc = Document::open(bytes.to_vec()).unwrap();
    let (mut styles, _) = style_sheet(&mut doc)?;
    let held = Held::take(&mut doc, first, t.expected.len())?;
    let held = held.typed(t, &mut styles)?;
    Ok(held.blocks.iter().map(|p| format!("{p:?}")).collect())
}

fn three() -> Vec<u8> {
    let run = |ppr: &str, rpr: &str, text: &str| {
        format!("<w:p><w:pPr>{ppr}</w:pPr><w:r><w:rPr>{rpr}</w:rPr><w:t>{text}</w:t></w:r></w:p>")
    };
    mini(
        &[
            run(r#"<w:jc w:val="both"/>"#, "<w:b/>", "alpha one"),
            run("", "<w:i/>", "beta two"),
            run("", "", "gamma three"),
        ]
        .concat(),
    )
}

fn strings(of: &[&str]) -> Vec<String> {
    of.iter().map(|s| s.to_string()).collect()
}

#[test]
fn enter_with_typed_text_writes_the_same_paragraphs() {
    let bytes = three();
    let (expected, texts) = (strings(&["beta two"]), strings(&["bexta", " two"]));
    let t = Typing {
        first: 0,
        expected: &expected,
        texts: &texts,
        caret: Some((0, 3)),
        cut: None,
        format: None,
        breaks: &[],
    };
    let real = split_paragraph_typed(&bytes, 1, "beta two", "bexta two", Some(3), 5).unwrap();
    assert_eq!(
        typed(&bytes, 1, &t).unwrap(),
        written(&real.edited.bytes)[1..3]
    );
}

/// The typed letter is the first of the text that goes, so the texts alone do not tell them apart.
#[test]
fn text_typed_over_a_selection_has_the_format_in_front_of_it() {
    let run = |rpr: &str, text: &str| {
        format!("<w:r><w:rPr>{rpr}</w:rPr><w:t xml:space=\"preserve\">{text}</w:t></w:r>")
    };
    let first = run("<w:b/>", "alpha ") + &run("<w:i/>", "one");
    let paras = [
        first,
        run("", "beta two"),
        run("<w:strike/>", "gamma three"),
    ];
    let bytes = mini(&paras.map(|p| format!("<w:p>{p}</w:p>")).concat());
    let expected = strings(&["alpha one", "beta two", "gamma three"]);
    for (word, all) in [("o", "alpha omma three"), ("onex", "alpha onexmma three")] {
        let (texts, caret) = (strings(&[all]), 6 + word.len());
        let t = Typing {
            first: 0,
            expected: &expected,
            texts: &texts,
            caret: Some((0, caret)),
            cut: Some(6),
            format: None,
            breaks: &[],
        };
        let cut = delete_range(&bytes, 0, "alpha one", 6, 2, "gamma three", 2).unwrap();
        assert_eq!(cut.text, "alpha mma three");
        let real = edit_paragraph_text_at(&cut.edited.bytes, 0, &cut.text, all, Some(caret));
        let file = written(&real.unwrap().edited.bytes);
        let alone = typed(&bytes, 0, &t).unwrap();
        assert_eq!(alone[0], file[0], "{word}");
        assert!(!alone[0].contains("\"w:i\""), "{word}: {}", alone[0]);
    }
}

#[test]
fn a_break_that_goes_can_take_its_paragraph_along() {
    let break_ = r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#;
    let next = r#"<w:p><w:pPr><w:jc w:val="both"/></w:pPr><w:r><w:t>next</w:t></w:r></w:p>"#;
    let bytes = mini(&[break_, next].concat());
    let (expected, texts) = (strings(&["", "next"]), strings(&["next"]));
    let t = Typing {
        first: 0,
        expected: &expected,
        texts: &texts,
        caret: Some((0, 0)),
        cut: None,
        format: None,
        breaks: &[(0, 0, true)],
    };
    let real = delete_break(&bytes, 0, "", 0, true).unwrap();
    assert_eq!(real.text, "next");
    assert_eq!(typed(&bytes, 0, &t).unwrap(), written(&real.edited.bytes));
    // Without its paragraph, and then the two are joined.
    let t = Typing {
        breaks: &[(0, 0, false)],
        ..t
    };
    let joined = typed(&bytes, 0, &t).unwrap();
    assert!(
        joined.len() == 1 && !joined[0].contains("w:br"),
        "{joined:?}"
    );
}

/// The ends of a range alone say what the whole range does, and what may not go is refused.
#[test]
fn a_range_is_known_by_its_ends() {
    let bytes = three();
    let mut doc = Document::open(bytes.clone()).unwrap();
    let (mut styles, _) = style_sheet(&mut doc).unwrap();
    let ends = Held::take_ends(&mut doc, 0, 2).unwrap();
    let (expected, texts) = (
        strings(&["alpha one", "gamma three"]),
        strings(&["alpha xmma three"]),
    );
    let t = Typing {
        first: 0,
        expected: &expected,
        texts: &texts,
        caret: Some((0, 7)),
        cut: None,
        format: None,
        breaks: &[],
    };
    let ends = ends.typed(&t, &mut styles).unwrap();
    let all = strings(&["alpha one", "beta two", "gamma three"]);
    let whole = typed(
        &bytes,
        0,
        &Typing {
            expected: &all,
            ..t
        },
    )
    .unwrap();
    let bold = |x: &str| x.matches("\"w:b\"").count();
    assert_eq!(LayoutText::of(&ends.blocks[0]).text, texts[0]);
    assert_eq!(bold(&whole[0]), bold(&format!("{:?}", ends.blocks[0])));

    let run = |t: &str| format!("<w:p><w:r><w:t>{t}</w:t></w:r></w:p>");
    let field = r#"<w:p><w:fldSimple w:instr=" DATE "><w:r><w:t>1</w:t></w:r></w:fldSimple></w:p>"#;
    let bytes = mini(&[run("a"), field.to_string(), run("b")].concat());
    let mut doc = Document::open(bytes).unwrap();
    let refused = Held::take_ends(&mut doc, 0, 2).unwrap_err();
    assert_eq!(refused, ParaRefusal::Field.into());
}

#[test]
fn paragraphs_that_are_not_there_are_refused() {
    let mut doc = Document::open(three()).unwrap();
    let gone = Held::take(&mut doc, 2, 2).unwrap_err();
    assert_eq!(gone, ParaRefusal::NotFound.into());
}
