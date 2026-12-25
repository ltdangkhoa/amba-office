# amba-office-view

Where a caret stands on the pages of a text document, and where a key or a click takes it.

An editor that shows laid-out pages has to answer the same questions again and again: which
place is under the pointer, where is the caret drawn, where does ↓ go from the last line of a
table cell, what does a double click select. The layout already knows where every line stands and
which places a caret can take on it. This crate answers the questions from those lines, so that
the rules are in one place and can be tested without a window.

```rust
use amba_office_view::{Area, CaretPlace, Dir, Line, NoAnswer, Page, Piece, Rect, TextModel};

fn main() -> Result<(), NoAnswer> {
    // One line with the word "một", as a layout measured it: points, from the top left.
    let mut line = Line::default();
    (line.end, line.top, line.bottom, line.baseline) = (3, 72.0, 90.0, 85.0);
    (line.ascent, line.descent) = (10.0, 3.0);
    line.places = (0..4).map(|i| CaretPlace::new(i, 72.0 + 6.0 * i as f32)).collect();
    let mut piece = Piece::default();
    piece.rect = Rect::new(72.0, 72.0, 468.0, 18.0);
    piece.text = "một".into();
    piece.lines = vec![line];
    let mut page = Page::default();
    page.height = 792.0;
    page.pieces = vec![piece];

    let mut model = TextModel::new(1);
    model.set_page(0, page);

    // A click, then the right arrow key.
    let clicked = model.hit(0, 79.0, 80.0, Area::Text)?;
    assert_eq!(clicked.offset, 1);
    let next = model.step_char(clicked, Dir::Forward)?;
    assert_eq!((next.offset, model.caret(next)?.x), (2, 84.0));
    Ok(())
}
```

- **Finding.** The place nearest to a point, the character under it, the place of an offset in a
  paragraph, and the caret's bar at a place.
- **Steps.** By character, word, line (keeping the column), view height, to the ends of a line, of
  a text and of the document. An accented letter, a joined emoji, a tab or a picture is one step.
- **Picking.** The word at a place, with or without the space after it, and the paragraph.
- **Ranges.** The boxes to highlight on a page, and the text to copy.
- **Links.** All of a page's steps written down once, for a viewer that is not written in Rust: where
  the arrow keys go from each line, and where words start and end. The viewer looks up and
  follows. The bytes are the format `AMBK`, described in `src/links_bytes.rs`.

Some rules it keeps:

- **One press, one step.** The end of a wrapped line and the start of the next one are the same
  offset. The arrow keys pass both at once; `End` stays on the upper line.
- **Text stays in its story.** The caret never walks from the document into a footer, a note or
  a text box. While headers and footers are edited, ↓ goes from the header to the footer and on
  to the next page's header. Table cells and columns are read one after the other; ↑ and ↓ go to the
  cell above or below.
- **It never guesses.** When the next page is not loaded the answer names the page and the line
  where the text goes on: load it and ask the same again. Inside text drawn from right to left the
  answer is the two ends of that text, unless the caller puts the places of its letters in with
  `Line::turn`.

The crate has no dependencies, reads no files and measures no text, so it also runs inside a page as
web assembly. It does not depend on [`amba-office`](https://github.com/ltdangkhoa/amba-office)
either, whose page layout makes such lines (`docx_layout::LayoutOptions::lines`): whoever has both
fills in the input types. Offsets count Unicode scalar values of the composed text (NFC), as the
layout's lines do; lengths are in points.

**Status:** the API is young. Before 1.0 a minor version may change it.

Licensed under either of Apache License 2.0 or MIT, at your option.
