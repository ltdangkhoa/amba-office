//! Clicks and keys on plain pages: characters, words, lines, the document's ends.
mod kit;
use amba_office_view::*;
use kit::*;

#[test]
fn a_click_lands_on_the_nearest_border_of_the_nearest_line() {
    let m = plain(&[&["Doanh thu", "tăng"]]);
    let hit = |x, y| po(m.hit(0, x, y, TEXT));
    // Left of a character's middle: before it; right of it: after it.
    assert_eq!(hit(LEFT + 2.0 * CHAR + 2.0, mid(0)), (0, 2));
    assert_eq!(hit(LEFT + 2.0 * CHAR + 4.0, mid(0)), (0, 3));
    // Far right of a line its end, left of the margin its start, below the text the last line.
    assert_eq!(hit(500.0, mid(1)), (1, 4));
    assert_eq!(hit(10.0, mid(0)), (0, 0));
    assert_eq!(hit(LEFT + 1.0, 700.0), (1, 0));
    let bar = m.caret(at(&m, 0, 3)).unwrap();
    assert_eq!((bar.page, bar.x), (0, LEFT + 3.0 * CHAR));
    // As high as the text, not as the line.
    assert_eq!((bar.y, bar.h), (TOP + 3.0, 13.0));
}

#[test]
fn a_step_is_one_letter_whatever_its_marks() {
    // The letter composed and in three characters.
    for (letter, chars) in [("ệ", 1), ("e\u{302}\u{323}", 3)] {
        let word = format!("Vi{letter}t nam");
        let end = 7 + chars;
        let m = plain(&[&[&word, "hai"]]);
        assert_eq!(po(m.step_char(at(&m, 0, 2), FWD)), (0, 2 + chars));
        assert_eq!(po(m.step_char(at(&m, 0, 2 + chars), BACK)), (0, 2));
        // A paragraph's end and the next one's start are one step apart, both ways.
        assert_eq!(po(m.step_char(at(&m, 0, end), FWD)), (1, 0));
        assert_eq!(po(m.step_char(at(&m, 1, 0), BACK)), (0, end));
        // The document's ends stay put.
        assert_eq!(po(m.step_char(at(&m, 0, 0), BACK)), (0, 0));
        assert_eq!(po(m.step_char(at(&m, 1, 3), FWD)), (1, 3));
    }
}

#[test]
fn steps_by_word_over_punctuation_spaces_and_line_ends() {
    let m = plain(&[&["Doanh thu, don’t tăng.", "Chi phí"]]);
    let step = |p, o, dir| po(m.step_word(at(&m, p, o), dir));
    assert_eq!(step(0, 0, FWD), (0, 5));
    assert_eq!(step(0, 5, FWD), (0, 9));
    assert_eq!(step(0, 9, FWD), (0, 16)); // "don’t" is one word
    assert_eq!(step(0, 21, FWD), (1, 3)); // over "." and the line's end
    assert_eq!(step(1, 3, BACK), (1, 0));
    assert_eq!(step(1, 0, BACK), (0, 17));
    assert_eq!(step(0, 3, BACK), (0, 0));
    assert_eq!(step(1, 7, FWD), (1, 7));
}

#[test]
fn goes_to_the_ends_of_the_line_and_of_the_document() {
    let m = plain(&[&["một", "hai ba"], &["bốn", "năm sáu"]]);
    assert_eq!(po(m.line_edge(at(&m, 1, 2), FWD)), (1, 6));
    assert_eq!(po(m.line_edge(at(&m, 1, 2), BACK)), (1, 0));
    assert_eq!(ppo(m.document_edge(BACK)), (0, 0, 0));
    assert_eq!(ppo(m.document_edge(FWD)), (1, 3, 7));
}

#[test]
fn up_and_down_keep_the_column_over_a_short_line_and_a_page_end() {
    let m = plain(&[&["abcdefghij", "abc", "abcdefghij"], &["klmnopqrst"]]);
    let x = LEFT + 8.0 * CHAR;
    let a = m.step_line(at(&m, 0, 8), FWD, x, TEXT);
    assert_eq!(po(a), (1, 3));
    let b = m.step_line(a.unwrap(), FWD, x, TEXT);
    assert_eq!(po(b), (2, 8));
    let c = m.step_line(b.unwrap(), FWD, x, TEXT);
    assert_eq!(ppo(c), (1, 3, 8));
    assert_eq!(ppo(m.step_line(c.unwrap(), BACK, x, TEXT)), (0, 2, 8));
    // From the first line up its start, from the last line down its end.
    assert_eq!(po(m.step_line(at(&m, 0, 4), BACK, x, TEXT)), (0, 0));
    assert_eq!(po(m.step_line(c.unwrap(), FWD, x, TEXT)), (3, 10));
}

