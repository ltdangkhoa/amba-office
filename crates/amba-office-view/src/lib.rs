//! Where a caret stands on the laid-out pages of a text document, and where a key or a click
//! takes it.
//!
//! A layout says where each line stands and which places a caret can take on it. [`TextModel`]
//! gets these lines, page by page ([`Page`]), and answers from them:
//!
//! - the place a point belongs to ([`TextModel::hit`], [`TextModel::under`]);
//! - the caret's bar at a place ([`TextModel::caret`]), and the place of an offset in a paragraph
//!   ([`TextModel::place`]);
//! - a step by character, word, line, view height, to the ends of a line, of a text and of the
//!   document ([`TextModel::step_char`] and those after it);
//! - the word and the paragraph at a place, and the boxes and the text of a range
//!   ([`TextModel::word`], [`TextModel::paragraph`], [`TextModel::rects`],
//!   [`TextModel::text_of`]).
//!
//! The model measures nothing and draws nothing. It has no dependencies, not even on the layout:
//! whoever has the lines fills in the input types, which have public fields and defaults.
//!
//! ```
//! use amba_office_view::{Area, CaretPlace, Dir, Line, Page, Piece, Rect, TextModel};
//!
//! let mut line = Line::default();
//! (line.end, line.top, line.bottom, line.baseline) = (3, 72.0, 90.0, 85.0);
//! (line.ascent, line.descent) = (10.0, 3.0);
//! line.places = (0..4).map(|i| CaretPlace::new(i, 72.0 + 6.0 * i as f32)).collect();
//! let mut piece = Piece::default();
//! piece.rect = Rect::new(72.0, 72.0, 468.0, 18.0);
//! piece.text = "một".into();
//! piece.lines = vec![line];
//! let mut page = Page::default();
//! page.height = 792.0;
//! page.pieces = vec![piece];
//!
//! let mut model = TextModel::new(1);
//! model.set_page(0, page);
//! let place = model.hit(0, 79.0, 80.0, Area::Text)?;
//! assert_eq!(place.offset, 1);
//! let next = model.step_char(place, Dir::Forward)?;
//! assert_eq!((next.offset, model.caret(next)?.x), (2, 84.0));
//! # Ok::<(), amba_office_view::NoAnswer>(())
//! ```
//!
//! # One offset, two places
//!
//! Where a line wraps, the offset after its last character is also the one before the first
//! character of the next line. [`Place::side`] says which of the two is meant. A step by
//! character takes both in one go, so every press of an arrow key moves on in the text. The end
//! of a line ([`TextModel::line_edge`]) and a click past it stay on the upper line.
//!
//! At a page or column break in a paragraph one offset has two places as well. There a step stops
//! at both, because a break stands between them.
//!
//! # What it does not know
//!
//! The model never guesses. Instead of an answer it gives [`NoAnswer`]:
//!
//! - [`NoAnswer::Page`]: the answer is on a page that is not loaded, with the page and whether the
//!   text goes on at its first or last line. Load it and ask the same again.
//! - [`NoAnswer::RightToLeft`]: a point or an offset inside text drawn from right to left. A
//!   layout can leave out the places between such letters ([`Line::gaps`]). Both ends of the text
//!   are known, and the caller may take one. Steps pass such text in one go and end only at places
//!   that are known; its words are not told apart. [`Line::turn`] puts the places in when the
//!   letters and their widths are known. Then such text is like any other, but its x is an estimate.
//! - [`NoAnswer::Nowhere`]: there is no such text.
//!
//! # Links
//!
//! [`TextModel::links`] writes the answers for a page down: for each line, where the arrow keys go
//! from it, and which places are the ends of words. A page viewer that has them only looks up and
//! follows. [`PageLinks::body`] is the form they are sent in.
//!
//! # Reading order
//!
//! A step stays in its [`Story`]: the document's text, one header, one text box; it goes on from
//! one footnote to the next, and from one endnote to the next. Within a story lines follow each
//! other by paragraph number and offset, so the text of one cell or column comes before that of the
//! next. A row that a page's end cuts is read cell by cell too, over both pages.
//!
//! Only a step by line can leave its story: while a person edits headers and footers
//! ([`Area::HeadersAndFooters`]) it goes from the header to the footer and on to the next page.
//!
//! Licensed under either of Apache License 2.0 or MIT, at your option.
#![deny(missing_docs)]
#![forbid(unsafe_code)]

/// Compiles and runs the example of the README with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;

mod answer;
mod chars;
mod find;
mod input;
mod links;
mod links_bytes;
mod marks;
mod model;
mod ranges;
mod steps;
mod turned;
mod ways;

pub use answer::{Area, CaretBox, Dir, Edge, NoAnswer, Place, Range, Side, Spot};
pub use input::{CaretPlace, Line, LineEnding, Page, Piece, Rect, Story};
pub use links::{LineLinks, Links, PageLinks, PieceLinks, To, TurnedLinks};
pub use links_bytes::{LinksError, LinksHead};
pub use model::TextModel;
pub use turned::{Letter, Turned};
