//! Header, footer and text-box paragraphs as addressable stories (W3, typing there): the layout
//! lists them with the address an edit names them by, places each one on every page it is drawn
//! on, and shows an edited header's text on every page that uses it.

use super::fixture::{anchor, p, position, txbx_graphic, Fx, A4};
use super::{layout, page_text};
use crate::docx::para_edit::edit_paragraph_text;
use crate::docx::target::{within, ParaScope};
use crate::docx_layout::{StoryKind, STORY_BASE};

const NORMAL: &str = r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>"#;
const BREAK: &str = r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#;

fn package() -> Vec<u8> {
    let float = anchor(
        &format!(
            "{}<wp:wrapNone/>",
            position("margin", 200.0, "paragraph", 10.0)
        ),
        150.0,
        50.0,
        &txbx_graphic(&format!(
            "{}{}",
            p(None, "", "Box one"),
            p(None, "", "Box two")
        )),
    );
    let body = format!(
        "<w:p>{float}<w:r><w:t>Alpha</w:t></w:r></w:p>{BREAK}{}{BREAK}{}",
        p(None, "", "Beta"),
        p(None, "", "Gamma")
    );
    Fx {
        styles: NORMAL.into(),
        body,
        sect: format!(
            r#"<w:headerReference w:type="default" r:id="rIdH1"/><w:footerReference w:type="default" r:id="rIdF1"/>{A4}"#
        ),
        headers: vec![format!("{}{}", p(None, "", "Head one"), p(None, "", "Head two"))],
        footers: vec![p(None, "", "Foot")],
        ..Fx::default()
    }
    .build()
}

#[test]
fn headers_footers_and_text_boxes_are_listed_with_their_address() {
    let d = layout(&package());
    assert_eq!(d.pages.len(), 3);
    let sid = |kind: StoryKind, index: u32| -> u32 {
        d.stories
            .iter()
            .position(|s| s.kind == kind && s.index == index)
            .expect("story") as u32
    };
    let text = |sid: u32| d.stories[sid as usize].text.as_str();
    // The body (text boxes) is read first, then the parts.
    assert_eq!(d.stories.len(), 5);
    let (b1, b2) = (sid(StoryKind::TextBox, 0), sid(StoryKind::TextBox, 1));
    assert_eq!((text(b1), text(b2)), ("Box one", "Box two"));
    assert!(b1 < 2 && b2 < 2);
    assert_eq!((d.stories[0].host, d.stories[0].ordinal), (0, 0));
    let (h1, h2, ft) = (
        sid(StoryKind::Header, 0),
        sid(StoryKind::Header, 1),
        sid(StoryKind::Footer, 0),
    );
    assert_eq!(
        (text(h1), text(h2), text(ft)),
        ("Head one", "Head two", "Foot")
    );
    assert_eq!(
        d.stories[h1 as usize].part.as_deref(),
        Some("word/header1.xml")
    );
    assert_eq!(
        d.stories[ft as usize].part.as_deref(),
        Some("word/footer1.xml")
    );
    // The header and footer are drawn on every page, the box on the first only.
    let on = |sid: u32| -> Vec<u32> {
        d.story_fragments
            .iter()
            .filter(|f| f.paragraph == STORY_BASE + sid)
            .map(|f| f.page)
            .collect()
    };
    assert_eq!(on(b1), vec![0]);
    assert_eq!(on(h1), vec![0, 1, 2]);
    assert_eq!(on(h2), vec![0, 1, 2]);
    assert_eq!(on(ft), vec![0, 1, 2]);
    // The header paragraphs stack below each other near the top, the footer near the bottom.
    let f = |sid: u32| {
        d.story_fragments
            .iter()
            .find(|f| f.paragraph == STORY_BASE + sid)
            .unwrap()
    };
    assert!(f(h1).rect.y < f(h2).rect.y && f(h2).rect.y < 100.0);
    assert!(f(ft).rect.y > 700.0);
    // The box paragraphs sit inside the box.
    assert!(f(b1).rect.x > 85.0 + 200.0 && f(b1).rect.y < f(b2).rect.y);
    // Body paragraphs keep their ids and count.
    assert_eq!(d.texts.iter().filter(|t| !t.is_empty()).count(), 3);
}

#[test]
fn an_edited_header_is_drawn_on_every_page_that_uses_it() {
    let bytes = package();
    let scope = ParaScope::Part("word/header1.xml".into());
    let edited = within(&scope, || {
        edit_paragraph_text(&bytes, 0, "Head one", "Head ONE edited")
    })
    .unwrap_or_else(|e| panic!("refused: {e:?}"));
    let d = layout(&edited.edited.bytes);
    assert_eq!(d.pages.len(), 3);
    for (i, page) in d.pages.iter().enumerate() {
        let text = page_text(&page.list);
        assert!(text.contains("Head ONE edited"), "page {i}: {text}");
        assert!(!text.contains("Head one"));
    }
    let head = d
        .stories
        .iter()
        .find(|s| s.kind == StoryKind::Header && s.index == 0)
        .unwrap();
    assert_eq!(head.text, "Head ONE edited");
    // The footer and the other header paragraph are untouched.
    assert!(page_text(&d.pages[2].list).contains("Foot"));
    assert!(page_text(&d.pages[1].list).contains("Head two"));
}