#[test]
fn a_page_that_is_not_loaded_is_named_and_the_same_question_then_answered() {
    let mut m = TextModel::new(2);
    let first = page(vec![piece(0, LEFT, TOP, 468.0, &["một"])]);
    let second = page(vec![piece(1, LEFT, TOP, 468.0, &["hai"])]);
    m.set_page(0, first);
    let end = at(&m, 0, 3);
    let x = LEFT + 2.0 * CHAR;
    assert_eq!(m.step_char(end, FWD), Err(needs(1, Edge::First)));
    assert_eq!(m.step_word(end, FWD), Err(needs(1, Edge::First)));
    assert_eq!(m.step_line(end, FWD, x, TEXT), Err(needs(1, Edge::First)));
    assert_eq!(m.document_edge(FWD), Err(needs(1, Edge::Last)));
    assert_eq!(m.hit(1, x, mid(0), TEXT), Err(needs(1, Edge::First)));
    // What needs no other page is answered.
    assert_eq!(po(m.step_word(at(&m, 0, 0), FWD)), (0, 3));
    assert_eq!(text(&m, m.paragraph(end)), "một");
    m.set_page(1, second);
    assert_eq!(ppo(m.step_char(end, FWD)), (1, 1, 0));
    assert_eq!(ppo(m.step_line(end, FWD, x, TEXT)), (1, 1, 2));
    let last = m.document_edge(FWD).unwrap();
    assert_eq!((last.page, last.paragraph, last.offset), (1, 1, 3));
    m.drop_page(0);
    assert_eq!(m.step_char(at(&m, 1, 0), BACK), Err(needs(0, Edge::Last)));
    assert_eq!(m.caret(end), Err(needs(0, Edge::First)));
}

#[test]
fn a_place_is_the_paragraph_and_offset_of_an_edit() {
    let m = plain(&[&["Doanh thu", "Việt nam", "Vie\u{302}\u{323}t nam"]]);
    let hit = |line| po(m.hit(0, LEFT + 3.0 * CHAR, mid(line), TEXT));
    assert_eq!(hit(0), (0, 3));
    assert_eq!(hit(1), (1, 3));
    assert_eq!(hit(2), (2, 5));
    assert_eq!(po(m.hit(0, 500.0, mid(0), TEXT)), (0, 9));
}

#[test]
fn an_empty_paragraph_has_its_caret_where_the_layout_puts_it() {
    // Left, in the middle and right of its box: the alignment is the layout's.
    for x in [72.0, 272.0, 472.0] {
        let empty = piece_of(1, "", line("", 0, x, TOP + LINE, LineEnding::End));
        let m = model(vec![vec![piece(0, LEFT, TOP, 400.0, &["Tiêu đề"]), empty]]);
        let hit = m.hit(0, 100.0, mid(1), TEXT);
        assert_eq!(po(hit), (1, 0));
        assert_eq!(m.caret(hit.unwrap()).unwrap().x, x);
        assert_eq!(po(m.step_char(at(&m, 1, 0), BACK)), (0, 7));
        // Nothing to pick or to cover.
        assert_eq!(text(&m, m.word(at(&m, 1, 0))), "");
        assert_eq!(m.rects(m.paragraph(at(&m, 1, 0)).unwrap(), 0), Ok(vec![]));
    }
}

/// Three pages with a header and a footer; the last one has no text of its own.
fn stories() -> TextModel {
    let story = |n: u32, line: u32, text: &str, story| {
        let mut p = piece(n, LEFT, TOP + LINE * line as f32, 468.0, &[text]);
        p.story = story;
        p
    };
    let body = |n, line, text| story(n, line, text, Story::Body);
    let head = |line| story(100, line, "Hhead", Story::Header(0));
    let foot = |line| story(200, line, "Ffoot", Story::Footer(0));
    model(vec![
        vec![
            body(0, 1, "bodyaaaaa"),
            body(1, 2, "bodybbbbb"),
            head(0),
            foot(3),
        ],
        vec![
            body(2, 1, "bodyccccc"),
            body(3, 2, "bodyddddd"),
            head(0),
            foot(3),
        ],
        vec![head(0), foot(1)],
    ])
}
const COLUMN: f32 = LEFT + 3.0 * CHAR;

