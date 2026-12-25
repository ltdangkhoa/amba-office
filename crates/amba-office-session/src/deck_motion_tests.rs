//! What a slide moves with after every edit the slide view offers: its transition, its
//! animations, its sound and its film. An edit leaves them as they are, byte for byte; what it
//! deletes takes its own animation along, for an animation of a shape that is not there makes a
//! damaged file.

use std::collections::BTreeSet;

use amba_office::pptx::motion_deck::{motion_deck, MotionDeck, FILM, SOUND};
use amba_office::pptx::test_support::parts;
use amba_office::pptx::Deck;
use amba_office::verifier::xml::{parse, El};

use super::*;

/// What must be left of the motion.
enum Motion {
    /// All of it.
    Same,
    /// All of it, and once more on a new slide.
    Copied,
    /// All but that of this shape, which is gone.
    Without(u32),
    /// All but that of this shape, which lost its animated paragraph and is there.
    NotIn(u32),
    /// The animated paragraph has another number: this one, from 0.
    Paragraph(u32),
    /// The first slide is gone with what only it had.
    SecondSlideOnly,
}

/// What an animation is of: the shape and, in its text, the paragraph.
type Aim = (u32, Option<u32>);

fn slide(bytes: &[u8], part: &str) -> Option<String> {
    let bytes = parts(bytes).remove(part)?;
    Some(String::from_utf8(bytes).unwrap())
}

/// The part of `xml` from the first `open` to the last `close`.
fn between<'a>(xml: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let from = &xml[xml.find(open)?..];
    Some(&from[..from.rfind(close)? + close.len()])
}

fn transition(xml: &str) -> Option<&str> {
    between(xml, "<mc:AlternateContent", "</mc:AlternateContent>")
        .or_else(|| between(xml, "<p:transition", "</p:transition>"))
}

fn timing(xml: &str) -> Option<&str> {
    between(xml, "<p:timing>", "</p:timing>")
}

fn root(xml: &str) -> El {
    parse(xml.as_bytes()).unwrap().root
}

fn aims(xml: &str) -> Vec<Aim> {
    let root = root(xml);
    let mut all = Vec::new();
    for tree in root.els().filter(|e| e.local() == "timing") {
        tree.walk(&mut |e| {
            if let Some(id) = e.get("spid") {
                let range = e.find_all("pRg");
                let first = range.first().and_then(|r| r.get("st"));
                all.push((id.parse().unwrap(), first.map(|n| n.parse().unwrap())));
            }
        });
    }
    all
}

/// The number of paragraphs of each shape: 0 for one without text.
fn shapes(xml: &str) -> Vec<(u32, usize)> {
    let mut all = Vec::new();
    root(xml).walk(&mut |e| {
        let own = e.els().find(|c| c.local().starts_with("nv"));
        let id = own
            .and_then(|nv| nv.child("cNvPr"))
            .and_then(|c| c.get("id"));
        if let Some(id) = id {
            let text = e.child("txBody");
            let n = text.map_or(0, |t| t.els().filter(|p| p.local() == "p").count());
            all.push((id.parse().unwrap(), n));
        }
    });
    all
}

/// What is wrong with the motion of the deck `after`, made from `d` by an edit.
fn problems(d: &MotionDeck, after: &[u8], want: &Motion) -> Vec<String> {
    let mut wrong = Vec::new();
    let all = parts(after);
    let is_slide = |n: &&String| n.starts_with("ppt/slides/slide") && n.ends_with(".xml");
    for part in all.keys().filter(is_slide) {
        let xml = slide(after, part).unwrap();
        let there = shapes(&xml);
        for (id, para) in aims(&xml) {
            let hit = there.iter().find(|s| s.0 == id);
            let holds = |n: usize| para.is_none_or(|p| (p as usize) < n);
            if !hit.is_some_and(|s| holds(s.1)) {
                wrong.push(format!("{part}: an animation of {id} {para:?}, not there"));
            }
        }
    }

    let first_stays = !matches!(want, Motion::SecondSlideOnly);
    let film_stays = first_stays && !matches!(want, Motion::Without(id) if *id == d.film);
    for (media, stays) in [(SOUND, first_stays), (FILM, film_stays)] {
        if all.contains_key(media) != stays {
            wrong.push(format!("{media}: in the file: {}", !stays));
        }
    }

    for part in &d.slides[..2] {
        let old = slide(&d.bytes, part).unwrap();
        let Some(new) = slide(after, part) else {
            if first_stays || *part != d.slides[0] {
                wrong.push(format!("{part}: gone"));
            }
            continue;
        };
        if transition(&old) != transition(&new) {
            wrong.push(format!("{part}: another transition"));
        }
        let mut left = aims(&old);
        match want {
            // Ids repeat from slide to slide.
            Motion::Without(id) if !shapes(&new).iter().any(|s| s.0 == *id) => {
                left.retain(|a| a.0 != *id);
            }
            Motion::NotIn(id) if *part == d.slides[0] => left.retain(|a| a.0 != *id),
            Motion::Paragraph(n) => {
                for a in left.iter_mut().filter(|a| a.1.is_some()) {
                    a.1 = Some(*n);
                }
            }
            _ => {}
        }
        // A paragraph that became two has the same first number and another last one.
        let renumbered = matches!(want, Motion::Paragraph(_));
        if !renumbered && left == aims(&old) && timing(&old) != timing(&new) {
            wrong.push(format!("{part}: another timing"));
        }
        if left != aims(&new) {
            wrong.push(format!("{part}: animated {:?}, not {left:?}", aims(&new)));
        }
    }

    if matches!(want, Motion::Copied) {
        let old = slide(&d.bytes, &d.slides[0]).unwrap();
        let known: BTreeSet<&String> = d.slides.iter().collect();
        let mut copies = all.keys().filter(is_slide).filter(|n| !known.contains(n));
        let same = |xml: &str| transition(xml) == transition(&old) && timing(xml) == timing(&old);
        if !copies.any(|n| same(&slide(after, n).unwrap())) {
            wrong.push("the copy does not move as its slide".into());
        }
    }
    wrong
}

