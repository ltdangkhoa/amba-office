//! Text that is written from right to left inside a line. A line places its characters left to
//! right in the order of the text, with the room each needs. In that room such text is drawn from
//! its right end: here for the pages a program draws itself, and by a viewer that is given the
//! run's text. So both ends of such text stand where the line says, and no place between them does.
//!
//! What is found here is where no place can be said, and rather too much. What is drawn from right
//! to left is in [`super::turn`].

use std::ops::Range;

/// A letter of a script written right to left, or the mark that stands for one. The digits of
/// most of these scripts are written left to right.
pub(super) fn letter(c: char) -> bool {
    let block = matches!(c,
        '\u{590}'..='\u{8FF}'
        | '\u{200F}'
        | '\u{FB1D}'..='\u{FDFF}'
        | '\u{FE70}'..='\u{FEFE}'
        | '\u{10800}'..='\u{10FFF}'
        | '\u{1E800}'..='\u{1EFFF}');
    block && !digit(c) && !matches!(c, '\u{6F0}'..='\u{6F9}')
}

/// A digit that turns what stands between it and a letter written right to left, or another such
/// number. Other digits do not when they stand first.
pub(super) fn digit(c: char) -> bool {
    matches!(c, '\u{660}'..='\u{669}' | '\u{10D30}'..='\u{10D39}' | '\u{10E60}'..='\u{10E7E}')
}

/// Turns the direction of all text after it.
fn turns(c: char) -> bool {
    matches!(c, '\u{202B}' | '\u{202E}' | '\u{2067}' | '\u{2068}')
}

/// Starts text turned to left to right by hand. After right-to-left text it can stand on either
/// side of that.
fn embeds(c: char) -> bool {
    matches!(c, '\u{202A}' | '\u{202D}' | '\u{2066}')
}

/// The brackets text is written with, in pairs.
pub(super) const BRACKETS: [(char, char); 18] = [
    ('(', ')'),
    ('[', ']'),
    ('{', '}'),
    ('\u{27E6}', '\u{27E7}'),
    ('\u{27E8}', '\u{27E9}'),
    ('\u{27EA}', '\u{27EB}'),
    ('\u{3008}', '\u{3009}'),
    ('\u{300A}', '\u{300B}'),
    ('\u{300C}', '\u{300D}'),
    ('\u{300E}', '\u{300F}'),
    ('\u{3010}', '\u{3011}'),
    ('\u{3014}', '\u{3015}'),
    ('\u{3016}', '\u{3017}'),
    ('\u{3018}', '\u{3019}'),
    ('\u{301A}', '\u{301B}'),
    ('\u{FF08}', '\u{FF09}'),
    ('\u{FF3B}', '\u{FF3D}'),
    ('\u{FF5B}', '\u{FF5D}'),
];

/// A sign that takes the direction of the number before it: per cent, a currency, a degree.
pub(super) fn number_sign(c: char) -> bool {
    matches!(c,
        '#' | '$' | '%' | '\u{A2}'..='\u{A5}' | '\u{B0}' | '\u{B1}'
        | '\u{E3F}' | '\u{17DB}'
        | '\u{2030}'..='\u{2034}' | '\u{20A0}'..='\u{20CF}' | '\u{212E}' | '\u{2213}'
        | '\u{FF03}'..='\u{FF05}' | '\u{FFE0}' | '\u{FFE1}' | '\u{FFE5}' | '\u{FFE6}')
}

