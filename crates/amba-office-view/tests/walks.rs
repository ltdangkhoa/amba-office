//! Whole documents walked from end to end, both ways.
mod kit;
use amba_office_view::*;
use kit::*;

/// Paragraphs of all lengths over three pages, with wraps, breaks and empty lines.
fn document() -> TextModel {
    let (wrap, end) = (LineEnding::Wrap, LineEnding::End);
    let (line_break, page_break) = (LineEnding::Break, LineEnding::PageBreak);
    let rect = |line: u32| Rect::new(LEFT, TOP + LINE * line as f32, 468.0, 0.0);
    let new =
        |n, line, start, parts: &[(&str, LineEnding)]| piece_from(n, rect(line), start, parts);
    model(vec![
        vec![
            new(0, 0, 0, &[("", end)]),
            new(
                1,
                1,
                0,
                &[("Một hai ", wrap), ("ba bốn ", wrap), ("năm", end)],
            ),
            new(
                2,
                4,
                0,
                &[("a\n", line_break), ("\n", line_break), ("", end)],
            ),
            new(3, 7, 0, &[("dòng ", wrap), ("cuối ", wrap)]),
        ],
        vec![
            new(3, 0, 10, &[("sang trang", end)]),
            new(4, 1, 0, &[("", page_break)]),
        ],
        vec![
            new(4, 0, 0, &[("sau", page_break)]),
            new(5, 1, 0, &[(".", end)]),
        ],
    ])
}

#[test]
fn every_place_is_walked_over_once_and_back_the_same_way() {
    let m = document();
    let (first, last) = (
        m.document_edge(BACK).unwrap(),
        m.document_edge(FWD).unwrap(),
    );
    let mut there = vec![first];
    while let Some(p) = there.last().copied().filter(|p| *p != last) {
        let next = m.step_char(p, FWD).unwrap();
        assert_ne!(next, p);
        there.push(next);
    }
    // One place more than characters in each paragraph, and one for the far side of the break
    // that paragraph 4 begins with.
    assert_eq!(there.len(), 1 + 19 + 4 + 21 + (4 + 1) + 2);
    let mut back = vec![last];
    while let Some(p) = back.last().copied().filter(|p| *p != first) {
        back.push(m.step_char(p, BACK).unwrap());
    }
    back.reverse();
    assert_eq!(back, there);
    // Each one is found by its paragraph, offset and side, and by a click on its caret.
    for p in &there {
        assert_eq!(m.place(p.paragraph, p.offset, p.side, p.page), Ok(*p));
        let c = m.caret(*p).unwrap();
        assert_eq!(m.hit(c.page, c.x, c.y + 1.0, TEXT), Ok(*p));
        assert_eq!((c.page, c.h), (p.page, 13.0));
    }
}

#[test]
fn steps_by_word_end_at_the_ends_of_the_document() {
    let m = document();
    let (first, last) = (
        m.document_edge(BACK).unwrap(),
        m.document_edge(FWD).unwrap(),
    );
    let walk = |mut p: Place, dir| {
        let mut out = Vec::new();
        for _ in 0..40 {
            let next = m.step_word(p, dir).unwrap();
            if next == p {
                return (out, p);
            }
            out.push((next.paragraph, next.offset));
            p = next;
        }
        panic!("no end");
    };
    let (ends, end) = walk(first, FWD);
    let words = [
        (1, 3),
        (1, 7),
        (1, 10),
        (1, 14),
        (1, 18),
        (2, 1),
        (3, 4),
        (3, 9),
        (3, 14),
        (3, 20),
    ];
    assert_eq!(ends, [&words[..], &[(4, 3), (5, 1)]].concat());
    assert_eq!(end, last);
    let (starts, start) = walk(last, BACK);
    assert_eq!(starts.first(), Some(&(4, 0)));
    assert_eq!((starts.len(), start), (12, first));
}

