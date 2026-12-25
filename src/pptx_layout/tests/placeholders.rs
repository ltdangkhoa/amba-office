//! Empty text placeholders (F-p3-placeholders): listed with their box and prompt, never drawn;
//! creating the missing shape through the paragraph editor round-trips through the layout.

use super::fixture::{runs, DeckSpec, SlideSpec};
use crate::pptx::new_text::{create_text_shape, NewTextShape};

/// Title (own frame) and a content placeholder whose prompt the layout customises.
const LAYOUT: &str = r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Title"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="1270000" y="2540000"/><a:ext cx="9652000" cy="1270000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle><a:lvl1pPr><a:defRPr sz="3200"/></a:lvl1pPr></a:lstStyle><a:p><a:r><a:t>Click to edit Master title style</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="3" name="Content"/><p:cNvSpPr/><p:nvPr><p:ph idx="1" custPrompt="1"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="1270000" y="4000000"/><a:ext cx="9652000" cy="2000000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>Add the figures</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:nvSpPr><p:cNvPr id="4" name="Footer"/><p:cNvSpPr/><p:nvPr><p:ph type="ftr" idx="11"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="100000" cy="100000"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr/></a:p></p:txBody></p:sp>"#;

/// A slide with only a title shape that has no text body.
const SLIDE_TITLE_ONLY: &str = r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp>"#;

fn deck() -> DeckSpec {
    DeckSpec {
        layout_tree: LAYOUT.into(),
        ..DeckSpec::default()
    }
    .with_slide(SlideSpec::new(SLIDE_TITLE_ONLY))
}

#[test]
fn an_empty_title_and_a_missing_body_are_listed_but_never_drawn() {
    let d = deck().layout();
    let s = &d.slides[0];
    assert!(runs(&s.list).is_empty(), "no prompt in the display list");
    assert!(s.texts.is_empty());
    assert_eq!(s.placeholders.len(), 2, "{:?}", s.placeholders);
    let title = &s.placeholders[0];
    assert_eq!(
        (
            title.shape.as_deref(),
            title.role.as_str(),
            title.ph_type.as_str()
        ),
        (Some("2"), "title", "title")
    );
    assert!((title.rect.x - 100.0).abs() < 0.01 && (title.rect.y - 200.0).abs() < 0.01);
    assert_eq!(title.size, Some(32.0));
    let look = title.look.as_ref().unwrap();
    assert_eq!(look.size, 32.0);
    assert_eq!(look.color, crate::color::Rgba::rgb(0x1F, 0x4E, 0x79));
    assert!(look.font.starts_with("700 32px"), "{}", look.font);
    assert_eq!(title.prompt, None, "the stock layout prompt is not custom");
    let body = &s.placeholders[1];
    assert_eq!(
        (body.shape.as_deref(), body.role.as_str(), body.idx),
        (None, "body", 1)
    );
    assert_eq!(body.prompt.as_deref(), Some("Add the figures"));
    assert!((body.rect.y - 4_000_000.0 / 12_700.0).abs() < 0.01);
    // The footer placeholder is not listed.
    assert!(s.placeholders.iter().all(|p| p.ph_type != "ftr"));
}

#[test]
fn typed_placeholders_leave_the_list_and_draw_their_text() {
    let bytes = deck().bytes();
    // The title shape exists: the text goes in through the paragraph editor.
    let t = crate::pptx::para_edit::edit_paragraph_text(&bytes, 1, 2, 0, "Tiêu đề").unwrap();
    // The body is created from the layout.
    let b = create_text_shape(
        &t.bytes,
        1,
        &NewTextShape::Placeholder {
            ph_type: None,
            idx: 1,
        },
        "Nội dung",
    )
    .unwrap();
    let d = crate::pptx_layout::layout_pptx(
        &b.bytes,
        &crate::text::FontLibrary::bundled(),
        &Default::default(),
    )
    .unwrap();
    let s = &d.slides[0];
    assert!(s.placeholders.is_empty(), "{:?}", s.placeholders);
    assert_eq!(s.title, "Tiêu đề");
    let id = b.shape_id.to_string();
    let texts: Vec<_> = s
        .texts
        .iter()
        .map(|t| (t.shape.as_str(), t.text.as_str(), t.shape_para))
        .collect();
    assert_eq!(
        texts,
        vec![
            ("2", "Tiêu đề", Some(0)),
            (id.as_str(), "Nội dung", Some(0))
        ]
    );
    // The new body inherits the layout's frame.
    let r = s.texts[1].rect;
    assert!(r.x >= 100.0 && r.y >= 4_000_000.0 / 12_700.0 - 1.0, "{r:?}");
}
