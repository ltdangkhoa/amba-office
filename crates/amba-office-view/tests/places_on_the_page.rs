//! Tables, columns, notes, text boxes, view heights and text from right to left.
mod kit;
use amba_office_view::*;
use kit::*;

const COLUMNS: [f32; 4] = [72.0, 228.0, 384.0, 540.0];

fn cell(c: usize, top: f32, bottom: f32) -> Rect {
    Rect::new(
        COLUMNS[c] + 0.5,
        top + 0.5,
        COLUMNS[c + 1] - COLUMNS[c] - 1.0,
        bottom - top - 1.0,
    )
}

fn in_cell(n: u32, c: usize, (top, bottom): (f32, f32), lines: &[&str]) -> Piece {
    let w = COLUMNS[c + 1] - COLUMNS[c] - 10.0;
    let mut p = piece(n, COLUMNS[c] + 5.0, top + 1.0, w, lines);
    p.cell = Some(cell(c, top, bottom));
    p
}

const HEAD: (f32, f32) = (100.0, 120.0);
const ROW: (f32, f32) = (120.0, 158.0);

/// A line, a table of three columns and two rows, and a line.
fn table() -> TextModel {
    model(vec![vec![
        piece(
            0,
            72.0,
            72.0,
            468.0,
            &["Bảng tổng hợp có một dòng dài qua cả ba cột của bảng này"],
        ),
        in_cell(1, 0, HEAD, &["Hạng mục"]),
        in_cell(2, 1, HEAD, &["Số tiền"]),
        in_cell(3, 2, HEAD, &["Ghi chú"]),
        in_cell(4, 0, ROW, &["Doanh thu bán hàng ", "và dịch vụ"]),
        in_cell(5, 1, ROW, &["1.250.000"]),
        in_cell(6, 2, ROW, &[""]),
        piece(7, 72.0, 160.0, 468.0, &["Sau bảng"]),
    ]])
}

#[test]
fn a_click_lands_in_the_cell_it_is_in() {
    let m = table();
    let hit = |x, y| po(m.hit(0, x, y, TEXT));
    assert_eq!(hit(77.0 + 3.0 * CHAR, 148.0), (4, 22));
    assert_eq!(hit(233.0 + 3.0 * CHAR, 130.0), (5, 3));
    // Below a short cell's text: that cell, not the taller one beside it.
    assert_eq!(hit(300.0, 150.0), (5, 9));
    assert_eq!(hit(229.0, 157.0), (5, 0));
    assert_eq!(hit(500.0, 150.0), (6, 0));
}

#[test]
fn up_and_down_stay_in_the_column_of_a_table() {
    let m = table();
    let walk = |from: Place, x: f32, dir| {
        let mut out = Vec::new();
        let mut p = from;
        loop {
            let next = m.step_line(p, dir, x, TEXT).unwrap();
            if (next.paragraph, next.line) == (p.paragraph, p.line) {
                return out;
            }
            out.push((next.paragraph, next.line));
            p = next;
        }
    };
    let (first, last) = (at(&m, 0, 0), at(&m, 7, 0));
    assert_eq!(walk(first, 80.0, FWD), [(1, 0), (4, 0), (4, 1), (7, 0)]);
    assert_eq!(walk(first, 250.0, FWD), [(2, 0), (5, 0), (7, 0)]);
    assert_eq!(walk(first, 400.0, FWD), [(3, 0), (6, 0), (7, 0)]);
    assert_eq!(walk(last, 80.0, BACK), [(4, 1), (4, 0), (1, 0), (0, 0)]);
    assert_eq!(walk(last, 250.0, BACK), [(5, 0), (2, 0), (0, 0)]);
    assert_eq!(walk(last, 400.0, BACK), [(6, 0), (3, 0), (0, 0)]);
}

#[test]
fn a_step_by_character_goes_from_cell_to_cell() {
    let m = table();
    assert_eq!(po(m.step_char(at(&m, 4, 29), FWD)), (5, 0));
    assert_eq!(po(m.step_char(at(&m, 5, 9), FWD)), (6, 0));
    assert_eq!(po(m.step_char(at(&m, 6, 0), FWD)), (7, 0));
    assert_eq!(po(m.step_char(at(&m, 5, 0), BACK)), (4, 29));
    assert_eq!(po(m.step_word(at(&m, 6, 0), BACK)), (5, 0));
}

