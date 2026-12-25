//! What the reader of the links refuses, and that it reads what is written.

use super::*;

fn to(piece: u32, line: u32) -> To {
    To {
        page: 3,
        piece,
        line,
    }
}

/// Page 3: a piece of two lines, the second with text from right to left, and one of one line.
fn page() -> PageLinks {
    let above = To {
        page: 1,
        piece: 70,
        line: 9,
    };
    let one = LineLinks {
        up: Some(Links {
            first: above,
            more: Vec::new(),
        }),
        down: Some(Links {
            first: to(0, 1),
            more: vec![(-4.5, to(1, 0)), (90.0, to(0, 1))],
        }),
        next: Some((to(0, 1), true)),
        marks: vec![(0, 6), (3, 13)],
        unknown: vec![0, 2],
        ..LineLinks::default()
    };
    let text = |first| TurnedLinks {
        first,
        steps: vec![1],
        letters: vec![(700, 1, 1), (640, 0, 2)],
    };
    let two = LineLinks {
        previous: Some((to(0, 0), true)),
        turned: vec![text(1), text(3)],
        ..LineLinks::default()
    };
    let piece = |lines| PieceLinks {
        lines,
        ..PieceLinks::default()
    };
    PageLinks {
        pieces: vec![piece(vec![one, two]), piece(vec![LineLinks::default()])],
    }
}

fn read(links: &PageLinks) -> Result<(PageLinks, LinksHead), LinksError> {
    PageLinks::from_bytes(&PageLinks::with_head(&links.body(3), 3, 7, "v1"))
}

/// The page with a change that no writer makes is refused.
fn refused(what: &str, change: impl FnOnce(&mut LineLinks, &mut LineLinks)) {
    let mut links = page();
    let [one, two] = &mut links.pieces[0].lines[..] else {
        unreachable!()
    };
    change(one, two);
    assert_eq!(read(&links), Err(LinksError), "{what}");
}

fn limits(one: &mut LineLinks, limits: [f32; 2]) {
    let more = &mut one.down.as_mut().unwrap().more;
    (more[0].0, more[1].0) = (limits[0], limits[1]);
}

#[test]
fn what_is_written_is_read() {
    let (links, head) = read(&page()).unwrap();
    assert_eq!(links, page());
    assert_eq!((head.page, head.generation), (3, 7));
}

#[test]
fn limits_ascend() {
    refused("falling", |one, _| limits(one, [90.0, -4.5]));
    refused("the same", |one, _| limits(one, [90.0, 90.0]));
    refused("no number", |one, _| limits(one, [f32::NAN, 90.0]));
    refused("no number at last", |one, _| limits(one, [1.0, f32::NAN]));
}

#[test]
fn an_index_comes_once() {
    refused("a mark", |one, _| one.marks[1].0 = 0);
    refused("an unknown place", |one, _| one.unknown[1] = 0);
    refused("text inside text", |_, two| two.turned[1].first = 2);
    refused("the same text", |_, two| two.turned[1].first = 1);
}

#[test]
fn letters_and_places_from_right_to_left_come_once() {
    let set = |two: &mut LineLinks, n: usize, letter| two.turned[0].letters[n] = letter;
    refused("a letter twice", |_, two| set(two, 1, (640, 1, 2)));
    refused("a place twice", |_, two| set(two, 1, (640, 0, 1)));
    refused("no such letter", |_, two| set(two, 0, (700, 2, 1)));
    refused("no such place", |_, two| set(two, 1, (640, 0, 3)));
    refused("the left end", |_, two| set(two, 0, (700, 1, 0)));
    refused("an offset twice", |_, two| two.turned[0].steps[0] = 0);
}

#[test]
fn the_lines_of_the_own_page_are_there() {
    refused("no such line", |one, _| {
        one.down.as_mut().unwrap().more[0].1 = to(1, 1)
    });
    refused("no such piece", |one, _| one.next = Some((to(2, 0), false)));
    // The line after this one in the piece, which has none.
    let mut links = page();
    links.pieces[1].lines[0].next = Some((to(1, 1), false));
    assert_eq!(read(&links), Err(LinksError));
    // What another page has is not known here.
    let far = To {
        page: 4,
        ..to(900, 0)
    };
    links.pieces[1].lines[0].next = Some((far, false));
    assert!(read(&links).is_ok());
}

/// Bits 8 and 9 of a line without the line they are about.
#[test]
fn a_line_that_is_joined_is_there() {
    let bytes = |flags: u16| {
        let mut body = vec![1, 0, 1];
        body.extend(flags.to_le_bytes());
        body.push(0);
        PageLinks::with_head(&body, 0, 1, "")
    };
    assert!(PageLinks::from_bytes(&bytes(0)).is_ok());
    for flag in [PREVIOUS_JOINED, NEXT_JOINED] {
        assert_eq!(PageLinks::from_bytes(&bytes(flag)), Err(LinksError));
    }
}
