//! How a paragraph's characters in the file become the characters of its composed (NFC) text.
//! One rule for the page layout, which says where each character stands, and for the edits, which
//! find the characters again in the file: an offset of the one is the same place for the other.

use std::ops::Range;

use unicode_normalization::char::{canonical_combining_class, compose};
use unicode_normalization::{is_nfc_quick, IsNormalized, UnicodeNormalization};

/// Characters that are composed together: a letter with its accents, a Hangul syllable of two or
/// three letters, or one character by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Group {
    /// The characters in the file, by index.
    pub from: Range<usize>,
    /// The characters they are in the composed text.
    pub to: Range<usize>,
}

/// A text composed, with where each part of it comes from.
#[derive(Clone, Debug, Default)]
pub(crate) struct Composed {
    /// The composed text.
    pub text: Vec<char>,
    /// The groups, in order and without gaps.
    pub groups: Vec<Group>,
}

/// Whether `c` may become one character with, or trade places with, the text before it.
pub(crate) fn may_join(c: char) -> bool {
    c >= '\u{300}'
        && (canonical_combining_class(c) != 0
            || is_nfc_quick(std::iter::once(c)) != IsNormalized::Yes)
}

/// Whether `c` belongs to the group of the characters before it, `group`.
fn joins(group: &[char], c: char) -> bool {
    if !may_join(c) {
        return false;
    }
    // A few marks are no marks themselves but stand for two.
    let first = std::iter::once(c).nfd().next().unwrap_or(c);
    if canonical_combining_class(first) != 0 {
        return true;
    }
    // What the group is so far decides: a Hangul syllable of two letters takes a third one.
    let last = group.iter().copied().nfc().last();
    last.is_some_and(|l| compose(l, first).is_some())
}

impl Composed {
    pub(crate) fn of(chars: &[char]) -> Composed {
        let mut out = Composed::default();
        let mut start = 0;
        for k in 1..=chars.len() {
            if k < chars.len() && joins(&chars[start..k], chars[k]) {
                continue;
            }
            let at = out.text.len();
            out.text.extend(chars[start..k].iter().copied().nfc());
            out.groups.push(Group {
                from: start..k,
                to: at..out.text.len(),
            });
            start = k;
        }
        out
    }

    /// The characters of the file each composed character stands for. In a group that stays more
    /// than one character, the first one takes what the others leave.
    pub(crate) fn sources(&self) -> Vec<Range<usize>> {
        let mut out = Vec::with_capacity(self.text.len());
        for g in &self.groups {
            let extra = g.from.len().saturating_sub(g.to.len());
            for j in 0..g.to.len() {
                let first = if j == 0 { 0 } else { j + extra };
                let first = g.from.start + first.min(g.from.len() - 1);
                let end = (g.from.start + j + extra + 1).min(g.from.end);
                out.push(first..end.max(first + 1));
            }
        }
        out
    }

    /// For each character of the file, and for its end: the offset of the composed character that
    /// starts there, or `None` inside a group, where no caret can stand.
    pub(crate) fn starts(&self) -> Vec<Option<u32>> {
        let mut out = Vec::new();
        for g in &self.groups {
            out.push(Some(g.to.start as u32));
            out.extend(std::iter::repeat_n(None, g.from.len() - 1));
        }
        out.push(Some(self.text.len() as u32));
        out
    }

    /// For each character of the file, and for its end: how many composed characters start before
    /// it. A page break inside a group stands after the group's first character, as an edit
    /// counts.
    pub(crate) fn before(&self) -> Vec<u32> {
        let sources = self.sources();
        let n = self.groups.last().map_or(0, |g| g.from.end);
        let mut at = 0;
        (0..=n)
            .map(|k| {
                while sources.get(at).is_some_and(|s| s.start < k) {
                    at += 1;
                }
                at as u32
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Letters, marks of several kinds, syllables, marks that stand for two and characters that
    /// become two.
    const ODD: [char; 22] = [
        'a', 'e', 'i', 'x', ' ', '\u{300}', '\u{301}', '\u{302}', '\u{307}', '\u{31B}', '\u{323}',
        '\u{334}', '\u{1100}', '\u{1161}', '\u{11A8}', '\u{AC00}', '\u{958}', '\u{F73}', '\u{F71}',
        '\u{9C7}', '\u{9BE}', '\u{212B}',
    ];

    #[test]
    fn groups_compose_to_what_the_whole_text_does() {
        for a in ODD {
            for b in ODD {
                for c in ODD {
                    for d in ODD {
                        let chars = [a, b, c, d];
                        let whole: Vec<char> = chars.iter().copied().nfc().collect();
                        let composed = Composed::of(&chars);
                        assert_eq!(composed.text, whole, "{chars:?}");
                        let mut from = 0;
                        for g in &composed.groups {
                            assert!(g.from.start == from && !g.from.is_empty(), "{chars:?}");
                            from = g.from.end;
                        }
                        assert_eq!(from, 4);
                    }
                }
            }
        }
    }

    #[test]
    fn the_sources_of_a_group_leave_no_character_out() {
        let of = |s: &str| {
            let chars: Vec<char> = s.chars().collect();
            Composed::of(&chars).sources()
        };
        // One character of three; then a mark that stays beside its letter.
        assert_eq!(of("e\u{302}\u{301}x"), [0..3, 3..4]);
        assert_eq!(of("e\u{302}\u{301}\u{30D}"), [0..3, 3..4]);
        assert_eq!(of("q\u{302}"), [0..1, 1..2]);
        // One character of the file that is two in the text.
        assert_eq!(of("\u{958}a"), [0..1, 0..1, 1..2]);
    }

    #[test]
    fn a_syllable_of_three_letters_is_one_character() {
        let c = Composed::of(&['\u{1100}', '\u{1161}', '\u{11A8}', 'x']);
        assert_eq!(c.text, ['\u{AC01}', 'x']);
        assert_eq!(c.starts(), [Some(0), None, None, Some(1), Some(2)]);
        assert_eq!(c.before(), [0, 1, 1, 1, 2]);
    }
}