#[test]
fn down_from_a_page_goes_to_the_next_ones_text_past_the_footer() {
    let m = stories();
    assert_eq!(ppo(m.step_line(at(&m, 1, 3), FWD, COLUMN, TEXT)), (1, 2, 3));
    assert_eq!(ppo(m.step_char(at(&m, 1, 9), FWD)), (1, 2, 0));
}

#[test]
fn up_from_a_page_goes_to_the_text_of_the_one_before() {
    let m = stories();
    assert_eq!(
        ppo(m.step_line(at(&m, 2, 3), BACK, COLUMN, TEXT)),
        (0, 1, 3)
    );
    assert_eq!(ppo(m.step_char(at(&m, 2, 0), BACK)), (0, 1, 9));
}

#[test]
fn a_page_without_text_of_its_own_is_passed_over() {
    let m = stories();
    assert_eq!(po(m.step_line(at(&m, 3, 3), FWD, COLUMN, TEXT)), (3, 9));
    assert_eq!(ppo(m.document_edge(FWD)), (1, 3, 9));
    let mut m = stories();
    m.set_page_count(4);
    m.set_page(3, page(vec![piece(4, LEFT, TOP, 468.0, &["xong"])]));
    assert_eq!(ppo(m.step_line(at(&m, 3, 3), FWD, COLUMN, TEXT)), (3, 4, 3));
    assert_eq!(
        ppo(m.step_line(at(&m, 4, 3), BACK, COLUMN, TEXT)),
        (1, 3, 3)
    );
}

#[test]
fn a_header_is_a_text_of_its_own_on_each_page() {
    let m = stories();
    let on = |page| m.place(100, 3, Side::After, page).unwrap();
    assert_eq!(on(1).page, 1);
    // Only what the pointer is meant for is hit.
    assert_eq!(po(m.hit(0, LEFT, mid(0), TEXT)), (0, 0));
    let hit = m.hit(0, LEFT, mid(1), Area::HeadersAndFooters);
    assert_eq!(po(hit), (100, 0));
    // No other key than one by line leaves it.
    let end = m.story_edge(on(1), FWD);
    assert_eq!(ppo(end), (1, 100, 5));
    assert_eq!(ppo(m.step_char(end.unwrap(), FWD)), (1, 100, 5));
    // And no range goes from one into the other.
    let across = Range::new(on(1), at(&m, 0, 0));
    assert_eq!(m.text_of(across), Err(NoAnswer::Nowhere));
    assert_eq!(m.rects(Range::new(on(0), on(1)), 0), Err(NoAnswer::Nowhere));
}

#[test]
fn a_caret_in_a_header_or_footer_steps_on_into_the_text() {
    let m = stories();
    let on = |n, page| m.place(n, 2, Side::After, page).unwrap();
    let step = |n, page, dir| ppo(m.step_line(on(n, page), dir, COLUMN, TEXT));
    assert_eq!(step(100, 0, FWD), (0, 0, 3));
    assert_eq!(step(200, 0, BACK), (0, 1, 3));
    // Out of the page, over the header and the footer between.
    assert_eq!(step(200, 0, FWD), (1, 2, 3));
    assert_eq!(step(100, 1, BACK), (0, 1, 3));
    // No text that way: the end of the line.
    assert_eq!(step(100, 0, BACK), (0, 100, 0));
    assert_eq!(step(200, 1, FWD), (1, 200, 5));
    let down = m.step_page(on(100, 0), FWD, COLUMN, 2.0 * LINE, TEXT);
    assert_eq!(ppo(down), (0, 1, 3));
}

#[test]
fn while_headers_and_footers_are_edited_the_caret_stays_in_them() {
    let m = stories();
    let on = |n, page| m.place(n, 3, Side::After, page).unwrap();
    let area = Area::HeadersAndFooters;
    let step = |from, dir| ppo(m.step_line(from, dir, COLUMN, area));
    assert_eq!(step(on(100, 0), FWD), (0, 200, 3));
    assert_eq!(step(on(200, 0), FWD), (1, 100, 3));
    assert_eq!(step(on(100, 1), BACK), (0, 200, 3));
    // At both ends of the document the ends of the line.
    assert_eq!(step(on(100, 0), BACK), (0, 100, 0));
    assert_eq!(step(on(200, 2), FWD), (2, 200, 5));
    // A caret in the text goes to the one next to it.
    assert_eq!(step(at(&m, 1, 3), FWD), (0, 200, 3));
    assert_eq!(step(at(&m, 1, 3), BACK), (0, 100, 3));
    // By the height of a view: over a page, and at least one line.
    let view = |from, dir, height| ppo(m.step_page(from, dir, COLUMN, height, area));
    assert_eq!(view(on(100, 0), FWD, 792.0), (1, 100, 3));
    assert_eq!(view(on(100, 1), BACK, 792.0), (0, 100, 3));
    assert_eq!(view(on(100, 0), FWD, 5.0), (0, 200, 3));
}

