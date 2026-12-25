//! List labels and tabs: the label is no text, and a tab has a place on both sides.
mod kit;
use amba_office_view::*;
use kit::*;

/// One paragraph on one line, its places given.
fn one(text: &str, places: &[(u32, f32)]) -> TextModel {
    let end = text.chars().count() as u32;
    model(vec![vec![piece_of(0, text, placed(end, places))]])
}

fn x_of(m: &TextModel, offset: u32) -> f32 {
    m.caret(at(m, 0, offset)).unwrap().x
}

/// The places of `text` from `x` on.
fn run(start: u32, text: &str, x: f32) -> Vec<(u32, f32)> {
    let n = text.chars().count() as u32;
    (0..=n).map(|i| (start + i, x + CHAR * i as f32)).collect()
}

#[test]
fn an_empty_item_has_its_caret_at_the_text_indent() {
    // The label is drawn at 82.
    let m = one("", &[(0, 108.0)]);
    assert_eq!(x_of(&m, 0), 108.0);
    // A click on the label too.
    assert_eq!(
        m.caret(m.hit(0, 83.0, mid(0), TEXT).unwrap()).unwrap().x,
        108.0
    );
}

#[test]
fn an_item_with_text_has_it_before_the_first_character() {
    let m = one("Mục", &run(0, "Mục", 108.0));
    assert_eq!(x_of(&m, 0), 108.0);
    for x in [70.0, 82.0, 100.0, 109.0] {
        assert_eq!(po(m.hit(0, x, mid(0), TEXT)), (0, 0));
    }
}

#[test]
fn a_tab_that_ends_a_line_has_a_place_at_its_stop() {
    let m = one("Ab\t", &[(0, 72.0), (1, 78.0), (2, 84.0), (3, 108.0)]);
    assert_eq!((x_of(&m, 2), x_of(&m, 3)), (84.0, 108.0));
    let centred = one(
        "Cột\t",
        &[(0, 72.0), (1, 78.0), (2, 84.0), (3, 90.0), (4, 288.0)],
    );
    assert_eq!(x_of(&centred, 4), 288.0);
    assert_eq!(po(centred.step_char(at(&centred, 0, 4), BACK)), (0, 3));
}

#[test]
fn a_tab_beside_a_space_has_a_place_on_either_side() {
    for text in ["ab \tcd", "ab \t cd"] {
        let n = text.chars().count() as u32;
        // The tab is 3.5 points wide.
        let x = |i: u32| LEFT + CHAR * i as f32 - if i > 3 { 2.5 } else { 0.0 };
        let places: Vec<_> = (0..=n).map(|i| (i, x(i))).collect();
        let m = one(text, &places);
        round_trips(&m, 0, n);
        for i in 0..n {
            assert_eq!(po(m.step_char(at(&m, 0, i), FWD)), (0, i + 1));
        }
        assert_eq!(po(m.hit(0, x(3) + 3.0, mid(0), TEXT)), (0, 4));
    }
}

#[test]
fn a_space_that_justified_text_stretches_is_one_character() {
    let xs = [0.0, 6.0, 16.0, 22.0, 32.0, 38.0, 44.0];
    let places: Vec<_> = (0..7).map(|i| (i, LEFT + xs[i as usize])).collect();
    let m = one("a b cd", &places);
    round_trips(&m, 0, 6);
    assert_eq!(po(m.hit(0, LEFT + 8.0, mid(0), TEXT)), (0, 1));
    assert_eq!(po(m.hit(0, LEFT + 12.0, mid(0), TEXT)), (0, 2));
}

#[test]
fn two_spaces_keep_every_offset_whether_the_line_wraps_there_or_not() {
    let m = one("ab  cd", &run(0, "ab  cd", LEFT));
    round_trips(&m, 0, 6);
    let m = model(vec![vec![piece(0, LEFT, TOP, 468.0, &["ab  ", "cd"])]]);
    round_trips(&m, 0, 6);
    assert_eq!(
        (at(&m, 0, 2).line, at(&m, 0, 4).line, at(&m, 0, 6).line),
        (0, 1, 1)
    );
}

#[test]
fn no_offset_shifts_before_or_after_a_label() {
    // "1." stands at 72, the text at 100.
    let m = one("ab cd ef", &run(0, "ab cd ef", 100.0));
    round_trips(&m, 0, 8);
    for (x, offset) in [
        (72.0, 0),
        (90.0, 0),
        (100.0, 0),
        (106.0, 1),
        (148.0, 8),
        (300.0, 8),
    ] {
        assert_eq!(po(m.hit(0, x, mid(0), TEXT)), (0, offset));
    }
}

#[test]
fn the_start_of_the_text_is_after_the_label() {
    let m = one("ab cd ef", &run(0, "ab cd ef", 100.0));
    assert_eq!((x_of(&m, 0), x_of(&m, 3)), (100.0, 118.0));
    assert_eq!(po(m.line_edge(at(&m, 0, 5), BACK)), (0, 0));
}

