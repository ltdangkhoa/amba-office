//! Places and offsets of a paragraph over several lines and pages, and the two sides of a wrap.
mod kit;
use amba_office_view::*;
use kit::*;

fn wrapped() -> TextModel {
    let second = piece(1, LEFT, TOP + LINE, 468.0, &["Doanh thu ", "tăng mạnh"]);
    model(vec![vec![piece(0, LEFT, TOP, 468.0, &["Mở đầu"]), second]])
}

#[test]
fn counts_the_lines_before_and_the_space_at_the_wrap() {
    let m = wrapped();
    let hit = |chars: f32, line| po(m.hit(0, LEFT + chars * CHAR, mid(line), TEXT));
    assert_eq!(hit(2.0, 2), (1, 12));
    assert_eq!(hit(9.0, 1), (1, 9));
    assert_eq!(hit(2.0, 0), (0, 2));
    let place = |offset| {
        let p = at(&m, 1, offset);
        (p.line, p.offset)
    };
    assert_eq!(place(12), (1, 12));
    assert_eq!(place(19), (1, 19));
    // Past the end: the end.
    assert_eq!(place(99), (1, 19));
}

#[test]
fn a_part_of_a_paragraph_starts_at_its_own_offset() {
    let rect = Rect::new(LEFT, TOP, 468.0, 0.0);
    let p = piece_from(4, rect, 10, &[("tăng mạnh", LineEnding::End)]);
    let mut m = TextModel::new(2);
    m.set_page(1, page(vec![p]));
    assert_eq!(ppo(m.hit(1, LEFT + 4.0 * CHAR, mid(0), TEXT)), (1, 4, 14));
    assert_eq!(ppo(m.place(4, 14, Side::After, 1)), (1, 4, 14));
    // The part before it is on the page before.
    assert_eq!(m.place(4, 3, Side::After, 1), Err(needs(0, Edge::Last)));
    assert_eq!(m.paragraph(at(&m, 4, 14)), Err(needs(0, Edge::Last)));
}

#[test]
fn a_tab_is_one_character() {
    let m = model(vec![vec![piece(0, LEFT, TOP, 468.0, &["A\tB"])]]);
    round_trips(&m, 0, 3);
}

#[test]
fn nothing_is_found_where_nothing_is() {
    let m = wrapped();
    assert_eq!(m.place(7, 0, Side::After, 0), Err(NoAnswer::Nowhere));
    let empty = model(vec![vec![]]);
    assert_eq!(empty.hit(0, 100.0, 100.0, TEXT), Err(NoAnswer::Nowhere));
    assert_eq!(empty.hit(3, 100.0, 100.0, TEXT), Err(NoAnswer::Nowhere));
    assert_eq!(empty.document_edge(FWD), Err(NoAnswer::Nowhere));
    assert_eq!(
        TextModel::new(0).document_edge(BACK),
        Err(NoAnswer::Nowhere)
    );
}

#[test]
fn one_offset_at_a_wrap_has_two_places() {
    let m = wrapped();
    let after = m.place(1, 10, Side::After, 0).unwrap();
    let before = m.place(1, 10, Side::Before, 0).unwrap();
    assert_eq!((before.line, before.side), (0, Side::Before));
    assert_eq!((after.line, after.side), (1, Side::After));
    let (a, b) = (m.caret(before).unwrap(), m.caret(after).unwrap());
    assert_eq!((a.x, b.x), (LEFT + 10.0 * CHAR, LEFT));
    assert!(a.y < b.y);
    // Elsewhere the side makes no difference.
    let side = |s| m.place(1, 4, s, 0);
    assert_eq!(side(Side::Before), side(Side::After));
    // The line's end and a click past it stay on the upper line.
    let from = at(&m, 1, 3);
    assert_eq!(m.line_edge(from, FWD), Ok(before));
    assert_eq!(m.hit(0, 500.0, mid(1), TEXT), Ok(before));
    assert_eq!(m.line_edge(before, BACK).unwrap().offset, 0);
}