#[test]
fn a_header_on_a_page_that_is_not_loaded_is_asked_for() {
    let mut m = stories();
    m.drop_page(1);
    let foot = m.place(200, 0, Side::After, 0).unwrap();
    for area in [TEXT, Area::HeadersAndFooters] {
        assert_eq!(
            m.step_line(foot, FWD, COLUMN, area),
            Err(needs(1, Edge::First))
        );
    }
}

#[test]
fn a_number_with_its_separators_is_one_word() {
    let text = "Tổng 1.234.567,89 (tăng 1,5). Quý 3/2026: 12. Hết ,7";
    let m = plain(&[&[text]]);
    let find = |s: &str| {
        let at = text.find(s).unwrap();
        text[..at].chars().count() as u32
    };
    let word = |o| m.text_of(m.word(at(&m, 0, o)).unwrap()).unwrap();
    let number = find("1.234");
    for o in number..number + 12 {
        assert_eq!(word(o), "1.234.567,89", "at {o}");
    }
    assert_eq!(word(find("1,5")), "1,5");
    // No sign beside a space or a bracket, and no other one, is part of it.
    assert_eq!(word(find("3/")), "3");
    assert_eq!(word(find("2026")), "2026");
    assert_eq!(word(find("12.")), "12");
    assert_eq!(word(find(". Hết")), ".");
    assert_eq!(word(find(",7") + 1), "7");
    let step = |o, dir| po(m.step_word(at(&m, 0, o), dir)).1;
    assert_eq!(step(number, FWD), number + 12);
    assert_eq!(step(number + 12, BACK), number);
}

#[test]
fn a_double_click_takes_no_tab_with_the_word() {
    let m = plain(&[&["Mục\tSố tiền\t\tghi chú"]]);
    let word = |o| m.text_of(m.word_and_space(at(&m, 0, o)).unwrap()).unwrap();
    assert_eq!(word(1), "Mục");
    assert_eq!(word(4), "Số ");
    assert_eq!(word(8), "tiền");
    assert_eq!(word(13), "ghi ");
}

#[test]
fn steps_by_word_stop_at_an_empty_paragraph_and_at_a_picture_of_its_own() {
    let texts = [
        "một",
        "",
        "",
        "hai",
        "\u{FFFC}",
        "a \u{FFFC} b",
        "\u{FFFC} \u{FFFC}",
        "",
    ];
    let m = plain(&[&texts[..3], &texts[3..]]);
    let walk = |mut p: Place, dir| {
        let mut out = Vec::new();
        loop {
            let next = m.step_word(p, dir).unwrap();
            if next == p {
                return out;
            }
            out.push((next.paragraph, next.offset));
            p = next;
        }
    };
    let forward = [
        (0, 3),
        (1, 0),
        (2, 0),
        (3, 3),
        (4, 1),
        (5, 1),
        (5, 5),
        (6, 1),
        (6, 3),
        (7, 0),
    ];
    assert_eq!(walk(at(&m, 0, 0), FWD), forward);
    let back = [
        (6, 2),
        (6, 0),
        (5, 4),
        (5, 0),
        (4, 0),
        (3, 0),
        (2, 0),
        (1, 0),
        (0, 0),
    ];
    assert_eq!(walk(at(&m, 7, 0), BACK), back);
}

#[test]
fn a_paragraph_with_only_a_page_break_is_empty() {
    let one = |n, text| piece(n, LEFT, TOP, 468.0, &[text]);
    let brk = |n| {
        piece_from(
            n,
            Rect::new(LEFT, 200.0, 468.0, 0.0),
            0,
            &[("", LineEnding::PageBreak)],
        )
    };
    let rest = piece_from(
        4,
        Rect::new(LEFT, TOP, 468.0, 0.0),
        0,
        &[("sau", LineEnding::End)],
    );
    let m = model(vec![
        vec![one(0, "một"), brk(1)],
        vec![one(2, "hai")],
        vec![one(3, "ba"), brk(4)],
        vec![rest],
    ]);
    let step = |p, o, dir| ppo(m.step_word(at(&m, p, o), dir));
    assert_eq!(step(0, 3, FWD), (0, 1, 0));
    assert_eq!(step(2, 0, BACK), (0, 1, 0));
    // This one goes on on the next page.
    assert_eq!(step(3, 2, FWD), (3, 4, 3));
}
