//! Glyph advances of the bundled metric twins, kept as numbers for a build without the
//! `bundled-fonts` feature: column widths, text widths and the lines of wrapped text then come
//! out as they do with the font files.
//!
//! [`FACES`] has the advance of every character of [`CHARS`] in each face: printable ASCII,
//! the letters and signs of the Latin blocks, the usual punctuation and the combining marks of
//! Vietnamese. A letter with marks that is as wide as its base letter in every face is not
//! listed ([`Twin::glyph`] looks its base letter up). Caladea has few Vietnamese letters; the
//! text engine takes the others from Noto Sans, so its widths are here too. Tests check the
//! numbers against the files; `print_tables` prints them.

use crate::xlsx::style_table::Font;
use unicode_normalization::char::{compose, decompose_canonical};
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

#[path = "twin_tables.rs"]
mod tables;
use tables::{CHARS, FACES};

/// One face of a twin: its advances in font units, in the order of [`CHARS`].
type Face = (u16, &'static [u16; CHARS.len()]);

/// In a table: the face has no glyph for the character.
const NO_GLYPH: u16 = u16::MAX;
/// Caladea's place among the families of [`FACES`].
const CALADEA: usize = 1;
/// Noto Sans Regular in [`FACES`], its bold after it.
const NOTO: usize = 20;
/// The combining horn: a letter keeps it when its base letter is looked up (ớ is as wide as ơ).
const HORN: char = '\u{31b}';
/// Points between the default tab stops of the text engine.
const TAB_PT: f32 = 36.0;
/// The text engine's tolerance for "fits", points.
const EPS: f32 = 0.001;

/// The advances of the twin that stands for a font.
#[derive(Clone, Copy)]
pub(super) struct Twin {
    face: Face,
    caladea: bool,
    bold: bool,
}

/// What a face has for a character.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Glyph {
    /// The advance in font units.
    Advance(u16),
    /// The face has no glyph.
    Missing,
    /// The tables do not cover the character.
    Unknown,
}

impl Twin {
    /// The twin of `font` in its style; `None` for a family without one.
    pub(super) fn of(font: &Font) -> Option<Twin> {
        Twin::of_style(&font.name, font.bold, font.italic)
    }

    fn of_style(family: &str, bold: bool, italic: bool) -> Option<Twin> {
        let family = match family.trim().to_ascii_lowercase().as_str() {
            "calibri" | "calibri light" | "carlito" => 0,
            "cambria" | "caladea" => CALADEA,
            "arial" | "helvetica" | "liberation sans" => 2,
            "times new roman" | "times" | "liberation serif" => 3,
            "courier new" | "courier" | "liberation mono" => 4,
            _ => return None,
        };
        let style = usize::from(bold) + 2 * usize::from(italic);
        Some(Twin {
            face: FACES[family * 4 + style],
            caladea: family == CALADEA,
            bold,
        })
    }

    /// Font units per em.
    pub(super) fn em(self) -> u16 {
        self.face.0
    }

    /// What the face has for `c`.
    pub(super) fn glyph(self, c: char) -> Glyph {
        if self.caladea && caladea_lacks(c) {
            return Glyph::Missing;
        }
        match advance_in(self.face, c) {
            Some(NO_GLYPH) => Glyph::Missing,
            Some(a) => Glyph::Advance(a),
            None => Glyph::Unknown,
        }
    }

    /// The advance of `c` as the text engine draws it, in em: from Noto Sans when the face
    /// lacks it.
    fn drawn_em(self, c: char) -> Option<f32> {
        let em = |(units, _): Face, a: u16| f32::from(a) / f32::from(units);
        match self.glyph(c) {
            Glyph::Advance(a) => Some(em(self.face, a)),
            Glyph::Missing => {
                let noto = FACES[NOTO + usize::from(self.bold)];
                advance_in(noto, c)
                    .filter(|&a| a != NO_GLYPH)
                    .map(|a| em(noto, a))
            }
            Glyph::Unknown => None,
        }
    }

    /// The advance of the digit zero in font units.
    pub(super) fn zero(self) -> u16 {
        self.face.1['0' as usize - ' ' as usize]
    }

    /// The advance of the widest digit in font units.
    pub(super) fn widest_digit(self) -> u16 {
        let zero = '0' as usize - ' ' as usize;
        self.face.1[zero..zero + 10]
            .iter()
            .copied()
            .fold(0, u16::max)
    }