#[test]
fn a_table_in_a_cell_is_entered_and_left_by_lines() {
    let outer = |n, y, text| {
        let mut p = piece(n, 77.0, y, 460.0, &[text]);
        p.cell = Some(Rect::new(72.5, 100.5, 467.0, 99.0));
        p
    };
    let inner = |n, x, text| {
        let mut p = piece(n, x, 120.0, 90.0, &[text]);
        p.cell = Some(Rect::new(x - 5.0, 119.0, 100.0, 20.0));
        p
    };
    let m = model(vec![vec![
        outer(1, 101.0, "trên"),
        inner(2, 90.0, "a"),
        inner(3, 200.0, "b"),
        outer(4, 141.0, "dưới"),
        piece(5, 72.0, 200.0, 468.0, &["sau"]),
    ]]);
    let step = |p, x, dir| po(m.step_line(at(&m, p, 0), dir, x, TEXT)).0;
    assert_eq!((step(1, 80.0, FWD), step(1, 210.0, FWD)), (2, 3));
    assert_eq!(
        (step(2, 80.0, FWD), step(3, 210.0, FWD), step(4, 80.0, FWD)),
        (4, 4, 5)
    );
    assert_eq!(
        (
            step(5, 80.0, BACK),
            step(4, 80.0, BACK),
            step(4, 210.0, BACK)
        ),
        (4, 2, 3)
    );
    assert_eq!((step(2, 80.0, BACK), step(3, 210.0, BACK)), (1, 1));
}

/// A table with a position of its own stands below the text that comes after it.
#[test]
fn text_above_the_table_it_comes_after_is_reached_by_lines() {
    let line = |n, y, text| piece(n, 72.0, y, 468.0, &[text]);
    let row = (200.0, 220.0);
    let m = model(vec![vec![
        line(0, 72.0, "trước"),
        in_cell(1, 0, row, &["trái"]),
        in_cell(2, 1, row, &["phải"]),
        line(3, 90.0, "sau"),
        line(4, 108.0, "cuối"),
    ]]);
    let step = |p, x, dir| po(m.step_line(at(&m, p, 0), dir, x, TEXT)).0;
    assert_eq!((step(0, 80.0, FWD), step(0, 250.0, FWD)), (1, 2));
    assert_eq!((step(1, 80.0, FWD), step(2, 250.0, FWD)), (3, 3));
    assert_eq!((step(3, 80.0, BACK), step(3, 250.0, BACK)), (1, 2));
    assert_eq!((step(1, 80.0, BACK), step(2, 250.0, BACK)), (0, 0));
}

/// Two tables with positions of their own beside each other, and a paragraph between them in the
/// text.
#[test]
fn tables_side_by_side_are_passed_one_after_the_other() {
    let row = (100.0, 120.0);
    for y in [72.0, 130.0] {
        let m = model(vec![vec![
            in_cell(0, 0, row, &["A"]),
            piece(1, 72.0, y, 468.0, &["giữa"]),
            in_cell(2, 1, row, &["B"]),
            piece(3, 72.0, 150.0, 468.0, &["sau"]),
        ]]);
        let step = |p, x, dir| po(m.step_line(at(&m, p, 0), dir, x, TEXT)).0;
        for x in [80.0, 250.0] {
            assert_eq!([0, 1, 2].map(|p| step(p, x, FWD)), [1, 2, 3], "{y} {x}");
            assert_eq!([3, 2, 1].map(|p| step(p, x, BACK)), [2, 1, 0], "{y} {x}");
        }
    }
}

/// The text of a cell goes on at the top of the next column.
#[test]
fn a_row_cut_by_the_end_of_a_column_goes_on_in_the_next_one() {
    let part = |n, c: usize, start, (top, bottom), text| {
        let rect = Rect::new(COLUMNS[c] + 5.0, top + 1.0, 146.0, 0.0);
        let ending = [LineEnding::End, LineEnding::Wrap][usize::from(start == 0)];
        let mut p = piece_from(n, rect, start, &[(text, ending)]);
        p.cell = Some(cell(c, top, bottom));
        p
    };
    let m = model(vec![vec![
        part(0, 0, 0, (700.0, 720.0), "dưới "),
        part(0, 1, 5, (72.0, 92.0), "trên"),
        piece(1, 228.0, 100.0, 156.0, &["sau"]),
    ]]);
    assert_eq!(po(m.step_line(at(&m, 0, 0), FWD, 78.0, TEXT)), (0, 5));
    assert_eq!(po(m.step_line(at(&m, 0, 6), BACK, 78.0, TEXT)), (0, 0));
}

/// A row that the page's end cuts: two cells, each with a line on both pages, and the header row
/// drawn again.
fn cut_row() -> TextModel {
    let part = |n, c: usize, y: f32, start, text, ending| {
        let rect = Rect::new(COLUMNS[c] + 5.0, y, 140.0, 0.0);
        let mut p = piece_from(n, rect, start, &[(text, ending)]);
        p.cell = Some(cell(c, y - 1.0, y + 19.0));
        p
    };
    let (wrap, end) = (LineEnding::Wrap, LineEnding::End);
    let again = |n, c, text| {
        let mut p = part(n, c, 72.0, 0, text, end);
        p.repeated = true;
        p
    };
    model(vec![
        vec![
            part(0, 0, 700.0, 0, "đầu", end),
            part(1, 1, 700.0, 0, "tên", end),
            part(2, 0, 720.0, 0, "ab ", wrap),
            part(3, 1, 720.0, 0, "cd ", wrap),
        ],
        vec![
            again(0, 0, "đầu"),
            again(1, 1, "tên"),
            part(2, 0, 92.0, 3, "xy", end),
            part(3, 1, 92.0, 3, "zt", end),
            piece(4, 72.0, 120.0, 468.0, &["sau"]),
        ],
    ])
}

