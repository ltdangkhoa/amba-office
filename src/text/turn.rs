//! Which characters of a run are drawn from right to left on the pages a program draws itself, by
//! the Unicode bidirectional algorithm (UAX #9) for a text that reads left to right as a whole.
//!
//! * Without a letter of a right-to-left script nothing is turned, whatever marks the text has.
//! * Numbers keep their order, with the signs in them (rules W4 and W5): `2026-12-23`, `12.5%`.
//!   After an Arabic letter a number is an Arabic one (W2), as after its own digits: `.`, `,`, `:`
//!   and `/` join it, `-` and `+` do not, so the parts of `2026-12-23` stand from right to left.
//! * The marks that open or close an embedded or isolated text end what is turned, and each part
//!   between them is taken as a text of its own. This is simpler than the algorithm: such a mark
//!   turns no other letters, and does not order the parts.
//! * An accent straight after a closing bracket can keep the direction from left to right where the
//!   algorithm gives it the one of the bracket.

use std::ops::Range;

use unicode_normalization::char::canonical_combining_class;
use unicode_segmentation::UnicodeSegmentation;

use super::rtl::{digit, letter, number_sign, BRACKETS};

/// Characters drawn from right to left.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Turned {
    pub range: Range<usize>,
    /// The numbers in it, which read left to right.
    pub numbers: Vec<Range<usize>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    /// Strong: left to right, right to left, and an Arabic letter.
    L,
    R,
    Al,
    /// Numbers: European and Arabic.
    En,
    An,
    /// What can belong to a number: plus and minus, separators, signs such as per cent.
    Es,
    Cs,
    Et,
    /// Goes with the character before it.
    Joined,
    Neutral,
    /// Opens or closes a part.
    Edge,
}

/// Whether `text` has a letter of a right-to-left script; its marks are none.
pub(super) fn has_letters(text: &str) -> bool {
    let strong = |c: char| letter(c) && c.is_alphabetic() && canonical_combining_class(c) == 0;
    text.chars().any(strong)
}

fn class(c: char) -> Class {
    match c {
        '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' => Class::Edge,
        '\u{200E}' => Class::L,
        '\u{200F}' => Class::R,
        '\u{61C}' => Class::Al,
        '\u{200B}'..='\u{200D}' | '\u{AD}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}' => Class::Joined,
        '\u{FE00}'..='\u{FE0F}' => Class::Joined,
        _ if canonical_combining_class(c) != 0 => Class::Joined,
        '\u{600}'..='\u{605}' | '\u{66B}' | '\u{66C}' | '\u{6DD}' => Class::An,
        _ if digit(c) => Class::An,
        '0'..='9' | '\u{6F0}'..='\u{6F9}' | '\u{B2}' | '\u{B3}' | '\u{B9}' => Class::En,
        '\u{2070}' | '\u{2074}'..='\u{2079}' | '\u{2080}'..='\u{2089}' => Class::En,
        '\u{FF10}'..='\u{FF19}' => Class::En,
        '+' | '-' | '\u{207A}' | '\u{207B}' | '\u{208A}' | '\u{208B}' | '\u{2212}' => Class::Es,
        '\u{FF0B}' | '\u{FF0D}' => Class::Es,
        ',' | '.' | '/' | ':' | '\u{A0}' | '\u{60C}' | '\u{202F}' | '\u{2044}' => Class::Cs,
        '\u{FF0C}' | '\u{FF0E}' | '\u{FF0F}' | '\u{FF1A}' => Class::Cs,
        '\u{609}' | '\u{60A}' | '\u{66A}' => Class::Et,
        _ if number_sign(c) => Class::Et,
        '\u{606}'..='\u{608}' | '\u{60E}' | '\u{60F}' | '\u{6DE}' | '\u{6E9}' => Class::Neutral,
        _ if letter(c) => match c {
            '\u{600}'..='\u{7BF}' | '\u{860}'..='\u{8FF}' | '\u{FB50}'..='\u{FEFE}' => Class::Al,
            _ => Class::R,
        },
        _ if c.is_alphanumeric() => Class::L,
        _ => Class::Neutral,
    }
}

/// The parts of `text`, which is drawn as one, that read from right to left.
pub(crate) fn turned(text: &str) -> Vec<Turned> {
    let mut out: Vec<Turned> = Vec::new();
    // Most text has nothing of the kind.
    if !has_letters(text) {
        return out;
    }
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    for part in chars.split(|(_, c)| class(*c) == Class::Edge) {
        let classes = resolve(part);
        let mut number = false;
        let mut open = false;
        for (&(at, c), class) in part.iter().zip(classes) {
            let end = at + c.len_utf8();
            if class == Class::L {
                (open, number) = (false, false);
                continue;
            }
            let new = || Turned {
                range: at..end,
                numbers: Vec::new(),
            };
            if !open {
                out.push(new());
            }
            open = true;
            let Some(last) = out.last_mut() else { continue };
            last.range.end = end;
            let is_number = matches!(class, Class::En | Class::An);
            match last.numbers.last_mut().filter(|_| number) {
                Some(n) if is_number => n.end = end,
                _ if is_number => last.numbers.push(at..end),
                _ => {}
            }
            number = is_number;
        }
    }
    // A number alone stands as it is written.
    out.retain(|t| t.numbers.first() != Some(&t.range));
    out
}

