//! Floating objects anchored in a table cell.

use super::fixture::{anchor, p, pic_graphic, position, tc, tiny_png, txbx_graphic, Fx};
use super::{layout, runs};
use crate::display::{Item, Rect};
use crate::docx_layout::PagedDocument;

const SQUARE: &str = r#"<wp:wrapSquare wrapText="bothSides"/>"#;
const NONE: &str = "<wp:wrapNone/>";
const LONG: &str = "Nội dung của ô bên cạnh hình, đủ dài để xuống dòng nhiều lần trong ô này. ";

/// A box of 60 × 40 points with "Hộp" in it.
fn boxed((h_rel, x, v_rel, y): (&str, f32, &str, f32), wrap: &str) -> String {
    let at = position(h_rel, x, v_rel, y);
    let graphic = txbx_graphic(&p(None, "", "Hộp"));
    anchor(&format!("{at}{wrap}"), 60.0, 40.0, &graphic)
}

fn with(object: &str, text: &str) -> String {
    format!(r#"<w:p>{object}<w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#)
}

fn table(rows: &[[String; 2]]) -> String {
    let cell = |c: &String| format!("<w:tc><w:tcPr/>{c}</w:tc>");
    let row = |r: &[String; 2]| format!("<w:tr>{}{}</w:tr>", cell(&r[0]), cell(&r[1]));
    let rows: String = rows.iter().map(row).collect();
    format!(
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="4000"/><w:gridCol w:w="4000"/></w:tblGrid>{rows}</w:tbl>"#
    )
}

/// Two rows; the right cell of the first one, paragraph 1, has `content`.
fn beside(content: String) -> PagedDocument {
    beside_in("", content)
}

/// The same with these settings.
fn beside_in(settings: &str, content: String) -> PagedDocument {
    let plain = |t: &str| p(None, "", t);
    let rows = [[plain("Trái"), content], [plain("Dưới"), plain("x")]];
    let fx = Fx {
        body: table(&rows) + &plain("Cuối"),
        images: vec![tiny_png()],
        settings: settings.into(),
        ..Fx::default()
    };
    layout(&fx.build())
}

/// The page and box of the filled rectangle of [`boxed`].
fn found(d: &PagedDocument) -> (usize, Rect) {
    let mut all = Vec::new();
    for (n, page) in d.pages.iter().enumerate() {
        for item in &page.list.items {
            match item {
                Item::FillRect { rect, .. } if (rect.w - 60.0).abs() < 0.1 => all.push((n, *rect)),
                _ => {}
            }
        }
    }
    assert_eq!(all.len(), 1, "drawn once");
    all[0]
}

/// The first cell a paragraph is in.
fn cell(d: &PagedDocument, paragraph: u32) -> Rect {
    let mut all = d.fragments.iter();
    let f = all.find(|f| f.paragraph == paragraph);
    f.and_then(|f| f.cell).expect("in a cell")
}

/// Left edge and baseline of the run of the first page that starts with `text`.
fn at(d: &PagedDocument, text: &str) -> (f32, f32) {
    let mut runs = runs(&d.pages[0].list).into_iter();
    let run = runs.find(|r| r.text.starts_with(text));
    let run = run.unwrap_or_else(|| panic!("no {text:?}"));
    (run.x, run.y)
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.6
}

#[test]
fn a_picture_in_a_cell_is_drawn() {
    let at = position("column", 0.0, "paragraph", 0.0);
    let picture = anchor(&format!("{at}{SQUARE}"), 60.0, 40.0, &pic_graphic(1));
    let d = beside(with(&picture, "Chữ"));
    let items = d.pages[0].list.items.iter();
    let images = items.filter(|i| matches!(i, Item::Image { .. })).count();
    assert_eq!(images, 1);
}

#[test]
fn a_box_in_front_of_the_text_of_a_cell_leaves_the_row_alone() {
    let without = beside(with("", "Chữ"));
    let object = boxed(("column", 10.0, "paragraph", 5.0), NONE);
    let d = beside(with(&object, "Chữ"));
    let (_, r) = found(&d);
    let (x, _) = at(&d, "Chữ");
    assert!(
        near(r.x, x + 10.0) && near(r.y, cell(&d, 1).y + 5.0),
        "{r:?}"
    );
    assert_eq!(cell(&d, 1), cell(&without, 1));
    assert!(at(&d, "Hộp").0 > r.x);
    assert_eq!(d.story_fragments.len(), 1, "its text can be clicked");
}

#[test]
fn text_keeps_clear_of_an_object_and_the_cell_holds_it() {
    let object = boxed(("column", 0.0, "paragraph", 0.0), SQUARE);
    let d = beside(with(&object, LONG));
    let (_, r) = found(&d);
    assert!(at(&d, "Nội").0 >= r.right() - 0.1);
    assert!(cell(&d, 1).bottom() >= r.bottom() - 0.1);
    // Short text: the row is as tall as the object.
    let d = beside(with(&object, "a"));
    let (_, r) = found(&d);
    assert!(cell(&d, 1).h > 39.0 && cell(&d, 2).y >= r.bottom() - 0.6);
    // The next paragraph keeps clear of it too.
    let d = beside(with(&object, "a") + &p(None, "", "Đoạn hai"));
    assert!(at(&d, "Đoạn hai").0 >= found(&d).1.right() - 0.1);
}

#[test]
fn page_and_margins_are_those_of_the_cell_unless_it_says_otherwise() {
    let object = |rel| boxed((rel, 4.0, rel, 6.0), NONE);
    let d = beside(with(&object("page"), "Chữ"));
    let (r, c) = (found(&d).1, cell(&d, 1));
    assert!(near(r.x, c.x + 4.0) && near(r.y, c.y + 6.0), "{r:?} {c:?}");
    let d = beside(with(&object("margin"), "Chữ"));
    assert!(near(found(&d).1.x, at(&d, "Chữ").0 + 4.0));
    let out = object("page").replace(r#"layoutInCell="1""#, r#"layoutInCell="0""#);
    let (_, r) = found(&beside(with(&out, "Chữ")));
    assert!(near(r.x, 4.0) && near(r.y, 6.0), "{r:?}");
    // Not in the mode of newer files.
    let mode = r#"<w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"/></w:compat>"#;
    let d = beside_in(mode, with(&out, "Chữ"));
    let (r, c) = (found(&d).1, cell(&d, 1));
    assert!(near(r.x, c.x + 4.0) && near(r.y, c.y + 6.0), "{r:?} {c:?}");
}

#[test]
fn an_object_goes_to_the_next_page_with_its_paragraph() {
    let lines = |n: u32| (0..n).map(|i| p(None, "", &format!("Dòng {i}")));
    let object = with(&boxed(("column", 0.0, "paragraph", 0.0), SQUARE), "Neo");
    let mut pages = Vec::new();
    // From few enough lines that a taller face, as without the bundled fonts, has room for them too.
    for n in 15..70 {
        let above: String = lines(n).collect();
        let d = beside(above + &object + &p(None, "", "Sau"));
        let (page, r) = found(&d);
        let anchor = d.fragments.iter().find(|f| f.paragraph == n + 1).unwrap();
        assert_eq!(anchor.page as usize, page, "{n}");
        // The cell on that page holds all of it.
        assert!(anchor.cell.unwrap().bottom() >= r.bottom() - 0.6, "{n}");
        pages.push(page);
    }
    assert!(pages.contains(&0) && pages.contains(&1));
}

#[test]
fn a_positioned_table_in_a_cell_is_drawn_and_its_cells_can_be_clicked() {
    let place = r#"<w:tblpPr w:vertAnchor="text" w:horzAnchor="text" w:tblpY="200"/>"#;
    let grid = r#"<w:tblGrid><w:gridCol w:w="1200"/><w:gridCol w:w="1200"/></w:tblGrid>"#;
    let cells = tc("", &["Trong A"]) + &tc("", &["Trong B"]);
    let inner = format!("<w:tbl><w:tblPr>{place}</w:tblPr>{grid}<w:tr>{cells}</w:tr></w:tbl>");
    let d = beside(inner + &p(None, "", "a"));
    let outer = cell(&d, 3);
    for (paragraph, text) in [(1, "Trong A"), (2, "Trong B")] {
        let ((x, y), c) = (at(&d, text), cell(&d, paragraph));
        assert!(x > c.x && y > c.y && y < c.bottom(), "{text}");
        assert!(c.x >= outer.x && c.bottom() <= outer.bottom() + 0.1);
    }
    assert!(at(&d, "Dưới").1 > at(&d, "Trong A").1);
}

#[test]
fn an_object_in_a_cell_of_a_header_is_drawn() {
    let names = r#"<wp:anchor xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" "#;
    let object = boxed(("column", 0.0, "paragraph", 0.0), SQUARE).replace("<wp:anchor ", names);
    let header = table(&[[with(&object, "Chữ"), p(None, "", "Phải")]]) + &p(None, "", "");
    let body = p(None, "", "Thân");
    let d = layout(&crate::docx::test_support::mini_hf(&body, &header, ""));
    let (_, r) = found(&d);
    assert!(at(&d, "Chữ").0 >= r.right() - 0.1);
    assert!(at(&d, "Hộp").0 >= r.x);
    assert!(at(&d, "Thân").1 > r.bottom());
}

/// A cell merged over a row of 20 points and one of 100, with `content`, after `n` lines.
fn merged(n: u32, content: &str) -> PagedDocument {
    let above: String = (0..n).map(|i| p(None, "", &format!("Trên {i}"))).collect();
    let row = |height: u32, merge: &str, content: &str| {
        let cell = format!("<w:tc><w:tcPr>{merge}</w:tcPr>{content}</w:tc>");
        let height = format!(r#"<w:trPr><w:trHeight w:val="{height}"/></w:trPr>"#);
        format!("<w:tr>{height}{cell}{}</w:tr>", tc("", &["Phải"]))
    };
    let rows = row(400, r#"<w:vMerge w:val="restart"/>"#, content)
        + &row(2000, "<w:vMerge/>", &p(None, "", ""));
    let grid = r#"<w:tblGrid><w:gridCol w:w="4000"/><w:gridCol w:w="4000"/></w:tblGrid>"#;
    let table = format!("<w:tbl><w:tblPr/>{grid}{rows}</w:tbl>");
    let fx = Fx {
        body: above + &table + &p(None, "", "Cuối"),
        ..Fx::default()
    };
    layout(&fx.build())
}

#[test]
fn a_merged_cell_that_is_cut_draws_each_line_once() {
    let lines =
        |n: u32| -> String { (0..n).map(|i| p(None, "", &format!("Dòng {i}."))).collect() };
    let at = position("column", 0.0, "paragraph", 0.0);
    let hop = txbx_graphic(&p(None, "", "Hộp"));
    let tall = anchor(&format!("{at}<wp:wrapTopAndBottom/>"), 60.0, 60.0, &hop);
    for (content, count) in [(lines(9), 9), (with(&tall, "Neo") + &lines(5), 5)] {
        let mut cut = 0;
        for n in 30..70 {
            let d = merged(n, &content);
            let pages: Vec<Vec<String>> = (d.pages.iter())
                .map(|page| {
                    runs(&page.list)
                        .into_iter()
                        .map(|r| r.text.clone())
                        .collect()
                })
                .collect();
            for i in 0..count {
                let text = format!("Dòng {i}.");
                let drawn = pages.iter().flatten().filter(|t| **t == text).count();
                assert_eq!(drawn, 1, "{text} with {n} lines above");
            }
            let with_one = pages
                .iter()
                .filter(|p| p.iter().any(|t| t.starts_with("Dòng")));
            cut += usize::from(with_one.count() > 1);
        }
        assert!(count == 5 || cut > 0);
    }
}

#[test]
fn an_object_behind_the_cut_stays_in_its_row() {
    for rel in ["page", "margin"] {
        let object = with(&boxed((rel, 4.0, rel, 6.0), NONE), "Neo");
        let mut cut = 0;
        for n in 30..70 {
            let above: String = (0..n).map(|i| p(None, "", &format!("Dòng {i}"))).collect();
            let d = beside(above + &object);
            let (page, r) = found(&d);
            let anchor = d.fragments.iter().find(|f| f.paragraph == n + 1).unwrap();
            assert_eq!(anchor.page as usize, page);
            let cell = anchor.cell.unwrap();
            assert!(r.y >= cell.y - 0.1, "{n}: {r:?} is above {cell:?}");
            cut += page;
        }
        assert!(cut > 0);
    }
}

#[test]
fn only_the_page_of_an_object_makes_room_for_it() {
    let at = position("column", 0.0, "paragraph", 0.0);
    let hop = txbx_graphic(&p(None, "", "Hộp"));
    let tall = anchor(&format!("{at}{SQUARE}"), 60.0, 1000.0, &hop);
    let d = beside(with(&tall, &LONG.repeat(3)));
    let own = d.fragments.iter().filter(|f| f.paragraph == 1);
    let next: Vec<_> = own.filter(|f| f.page > 0).collect();
    assert!(!next.is_empty());
    for f in next {
        assert!(f.cell.unwrap().h < f.rect.h + 20.0, "{f:?}");
    }
}