#[test]
fn a_row_cut_by_the_page_end_is_read_cell_by_cell() {
    let m = cut_row();
    let mut p = at(&m, 2, 2);
    let mut seen = Vec::new();
    for _ in 0..7 {
        p = m.step_char(p, FWD).unwrap();
        seen.push((p.page, p.paragraph, p.offset));
    }
    let want = [
        (1, 2, 3),
        (1, 2, 4),
        (1, 2, 5),
        (0, 3, 0),
        (0, 3, 1),
        (0, 3, 2),
        (1, 3, 3),
    ];
    assert_eq!(seen, want);
    // Down stays in the column, past the header row drawn again.
    assert_eq!(ppo(m.step_line(at(&m, 2, 0), FWD, 78.0, TEXT)), (1, 2, 3));
    assert_eq!(ppo(m.step_line(at(&m, 3, 0), FWD, 235.0, TEXT)), (1, 3, 3));
    assert_eq!(ppo(m.step_line(at(&m, 3, 4), BACK, 235.0, TEXT)), (0, 3, 0));
    let all = Range::new(at(&m, 2, 0), at(&m, 4, 3));
    assert_eq!(m.text_of(all).unwrap(), "ab xy\ncd zt\nsau");
}

#[test]
fn the_other_part_of_a_cut_row_is_asked_for() {
    let mut m = cut_row();
    m.drop_page(1);
    // The rest of this cell can be on the next page, whatever stands beside it.
    assert_eq!(m.step_char(at(&m, 2, 2), FWD), Err(needs(1, Edge::First)));
    let mut m = cut_row();
    m.drop_page(0);
    assert_eq!(po(m.step_char(at(&m, 2, 4), BACK)), (2, 3));
    assert_eq!(m.step_char(at(&m, 2, 3), BACK), Err(needs(0, Edge::Last)));
}

#[test]
fn a_repeated_header_row_can_be_clicked_and_left() {
    let m = cut_row();
    let p = m.hit(1, 78.0, 80.0, TEXT).unwrap();
    assert_eq!((p.page, p.paragraph), (1, 0));
    assert_eq!(ppo(m.step_line(p, FWD, 78.0, TEXT)), (1, 2, 3));
    assert_eq!(ppo(m.step_line(p, BACK, 78.0, TEXT)), (1, 0, 0));
    assert_eq!(ppo(m.place(0, 1, Side::After, 1)), (0, 0, 1));
}

#[test]
fn columns_are_read_one_after_the_other() {
    let left = ["Cột trái một", "Cột trái hai"];
    let right = ["Cột phải một", "Cột phải hai"];
    let mut pieces = Vec::new();
    for (i, t) in left.iter().enumerate() {
        pieces.push(piece(i as u32, 72.0, 72.0 + LINE * i as f32, 220.0, &[t]));
    }
    for (i, t) in right.iter().enumerate() {
        pieces.push(piece(
            2 + i as u32,
            320.0,
            72.0 + LINE * i as f32,
            220.0,
            &[t],
        ));
    }
    // Text over both columns below them.
    pieces.push(piece(4, 72.0, 120.0, 468.0, &["Hết"]));
    let m = model(vec![pieces]);
    assert_eq!(po(m.hit(0, 320.0 + 3.0 * CHAR, mid(1), TEXT)), (3, 3));
    assert_eq!(po(m.step_line(at(&m, 1, 3), FWD, 90.0, TEXT)).0, 2);
    assert_eq!(po(m.step_line(at(&m, 2, 0), BACK, 90.0, TEXT)), (1, 3));
    assert_eq!(po(m.step_line(at(&m, 3, 0), FWD, 330.0, TEXT)), (4, 3));
    assert_eq!(po(m.step_char(at(&m, 1, 12), FWD)), (2, 0));
    let range = Range::new(at(&m, 1, 9), at(&m, 2, 3));
    assert_eq!(m.text_of(range).unwrap(), "hai\nCột");
}