/// The direction of each character of a part: [`Class::L`], [`Class::R`] or a number in text from
/// right to left ([`Class::En`], [`Class::An`]).
fn resolve(part: &[(usize, char)]) -> Vec<Class> {
    use Class::*;
    let mut all: Vec<Class> = part.iter().map(|(_, c)| class(*c)).collect();
    // W1 to W3.
    let (mut before, mut strong) = (Neutral, L);
    for c in &mut all {
        if *c == Joined {
            *c = before;
        }
        before = *c;
        match *c {
            L | R | Al => strong = *c,
            En if strong == Al => *c = An,
            _ => {}
        }
        if *c == Al {
            *c = R;
        }
    }
    // W4.
    for i in 1..all.len().saturating_sub(1) {
        let (a, b) = (all[i - 1], all[i + 1]);
        if a == b && ((a == En && matches!(all[i], Es | Cs)) || (a == An && all[i] == Cs)) {
            all[i] = a;
        }
    }
    // W5 and W6.
    let mut i = 0;
    while i < all.len() {
        let n = all[i..].iter().take_while(|c| **c == Et).count();
        if n > 0 {
            let beside = (i > 0 && all[i - 1] == En) || all.get(i + n) == Some(&En);
            all[i..i + n].fill(if beside { En } else { Neutral });
        }
        i += n.max(1);
    }
    // W7.
    strong = L;
    for c in &mut all {
        match *c {
            L | R => strong = *c,
            En if strong == L => *c = L,
            Es | Cs => *c = Neutral,
            _ => {}
        }
    }
    brackets(part, &mut all);
    // N1 and N2: what stands between two characters from right to left goes with them.
    let mut i = 0;
    while i < all.len() {
        let n = all[i..].iter().take_while(|c| **c == Neutral).count();
        if n > 0 {
            let rtl = |c: Option<&Class>| c.is_some_and(|c| *c != L);
            let inside = i > 0 && rtl(all.get(i - 1)) && rtl(all.get(i + n));
            all[i..i + n].fill(if inside { R } else { L });
        }
        i += n.max(1);
    }
    all
}

/// Open brackets that are remembered (definition BD16).
const MAX_OPEN: usize = 63;

/// Rule N0: two brackets that belong together have one direction. As the rules say, the search for
/// pairs ends at a bracket that is one too many inside the others.
fn brackets(part: &[(usize, char)], all: &mut [Class]) {
    let mut open: Vec<(char, usize)> = Vec::new();
    let mut close = vec![0usize; all.len()];
    for (i, (_, c)) in part
        .iter()
        .enumerate()
        .filter(|(i, _)| all[*i] == Class::Neutral)
    {
        let Some(pair) = BRACKETS.iter().find(|p| *c == p.0 || *c == p.1) else {
            continue;
        };
        if *c == pair.0 {
            if open.len() == MAX_OPEN {
                break;
            }
            open.push((*c, i));
        } else if let Some(k) = open.iter().rposition(|o| o.0 == pair.0) {
            close[open[k].1] = i;
            open.truncate(k);
        }
    }
    // How many characters of each direction stand before a place.
    let mut counts = vec![(0usize, 0usize)];
    for c in all.iter() {
        let (l, r) = counts[counts.len() - 1];
        counts.push(match c {
            Class::L => (l + 1, r),
            Class::Neutral => (l, r),
            _ => (l, r + 1),
        });
    }
    let mut strong = Class::L;
    for i in 0..all.len() {
        let to = close[i];
        if to > 0 {
            let (a, b) = (counts[i + 1], counts[to]);
            let is = match (b.0 > a.0, b.1 > a.1) {
                (true, _) => Class::L,
                (false, true) => strong,
                _ => Class::Neutral,
            };
            (all[i], all[to]) = (is, is);
        }
        match all[i] {
            Class::Neutral => {}
            Class::L => strong = Class::L,
            _ => strong = Class::R,
        }
    }
}

