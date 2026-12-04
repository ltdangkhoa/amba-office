//! Tracked changes in the page layout (TASK-859): "All markup" against "Final", change bars,
//! revision places, and deleted paragraphs and rows.

use super::{fonts, page_text, runs};
use crate::display::Item;
use crate::docx::test_support::mini;
use crate::docx_layout::revisions::{AUTHOR_COLORS, BAR_COLOR};
use crate::docx_layout::{layout_docx, LayoutOptions, PagedDocument, RevisionKind};

const A: &str = r#"w:author="Lan" w:date="2026-11-01T09:00:00Z""#;
const B: &str = r#"w:author="Minh""#;

fn lay(body: &str, markup: bool) -> PagedDocument {
    let opts = LayoutOptions {
        markup,
        ..Default::default()
    };
    layout_docx(&mini(body), fonts(), &opts).unwrap()
}

fn r(t: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{t}</w:t></w:r>"#)
}

fn bars(doc: &PagedDocument, page: usize) -> Vec<(f32, f32, f32)> {
    doc.pages[page]
        .list
        .items
        .iter()
        .filter_map(|i| match i {
            Item::FillRect { rect, color } if *color == BAR_COLOR => Some((rect.x, rect.y, rect.h)),
            _ => None,
        })
        .collect()
}

/// Number of lines of paragraph `id` (its fragments' heights over one line's height).
fn height(doc: &PagedDocument, id: u32) -> f32 {
    doc.fragments
        .iter()
        .filter(|f| f.paragraph == id)
        .map(|f| f.rect.h)
        .sum()
}

#[test]
fn markup_lays_out_deleted_text_and_final_does_not() {
    let long = "đoạn văn bị xoá khá dài để chiếm thêm nhiều dòng trên trang giấy A4 ".repeat(6);
    let body = format!(
        r#"<w:p>{}<w:del w:id="1" {A}><w:r><w:delText xml:space="preserve">{long}</w:delText></w:r></w:del><w:ins w:id="2" {B}><w:r><w:t>mới</w:t></w:r></w:ins>{}</w:p><w:p>{}</w:p>"#,
        r("Đầu "),
        r(" cuối."),
        r("Đoạn sau không đổi.")
    );
    let all = lay(&body, true);
    let fin = lay(&body, false);
    assert_eq!(fin.texts[0], "Đầu mới cuối.");
    assert_eq!(all.texts[0], format!("Đầu {long}mới cuối."));
    assert!(
        height(&all, 0) > 3.0 * height(&fin, 0),
        "deleted text takes room only in markup: {} vs {}",
        height(&all, 0),
        height(&fin, 0)
    );
    // The paragraph after moves down in markup only; its own height is the same.
    let y = |d: &PagedDocument| d.place_of(1).unwrap().rect.y;
    assert!((y(&all) - y(&fin) - (height(&all, 0) - height(&fin, 0))).abs() < 0.5);
    assert!((height(&all, 1) - height(&fin, 1)).abs() < 0.01);

    // Revisions in both views: same ids, kinds and authors; places follow each view's text.
    for d in [&all, &fin] {
        let k: Vec<_> = d
            .revisions
            .iter()
            .map(|r| (r.id.as_str(), r.kind, r.author.as_str()))
            .collect();
        assert_eq!(
            k,
            vec![
                ("1", RevisionKind::Delete, "Lan"),
                ("2", RevisionKind::Insert, "Minh")
            ]
        );
    }
    let n = long.chars().count() as u32;
    assert_eq!((all.revisions[0].start, all.revisions[0].end), (4, 4 + n));
    assert_eq!(
        (all.revisions[1].start, all.revisions[1].end),
        (4 + n, 7 + n)
    );
    assert_eq!(
        (fin.revisions[0].start, fin.revisions[0].end),
        (4, 4),
        "deleted text has no room"
    );
    assert_eq!((fin.revisions[1].start, fin.revisions[1].end), (4, 7));
    assert!(fin.revisions[0].text.starts_with("đoạn văn bị xoá"));
    assert_eq!(
        fin.revisions[0].date.as_deref(),
        Some("2026-11-01T09:00:00Z")
    );
    assert_ne!(
        all.revisions[0].color, all.revisions[1].color,
        "one colour per author"
    );
}