fn text(shape: u32, para: usize, op: TextOp<'static>) -> Write {
    Box::new(move |d, base| {
        let at = TextTarget::shape(1, shape, para);
        let out = d
            .session
            .edit_slide_text(&d.target, &at, op, base, &show())?;
        Ok(out.deck)
    })
}

/// The edits of the slide view, each with what it must leave.
fn edits(m: &MotionDeck) -> Vec<(String, Write, Motion)> {
    use Motion::{Copied, NotIn, Paragraph, Same, SecondSlideOnly, Without};
    let (body, picture, film) = (m.body, m.picture, m.film);
    let format: Write = Box::new(move |d, base| {
        let change = FormatChange {
            italic: Some(true),
            ..FormatChange::default()
        };
        let at = TextTarget::shape(1, body, 2);
        d.session
            .format_slide_text(&d.target, &at, (0, 2), &change, base, &show())
    });
    let level: Write = Box::new(move |d, base| {
        let at = LevelTarget {
            shape_id: body,
            cell: None,
            para: 2,
        };
        d.session
            .shift_slide_levels(&d.target, 1, &[at], 1, base, &show())
    });
    let text_box: Write = Box::new(|d, base| {
        let spec = NewTextSpec::TextBox {
            x: 914_400,
            y: 914_400,
            cx: 4_064_000,
            cy: 457_200,
        };
        let out = d
            .session
            .add_slide_text(&d.target, 1, &spec, "Hộp", base, &show())?;
        Ok(out.deck)
    });
    let mut all: Vec<(String, Write, Motion)> = vec![
        (
            "add a slide".into(),
            slides(SlideEditOp::Add { after: 1 }),
            Same,
        ),
        (
            "copy a slide".into(),
            slides(SlideEditOp::Duplicate { slide: 1 }),
            Copied,
        ),
        (
            "move a slide".into(),
            slides(SlideEditOp::Move { slide: 1, to: 3 }),
            Same,
        ),
        (
            "delete a slide".into(),
            slides(SlideEditOp::Delete { slide: 1 }),
            SecondSlideOnly,
        ),
        (
            "type".into(),
            text(body, 0, TextOp::Replace("Một nữa")),
            Same,
        ),
        (
            "type in the animated paragraph".into(),
            text(body, 2, TextOp::Replace("Ba nữa")),
            Same,
        ),
        (
            "Enter above it".into(),
            text(body, 0, TextOp::Replace("Một\nMới")),
            Paragraph(3),
        ),
        (
            "join above it".into(),
            text(body, 0, TextOp::JoinNext),
            Paragraph(1),
        ),
        (
            "Enter in it".into(),
            text(body, 2, TextOp::Replace("Ba\nMới")),
            Paragraph(2),
        ),
        (
            "join it with the one above".into(),
            text(body, 1, TextOp::JoinNext),
            NotIn(body),
        ),
        ("format".into(), format, Same),
        ("level".into(), level, Same),
        ("text box".into(), text_box, Same),
    ];

    let layouts = Deck::open(m.bytes.clone()).unwrap().layouts().unwrap();
    let title_only = layouts.iter().find(|l| l.name == "Title Only").unwrap();
    let layout = |slide| SlideObjectEdit::Layout {
        slide,
        layout: title_only.number,
    };
    let paste = |slide, shape: u32, cut| SlideObjectEdit::Paste {
        slide,
        from_slide: 1,
        shape_ids: vec![shape],
        cut,
        dx: None,
        dy: None,
    };
    let delete = |slide, shape_id| SlideObjectEdit::DeleteShape { slide, shape_id };
    let mut objects = vec![
        (
            SlideObjectEdit::Notes {
                slide: 1,
                text: "Ghi chú".into(),
            },
            Same,
        ),
        (layout(1), Same),
        // The new layout has no body, so the empty one goes.
        (layout(2), Without(m.empty)),
        (
            SlideObjectEdit::InsertPicture {
                slide: 1,
                image_path: "b.png".into(),
            },
            Same,
        ),
        (
            SlideObjectEdit::InsertTable {
                slide: 1,
                rows: 2,
                cols: 3,
            },
            Same,
        ),
        (
            SlideObjectEdit::InsertChart {
                slide: 1,
                kind: "pie".into(),
                data: data(3),
            },
            Same,
        ),
        (
            SlideObjectEdit::SetChartData {
                slide: 1,
                shape_id: m.chart,
                data: data(4),
            },
            Same,
        ),
        (delete(1, picture), Without(picture)),
        (delete(1, film), Without(film)),
        (delete(1, m.table), Same),
        (delete(2, m.group), Without(m.member)),
        (paste(1, picture, false), Same),
        (paste(3, picture, false), Same),
        (paste(1, picture, true), Without(picture)),
        (paste(3, picture, true), Without(picture)),
    ];
    for shape_id in [picture, film] {
        objects.extend([
            (
                SlideObjectEdit::ReplaceImage {
                    slide: 1,
                    shape_id,
                    image_path: "b.png".into(),
                },
                Same,
            ),
            (
                SlideObjectEdit::Transform {
                    slide: 1,
                    shape_id,
                    x: 1,
                    y: 2,
                    cx: 300_000,
                    cy: 400_000,
                    rot: 60_000,
                },
                Same,
            ),
            (SlideObjectEdit::Duplicate { slide: 1, shape_id }, Same),
            (
                SlideObjectEdit::Reorder {
                    slide: 1,
                    shape_id,
                    to: "back".into(),
                },
                Same,
            ),
        ]);
    }
    objects.extend(TABLE_ACTIONS.map(|action| {
        let edit = SlideObjectEdit::Table {
            slide: 1,
            shape_id: m.table,
            action: action.into(),
            row: 0,
            col: 1,
        };
        (edit, Same)
    }));
    for (edit, want) in objects {
        all.push((format!("{edit:?}"), object(edit), want));
    }
    all
}