#[test]
fn the_later_lines_of_a_long_item_keep_their_offsets() {
    let mut p = piece(0, LEFT, TOP, 468.0, &["Return it ", "to us"]);
    for place in &mut p.lines[0].places {
        place.x += 28.0;
    }
    let m = model(vec![vec![p]]);
    assert_eq!(po(m.hit(0, LEFT, mid(1), TEXT)), (0, 10));
    assert_eq!(po(m.hit(0, LEFT + 2.0 * CHAR, mid(1), TEXT)), (0, 12));
    assert_eq!((at(&m, 0, 12).line, x_of(&m, 12)), (1, LEFT + 2.0 * CHAR));
}

#[test]
fn a_space_at_the_start_of_the_text_is_a_character() {
    for text in [" ab cd", " Party"] {
        let m = one(text, &run(0, text, 100.0));
        round_trips(&m, 0, 6);
        assert_eq!(po(m.step_char(at(&m, 0, 0), FWD)), (0, 1));
    }
}

#[test]
fn a_tab_at_the_start_of_the_text_has_a_place_before_it() {
    let m = one(
        "\tParty",
        &[&[(0, 72.0)], &run(1, "Party", 100.0)[..]].concat(),
    );
    round_trips(&m, 0, 6);
    assert_eq!((x_of(&m, 0), x_of(&m, 1)), (72.0, 100.0));
    // After a label it stands where the label ends.
    let m = one("\tsau", &[&[(0, 78.0)], &run(1, "sau", 130.0)[..]].concat());
    round_trips(&m, 0, 4);
    assert_eq!((x_of(&m, 0), x_of(&m, 1)), (78.0, 130.0));
}

#[test]
fn a_paragraph_goes_on_on_another_page_at_its_offset() {
    let rect = Rect::new(LEFT, TOP, 468.0, 0.0);
    let p = piece_from(4, rect, 10, &[("ab cd", LineEnding::End)]);
    let m = model(vec![vec![], vec![p]]);
    assert_eq!(ppo(m.hit(1, LEFT, mid(0), TEXT)), (1, 4, 10));
}

#[test]
fn a_paragraph_in_two_columns_reads_each_with_its_own_offsets() {
    let left = piece_from(
        0,
        Rect::new(72.0, 90.0, 220.0, 0.0),
        0,
        &[("Hà Nội ", LineEnding::Wrap)],
    );
    let right = Rect::new(320.0, 40.0, 220.0, 0.0);
    let right = piece_from(0, right, 7, &[("Việt Nam", LineEnding::End)]);
    let m = model(vec![vec![left, right]]);
    assert_eq!(po(m.hit(0, 320.0, 49.0, TEXT)), (0, 7));
    assert_eq!(po(m.hit(0, 320.0 + 8.0 * CHAR, 49.0, TEXT)), (0, 15));
    round_trips(&m, 0, 15);
    let start = at(&m, 0, 7);
    assert_eq!((start.piece, start.side), (1, Side::After));
}

#[test]
fn a_leader_is_the_tab_it_fills() {
    let text = "Kết quả kinh doanh\t1";
    let mut places = run(0, "Kết quả kinh doanh", LEFT);
    places.extend([(19, 480.0), (20, 486.0)]);
    let m = one(text, &places);
    round_trips(&m, 0, 20);
    // The dots are one character, not many.
    assert_eq!(po(m.hit(0, 200.0, mid(0), TEXT)), (0, 18));
    assert_eq!(po(m.hit(0, 460.0, mid(0), TEXT)), (0, 19));
    assert_eq!(text_of(&m, 10, 20), "nh doanh\t1"[..].to_string());
}

fn text_of(m: &TextModel, from: u32, to: u32) -> String {
    m.text_of(Range::new(at(m, 0, from), at(m, 0, to))).unwrap()
}

#[test]
fn text_that_opens_with_a_position_tab_has_a_place_before_it() {
    let mut places = vec![(0, 72.0)];
    places.extend(run(1, "Người lập", 108.0));
    places.extend(run(11, "Giám đốc", 362.0));
    let m = one("\tNgười lập\tGiám đốc", &places);
    round_trips(&m, 0, 19);
    assert_eq!((x_of(&m, 0), x_of(&m, 1)), (72.0, 108.0));
}

#[test]
fn a_tab_narrower_than_a_letter_has_two_places() {
    let m = one(
        "AB\tCD",
        &[
            (0, 72.0),
            (1, 78.0),
            (2, 84.0),
            (3, 85.0),
            (4, 91.0),
            (5, 97.0),
        ],
    );
    round_trips(&m, 0, 5);
    assert_eq!(text_of(&m, 2, 3), "\t");
}

#[test]
fn dots_typed_after_a_tab_are_characters() {
    let mut places = run(0, "Họ tên:", LEFT);
    places.extend(run(8, ".....", 144.0));
    let m = one("Họ tên:\t.....", &places);
    round_trips(&m, 0, 13);
    assert_eq!(text_of(&m, 7, 10), "\t..");
}
