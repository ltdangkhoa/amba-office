//! Words, paragraphs, highlight boxes and copied text.
mod kit;
use amba_office_view::*;
use kit::*;

#[test]
fn a_range_over_two_paragraphs_has_their_text_and_boxes() {
    let m = plain(&[&["Một hai ba", "bốn năm"]]);
    let a = m.hit(0, LEFT + 4.0 * CHAR, 80.0, TEXT).unwrap();
    let b = m.hit(0, LEFT + 3.0 * CHAR + 1.0, mid(1), TEXT).unwrap();
    for range in [Range::new(a, b), Range::new(b, a)] {
        assert_eq!(m.text_of(range).unwrap(), "hai ba\nbốn");
        let rects = m.rects(range, 0).unwrap();
        let boxes: Vec<_> = rects.iter().map(|r| (r.x, r.y, r.w, r.h)).collect();
        let (x, w) = (LEFT + 4.0 * CHAR, 6.0 * CHAR);
        assert_eq!(boxes, [(x, 75.0, w, 13.0), (LEFT, 93.0, 3.0 * CHAR, 13.0)]);
    }
    assert_eq!(m.rects(Range::new(a, a), 0), Ok(vec![]));
}

#[test]
fn raised_and_larger_text_is_one_line() {
    // "1" is raised, "2" lowered, "BIG" larger: the layout has them on one line.
    let mut l = line("Revenue1 and2 BIG", 0, LEFT, 80.0, LineEnding::End);
    (l.bottom, l.baseline, l.ascent, l.descent) = (106.0, 100.0, 17.0, 6.0);
    let next = piece(1, LEFT, 106.0, 468.0, &["next line"]);
    let m = model(vec![vec![piece_of(0, "Revenue1 and2 BIG", l), next]]);
    // From the height of the mark to the end of the line.
    let a = m.hit(0, LEFT + 7.0 * CHAR + 1.0, 86.0, TEXT).unwrap();
    let b = m.hit(0, 612.0, 100.0, TEXT).unwrap();
    assert_eq!((a.paragraph, b.paragraph), (0, 0));
    let range = Range::new(a, b);
    assert_eq!(m.text_of(range).unwrap(), "1 and2 BIG");
    assert_eq!(m.rects(range, 0).unwrap().len(), 1);
}

#[test]
fn picks_the_word_and_the_paragraph() {
    let m = plain(&[&["Doanh thu tăng, lợi nhuận giảm", "Chi phí don’t"]]);
    let under = |line, chars: f32| m.under(0, LEFT + chars * CHAR + 1.0, mid(line), TEXT);
    let word = |line, chars| text(&m, m.word(under(line, chars).unwrap()));
    assert_eq!(word(0, 11.0), "tăng");
    assert_eq!(word(0, 14.0), ",");
    assert_eq!(word(0, 15.0), " ");
    assert_eq!(word(1, 9.0), "don’t");
    assert_eq!(
        text(&m, m.paragraph(under(1, 2.0).unwrap())),
        "Chi phí don’t"
    );
    // Past the end of a line: its last character.
    assert_eq!(po(m.under(0, 600.0, mid(0), TEXT)), (0, 29));
    // The right half of a letter is still that letter.
    assert_eq!(po(m.under(0, LEFT + 11.0, mid(0), TEXT)), (0, 1));
    // The end of a line has the word before it.
    assert_eq!(text(&m, m.word(at(&m, 1, 13))), "don’t");
}

#[test]
fn a_double_click_takes_the_space_after_the_word() {
    let m = plain(&[&["Thời hạn thực hiện, xong", "Cuối cùng ", "Hết"]]);
    let pick = |p, offset| text(&m, m.word_and_space(at(&m, p, offset)));
    assert_eq!(pick(0, 10), "thực ");
    assert_eq!(pick(0, 1), "Thời ");
    // Not before a comma, not where there is none, and not the one that ends the paragraph.
    assert_eq!(pick(0, 15), "hiện");
    assert_eq!(pick(0, 21), "xong");
    assert_eq!(pick(1, 7), "cùng");
}

#[test]
fn a_double_click_at_a_wrap_looks_at_the_next_line() {
    let pick = |next: &str| {
        let m = model(vec![vec![piece(0, LEFT, TOP, 468.0, &["một hai ", next])]]);
        let word = m.word_and_space(at(&m, 0, 5));
        text(&m, word)
    };
    assert_eq!(pick("ba"), "hai ");
    assert_eq!(pick("– ba"), "hai");
}

#[test]
fn a_word_cut_by_the_line_is_one_word() {
    let m = model(vec![vec![piece(
        0,
        LEFT,
        TOP,
        60.0,
        &["xa abcdef", "ghijklm no"],
    )]]);
    for offset in [4, 9, 12] {
        assert_eq!(text(&m, m.word(at(&m, 0, offset))), "abcdefghijklm");
    }
    assert_eq!(po(m.step_word(at(&m, 0, 4), FWD)), (0, 16));
    assert_eq!(po(m.step_word(at(&m, 0, 12), BACK)), (0, 3));
}

#[test]
fn letters_with_marks_and_joined_emoji_are_whole() {
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
    let line = format!("Vie\u{302}\u{323}t {family} 👍🏽 x");
    let m = plain(&[&[&line]]);
    // "V", "i", the letter, "t", the space, the family, the space, the thumb, the space, "x".
    let mut p = at(&m, 0, 0);
    let mut seen = vec![0];
    for _ in 0..10 {
        p = m.step_char(p, FWD).unwrap();
        seen.push(p.offset);
    }
    assert_eq!(seen, [0, 1, 2, 5, 6, 7, 12, 13, 15, 16, 17]);
    assert_eq!(m.step_char(p, FWD), Ok(p));
    // An offset inside one is the place before it.
    assert_eq!(po(m.place(0, 4, Side::After, 0)), (0, 2));
    assert_eq!(po(m.place(0, 9, Side::After, 0)), (0, 7));
    assert_eq!(text(&m, m.word(at(&m, 0, 1))), "Vie\u{302}\u{323}t");
    assert_eq!(text(&m, m.word(at(&m, 0, 7))), family);
    assert_eq!(po(m.step_word(at(&m, 0, 0), FWD)), (0, 6));
    assert_eq!(po(m.step_word(at(&m, 0, 6), FWD)), (0, 17));
}

#[test]
fn a_range_over_pages_needs_all_of_them_for_its_text_only() {
    let mut m = plain(&[&["một"], &["hai"], &["ba"]]);
    let range = Range::new(at(&m, 0, 1), at(&m, 2, 1));
    assert_eq!(m.text_of(range).unwrap(), "ột\nhai\nb");
    assert_eq!(m.rects(range, 1).unwrap().len(), 1);
    m.drop_page(1);
    assert_eq!(m.text_of(range), Err(needs(1, Edge::First)));
    assert_eq!(m.rects(range, 1), Err(needs(1, Edge::First)));
    assert_eq!(m.rects(range, 2).unwrap().len(), 1);
}