#[test]
fn every_edit_keeps_what_moves_and_leaves_no_animation_of_nothing() {
    let m = motion_deck(false);
    let itself = problems(&m, &m.bytes, &Motion::Same);
    assert!(itself.is_empty(), "{itself:?}");
    let mut wrong = Vec::new();
    for (name, write, want) in edits(&m) {
        let d = Desk::new("a.pptx", m.bytes.clone());
        match write(&d, &now(&d)) {
            Ok(out) => {
                let found = problems(&m, &d.bytes(), &want);
                wrong.extend(found.into_iter().map(|p| format!("{name}: {p}")));
                undo(&d, &out);
                assert!(d.bytes() == d.original, "{name}: undone byte for byte");
            }
            Err(e) => wrong.push(format!("{name}: refused: {e:?}")),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// New shapes take the next free id: it must not be one an animation still names.
#[test]
fn a_new_shape_does_not_move_as_a_deleted_one_did() {
    let m = motion_deck(false);
    let d = Desk::new("a.pptx", m.bytes.clone());
    let (slide, shape_id) = (1, m.film);
    object(SlideObjectEdit::DeleteShape { slide, shape_id })(&d, &now(&d)).unwrap();
    let image_path = "b.png".into();
    object(SlideObjectEdit::InsertPicture { slide, image_path })(&d, &now(&d)).unwrap();
    let xml = part_text(&d.bytes(), &m.slides[0]);
    let new = shapes(&xml).into_iter().map(|s| s.0).max().unwrap();
    assert!(aims(&xml).iter().all(|a| a.0 != new), "{:?}", aims(&xml));
}

/// A film cannot go to another slide yet: that is said, and nothing is written.
#[test]
fn a_film_pasted_on_another_slide_is_refused() {
    let m = motion_deck(false);
    for cut in [false, true] {
        let d = Desk::new("a.pptx", m.bytes.clone());
        let paste = object(SlideObjectEdit::Paste {
            slide: 3,
            from_slide: 1,
            shape_ids: vec![m.film],
            cut,
            dx: None,
            dy: None,
        });
        let out = paste(&d, &now(&d));
        assert!(matches!(out, Err(SessionError::Invalid { .. })), "{out:?}");
        assert!(d.bytes() == d.original);
    }
}