#[test]
fn lines_are_walked_down_and_up_the_same_way() {
    let m = document();
    let lines = |mut p: Place, dir| {
        let mut out = vec![(p.page, p.piece, p.line)];
        for _ in 0..40 {
            p = m.step_line(p, dir, LEFT, TEXT).unwrap();
            let next = (p.page, p.piece, p.line);
            if out.last() == Some(&next) {
                return out;
            }
            out.push(next);
        }
        panic!("no end");
    };
    let down = lines(m.document_edge(BACK).unwrap(), FWD);
    let mut up = lines(m.document_edge(FWD).unwrap(), BACK);
    up.reverse();
    assert_eq!(down.len(), 13);
    assert_eq!(down, up);
}

#[test]
fn the_text_of_the_document_and_its_boxes() {
    let m = document();
    let all = Range::new(
        m.document_edge(FWD).unwrap(),
        m.document_edge(BACK).unwrap(),
    );
    let text = "\nMột hai ba bốn năm\na\n\n\ndòng cuối sang trang\n\nsau\n.";
    assert_eq!(m.text_of(all).unwrap(), text);
    // One for each line with characters on it: the breaks alone have none.
    let boxes: Vec<_> = (0..3).map(|p| m.rects(all, p).unwrap().len()).collect();
    assert_eq!(boxes, [6, 1, 2]);
}

/// Blocks at any place, over each other, some of them cells: a step by line never comes back.
#[test]
fn steps_by_line_end_whatever_stands_where() {
    let mut seed = 7u32;
    let mut any = |n: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) % n
    };
    for _ in 0..3000 {
        let mut n = 0;
        let mut pages = Vec::new();
        for _ in 0..1 + any(2) {
            let mut pieces = Vec::new();
            for _ in 0..2 + any(7) {
                let (x, y) = (72.0 + 60.0 * any(5) as f32, 72.0 + 10.0 * any(8) as f32);
                let texts = &["a b", "c d", "e"][..1 + any(3) as usize];
                let mut p = piece(n, x, y, 100.0, texts);
                if any(2) == 0 {
                    p.cell = Some(Rect::new(
                        x - 5.0,
                        y - 1.0,
                        110.0,
                        20.0 + 18.0 * any(4) as f32,
                    ));
                }
                if any(9) == 0 {
                    p.story = Story::Header(any(2));
                }
                pieces.push(p);
                n += 1;
            }
            pages.push(pieces);
        }
        let m = model(pages);
        let goal = 60.0 + 30.0 * any(14) as f32;
        for area in [Area::Text, Area::HeadersAndFooters] {
            for dir in [FWD, BACK] {
                for start in 0..n {
                    let page = |p| m.place(start, 0, Side::After, p).ok();
                    let mut p = page(0).or(page(1)).unwrap();
                    // The last step goes to the end of the line.
                    let more = (0..3 * n + 2).any(|_| {
                        let next = m.step_line(p, dir, goal, area).unwrap();
                        std::mem::replace(&mut p, next) == next
                    });
                    assert!(more, "from {start} {dir:?} at {goal}: {m:?}");
                }
            }
        }
    }
}

/// One cell's lines: paragraph and first offset.
type CellLines = Vec<(u32, u32)>;