#[test]
fn every_press_moves_on_over_a_wrap() {
    let m = wrapped();
    let mut p = at(&m, 1, 0);
    for offset in 1..=19 {
        p = m.step_char(p, FWD).unwrap();
        assert_eq!((p.offset, p.line), (offset, u32::from(offset >= 10)));
    }
    for offset in (0..19).rev() {
        p = m.step_char(p, BACK).unwrap();
        assert_eq!((p.offset, p.line), (offset, u32::from(offset >= 10)));
    }
    let before = m.place(1, 10, Side::Before, 0).unwrap();
    assert_eq!(m.step_char(before, FWD).unwrap().offset, 11);
    assert_eq!(m.step_char(before, BACK).unwrap().offset, 9);
}

#[test]
fn a_wrap_at_a_page_end_is_passed_once_the_page_is_there() {
    let part = |start, text, ending| {
        let rect = Rect::new(LEFT, TOP, 468.0, 0.0);
        page(vec![piece_from(0, rect, start, &[(text, ending)])])
    };
    let mut m = TextModel::new(2);
    m.set_page(0, part(0, "ab ", LineEnding::Wrap));
    let two = at(&m, 0, 2);
    assert_eq!(m.step_char(two, FWD), Err(needs(1, Edge::First)));
    assert_eq!(m.place(0, 3, Side::After, 0), Err(needs(1, Edge::First)));
    assert_eq!(m.paragraph(two), Err(needs(1, Edge::First)));
    m.set_page(1, part(3, "cd", LineEnding::End));
    let three = m.step_char(two, FWD);
    assert_eq!(ppo(three), (1, 0, 3));
    assert_eq!(ppo(m.step_char(three.unwrap(), BACK)), (0, 0, 2));
    assert_eq!(ppo(m.place(0, 3, Side::Before, 0)), (0, 0, 3));
    assert_eq!(text(&m, m.paragraph(two)), "ab cd");
}

#[test]
fn a_line_break_is_a_character_and_a_page_break_is_none() {
    let rect = Rect::new(LEFT, TOP, 468.0, 0.0);
    let parts = [("ab\n", LineEnding::Break), ("", LineEnding::PageBreak)];
    let first = piece_from(0, rect, 0, &parts);
    let second = piece_from(0, rect, 3, &[("cd", LineEnding::End)]);
    let m = model(vec![vec![first], vec![second]]);
    let mut p = at(&m, 0, 1);
    let mut seen = Vec::new();
    for _ in 0..4 {
        p = m.step_char(p, FWD).unwrap();
        seen.push((p.page, p.line, p.offset, p.side));
    }
    // A break between two places keeps them apart, though they are one offset.
    let (before, after) = (Side::Before, Side::After);
    assert_eq!(
        seen,
        [
            (0, 0, 2, after),
            (0, 1, 3, before),
            (1, 0, 3, after),
            (1, 0, 4, after)
        ]
    );
    for _ in 0..3 {
        p = m.step_char(p, BACK).unwrap();
    }
    assert_eq!((p.page, p.offset), (0, 2));
    assert_eq!(text(&m, m.paragraph(p)), "ab\n\ncd");
}

#[test]
fn a_place_is_found_again_after_an_edit() {
    let mut m = wrapped();
    let old = at(&m, 1, 12);
    let pieces = vec![
        piece(0, LEFT, TOP, 468.0, &["Mở đầu"]),
        piece(1, LEFT, TOP + LINE, 468.0, &["Doanh ", "thu tăng ", "mạnh"]),
    ];
    m.set_page(0, page(pieces));
    let bar = m.caret(old).unwrap();
    assert_eq!((bar.x, bar.y), (LEFT + 6.0 * CHAR, TOP + 2.0 * LINE + 3.0));
    assert_eq!(po(m.step_char(old, FWD)), (1, 13));
}