/// The parts of `text`, which is drawn as one, that are drawn right to left (byte ranges): from
/// such a letter to the last one, or the last digit, before a letter written left to right. A
/// number in [`digit`]s before the letter, or before another such number, starts the part.
///
/// Two kinds of signs after that last character are drawn with it, to its left, and belong to the
/// part too: a bracket that closes one opened inside the part, with what stands before it, and
/// the signs of a number. Other signs at the end stand to the right of the part. No place is
/// said inside a part, so a part that is too long loses places but never says a wrong one.
pub(crate) fn stretches(text: &str) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    // Most text has nothing of the kind.
    if !text.chars().any(|c| letter(c) || digit(c) || turns(c)) {
        return out;
    }
    let mut open = false;
    // The brackets not closed yet, and whether the last character was a number or its sign.
    let mut brackets: Vec<(char, usize)> = Vec::new();
    let mut number = false;
    // Outside a part: where a number in such digits started, and whether it is over.
    let mut first: Option<(usize, bool)> = None;
    for (at, c) in text.char_indices() {
        let end = at + c.len_utf8();
        if turns(c) || (open && embeds(c)) {
            match out.last_mut().filter(|_| open) {
                Some(last) => last.end = text.len(),
                None => out.push(at..text.len()),
            }
            break;
        }
        number = c.is_numeric() || (number && number_sign(c));
        // Where the bracket that `c` closes was opened.
        let mut opened = None;
        if let Some(pair) = BRACKETS.iter().find(|p| c == p.0 || c == p.1) {
            if c == pair.0 {
                brackets.push((c, at));
            } else if let Some(i) = brackets.iter().rposition(|b| b.0 == pair.0) {
                opened = Some(brackets[i].1);
                brackets.truncate(i);
            }
        }
        let again = digit(c) && first.is_some_and(|f| f.1);
        if !open && (letter(c) || again) {
            open = true;
            out.push(first.take().map_or(at, |f| f.0)..end);
        } else if !open && digit(c) {
            first = first.or(Some((at, false)));
        } else if letter(c) || number {
            if let Some(last) = out.last_mut().filter(|_| open) {
                last.end = end;
            }
        } else if c.is_alphabetic() {
            (open, first) = (false, None);
        } else if let Some(opened) = opened {
            let inside = |r: &&mut Range<usize>| open && r.contains(&opened);
            if let Some(last) = out.last_mut().filter(inside) {
                last.end = end;
            }
        }
        if !open && !digit(c) {
            // Common digits here are written as the letters before them, left to right.
            first = first.filter(|_| !c.is_ascii_digit()).map(|f| (f.0, true));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::stretches;

    #[test]
    fn a_stretch_goes_from_the_first_letter_to_the_last_letter_or_digit() {
        let of = |s: &str| -> Vec<String> {
            let parts = stretches(s).into_iter();
            parts.map(|r| s[r].to_string()).collect()
        };
        assert!(of("Tiếng Việt, 12.5 (x)").is_empty());
        // Digits alone go left to right, those of the script too.
        assert!(of("12 \u{661}\u{662}").is_empty());
        assert_eq!(of("a שלום עולם b"), ["שלום עולם"]);
        // Such digits before a letter, or two numbers of them, are turned together.
        assert_eq!(of("a \u{661}\u{662} שלום"), ["\u{661}\u{662} שלום"]);
        assert_eq!(of("\u{661} - \u{662} b"), ["\u{661} - \u{662}"]);
        assert_eq!(of("\u{661} 5 שלום"), ["שלום"]);
        assert_eq!(of("7 שלום 12, x سلام."), ["שלום 12", "سلام"]);
        // The rest of a text turned by hand.
        assert_eq!(of("a \u{202E}bc d"), ["\u{202E}bc d"]);
        assert_eq!(
            of("a שלום \u{2066}bc\u{2069} d"),
            ["שלום \u{2066}bc\u{2069} d"]
        );
    }

    #[test]
    fn a_bracket_closed_after_a_stretch_is_part_of_it_when_it_was_opened_inside() {
        let of = |s: &str| -> Vec<String> {
            let parts = stretches(s).into_iter();
            parts.map(|r| s[r].to_string()).collect()
        };
        assert_eq!(of("a שלום (עולם) b"), ["שלום (עולם)"]);
        assert_eq!(of("שלום [(עולם)!]."), ["שלום [(עולם)!]"]);
        assert_eq!(of("שלום (12)"), ["שלום (12)"]);
        // Opened before the part, or with letters of the other direction inside.
        assert_eq!(of("(שלום)"), ["שלום"]);
        assert_eq!(of("(שלום (עולם))"), ["שלום (עולם)"]);
        assert_eq!(of("שלום (abc)"), ["שלום"]);
        assert_eq!(of("שלום (עולם abc)"), ["שלום (עולם"]);
        // Nothing in the brackets, or no bracket to close.
        assert_eq!(of("שלום ()"), ["שלום"]);
        assert_eq!(of("שלום)"), ["שלום"]);
    }

    #[test]
    fn the_sign_of_a_number_is_part_of_its_stretch() {
        let of = |s: &str| -> Vec<String> {
            let parts = stretches(s).into_iter();
            parts.map(|r| s[r].to_string()).collect()
        };
        assert_eq!(of("שלום 5% b"), ["שלום 5%"]);
        assert_eq!(of("שלום 5₪."), ["שלום 5₪"]);
        assert_eq!(of("שלום $5"), ["שלום $5"]);
        assert_eq!(of("שלום (5%)"), ["שלום (5%)"]);
        // Not beside a number: at the end of the line's direction.
        assert_eq!(of("שלום%"), ["שלום"]);
        assert_eq!(of("שלום 5 %"), ["שלום 5"]);
        assert_eq!(of("b 5%").len(), 0);
    }
}