/// `text` cut at the ends of what is [`turned`], without cutting a grapheme. A part is shaped
/// alone, so that all its glyphs come in one direction.
pub(super) fn parts(text: &str) -> Vec<Range<usize>> {
    let turned = turned(text);
    if turned.is_empty() {
        return Vec::from_iter((!text.is_empty()).then_some(0..text.len()));
    }
    let mut borders: Vec<usize> = text.grapheme_indices(true).map(|(at, _)| at).collect();
    borders.push(text.len());
    let mut cuts = vec![0];
    for t in turned {
        let before = borders.partition_point(|b| *b <= t.range.start) - 1;
        cuts.push(borders[before]);
        cuts.push(borders[borders.partition_point(|b| *b < t.range.end)]);
    }
    cuts.push(text.len());
    let parts = cuts.windows(2).map(|w| w[0]..w[1]);
    parts.filter(|r| r.start < r.end).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The characters from left to right as they are drawn.
    fn drawn(text: &str) -> String {
        let mut out = String::new();
        let mut at = 0;
        for t in turned(text) {
            out.push_str(&text[at..t.range.start]);
            at = t.range.end;
            let mut end = t.range.end;
            for n in t.numbers.iter().rev() {
                out.extend(text[n.end..end].chars().rev());
                out.push_str(&text[n.clone()]);
                end = n.start;
            }
            out.extend(text[t.range.start..end].chars().rev());
        }
        out + &text[at..]
    }

    /// Every mark that says something about directions.
    pub const MARKS: &str = "\u{61C}\u{200E}\u{200F}\u{202A}\u{202B}\u{202C}\u{202D}\u{202E}\u{2066}\u{2067}\u{2068}\u{2069}";

    #[test]
    fn without_a_letter_nothing_is_turned_whatever_the_marks() {
        for mark in MARKS.chars() {
            for text in [
                format!("{mark}Kris Luu\u{2069} hello"),
                format!("a {mark}+84 90-123 (45%)\u{202C} b"),
                format!("{mark}\u{661}\u{662} - \u{663}{mark}"),
                format!("\u{60C} b\u{5B0} {mark}"),
            ] {
                assert!(turned(&text).is_empty(), "{text:?}");
                let all = parts(&text);
                assert!(all.len() == 1 && all[0] == (0..text.len()), "{all:?}");
            }
        }
        assert!(parts("").is_empty());
    }

    #[test]
    fn only_so_many_open_brackets_are_remembered() {
        // The closing bracket at the end is turned as one of a pair.
        let paired = |outer: usize| {
            let text = format!("ש{}(ש)", "[".repeat(outer));
            turned(&text)[0].range.end == text.len()
        };
        assert!(paired(62) && !paired(63));
        let many = format!("ש{}{}", "(".repeat(200_000), "]".repeat(200_000));
        assert_eq!(turned(&many).len(), 1);
    }

    #[test]
    fn a_closing_mark_ends_it() {
        assert_eq!(
            drawn("\u{2068}שלום\u{2069} hello"),
            "\u{2068}םולש\u{2069} hello"
        );
        assert_eq!(
            drawn("שלום \u{2068}Kris Luu\u{2069}, a"),
            "םולש \u{2068}Kris Luu\u{2069}, a"
        );
        assert_eq!(
            drawn("\u{202E}abc\u{202C} שלום"),
            "\u{202E}abc\u{202C} םולש"
        );
    }

    #[test]
    fn numbers_keep_their_order() {
        assert_eq!(drawn("שלום 2026-12-23"), "2026-12-23 םולש");
        assert_eq!(drawn("שלום +84 90"), "90 84+ םולש");
        assert_eq!(
            drawn("שלום 12.5% (3)"),
            "(3) 12.5% םולש".replace("(3)", ")3(")
        );
        assert_eq!(drawn("a 2026-12-23 שלום"), "a 2026-12-23 םולש");
        assert_eq!(drawn("שלום 1.250,5 $7 b"), "$7 1.250,5 םולש b");
        // After an Arabic letter.
        assert_eq!(drawn("سلام 2026-12-23"), "23-12-2026 مالس");
        assert_eq!(drawn("سلام 23/12/2026"), "23/12/2026 مالس");
    }

    #[test]
    fn a_text_is_cut_where_its_direction_changes() {
        let of = |s: &str| -> Vec<String> {
            let parts = parts(s).into_iter();
            parts.map(|r| s[r].to_string()).collect()
        };
        assert_eq!(of("Tiếng Việt 12"), ["Tiếng Việt 12"]);
        assert_eq!(of("a שלום עולם b"), ["a ", "שלום עולם", " b"]);
        assert_eq!(of("שלום"), ["שלום"]);
        // An accent stays with its letter.
        assert_eq!(of("ש\u{301} b"), ["ש\u{301}", " b"]);
        assert_eq!(of("שb\u{5B0}c"), ["ש", "b\u{5B0}c"]);
    }

    /// What is turned here has no caret place inside either.
    #[test]
    fn it_lies_in_the_stretches_without_places() {
        for text in [
            "a שלום (5%) b",
            "שלום 5 %",
            "(שלום) 2-3",
            "\u{661} 5 שלום",
            "x سلام, 1/2.",
        ] {
            let all = super::super::rtl::stretches(text);
            for t in turned(text) {
                let inside = |r: &Range<usize>| r.start <= t.range.start && t.range.end <= r.end;
                assert!(all.iter().any(inside), "{text:?}: {t:?} {all:?}");
            }
        }
    }
}
