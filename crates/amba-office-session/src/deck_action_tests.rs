//! Films and buttons have links with an action and no target, `r:id=""`. A slide with them is
//! edited as any other, and keeps the links.

use amba_office::pptx::motion_deck::{motion_deck, NEXT, PLAY};
use amba_office::pptx::test_support::parts;

use super::*;

/// How often each of the two links is in the slides.
fn links(bytes: &[u8]) -> [usize; 2] {
    let parts = parts(bytes);
    let slides = parts.iter().filter(|p| p.0.starts_with("ppt/slides/slide"));
    let xml: String = slides.map(|p| String::from_utf8_lossy(p.1)).collect();
    [PLAY, NEXT].map(|link| xml.matches(link).count())
}

#[test]
fn a_slide_with_a_film_and_a_button_is_edited_and_keeps_their_links() {
    let m = motion_deck(true);
    let (body, film, button) = (m.body, m.film, m.button.unwrap());
    let transform = |shape_id| {
        object(SlideObjectEdit::Transform {
            slide: 1,
            shape_id,
            x: 1,
            y: 2,
            cx: 300_000,
            cy: 400_000,
            rot: 0,
        })
    };
    let paste = |slide, shape_id| {
        object(SlideObjectEdit::Paste {
            slide,
            from_slide: 1,
            shape_ids: vec![shape_id],
            cut: false,
            dx: None,
            dy: None,
        })
    };
    let delete = |shape_id| object(SlideObjectEdit::DeleteShape { slide: 1, shape_id });
    let typed = |shape| -> Write {
        Box::new(move |d, base| {
            let (at, op) = (TextTarget::shape(1, shape, 0), TextOp::Replace("Mới"));
            let out = d
                .session
                .edit_slide_text(&d.target, &at, op, base, &show())?;
            Ok(out.deck)
        })
    };
    let bold: Write = Box::new(move |d, base| {
        let change = FormatChange {
            bold: Some(true),
            ..FormatChange::default()
        };
        let at = TextTarget::shape(1, body, 0);
        d.session
            .format_slide_text(&d.target, &at, (0, 3), &change, base, &show())
    });
    let notes = object(SlideObjectEdit::Notes {
        slide: 1,
        text: "Ghi chú".into(),
    });
    let copy = slides(SlideEditOp::Duplicate { slide: 1 });

    let edits = [
        ("type", typed(body), [1, 1]),
        ("type on the button", typed(button), [1, 1]),
        ("format", bold, [1, 1]),
        ("notes", notes, [1, 1]),
        ("move the film", transform(film), [1, 1]),
        ("move the button", transform(button), [1, 1]),
        ("copy the slide", copy, [2, 2]),
        ("copy the film", paste(1, film), [2, 1]),
        ("copy the button to a slide", paste(3, button), [1, 2]),
        ("delete the film", delete(film), [0, 1]),
        ("delete the button", delete(button), [1, 0]),
    ];
    assert_eq!(links(&m.bytes), [1, 1]);
    for (name, write, want) in edits {
        let d = Desk::new("a.pptx", m.bytes.clone());
        let out = write(&d, &now(&d)).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!(links(&d.bytes()), want, "{name}");
        undo(&d, &out);
        assert!(d.bytes() == d.original, "{name}: undone byte for byte");
    }
}