#[test]
fn markup_marks_text_in_the_authors_colour_with_change_bars() {
    let body = format!(
        r#"<w:p>{}<w:ins w:id="2" {A}><w:r><w:t>thêm</w:t></w:r></w:ins></w:p><w:p>{}</w:p><w:p><w:del w:id="3" {B}><w:r><w:delText>bỏ</w:delText></w:r></w:del></w:p>"#,
        r("Giữ "),
        r("Không đổi")
    );
    let all = lay(&body, true);
    let fin = lay(&body, false);
    let list = &all.pages[0].list;
    let colored: Vec<_> = runs(list)
        .into_iter()
        .filter(|g| g.color == AUTHOR_COLORS[0])
        .collect();
    assert!(
        colored.iter().any(|g| g.text.contains("thêm")),
        "insertion in the first author's colour"
    );
    assert!(runs(list)
        .iter()
        .any(|g| g.text.contains("bỏ") && g.color == AUTHOR_COLORS[1]));
    assert!(!page_text(&fin.pages[0].list).contains("bỏ"));
    // Two changed lines, two bars, left of the left margin (1440 twips = 72 pt).
    let b = bars(&all, 0);
    assert_eq!(b.len(), 2, "{b:?}");
    assert!(b.iter().all(|&(x, _, h)| x < 72.0 && x > 40.0 && h > 5.0));
    let y0 = all.place_of(0).unwrap().rect.y;
    assert!((b[0].1 - y0).abs() < 1.0);
    assert!(bars(&fin, 0).is_empty(), "no markup, no bars");
    // Final: inserted text is plain.
    assert!(runs(&fin.pages[0].list)
        .iter()
        .all(|g| g.color != AUTHOR_COLORS[0]));
}

#[test]
fn formatting_and_paragraph_mark_changes_get_a_bar_only() {
    let body = format!(
        r#"<w:p><w:r><w:rPr><w:b/><w:rPrChange w:id="5" {A}><w:rPr/></w:rPrChange></w:rPr><w:t>Đậm</w:t></w:r></w:p><w:p><w:pPr><w:jc w:val="center"/><w:pPrChange w:id="6" {A}><w:pPr/></w:pPrChange></w:pPr>{}</w:p><w:p><w:pPr><w:rPr><w:ins w:id="7" {A}/></w:rPr></w:pPr>{}</w:p><w:p>{}</w:p>"#,
        r("Giữa"),
        r("Mới tách"),
        r("Sau")
    );
    let all = lay(&body, true);
    assert_eq!(bars(&all, 0).len(), 3);
    let list = &all.pages[0].list;
    assert!(
        runs(list).iter().all(|g| g.color != AUTHOR_COLORS[0]),
        "formatting is not coloured"
    );
    let k: Vec<_> = all
        .revisions
        .iter()
        .map(|r| (r.kind, r.paragraph, r.start, r.end))
        .collect();
    assert_eq!(
        k,
        vec![
            (RevisionKind::Format, 0, 0, 3),
            (RevisionKind::ParagraphFormat, 1, 0, 4),
            (RevisionKind::ParagraphInsert, 2, 8, 8),
        ]
    );
}

#[test]
fn final_hides_deleted_paragraphs_and_rows_but_keeps_indexes() {
    let row = |trpr: &str, t: &str| format!("<w:tr>{trpr}<w:tc><w:p>{}</w:p></w:tc></w:tr>", r(t));
    let body = format!(
        r#"<w:p>{}</w:p><w:p><w:pPr><w:rPr><w:del w:id="8" {A}/></w:rPr></w:pPr><w:del w:id="9" {A}><w:r><w:delText>Cả đoạn bị xoá</w:delText></w:r></w:del></w:p><w:tbl><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid>{}{}</w:tbl><w:p>{}</w:p>"#,
        r("Một"),
        row("", "giữ"),
        row(
            &format!(r#"<w:trPr><w:del w:id="10" {A}/></w:trPr>"#),
            "hàng bỏ"
        ),
        r("Cuối")
    );
    let all = lay(&body, true);
    let fin = lay(&body, false);
    assert_eq!(
        all.texts.len(),
        fin.texts.len(),
        "indexes are the same in both views"
    );
    assert!(fin.place_of(1).is_none() && fin.place_of(3).is_none());
    assert!(all.place_of(1).is_some() && all.place_of(3).is_some());
    assert!(fin.place_of(4).unwrap().rect.y < all.place_of(4).unwrap().rect.y);
    let rowrev = all
        .revisions
        .iter()
        .find(|r| r.kind == RevisionKind::RowDelete)
        .unwrap();
    assert_eq!(
        (
            rowrev.paragraph,
            rowrev.last_paragraph,
            rowrev.text.as_str()
        ),
        (3, 3, "hàng bỏ")
    );
    let t = page_text(&all.pages[0].list);
    assert!(t.contains("hàng bỏ") && t.contains("Cả đoạn bị xoá"));
    let t = page_text(&fin.pages[0].list);
    assert!(!t.contains("hàng bỏ") && !t.contains("Cả đoạn"));
}