#[test]
fn a_line_that_a_picture_cuts_in_two_is_one_row() {
    let mut p = piece(0, 72.0, 72.0, 468.0, &["trái ", "phải ", "dưới"]);
    for place in &mut p.lines[1].places {
        place.x += 300.0;
    }
    for (i, top) in [(1, 72.0), (2, 90.0)] {
        let l = &mut p.lines[i];
        (l.top, l.bottom, l.baseline) = (top, top + LINE, top + 13.0);
    }
    let m = model(vec![vec![p]]);
    assert_eq!(at(&m, 0, 7).line, 1);
    assert_eq!(m.step_line(at(&m, 0, 1), FWD, 78.0, TEXT).unwrap().line, 2);
    assert_eq!(
        m.step_line(at(&m, 0, 11), BACK, 380.0, TEXT).unwrap().line,
        1
    );
    assert_eq!(
        m.step_line(at(&m, 0, 11), BACK, 78.0, TEXT).unwrap().line,
        0
    );
}

#[test]
fn a_footnote_goes_on_on_the_next_page_and_ends_there() {
    let note = |id, n, start, text, ending| {
        let mut p = piece_from(
            n,
            Rect::new(72.0, 700.0, 468.0, 0.0),
            start,
            &[(text, ending)],
        );
        p.story = Story::Footnote(id);
        p
    };
    let body = |n| piece(n, 72.0, 72.0, 468.0, &["thân bài"]);
    let first = vec![body(0), note(1, 50, 0, "ghi ", LineEnding::Wrap)];
    let second = vec![body(1), note(1, 50, 4, "chú", LineEnding::End)];
    let mut m = model(vec![first, second, vec![body(2)]]);
    assert_eq!(ppo(m.step_line(at(&m, 50, 1), FWD, 78.0, TEXT)), (1, 50, 5));
    assert_eq!(ppo(m.step_char(at(&m, 50, 7), FWD)), (1, 50, 7));
    assert_eq!(ppo(m.story_edge(at(&m, 50, 1), FWD)), (1, 50, 7));
    assert_eq!(ppo(m.step_char(at(&m, 50, 0), BACK)), (0, 50, 0));
    // The document's text passes it.
    assert_eq!(ppo(m.step_char(at(&m, 0, 8), FWD)), (1, 1, 0));
    m.drop_page(1);
    assert_eq!(
        m.step_line(at(&m, 50, 1), FWD, 78.0, TEXT),
        Err(needs(1, Edge::First))
    );
}

#[test]
fn a_text_box_takes_the_clicks_inside_it_and_keeps_the_caret() {
    let mut in_box = piece(90, 200.0, 80.0, 100.0, &["trong ", "hộp ", "khuất"]);
    in_box.story = Story::TextBox(1);
    in_box.clip = Some(Rect::new(195.0, 75.0, 110.0, 40.0));
    let under = piece(
        0,
        72.0,
        72.0,
        468.0,
        &["dòng một ", "dòng hai ", "dòng ba "],
    );
    let m = model(vec![
        vec![under, in_box],
        vec![piece(1, 72.0, 72.0, 468.0, &["sau"])],
    ]);
    assert_eq!(po(m.hit(0, 201.0, 85.0, TEXT)), (90, 0));
    // Its last line is cut off: the lowest one shown is nearest.
    assert_eq!(po(m.hit(0, 201.0, 114.0, TEXT)), (90, 6));
    assert_eq!(po(m.hit(0, 150.0, 80.0, TEXT)).0, 0);
    assert_eq!(po(m.step_char(at(&m, 90, 15), FWD)), (90, 15));
    assert_eq!(po(m.step_line(at(&m, 90, 0), BACK, 230.0, TEXT)), (90, 0));
    assert_eq!(po(m.step_char(at(&m, 0, 27), FWD)), (1, 0));
    // Only what the box shows is covered.
    let rects = m.rects(m.paragraph(at(&m, 90, 0)).unwrap(), 0).unwrap();
    let boxes: Vec<_> = rects.iter().map(|r| (r.y, r.h)).collect();
    assert_eq!(boxes, [(83.0, 13.0), (101.0, 13.0)]);
}

#[test]
fn a_view_height_moves_over_pages_at_the_column() {
    let lines: Vec<String> = (0..30).map(|i| format!("dòng số {i:02}")).collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    let mut m = plain(&[&lines, &lines]);
    let x = LEFT + 4.0 * CHAR;
    let a = m.step_page(at(&m, 0, 4), FWD, x, 180.0, TEXT);
    assert_eq!(ppo(a), (0, 10, 4));
    assert_eq!(
        ppo(m.step_page(a.unwrap(), BACK, x, 180.0, TEXT)),
        (0, 0, 4)
    );
    // Line 20 is at 432; 400 points on are 43 on the next page, above its first line.
    let b = m.step_page(at(&m, 20, 4), FWD, x, 400.0, TEXT);
    assert_eq!(ppo(b), (1, 30, 4));
    assert_eq!(
        ppo(m.step_page(b.unwrap(), BACK, x, 400.0, TEXT)),
        (0, 21, 4)
    );
    // Always a line at least, and never past the ends.
    assert_eq!(po(m.step_page(at(&m, 3, 4), FWD, x, 1.0, TEXT)), (4, 4));
    assert_eq!(
        po(m.step_page(at(&m, 58, 4), FWD, x, 5000.0, TEXT)),
        (59, 4)
    );
    assert_eq!(
        po(m.step_page(at(&m, 59, 4), FWD, x, 5000.0, TEXT)),
        (59, 10)
    );
    assert_eq!(po(m.step_page(at(&m, 0, 4), BACK, x, 5000.0, TEXT)), (0, 0));
    m.drop_page(1);
    assert_eq!(
        m.step_page(at(&m, 20, 4), FWD, x, 400.0, TEXT),
        Err(needs(1, Edge::First))
    );
}

