//! Floating pictures and text boxes, JPEG pictures, nested tables and pictures inside a
//! line of text.

use super::fixture::{
    anchor, p, pic_graphic, picture, position, r, tc, tiny_jpeg, tiny_png, txbx_graphic, Fx,
};
use super::{layout, runs};
use crate::display::{Item, Rect};
use crate::docx_layout::PagedDocument;

const NORMAL: &str = r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>"#;
const LEFT: f32 = 85.05;
const TOP: f32 = 56.7;

fn doc(body: String, images: Vec<Vec<u8>>) -> PagedDocument {
    layout(
        &Fx {
            styles: NORMAL.into(),
            body,
            images,
            ..Fx::default()
        }
        .build(),
    )
}

fn image_dests(d: &PagedDocument, page: usize) -> Vec<(usize, Rect)> {
    d.pages[page]
        .list
        .items
        .iter()
        .enumerate()
        .filter_map(|(k, i)| match i {
            Item::Image { dest, .. } => Some((k, *dest)),
            _ => None,
        })
        .collect()
}

fn long_text() -> String {
    "Lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor ".repeat(12)
}

#[test]
fn square_wrap_shortens_lines_beside_the_picture() {
    let pos = position("margin", 0.0, "paragraph", 0.0);
    let float = anchor(
        &format!(r#"{pos}<wp:wrapSquare wrapText="bothSides"/>"#),
        100.0,
        80.0,
        &pic_graphic(1),
    );
    let body = format!("<w:p>{float}{}</w:p>", r("", &long_text()));
    let d = doc(body, vec![tiny_png()]);
    let (_, dest) = image_dests(&d, 0)[0];
    assert!(
        (dest.x - LEFT).abs() < 0.01 && (dest.y - TOP).abs() < 0.01,
        "{dest:?}"
    );
    let rs = runs(&d.pages[0].list);
    let beside: Vec<_> = rs.iter().filter(|g| g.y < dest.bottom()).collect();
    let below: Vec<_> = rs.iter().filter(|g| g.y > dest.bottom() + 15.0).collect();
    assert!(beside.len() >= 3 && !below.is_empty());
    assert!(
        beside.iter().all(|g| g.x >= dest.right() - 0.01),
        "text right of the picture"
    );
    assert!(
        below.iter().any(|g| (g.x - LEFT).abs() < 0.01),
        "full width below it"
    );
    // Wrapped lines are part of the paragraph's single fragment.
    assert_eq!(d.fragments.iter().filter(|f| f.paragraph == 0).count(), 1);
}

#[test]
fn top_and_bottom_wrap_pushes_text_below() {
    let pos = position("column", 0.0, "paragraph", 0.0);
    let float = anchor(
        &format!("{pos}<wp:wrapTopAndBottom/>"),
        200.0,
        120.0,
        &pic_graphic(1),
    );
    let body = format!(
        "<w:p>{float}{}</w:p>{}",
        r("", "Caption text"),
        p(None, "", "Next")
    );
    let d = doc(body, vec![tiny_png()]);
    let (_, dest) = image_dests(&d, 0)[0];
    let rs = runs(&d.pages[0].list);
    let cap = rs.iter().find(|g| g.text.contains("Caption")).unwrap();
    assert!(cap.y > dest.bottom(), "{} {:?}", cap.y, dest);
    assert!((cap.x - LEFT).abs() < 0.01);
}

#[test]
fn wrap_none_behind_text_is_drawn_first() {
    let pos = position("page", 300.0, "page", 60.0);
    let float = anchor(
        &format!("{pos}<wp:wrapNone/>"),
        150.0,
        150.0,
        &pic_graphic(1),
    )
    .replace(r#"behindDoc="0""#, r#"behindDoc="1""#);
    let body = format!("<w:p>{}{float}</w:p>", r("", &long_text()));
    let d = doc(body, vec![tiny_png()]);
    let (k, dest) = image_dests(&d, 0)[0];
    assert_eq!(k, 1, "right after the page fill");
    assert!((dest.x - 300.0).abs() < 0.01 && (dest.y - 60.0).abs() < 0.01);
    // No wrapping: the text runs across the picture.
    let rs = runs(&d.pages[0].list);
    assert!(rs.iter().all(|g| (g.x - LEFT).abs() < 0.01));
}

#[test]
fn text_box_content_is_laid_out_inside_the_box() {
    let pos = position("margin", 250.0, "paragraph", 10.0);
    let inner = p(None, "", "BOX TEXT inside a small box");
    let float = anchor(
        &format!(r#"{pos}<wp:wrapSquare wrapText="bothSides"/>"#),
        120.0,
        60.0,
        &txbx_graphic(&inner),
    );
    let body = format!("<w:p>{float}{}</w:p>", r("", "Anchor"));
    let d = doc(body, Vec::new());
    let rs = runs(&d.pages[0].list);
    let bx = Rect::new(LEFT + 250.0, TOP + 10.0, 120.0, 60.0);
    let inside: Vec<_> = rs.iter().filter(|g| g.text.contains("BOX")).collect();
    assert_eq!(inside.len(), 1);
    // Default insets: 7.2 pt left, 3.6 pt top.
    assert!((inside[0].x - (bx.x + 7.2)).abs() < 0.01, "{}", inside[0].x);
    assert!(inside[0].y > bx.y && inside[0].y < bx.bottom());
    // The box is filled; its paragraph is not a body paragraph.
    assert!(d.pages[0].list.items.iter().any(|i| matches!(
        i,
        Item::FillRect { rect, .. } if (rect.x - bx.x).abs() < 0.01 && (rect.w - 120.0).abs() < 0.01
    )));
    assert_eq!(d.texts.len(), 1);
}

#[test]
fn jpeg_pictures_stay_jpeg_and_are_drawn() {
    let body = format!("<w:p>{}</w:p>", picture(1, 40.0, 40.0));
    let d = doc(body, vec![tiny_jpeg()]);
    let list = &d.pages[0].list;
    assert_eq!(list.images.len(), 1);
    assert_eq!(list.images[0].mime, "image/jpeg");
    // Small enough at the size shown: the file's own bytes, not encoded again.
    assert_eq!(list.images[0].data[..], tiny_jpeg());
    let png = crate::display::render_png(list, super::fonts(), 1.0).unwrap();
    let img = tiny_skia::Pixmap::decode_png(&png).unwrap();
    let px = img
        .pixel((LEFT + 20.0) as u32, (TOP + 20.0) as u32)
        .unwrap();
    assert!(
        px.red() < 200 && px.red() > 60,
        "grey JPEG pixels drawn: {px:?}"
    );
}

#[test]
fn nested_table_is_laid_out_in_the_cell() {
    let grid2 = r#"<w:tblGrid><w:gridCol w:w="1000"/><w:gridCol w:w="1000"/></w:tblGrid>"#;
    let inner = format!(
        r#"<w:tbl><w:tblPr><w:tblLayout w:type="fixed"/></w:tblPr>{grid2}<w:tr>{}{}</w:tr><w:tr>{}{}</w:tr></w:tbl>"#,
        tc("", &["a"]),
        tc("", &["b"]),
        tc("", &["c"]),
        tc("", &["d"])
    );
    let outer = format!(
        r#"<w:tbl><w:tblPr><w:tblLayout w:type="fixed"/></w:tblPr><w:tblGrid><w:gridCol w:w="6000"/></w:tblGrid><w:tr><w:tc><w:tcPr/>{}{inner}{}</w:tc></w:tr></w:tbl>"#,
        p(None, "", "above"),
        p(None, "", "below")
    );
    let d = doc(outer, Vec::new());
    let place = |i: u32| d.place_of(i).unwrap().rect;
    // Paragraphs: above, a, b, c, d, below.
    let content_left = LEFT + 5.4;
    assert!((place(0).x - content_left).abs() < 0.01);
    assert!(
        (place(1).x - (content_left + 5.4)).abs() < 0.01,
        "{:?}",
        place(1)
    );
    assert!(
        (place(2).x - (content_left + 50.0 + 5.4)).abs() < 0.01,
        "{:?}",
        place(2)
    );
    assert!((place(2).w - (50.0 - 10.8)).abs() < 0.01);
    assert!((place(3).y - place(1).y) > 5.0 && (place(3).x - place(1).x).abs() < 0.01);
    assert!(place(1).y >= place(0).bottom() - 0.01);
    assert!(place(5).y >= place(3).bottom());
}

#[test]
fn inline_picture_sits_on_the_baseline_inside_the_line() {
    let body = format!(
        "<w:p>{}{}{}</w:p>{}",
        r("", "Before "),
        picture(1, 30.0, 40.0),
        r("", " after"),
        p(None, "", "Next line")
    );
    let d = doc(body, vec![tiny_png()]);
    let (_, dest) = image_dests(&d, 0)[0];
    let rs = runs(&d.pages[0].list);
    let before = rs.iter().find(|g| g.text.starts_with("Before")).unwrap();
    let after = rs.iter().find(|g| g.text.contains("after")).unwrap();
    assert!(dest.x > before.x + 20.0 && after.x >= dest.right() - 0.01);
    // Same baseline: the picture's bottom edge on it.
    assert!((before.y - after.y).abs() < 0.01 && (dest.bottom() - before.y).abs() < 0.01);
    // The line grew to hold the picture.
    assert!((dest.y - TOP).abs() < 0.01, "{dest:?}");
    assert!(d.place_of(1).unwrap().rect.y > dest.bottom());
    // No placeholder glyphs are drawn.
    assert!(rs.iter().all(|g| !g.text.contains('\u{FFFC}')));
}

#[test]
fn the_pages_of_a_document_share_the_bytes_of_a_picture() {
    let shown = format!("<w:p>{}</w:p>", picture(1, 40.0, 40.0));
    let turn = r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#;
    let d = doc(format!("{shown}{turn}{shown}"), vec![tiny_jpeg()]);
    assert_eq!(d.pages.len(), 2);
    let on = |page: usize| &d.pages[page].list.images[0].data;
    assert!(on(0).shares(on(1)));
}