    /// Lines `text` takes in `width` points at `size` points, broken as the text engine breaks
    /// them (`text::layout`): at the opportunities of UAX #14, spaces hanging over the edge, a
    /// word wider than the line between its graphemes. The engine shapes the text, this adds up
    /// advances, so a ligature narrower than its letters may break elsewhere. `estimate` is the
    /// advance of a character the tables do not have, in digits.
    pub(super) fn lines(
        self,
        text: &str,
        width: f32,
        size: f32,
        estimate: impl Fn(char) -> f64,
    ) -> usize {
        let text: String = text.nfc().collect();
        let zero = f32::from(self.zero()) / f32::from(self.em());
        let mut breaks = unicode_linebreak::linebreaks(&text).peekable();
        let atoms: Vec<Atom> = text
            .grapheme_indices(true)
            .map(|(at, g)| {
                let end = at + g.len();
                while breaks.next_if(|b| b.0 < end).is_some() {}
                Atom {
                    kind: Kind::of(g),
                    width: g
                        .chars()
                        .map(|c| match self.drawn_em(c) {
                            _ if crate::text::is_ignorable(c) => 0.0,
                            Some(em) => em * size,
                            None => estimate(c) as f32 * zero * size,
                        })
                        .sum(),
                    may_break: breaks.peek().is_some_and(|b| b.0 == end),
                }
            })
            .collect();
        let mut lines = 0;
        let mut from = 0;
        while from < atoms.len() {
            lines += 1;
            let (next, broken) = line_end(&atoms, from, width);
            from = next;
            if broken && from == atoms.len() {
                lines += 1; // a line break at the end leaves an empty line
            }
        }
        lines.max(1)
    }
}

/// The width of `text` in points, on one line at `size` points, in the twin `family` stands for.
/// `None` without a twin, or with a character the tables do not cover.
pub(crate) fn twin_width_pt(
    text: &str,
    family: &str,
    (bold, italic): (bool, bool),
    size: f32,
) -> Option<f32> {
    let twin = Twin::of_style(family, bold, italic)?;
    text.nfc().map(|c| Some(twin.drawn_em(c)? * size)).sum()
}

/// The entry of `face` for `c`, or for the base letter that is as wide.
fn advance_in(face: Face, c: char) -> Option<u16> {
    let listed = |c: char| {
        let at = match c {
            ' '..='~' => c as usize - ' ' as usize,
            _ => CHARS.binary_search(&u16::try_from(c as u32).ok()?).ok()?,
        };
        Some(face.1[at])
    };
    listed(c).or_else(|| listed(base_letter(c)?))
}

/// The letter `c` is without its marks, a horn kept; `None` when it is no letter with marks.
fn base_letter(c: char) -> Option<char> {
    let mut base = None;
    let (mut marks, mut horn) = (true, false);
    decompose_canonical(c, |d| match base {
        None => base = Some(d),
        Some(_) => {
            marks &= ('\u{300}'..='\u{36f}').contains(&d);
            horn |= d == HORN;
        }
    });
    let plain = base.filter(|b| marks && b.is_alphabetic())?;
    let letter = if horn { compose(plain, HORN)? } else { plain };
    (letter != c).then_some(letter)
}

/// The letters of the Vietnamese block that Caladea has no glyph for.
fn caladea_lacks(c: char) -> bool {
    ('\u{1ea0}'..='\u{1ef9}').contains(&c) && !"ẼẽỲỳỸỹ".contains(c)
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Text,
    Space,
    Tab,
    Newline,
}

impl Kind {
    fn of(grapheme: &str) -> Kind {
        if grapheme == "\t" {
            Kind::Tab
        } else if crate::text::is_newline(grapheme) {
            Kind::Newline
        } else if crate::text::is_space(grapheme) {
            Kind::Space
        } else {
            Kind::Text
        }
    }
}

struct Atom {
    kind: Kind,
    /// Points; a tab's depends on where it starts.
    width: f32,
    /// A line may end after it.
    may_break: bool,
}

/// The atom after the line that starts at `from`, and whether a line break ended it.
fn line_end(atoms: &[Atom], from: usize, width: f32) -> (usize, bool) {
    let mut x = 0.0f32;
    let mut last_break = None;
    for (j, a) in atoms.iter().enumerate().skip(from) {
        let w = match a.kind {
            Kind::Newline => return (j + 1, true),
            Kind::Tab => {
                let stop = ((x + EPS) / TAB_PT).floor() * TAB_PT + TAB_PT;
                let stop = if x < width { stop.min(width) } else { stop };
                stop - x
            }
            _ => a.width,
        };
        if a.kind != Kind::Space && x + w > width + EPS && j > from {
            return (last_break.unwrap_or(j), false);
        }
        x += w;
        if a.may_break {
            last_break = Some(j + 1);
        }
    }
    (atoms.len(), false)
}

#[cfg(all(test, feature = "bundled-fonts", feature = "fallback-fonts"))]
#[path = "tests_twin_advances.rs"]
mod tests;