/// "a שלום b": the word has places at both ends only.
fn turned(word: &str) -> TextModel {
    let n = word.chars().count() as u32;
    let x = |i: u32| LEFT + CHAR * i as f32;
    let places: Vec<_> = [0, 1, 2, 2 + n, 3 + n, 4 + n].map(|i| (i, x(i))).to_vec();
    let mut l = placed(4 + n, &places);
    l.gaps = true;
    model(vec![vec![piece_of(0, &format!("a {word} b"), l)]])
}

#[test]
fn inside_text_from_right_to_left_only_the_ends_are_known() {
    let m = turned("שלום");
    let inside = |r: Result<Place, NoAnswer>| match r {
        Err(NoAnswer::RightToLeft { before, after }) => (before.offset, after.offset),
        r => panic!("{r:?}"),
    };
    assert_eq!(inside(m.hit(0, LEFT + 3.0 * CHAR, mid(0), TEXT)), (2, 6));
    assert_eq!(inside(m.under(0, LEFT + 3.0 * CHAR, mid(0), TEXT)), (2, 6));
    assert_eq!(inside(m.place(0, 4, Side::After, 0)), (2, 6));
    // Its ends, and the text beside it.
    assert_eq!(po(m.place(0, 2, Side::After, 0)), (0, 2));
    assert_eq!(po(m.place(0, 6, Side::After, 0)), (0, 6));
    assert_eq!(po(m.hit(0, LEFT + 1.0, mid(0), TEXT)), (0, 0));
    assert_eq!(po(m.hit(0, 500.0, mid(0), TEXT)), (0, 8));
    // A step passes it in one go.
    assert_eq!(po(m.step_char(at(&m, 0, 2), FWD)), (0, 6));
    assert_eq!(po(m.step_char(at(&m, 0, 6), BACK)), (0, 2));
    assert_eq!(po(m.step_word(at(&m, 0, 1), FWD)), (0, 6));
    // It is one word, so the word is known; its box too.
    let word = m.word(at(&m, 0, 2));
    assert_eq!(text(&m, word), "שלום");
    let rects = m.rects(word.unwrap(), 0).unwrap();
    assert_eq!((rects[0].x, rects[0].w), (LEFT + 2.0 * CHAR, 4.0 * CHAR));
}

#[test]
fn two_words_from_right_to_left_are_not_told_apart() {
    let m = turned("שלום עולם");
    let word = m.word(at(&m, 0, 2));
    assert!(
        matches!(word, Err(NoAnswer::RightToLeft { .. })),
        "{word:?}"
    );
    assert_eq!(po(m.step_word(at(&m, 0, 1), FWD)), (0, 11));
    let all = m.paragraph(at(&m, 0, 2));
    assert_eq!(text(&m, all), "a שלום עולם b");
}

#[test]
fn a_joined_emoji_beside_such_text_is_no_gap() {
    let text = "👍🏽 שלום";
    let mut l = placed(7, &[(0, 72.0), (2, 84.0), (3, 90.0), (7, 114.0)]);
    l.gaps = true;
    let m = model(vec![vec![piece_of(0, text, l)]]);
    assert_eq!(po(m.hit(0, 74.0, mid(0), TEXT)), (0, 0));
    assert_eq!(po(m.hit(0, 82.0, mid(0), TEXT)), (0, 2));
    assert_eq!(po(m.place(0, 1, Side::After, 0)), (0, 0));
}

#[test]
fn a_number_a_field_shows_with_other_digits_is_one_step() {
    // The file has "12", the page shows "7".
    let l = placed(
        9,
        &[
            (0, 72.0),
            (1, 78.0),
            (2, 84.0),
            (3, 90.0),
            (4, 96.0),
            (5, 102.0),
            (6, 108.0),
            (8, 114.0),
            (9, 120.0),
        ],
    );
    let m = model(vec![vec![piece_of(0, "Trang 12.", l)]]);
    assert_eq!(po(m.step_char(at(&m, 0, 6), FWD)), (0, 8));
    assert_eq!(po(m.hit(0, 109.0, mid(0), TEXT)), (0, 6));
    assert_eq!(po(m.place(0, 7, Side::After, 0)), (0, 6));
    assert_eq!(text(&m, m.word(at(&m, 0, 6))), "12");
}

