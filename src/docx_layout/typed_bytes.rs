//! The bytes of an answer to somebody who types (`AMBT` version 1), for a page.
//!
//! All numbers have four bytes, the lowest first; `f32` are points.
//!
//! ```text
//! "AMBT" | version: u16 = 1 | flags: u16 | size: u32    the length of this block
//! height | height_before
//! caret: text piece line: u32 | x top bottom baseline: f32
//! parts composing pictures turned: u32                  how many there are
//! part: text: u32 | after_break: u32 | top height width: f32
//! composing: x y w h: f32
//! picture: text offset: u32 | x y w h: f32
//! turned: piece line start end: u32 | letters: u32, for each: offset: u32 | width: f32 | right_to_left: u32
//! ```
//!
//! Flags: 1 = the lines are exact, 2 = the caret is. The lines and the drawing follow
//! ([`join_page`](super::join_page)).

use super::typed::TypedLines;
use crate::display::Rect;

const MAGIC: [u8; 4] = *b"AMBT";
const VERSION: u16 = 1;
const EXACT: u16 = 1;
const CARET_EXACT: u16 = 2;

struct Out(Vec<u8>);

impl Out {
    fn n(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }

    fn f(&mut self, vs: &[f32]) {
        for v in vs {
            self.0.extend_from_slice(&v.to_le_bytes());
        }
    }

    fn rect(&mut self, r: &Rect) {
        self.f(&[r.x, r.y, r.w, r.h]);
    }
}

impl TypedLines {
    /// The whole answer in one block, for a page: see `docx_layout/typed_bytes.rs`.
    pub fn bytes(&self) -> Vec<u8> {
        let mut out = Out(MAGIC.to_vec());
        out.0.extend_from_slice(&VERSION.to_le_bytes());
        let flag = |on: bool, bit: u16| if on { bit } else { 0 };
        let flags = flag(self.exact, EXACT) | flag(self.caret.exact, CARET_EXACT);
        out.0.extend_from_slice(&flags.to_le_bytes());
        out.n(0);
        out.f(&[self.height, self.height_before]);
        let c = &self.caret;
        for v in [c.text, c.piece, c.line] {
            out.n(v as u32);
        }
        out.f(&[c.x, c.top, c.bottom, c.baseline]);
        for n in [
            self.parts.len(),
            self.composing.len(),
            self.pictures.len(),
            self.turned.len(),
        ] {
            out.n(n as u32);
        }
        for p in &self.parts {
            out.n(p.text as u32);
            out.n(p.after_break as u32);
            out.f(&[p.top, p.height, p.width]);
        }
        for r in &self.composing {
            out.rect(r);
        }
        for p in &self.pictures {
            out.n(p.text as u32);
            out.n(p.offset);
            out.rect(&p.rect);
        }
        for t in &self.turned {
            for v in [t.piece, t.line, t.start, t.end, t.letters.len() as u32] {
                out.n(v);
            }
            for l in &t.letters {
                out.n(l.offset);
                out.f(&[l.width]);
                out.n(l.right_to_left as u32);
            }
        }
        let size = out.0.len() as u32;
        out.0[8..12].copy_from_slice(&size.to_le_bytes());
        out.0.extend_from_slice(&self.page());
        out.0
    }
}

#[cfg(test)]
mod tests {
    use super::super::lines::{LineBytes, PageLines, TurnedLetter, TurnedText};
    use super::super::typed::{TypedCaret, TypedPart, TypedPicture};
    use super::*;

    fn words(ws: &[u32]) -> Vec<u8> {
        ws.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    /// The viewer's reader (`typed.spec.ts`) reads the same bytes.
    #[test]
    fn the_bytes_of_an_answer() {
        let letter = |offset, width, right_to_left| TurnedLetter {
            offset,
            width,
            right_to_left,
        };
        let lines = TypedLines {
            lines: LineBytes::of(&PageLines::default()),
            parts: vec![TypedPart {
                text: 1,
                after_break: true,
                top: 1.0,
                height: 2.0,
                width: 4.0,
            }],
            exact: true,
            drawing: vec![1, 2, 3],
            caret: TypedCaret {
                text: 1,
                piece: 2,
                line: 3,
                x: 1.0,
                top: 2.0,
                bottom: 4.0,
                baseline: 0.5,
                exact: false,
            },
            composing: vec![Rect::new(1.0, 2.0, 4.0, 0.5)],
            pictures: vec![TypedPicture {
                text: 1,
                offset: 7,
                rect: Rect::new(0.5, 1.0, 2.0, 4.0),
            }],
            height: 4.0,
            height_before: 2.0,
            turned: vec![TurnedText {
                piece: 2,
                line: 3,
                start: 4,
                end: 6,
                letters: vec![letter(5, 1.0, true), letter(4, 2.0, false)],
            }],
        };
        let [half, one, two, four] = [0x3F00_0000, 0x3F80_0000, 0x4000_0000, 0x4080_0000];
        let mut expected = b"AMBT\x01\x00\x01\x00".to_vec();
        expected.extend(words(&[168, four, two]));
        expected.extend(words(&[1, 2, 3, one, two, four, half]));
        expected.extend(words(&[1, 1, 1, 1]));
        expected.extend(words(&[1, 1, one, two, four]));
        expected.extend(words(&[one, two, four, half]));
        expected.extend(words(&[1, 7, half, one, two, four]));
        expected.extend(words(&[2, 3, 4, 6, 2, 5, one, 1, 4, two, 0]));
        assert_eq!(expected.len(), 168);
        expected.extend(b"AMBP\x0A\0\0\0\x03\0\0\0AMBL\x01\0\0\0\0\0\x01\x02\x03");
        assert_eq!(lines.bytes(), expected);
    }
}
