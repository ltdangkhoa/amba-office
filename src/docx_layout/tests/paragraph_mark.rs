//! WH-fix-C: what an editor needs to draw text typed into an empty paragraph before the new
//! layout (the mark's font, caret x and baseline), and where a page's body ends.

use super::fixture::{p, r, Fx, A4};
use super::{layout, runs};
use crate::display::css_font;

/// Left margin of [`A4`], points.
const LEFT: f32 = 1701.0 / 20.0;
const MARK: &str = r#"<w:ind w:left="720"/><w:rPr><w:rFonts w:ascii="Cambria" w:hAnsi="Cambria"/><w:sz w:val="26"/></w:rPr>"#;

fn doc(body: String) -> super::PagedDocument {
    layout(
        &Fx {
            body,
            sect: A4.into(),
            ..Fx::default()
        }
        .build(),
    )
}

#[test]
fn an_empty_paragraph_tells_its_mark_as_typed_text_will_be_drawn() {
    let empty = doc([p(None, "", "Trước"), p(None, MARK, "")].concat());
    let mark = empty.fragments[1]
        .mark
        .as_ref()
        .expect("an empty paragraph has its mark");
    assert!(
        empty.fragments[0].mark.is_none(),
        "a paragraph with text has none"
    );
    assert!((mark.x - (LEFT + 36.0)).abs() < 0.5, "caret x {}", mark.x);
    assert!((mark.size - 13.0).abs() < 0.01);

    // The same paragraph with one character typed, in the mark's run properties.
    let rpr = r#"<w:rFonts w:ascii="Cambria" w:hAnsi="Cambria"/><w:sz w:val="26"/>"#;
    let typed = doc([
        p(None, "", "Trước"),
        format!(r#"<w:p><w:pPr>{MARK}</w:pPr>{}</w:p>"#, r(rpr, "X")),
    ]
    .concat());
    let list = &typed.pages[0].list;
    let x = runs(list)
        .into_iter()
        .find(|g| g.text == "X")
        .expect("typed run");
    assert!(
        (x.y - mark.baseline).abs() < 0.01,
        "baseline {} vs {}",
        x.y,
        mark.baseline
    );
    assert!((x.x - mark.x).abs() < 0.01, "x {} vs {}", x.x, mark.x);
    let font = &list.fonts[x.font.0 as usize];
    assert_eq!(css_font(font, x.size), mark.font);
}

#[test]
fn a_page_tells_where_its_body_ends() {
    let d = doc(p(None, "", "Một"));
    // A4 is 16838 twips tall with a 1134-twip bottom margin.
    let bottom = (16838.0 - 1134.0) / 20.0;
    assert!(
        (d.pages[0].body_bottom - bottom).abs() < 0.01,
        "{}",
        d.pages[0].body_bottom
    );
}