/// Three rows of two columns; the first cell goes over two rows and has its text at the top.
#[test]
fn up_from_below_a_merged_cell_goes_into_it() {
    let m = model(vec![vec![
        in_cell(0, 0, (80.0, 100.0), &["a"]),
        in_cell(1, 1, (80.0, 100.0), &["b"]),
        in_cell(2, 0, (100.0, 180.0), &["gộp ", "hai"]),
        in_cell(3, 1, (100.0, 140.0), &["trên"]),
        in_cell(4, 1, (140.0, 180.0), &["dưới"]),
        in_cell(5, 0, (180.0, 200.0), &["c"]),
        in_cell(6, 1, (180.0, 200.0), &["d"]),
    ]]);
    let (left, right) = (COLUMNS[0] + 5.0, COLUMNS[1] + 5.0);
    let step = |p, o, dir, x| po(m.step_line(at(&m, p, o), dir, x, TEXT));
    assert_eq!(step(5, 0, BACK, left), (2, 4));
    assert_eq!(step(6, 0, BACK, right), (4, 0));
    assert_eq!(step(2, 4, FWD, left), (5, 0));
    assert_eq!(step(4, 0, BACK, right), (3, 0));
    assert_eq!(step(2, 0, BACK, left), (0, 0));
}

/// At the page's end the last paragraph of a cell can reach out of the cell's box.
#[test]
fn down_goes_to_a_line_that_reaches_out_of_the_cell() {
    let box_of = cell(0, 700.0, 725.0);
    let mut cells = [
        in_cell(0, 0, (700.0, 725.0), &["một"]),
        in_cell(1, 0, (718.0, 736.0), &["hai"]),
        in_cell(2, 1, (700.0, 725.0), &["phải"]),
    ];
    cells[1].cell = Some(box_of);
    let after = piece(3, 72.0, 72.0, 468.0, &["sau"]);
    let m = model(vec![cells.to_vec(), vec![after]]);
    let step = |p, dir| ppo(m.step_line(at(&m, p, 0), dir, 78.0, TEXT));
    assert_eq!(step(0, FWD), (0, 1, 0));
    assert_eq!(step(1, FWD), (1, 3, 1));
    assert_eq!(step(1, BACK), (0, 0, 0));
}

/// A table of three columns; the third cell of its second row goes on on the next page, over `over`
/// pages. `tail`: a third row, else the text after the table.
fn split_row(over: usize, tail: bool) -> Vec<Vec<Piece>> {
    let (wrap, end) = (LineEnding::Wrap, LineEnding::End);
    let part = |n, c: usize, top: f32, start, text, ending| {
        let rect = Rect::new(COLUMNS[c] + 5.0, top + 1.0, 140.0, 0.0);
        let mut p = piece_from(n, rect, start, &[(text, ending)]);
        p.cell = Some(cell(c, top, top + 20.0));
        p
    };
    let mut pages = vec![vec![
        part(0, 0, 700.0, 0, "a0", end),
        part(1, 1, 700.0, 0, "b0", end),
        part(2, 2, 700.0, 0, "c0", end),
        part(3, 0, 720.0, 0, "a1", end),
        part(4, 1, 720.0, 0, "b1", end),
        part(5, 2, 720.0, 0, "c1 ", wrap),
    ]];
    for n in 1..=over {
        let ending = if n == over { end } else { wrap };
        pages.push(vec![part(5, 2, 72.0, 3 * n as u32, "c1 ", ending)]);
    }
    let last = pages.last_mut().unwrap();
    if tail {
        let texts = ["a2", "b2", "c2"];
        last.extend((0..3).map(|c| part(6 + c as u32, c, 92.0, 0, texts[c], end)));
    }
    last.push(piece(9, 72.0, 120.0, 468.0, &["sau"]));
    pages
}

#[test]
fn up_and_down_keep_the_column_where_a_row_is_cut() {
    let x = |c: usize| COLUMNS[c] + 5.0;
    for over in [1, 2] {
        let m = model(split_row(over, true));
        let step = |p, o, dir, c| ppo(m.step_line(at(&m, p, o), dir, x(c), TEXT));
        let end = over as u32;
        // The cells that end above go to the next row, and back.
        assert_eq!(step(3, 0, FWD, 0), (end, 6, 0));
        assert_eq!(step(4, 1, FWD, 1), (end, 7, 0));
        assert_eq!(step(6, 0, BACK, 0), (0, 3, 0));
        assert_eq!(step(7, 0, BACK, 1), (0, 4, 0));
        // The one that goes on is walked line by line.
        assert_eq!(step(5, 0, FWD, 2), (1, 5, 3));
        assert_eq!(step(5, 3 * end, FWD, 2), (end, 8, 0));
        assert_eq!(step(8, 0, BACK, 2), (end, 5, 3 * end));
        assert_eq!(step(5, 3, BACK, 2), (0, 5, 0));
        // The x of the third column is that of its rest, from the other cells too.
        assert_eq!(step(3, 0, FWD, 2), (1, 5, 3));
    }
}