/// A page of two columns with a line, a table whose rows the first column's end can cut, and a
/// line after it: the page, and the lines of each cell of each row.
fn cut_table(any: &mut impl FnMut(u32) -> u32) -> (Vec<Piece>, Vec<Vec<CellLines>>, u32) {
    const HEIGHT: u32 = 12;
    let width = 60.0;
    let columns = 1 + any(3) as usize;
    let mut n = 1;
    let mut pieces = vec![piece(0, 72.0, TOP, 200.0, &["đầu"])];
    let (mut column, mut at) = (0u32, 1 + any(8));
    let mut rows = Vec::new();
    for _ in 0..1 + any(6) {
        // The lines of each cell: paragraph, first offset, ending.
        let mut cells: Vec<Vec<(u32, u32, LineEnding)>> = Vec::new();
        for _ in 0..columns {
            let mut lines = Vec::new();
            for _ in 0..1 + any(3) {
                let count = 1 + any(3);
                for i in 0..count {
                    let last = i + 1 == count;
                    let ending = [LineEnding::Wrap, LineEnding::End][usize::from(last)];
                    lines.push((n, 3 * i, ending));
                }
                n += 1;
            }
            cells.push(lines);
        }
        let all = |c: &Vec<(u32, u32, LineEnding)>| c.iter().map(|l| (l.0, l.1)).collect();
        rows.push(cells.iter().map(all).collect());
        while cells.iter().any(|c| !c.is_empty()) {
            if at == HEIGHT {
                (column, at) = (column + 1, 0);
            }
            let need = cells.iter().map(Vec::len).max().unwrap_or(0) as u32;
            let taken = need.min(HEIGHT - at);
            let top = TOP + LINE * at as f32;
            for (k, cell) in cells.iter_mut().enumerate() {
                let x = 72.0 + 230.0 * column as f32 + width * k as f32;
                let now: Vec<_> = cell.drain(..cell.len().min(taken as usize)).collect();
                let mut y = top;
                for part in now.chunk_by(|a, b| a.0 == b.0) {
                    let text = |e| [("ab", e), ("ab ", e)][usize::from(e == LineEnding::Wrap)];
                    let parts: Vec<_> = part.iter().map(|l| text(l.2)).collect();
                    let rect = Rect::new(x + 5.0, y, width - 10.0, 0.0);
                    let mut p = piece_from(part[0].0, rect, part[0].1, &parts);
                    p.cell = Some(Rect::new(x, top, width, LINE * taken as f32));
                    y += LINE * part.len() as f32;
                    pieces.push(p);
                }
            }
            at += taken;
        }
    }
    if at == HEIGHT {
        (column, at) = (column + 1, 0);
    }
    let (x, y) = (72.0 + 230.0 * column as f32, TOP + LINE * at as f32);
    pieces.push(piece(n, x, y, 200.0, &["cuối"]));
    (pieces, rows, n)
}

/// Over a table that columns cut, steps by line pass every row, and all lines of a cell in it.
#[test]
fn steps_by_line_miss_no_line_of_a_table_that_columns_cut() {
    let mut seed = 11u32;
    let mut any = |n: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) % n
    };
    for _ in 0..500 {
        let (pieces, rows, last) = cut_table(&mut any);
        let goal = 60.0 + 10.0 * any(45) as f32;
        let m = model(vec![pieces.clone()]);
        for (dir, from, to) in [(FWD, 0, last), (BACK, last, 0)] {
            let mut p = at(&m, from, 0);
            let mut seen = Vec::new();
            for _ in 0..500 {
                let line = &pieces[p.piece as usize].lines[p.line as usize];
                seen.push((p.paragraph, line.start));
                let next = m.step_line(p, dir, goal, TEXT).unwrap();
                if (next.piece, next.line) == (p.piece, p.line) {
                    break;
                }
                p = next;
            }
            assert_eq!(p.paragraph, to, "{dir:?} at {goal}: {seen:?}");
            for row in &rows {
                let whole = |cell: &CellLines| cell.iter().all(|l| seen.contains(l));
                assert!(row.iter().any(whole), "{dir:?} at {goal}: {row:?} {seen:?}");
            }
        }
    }
}

/// A header that comes on the first page is the text above that of the sixth one, however far away
/// it is and whatever the other lines of the page lead to.
#[test]
fn links_that_lead_nowhere_depend_on_every_page_that_way() {
    let band = |n: u32, y: f32, story: Story| {
        let mut p = piece(1_000 + n, LEFT, y, 468.0, &["band"]);
        p.story = story;
        p
    };
    let with = |banded: &[u32]| {
        let pages = (0..8).map(|n| {
            let mut pieces = vec![piece(n, LEFT, TOP, 468.0, &["text"])];
            if banded.contains(&n) {
                pieces.push(band(n, 20.0, Story::Header(n)));
                pieces.push(band(100 + n, 740.0, Story::Footer(100 + n)));
            }
            pieces
        });
        model(pages.collect())
    };
    let one = with(&[4]).links(4).unwrap();
    for other in [0, 7] {
        let two = with(&[4, other]).links(4).unwrap();
        assert!(one != two, "page {other} changes them");
        assert!(one.depends_on(4).contains(&other), "page {other}");
        assert!(two.depends_on(4).contains(&other), "page {other}");
    }
}
