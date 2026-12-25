//! The bytes of text lines, with the golden stream the TypeScript decoder is checked against.

use crate::color::Rgba;
use crate::display::Rect;
use crate::docx_layout::{
    join_page, CaretPlace, LineBytes, LineEnding, LineLabel, LineStyle, PageLines, StyleRun,
    TextLine, TextPiece,
};

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/");

fn places(of: &[(u32, f32)]) -> Vec<CaretPlace> {
    let place = |&(offset, x)| CaretPlace { offset, x };
    of.iter().map(place).collect()
}

fn look(start: u32, end: u32, style: u32) -> StyleRun {
    StyleRun { start, end, style }
}

/// Every field and flag of the format; all numbers are exact in it.
fn page() -> PageLines {
    let plain = LineStyle {
        font: "400 11px \"Tiếng \\\"Việt\\\"\"".into(),
        size: 11.0,
        color: Rgba(0x1122_33FF),
        ..LineStyle::default()
    };
    let raised = LineStyle {
        font: "italic 700 6.5px \"Serif\"".into(),
        size: 6.5,
        shift: -3.75,
        color: Rgba(0xC000_0080),
        underline: true,
        strike: true,
        ..LineStyle::default()
    };
    let capitals = LineStyle {
        caps: true,
        ..plain.clone()
    };
    let small = LineStyle {
        size: 8.75,
        small_caps: true,
        ..plain.clone()
    };
    let line = TextLine {
        top: 72.5,
        bottom: 88.25,
        baseline: 84.0,
        ascent: 10.5,
        descent: 3.25,
        ..TextLine::default()
    };
    let labelled = TextLine {
        end: 5,
        ending: LineEnding::Wrap,
        label: Some(LineLabel {
            // A byte order mark is a character like any other.
            text: "\u{FEFF}Điều 1.\t".into(),
            x0: 72.0,
            x1: 108.0,
            style: 1,
        }),
        places: places(&[(0, 108.0), (1, 114.5), (3, 114.5), (5, 17_921.0 / 128.0)]),
        styles: vec![look(0, 1, 0), look(3, 5, 1)],
        ..line.clone()
    };
    let broken = TextLine {
        start: 5,
        end: 8,
        ending: LineEnding::Break,
        places: places(&[(5, 72.0), (6, 80.0), (7, 90.25)]),
        styles: vec![look(5, 8, 0)],
        ..line.clone()
    };
    let cut = TextLine {
        start: 8,
        end: 8,
        ending: LineEnding::PageBreak,
        places: places(&[(8, -4.5)]),
        styles: vec![look(8, 8, 1)],
        ..line.clone()
    };
    let far = TextLine {
        start: 70_000,
        end: 70_002,
        places: places(&[(70_000, 72.0), (70_002, 1600.5)]),
        gaps: true,
        ..line.clone()
    };
    // `aßb`, drawn as `ASSB`: the letter in the middle is as wide as two and has no place inside.
    let changed = TextLine {
        end: 3,
        places: places(&[(0, 72.0), (1, 79.5), (2, 93.0), (3, 97.25)]),
        styles: vec![look(0, 2, 2), look(2, 3, 3)],
        ..line
    };
    let piece = |paragraph, cell, clip, lines| TextPiece {
        paragraph,
        rect: Rect::new(72.0, 72.5, 451.25, 47.25),
        cell,
        clip,
        lines,
    };
    let cell = Some(Rect::new(70.0, 70.0, 100.0, 60.0));
    let clip = Some(Rect::new(64.5, 60.0, 128.0, 256.0));
    PageLines {
        styles: vec![plain, raised, capitals, small],
        pieces: vec![
            piece(3, None, None, vec![labelled, broken, cut]),
            piece(1 << 30, cell, clip, vec![far.clone()]),
            piece(4, None, clip, vec![far, changed]),
        ],
    }
}

#[test]
fn golden_bytes_and_their_reading_are_current() {
    let bytes = LineBytes::of(&page());
    let read = bytes.decode().unwrap();
    assert_eq!(read, page());
    let json = serde_json::to_string_pretty(&read).unwrap() + "\n";
    let files = [
        ("text_lines_v1.bin", bytes.as_bytes()),
        ("text_lines_v1.json", json.as_bytes()),
    ];
    for (name, now) in files {
        let path = std::path::PathBuf::from(format!("{DIR}{name}"));
        if std::env::var_os("AMBA_UPDATE_DISPLAY_GOLDEN").is_some() || !path.exists() {
            std::fs::write(&path, now).unwrap();
        }
        assert!(
            std::fs::read(&path).unwrap() == now,
            "{name} is stale; run with AMBA_UPDATE_DISPLAY_GOLDEN=1 and commit it"
        );
    }
}

#[test]
fn places_are_exact_to_a_256th_of_a_point_and_rounding_does_not_add_up() {
    let mut page = page();
    let line = &mut page.pieces[0].lines[0];
    line.end = 1000;
    line.styles.clear();
    line.places = (0..=1000)
        .map(|i| CaretPlace {
            offset: i,
            x: 72.0 + i as f32 * 0.3337,
        })
        .collect();
    let read = LineBytes::of(&page).decode().unwrap();
    let read = &read.pieces[0].lines[0].places;
    assert_eq!(read.len(), 1001);
    for (a, b) in read.iter().zip(&page.pieces[0].lines[0].places) {
        assert!(a.offset == b.offset && (a.x - b.x).abs() <= 1.0 / 256.0 + 1e-4);
    }
}

#[test]
fn cut_or_longer_bytes_are_an_error() {
    let bytes = LineBytes::of(&page()).as_bytes().to_vec();
    for n in 0..bytes.len() {
        let cut = LineBytes::from_bytes(bytes[..n].to_vec());
        assert!(cut.decode().is_err(), "{n} bytes");
    }
    let long = [&bytes[..], &[0]].concat();
    let error = LineBytes::from_bytes(long).decode().unwrap_err();
    assert_eq!((error.what, error.at), ("bytes after the end", bytes.len()));
}

#[test]
fn a_wrong_byte_never_gives_a_place_out_of_order() {
    let bytes = LineBytes::of(&page()).as_bytes().to_vec();
    for at in 0..bytes.len() {
        for flip in [0x01, 0x04, 0x08, 0x80, 0xFF] {
            let mut wrong = bytes.clone();
            wrong[at] ^= flip;
            let Ok(read) = LineBytes::from_bytes(wrong).decode() else {
                continue;
            };
            let styles = read.styles.len() as u32;
            for l in read.pieces.iter().flat_map(|p| &p.lines) {
                assert!(l.places[0].offset >= l.start, "byte {at}");
                assert!(l.places.last().unwrap().offset <= l.end, "byte {at}");
                for w in l.places.windows(2) {
                    assert!(w[0].offset < w[1].offset && w[0].x <= w[1].x, "byte {at}");
                }
                assert!(l.styles.iter().all(|r| r.style < styles), "byte {at}");
            }
        }
    }
}

#[test]
fn a_page_with_its_lines_holds_both_parts_unchanged() {
    let lines = LineBytes::of(&page());
    let joined = join_page(&lines, b"the page");
    let n = lines.as_bytes().len();
    assert_eq!(joined[..4], *b"AMBP");
    assert_eq!(joined[4..8], (n as u32).to_le_bytes());
    assert_eq!(joined[8..12], 8u32.to_le_bytes());
    assert_eq!(joined[12..12 + n], *lines.as_bytes());
    assert_eq!(joined[12 + n..], *b"the page");
}