#[test]
fn down_from_the_last_row_goes_past_the_rest_of_another_cell() {
    let m = model(split_row(1, false));
    let down = |p| ppo(m.step_line(at(&m, p, 0), FWD, 78.0, TEXT));
    assert_eq!(down(3), (1, 9, 1));
    let mut m = model(split_row(2, true));
    m.drop_page(2);
    // The third column alone is on the page between.
    let asked = m.step_line(at(&m, 3, 0), FWD, 78.0, TEXT);
    assert_eq!(asked, Err(needs(2, Edge::First)));
}

/// The third cell has no line above the page's end: all its text is on the next page.
#[test]
fn up_and_down_find_a_cell_that_starts_on_the_next_page() {
    let mut pages = split_row(1, true);
    pages[0].retain(|p| p.paragraph != 5);
    let part = &mut pages[1][0];
    let text = part.text.clone();
    let cell = part.cell;
    *part = piece_from(5, part.rect, 0, &[(&text, LineEnding::End)]);
    part.cell = cell;
    let m = model(pages);
    let x = COLUMNS[2] + 5.0;
    assert_eq!(ppo(m.step_line(at(&m, 2, 0), FWD, x, TEXT)), (1, 5, 0));
    assert_eq!(ppo(m.step_line(at(&m, 5, 0), BACK, x, TEXT)), (0, 2, 0));
}

/// The header row is drawn again above the rest of a row of which one cell goes on.
#[test]
fn down_from_a_header_row_drawn_again_keeps_the_column() {
    let mut pages = split_row(1, true);
    let mut head: Vec<Piece> = pages[0][..3].to_vec();
    for p in &mut head {
        let up = p.rect.y - 53.0;
        p.rect.y -= up;
        p.cell.as_mut().unwrap().y -= up;
        let l = &mut p.lines[0];
        (l.top, l.bottom, l.baseline) = (l.top - up, l.bottom - up, l.baseline - up);
        p.repeated = true;
    }
    pages[1].splice(0..0, head);
    let m = model(pages);
    for (c, want) in [(0, (1, 6, 0)), (1, (1, 7, 0)), (2, (1, 5, 3))] {
        let x = COLUMNS[c] + 5.0;
        let from = m.hit(1, x, 60.0, TEXT).unwrap();
        assert_eq!((from.page, from.paragraph), (1, c as u32));
        assert_eq!(ppo(m.step_line(from, FWD, x, TEXT)), want);
    }
}

/// A merged cell has its text above the page's end; two of the rows beside it are below.
#[test]
fn up_from_below_a_merged_cell_finds_its_text_on_the_page_above() {
    let m = model(vec![
        vec![
            in_cell(0, 0, (700.0, 760.0), &["gộp"]),
            in_cell(1, 1, (700.0, 760.0), &["một"]),
        ],
        vec![
            in_cell(2, 1, (72.0, 92.0), &["hai"]),
            in_cell(3, 1, (92.0, 112.0), &["ba"]),
            in_cell(4, 0, (112.0, 132.0), &["dưới"]),
            in_cell(5, 1, (112.0, 132.0), &["bốn"]),
        ],
    ]);
    let (left, right) = (COLUMNS[0] + 5.0, COLUMNS[1] + 5.0);
    let step = |p, dir, x| ppo(m.step_line(at(&m, p, 0), dir, x, TEXT));
    assert_eq!(step(4, BACK, left), (0, 0, 0));
    assert_eq!(step(0, FWD, left), (1, 4, 0));
    assert_eq!(step(5, BACK, right), (1, 3, 0));
    assert_eq!(step(1, FWD, right), (1, 2, 0));
}

