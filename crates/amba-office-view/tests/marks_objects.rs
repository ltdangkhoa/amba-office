//! An empty paragraph's mark, and pictures in the text: one character each.
mod kit;
use amba_office_view::*;
use kit::*;

const PICTURE: &str = "\u{FFFC}";

#[test]
fn an_empty_paragraph_has_the_caret_a_typed_character_will_have() {
    let mut l = line("", 0, 108.0, TOP, LineEnding::End);
    (l.baseline, l.ascent, l.descent) = (86.0, 11.7, 3.9);
    let m = model(vec![vec![piece_of(0, "", l)]]);
    let bar = m.caret(at(&m, 0, 0)).unwrap();
    assert_eq!(bar.x, 108.0);
    assert!((bar.y - 74.3).abs() < 1e-3 && (bar.h - 15.6).abs() < 1e-3);
    // Without a height of its own the caret is as high as the line.
    let mut l = line("", 0, LEFT, TOP, LineEnding::End);
    (l.ascent, l.descent) = (0.0, 0.0);
    let m = model(vec![vec![piece_of(0, "", l)]]);
    let bar = m.caret(at(&m, 0, 0)).unwrap();
    assert_eq!((bar.x, bar.y, bar.h), (LEFT, TOP, LINE));
}

/// "Trước ảnh ￼ sau ảnh." with a picture from 132 to 172.
fn beside() -> TextModel {
    let text = format!("Trước ảnh {PICTURE} sau ảnh.");
    let x = |i: u32| LEFT + CHAR * i as f32 + if i > 10 { 34.0 } else { 0.0 };
    let places: Vec<_> = (0..=20).map(|i| (i, x(i))).collect();
    model(vec![vec![piece_of(0, &text, placed(20, &places))]])
}

#[test]
fn a_picture_is_one_character_of_its_width() {
    let m = beside();
    round_trips(&m, 0, 20);
    let x = |offset| m.caret(at(&m, 0, offset)).unwrap().x;
    assert_eq!((x(10), x(11)), (132.0, 172.0));
    assert_eq!(po(m.step_char(at(&m, 0, 10), FWD)), (0, 11));
    assert_eq!(po(m.step_char(at(&m, 0, 11), BACK)), (0, 10));
}

#[test]
fn a_click_on_a_picture_lands_on_its_nearer_side() {
    let m = beside();
    assert_eq!(po(m.hit(0, 140.0, mid(0), TEXT)), (0, 10));
    assert_eq!(po(m.hit(0, 165.0, mid(0), TEXT)), (0, 11));
}

#[test]
fn copied_text_leaves_the_picture_out() {
    let m = beside();
    let all = m.paragraph(at(&m, 0, 3));
    assert_eq!(text(&m, all), "Trước ảnh  sau ảnh.");
    // It is covered all the same.
    let one = m
        .rects(Range::new(at(&m, 0, 10), at(&m, 0, 11)), 0)
        .unwrap();
    assert_eq!((one.len(), one[0].x, one[0].w), (1, 132.0, 40.0));
}

#[test]
fn a_picture_alone_in_its_paragraph_has_two_places() {
    let mut l = placed(1, &[(0, 72.0), (1, 172.0)]);
    (l.top, l.bottom, l.baseline, l.ascent, l.descent) = (40.0, 90.0, 85.0, 40.0, 0.0);
    let m = model(vec![vec![piece_of(0, PICTURE, l)]]);
    assert_eq!(po(m.hit(0, 100.0, 70.0, TEXT)), (0, 0));
    assert_eq!(po(m.hit(0, 150.0, 70.0, TEXT)), (0, 1));
    let bar = m.caret(at(&m, 0, 1)).unwrap();
    assert_eq!((bar.y, bar.h), (45.0, 40.0));
}

#[test]
fn a_picture_alone_on_a_line_keeps_the_offsets_after_it() {
    let picture = format!("{PICTURE} ");
    let p = piece(0, LEFT, TOP, 468.0, &["Doanh thu ", &picture, "tăng"]);
    let m = model(vec![vec![p]]);
    round_trips(&m, 0, 16);
    let line = |offset| at(&m, 0, offset).line;
    assert_eq!(
        (line(9), line(10), line(11), line(12), line(13)),
        (0, 1, 1, 2, 2)
    );
}