#[test]
fn steps_go_from_one_note_to_the_next() {
    let note = |story, n, top, text| {
        let mut p = piece(n, 72.0, top, 468.0, &[text]);
        p.story = story;
        p
    };
    let body = |n| piece(n, 72.0, 72.0, 468.0, &["thân bài"]);
    let foot = Story::Footnote;
    let mut m = model(vec![
        vec![
            body(0),
            note(foot(1), 50, 700.0, "một"),
            note(foot(2), 51, 718.0, "hai"),
        ],
        vec![body(1)],
        vec![
            body(2),
            note(foot(3), 52, 700.0, "ba"),
            note(Story::Endnote(4), 53, 718.0, "cuối"),
        ],
    ]);
    let step = |m: &TextModel, p, o, dir| ppo(m.step_line(at(m, p, o), dir, 78.0, TEXT));
    assert_eq!(step(&m, 50, 1, FWD), (0, 51, 1));
    assert_eq!(step(&m, 51, 1, FWD), (2, 52, 1));
    assert_eq!(step(&m, 52, 1, BACK), (0, 51, 1));
    assert_eq!(ppo(m.step_char(at(&m, 50, 3), FWD)), (0, 51, 0));
    assert_eq!(ppo(m.step_char(at(&m, 52, 0), BACK)), (0, 51, 3));
    assert_eq!(ppo(m.step_word(at(&m, 50, 3), FWD)), (0, 51, 3));
    // Its first and its last end; an endnote is another text, and so is the page's.
    assert_eq!(step(&m, 50, 1, BACK), (0, 50, 0));
    assert_eq!(step(&m, 52, 1, FWD), (2, 52, 2));
    assert_eq!(ppo(m.step_char(at(&m, 53, 0), BACK)), (2, 53, 0));
    assert_eq!(ppo(m.step_char(at(&m, 0, 8), FWD)), (1, 1, 0));
    // One note is still a text with ends of its own.
    assert_eq!(ppo(m.story_edge(at(&m, 50, 1), FWD)), (0, 50, 3));
    let range = Range::new(at(&m, 50, 1), at(&m, 52, 1));
    assert_eq!(m.text_of(range).unwrap(), "ột\nhai\nb");
    // A page that is known to have none is not asked for.
    m.drop_page(1);
    let down = m.step_line(at(&m, 51, 1), FWD, 78.0, TEXT);
    assert_eq!(down, Err(needs(1, Edge::First)));
    m.set_pages_with_notes([0, 2]);
    assert_eq!(step(&m, 51, 1, FWD), (2, 52, 1));
    assert_eq!(ppo(m.step_char(at(&m, 51, 3), FWD)), (2, 52, 0));
}

/// A table goes on in the next text column of the page, with its header row drawn again there.
#[test]
fn down_from_a_header_row_drawn_again_stays_in_its_text_column() {
    let part = |n, x: f32, top: f32, texts: &[&str]| {
        let mut p = piece(n, x, top, 90.0, texts);
        p.cell = Some(Rect::new(
            x - 5.0,
            top - 1.0,
            99.0,
            18.0 * texts.len() as f32 + 1.0,
        ));
        p
    };
    let again = |n, x, texts: &[&str]| {
        let mut p = part(n, x, 72.0, texts);
        p.repeated = true;
        p
    };
    let m = model(vec![vec![
        part(0, 72.0, 700.0, &["khoản ", "mục"]),
        part(1, 172.0, 700.0, &["kỳ ", "này"]),
        part(2, 72.0, 738.0, &["a"]),
        part(3, 172.0, 738.0, &["b"]),
        again(0, 320.0, &["khoản ", "mục"]),
        again(1, 420.0, &["kỳ ", "này"]),
        part(4, 320.0, 110.0, &["c"]),
        part(5, 420.0, 110.0, &["d"]),
    ]]);
    for (x, head, want) in [(320.0, 0, 4), (420.0, 1, 5)] {
        let first = m.hit(0, x, 80.0, TEXT).unwrap();
        assert_eq!((first.paragraph, first.piece), (head, 4 + head));
        let second = m.step_line(first, FWD, x, TEXT).unwrap();
        assert_eq!((second.piece, second.line), (4 + head, 1));
        assert_eq!(po(m.step_line(second, FWD, x, TEXT)), (want, 0));
        assert_eq!(m.step_line(second, BACK, x, TEXT).unwrap(), first);
    }
}

/// The keys stay in the text box they start in, and a page with thousands of boxes is answered in
/// one pass over them: with a look at all lines for each line this takes minutes.
#[test]
fn a_page_of_very_many_text_boxes() {
    const BOXES: u32 = 20_000;
    let mut page = Page::default();
    page.height = 800.0;
    page.pieces = (0..BOXES)
        .map(|n| {
            let at = (n * 37 % BOXES) as f32 / 40.0;
            let mut p = piece(n, at, at, 60.0, &["one", "two"]);
            p.story = Story::TextBox(n);
            p
        })
        .collect();
    let mut model = TextModel::new(1);
    model.set_page(0, page);
    let links = model.links(0).unwrap();
    for (n, piece) in links.pieces.iter().enumerate() {
        let to = |line| To {
            page: 0,
            piece: n as u32,
            line,
        };
        let [first, second] = &piece.lines[..] else {
            panic!("two lines");
        };
        assert_eq!((first.previous, first.up.is_none()), (None, true));
        assert_eq!((second.next, second.down.is_none()), (None, true));
        assert_eq!(first.next.map(|l| l.0), Some(to(1)));
        assert_eq!(second.previous.map(|l| l.0), Some(to(0)));
        assert_eq!(first.down.as_ref().map(|l| l.first), Some(to(1)));
        assert_eq!(second.up.as_ref().map(|l| l.first), Some(to(0)));
    }
}
