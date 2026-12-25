//! Functions of one text: `SUBSTITUTE`, `REPLACE`, `SEARCH`, `FIND`, `PROPER`, `REPT`, `CHAR`, `CODE`,
//! `UNICHAR`, `UNICODE`, `CLEAN`; and `NA`.
//!
//! Where spreadsheets are known to differ, or it is not known what they answer, there is no value:
//!
//! - a position behind a character outside the basic plane (an emoji): it counts as two characters in
//!   some workbooks and as one in others;
//! - a text with letters composed (`é`) as well as decomposed (`e` and an accent), when it matters
//!   whether the two are the same;
//! - `CHAR` and `CODE` above 127, but for the space that does not break (160): they depend on the
//!   code page of the system.

use super::{text_of, FnArg, Parser, Val};

/// UTF-16 units of a text a cell can hold.
const MAX_TEXT: usize = 32_767;

/// An accent that stands behind its letter as a character of its own.
pub(super) fn is_mark(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36f}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}' | '\u{20d0}'..='\u{20ff}')
}

/// Whether a text is what this function wants there, and no error.
pub(super) fn wants_text(name: &str, at: usize) -> bool {
    match name {
        "SUBSTITUTE" => at < 3,
        "REPLACE" => at == 0 || at == 3,
        "SEARCH" | "FIND" => at < 2,
        "PROPER" | "REPT" | "CLEAN" | "CODE" | "UNICODE" => at == 0,
        _ => false,
    }
}

/// Whether two texts have letters composed as well as decomposed, so that they may be the same though
/// their characters are not.
pub(super) fn forms_differ(a: &str, b: &str) -> bool {
    let both = || a.chars().chain(b.chars());
    // The two letters that have no other form.
    let composed = |c: char| !c.is_ascii() && c.is_alphabetic() && !matches!(c, 'đ' | 'Đ');
    both().any(is_mark) && both().any(composed)
}

fn is_astral(c: char) -> bool {
    c.len_utf16() > 1
}

/// A character in lower case, or itself where that is not one character.
fn lower(c: char) -> char {
    let mut l = c.to_lowercase();
    match (l.next(), l.next()) {
        (Some(one), None) => one,
        _ => c,
    }
}

/// A part of what `SEARCH` looks for.
#[derive(Clone, Copy, PartialEq)]
enum Sign {
    Is(char),
    /// `?`
    Any,
    /// `*`
    Run,
}

/// The signs of a text to look for. `None` for a `~` before anything but a wildcard.
fn signs(find: &str, wild: bool) -> Option<Vec<Sign>> {
    if !wild {
        return Some(find.chars().map(Sign::Is).collect());
    }
    let mut out = Vec::new();
    let mut chars = find.chars();
    while let Some(c) = chars.next() {
        out.push(match c {
            '?' => Sign::Any,
            '*' => Sign::Run,
            '~' => match chars.next() {
                Some(c @ ('?' | '*' | '~')) => Sign::Is(c),
                _ => return None,
            },
            c => Sign::Is(lower(c)),
        });
    }
    Some(out)
}

/// The first place at or behind `from` where the signs are found, and the end of the first run without
/// a `*` there.
fn find_signs(signs: &[Sign], text: &[char], from: usize) -> Option<(usize, usize)> {
    let mut parts = signs.split(|s| *s == Sign::Run);
    let place = |part: &[Sign], from: usize| {
        let last = text.len().checked_sub(part.len())?;
        (from..=last).find(|at| {
            part.iter().zip(&text[*at..]).all(|(s, c)| match s {
                Sign::Is(want) => want == c,
                _ => true,
            })
        })
    };
    let first = parts.next()?;
    let at = place(first, from)?;
    let end = at + first.len();
    // The nearest place for each part behind the first: if there is none, there is none behind a
    // later first part either.
    let mut next = end;
    for part in parts {
        next = place(part, next)? + part.len();
    }
    Some((at, end))
}

/// A letter whose upper and lower case are one character each, in a script whose capitals are not in
/// doubt.
fn has_plain_case(c: char) -> bool {
    let odd = matches!(c, 'Σ' | 'σ' | 'ς' | '\u{1c4}'..='\u{1cc}' | '\u{1f1}'..='\u{1f3}' | '\u{10a0}'..='\u{10ff}' | '\u{1c80}'..='\u{1cbf}');
    !odd && !is_astral(c) && c.to_uppercase().count() == 1 && c.to_lowercase().count() == 1
}

impl Parser<'_> {
    /// Whether a call has between `least` and `most` arguments; a spreadsheet takes no other.
    pub(super) fn takes(&mut self, name: &str, args: usize, least: usize, most: usize) -> bool {
        let fits = (least..=most).contains(&args);
        if !fits {
            self.note(format!("{name}: wrong number of arguments"));
        }
        fits
    }

    /// No value, by a reason that is no error.
    pub(super) fn unknown<T>(&mut self, why: &str) -> Option<T> {
        self.note(why);
        None
    }

    /// A text as a result.
    fn text(&mut self, name: &str, out: String) -> Option<Val> {
        if out.encode_utf16().count() > MAX_TEXT {
            return self.excel_error(&format!("{name}: a text longer than a cell holds"));
        }
        Some(Val::Text(out))
    }

    /// The value of one of the functions of this file, or `None` when `name` is not one.
    pub(super) fn text_function(&mut self, name: &str, args: &[FnArg]) -> Option<Option<Val>> {
        let (least, most) = match name {
            "NA" => (0, 0),
            "SUBSTITUTE" => (3, 4),
            "REPLACE" => (4, 4),
            "SEARCH" | "FIND" => (2, 3),
            "REPT" => (2, 2),
            "PROPER" | "CLEAN" | "CHAR" | "CODE" | "UNICHAR" | "UNICODE" => (1, 1),
            _ => return None,
        };
        if !self.takes(name, args.len(), least, most) {
            return Some(None);
        }
        Some(self.text_value(name, args))
    }

    fn text_value(&mut self, name: &str, args: &[FnArg]) -> Option<Val> {
        match name {
            "NA" => self.sure_error("#N/A", "NA()"),
            "SUBSTITUTE" => {
                let text = self.scalar_text(args.first())?;
                let old = self.scalar_text(args.get(1))?;
                let new = self.scalar_text(args.get(2))?;
                let which = match args.get(3) {
                    None => None,
                    some => {
                        let n = self.one_num(some)?.trunc();
                        if n < 1.0 {
                            return self.excel_error("SUBSTITUTE: the instance is below 1");
                        }
                        Some(n as usize)
                    }
                };
                self.substitute(&text, &old, &new, which)
            }
            "REPLACE" => {
                let text = self.scalar_text(args.first())?;
                let start = self.one_num(args.get(1))?.trunc();
                let count = self.one_num(args.get(2))?.trunc();
                let new = self.scalar_text(args.get(3))?;
                if start < 1.0 || count < 0.0 {
                    return self.sure_error("#VALUE!", "REPLACE: start or length out of range");
                }
                let chars: Vec<char> = text.chars().collect();
                let from = (start as usize - 1).min(chars.len());
                let to = from.saturating_add(count as usize).min(chars.len());
                if chars[..to].iter().any(|c| is_astral(*c)) {
                    return self.unknown("REPLACE: a position behind an emoji");
                }
                let mut out: String = chars[..from].iter().collect();
                out.push_str(&new);
                out.extend(&chars[to..]);
                self.text(name, out)
            }
            "SEARCH" | "FIND" => {
                let find = self.scalar_text(args.first())?;
                let text = self.scalar_text(args.get(1))?;
                let start = match args.get(2) {
                    None => 1.0,
                    some => self.one_num(some)?.trunc(),
                };
                self.find_text(name, &find, &text, start)
            }
            "PROPER" => {
                let text = self.scalar_text(args.first())?;
                self.proper(&text)
            }
            "REPT" => {
                let text = self.scalar_text(args.first())?;
                let times = self.one_num(args.get(1))?.trunc();
                if times < 0.0 {
                    return self.excel_error("REPT: a negative number of times");
                }
                if text.is_empty() || times == 0.0 {
                    return Some(Val::Text(String::new()));
                }
                if text.encode_utf16().count() as f64 * times > MAX_TEXT as f64 {
                    return self.sure_error("#VALUE!", "REPT: a text longer than a cell holds");
                }
                Some(Val::Text(text.repeat(times as usize)))
            }
            "CLEAN" => {
                let text = self.scalar_text(args.first())?;
                if text.contains(|c| matches!(c, '\u{7f}'..='\u{9f}')) {
                    return self.unknown("CLEAN: a control character above 126");
                }
                Some(Val::Text(text.chars().filter(|c| *c >= ' ').collect()))
            }
            "CHAR" | "UNICHAR" => {
                let n = self.one_num(args.first())?.trunc();
                let most = if name == "CHAR" { 255.0 } else { 1_114_111.0 };
                if !(1.0..=most).contains(&n) {
                    return self.sure_error("#VALUE!", &format!("{name}: no such character"));
                }
                let n = n as u32;
                let known = match n {
                    9 | 10 | 13 | 32..=126 | 160 => true,
                    // Control characters; the halves of a pair and what is no character at all.
                    1..=159 | 0xd800..=0xdfff | 0xfdd0..=0xfdef => false,
                    _ => name == "UNICHAR" && n & 0xfffe != 0xfffe,
                };
                match char::from_u32(n).filter(|_| known) {
                    Some(c) => Some(Val::Text(c.into())),
                    None => self.unknown(&format!("{name}: character {n} is not certain")),
                }
            }
            _ => {
                let text = self.scalar_text(args.first())?;
                let Some(first) = text.chars().next() else {
                    return self.sure_error("#VALUE!", &format!("{name} of an empty text"));
                };
                let n = u32::from(first);
                if name == "CODE" && n > 127 && n != 160 {
                    return self.unknown("CODE of a character that depends on the code page");
                }
                Some(Val::Num(f64::from(n)))
            }
        }
    }

    fn substitute(
        &mut self,
        text: &str,
        old: &str,
        new: &str,
        which: Option<usize>,
    ) -> Option<Val> {
        if old.is_empty() {
            return Some(Val::Text(text.into()));
        }
        let half = |at: usize| text[at + old.len()..].starts_with(is_mark);
        let places: Vec<usize> = text.match_indices(old).map(|(at, _)| at).collect();
        if (!old.is_ascii() && forms_differ(old, text)) || places.iter().any(|at| half(*at)) {
            return self.unknown("SUBSTITUTE: letters composed and decomposed");
        }
        let Some(n) = which else {
            // The length before the text is made: it may be thousands of times longer.
            let units = |t: &str| t.encode_utf16().count();
            let kept = units(text) - places.len() * units(old);
            if kept + places.len() * units(new) > MAX_TEXT {
                return self.excel_error("SUBSTITUTE: a text longer than a cell holds");
            }
            return Some(Val::Text(text.replace(old, new)));
        };
        // `aa` in `aaa` is there once or twice, by how it is counted.
        let overlaps = places.iter().any(|at| {
            (at + 1..at + old.len()).any(|k| text.is_char_boundary(k) && text[k..].starts_with(old))
        });
        if n > 1 && overlaps {
            return self.unknown("SUBSTITUTE: places that overlap");
        }
        let Some(at) = places.get(n - 1) else {
            return Some(Val::Text(text.into()));
        };
        let out = format!("{}{new}{}", &text[..*at], &text[at + old.len()..]);
        self.text("SUBSTITUTE", out)
    }

    /// `SEARCH` (without regard to case, with wildcards) and `FIND`.
    fn find_text(&mut self, name: &str, find: &str, text: &str, start: f64) -> Option<Val> {
        let wild = name == "SEARCH";
        if start < 1.0 {
            return self.sure_error("#VALUE!", &format!("{name}: the start is below 1"));
        }
        let from = start as usize - 1;
        let chars: Vec<char> = match wild {
            true => text.chars().map(lower).collect(),
            false => text.chars().collect(),
        };
        let Some(signs) = signs(find, wild) else {
            return self.unknown("SEARCH: a ~ before what is no wildcard");
        };
        let place = signs.iter().any(|s| *s != Sign::Run);
        if !place {
            // Nothing to look for is found at the start.
            return match from < chars.len() && !chars[..from].iter().any(|c| is_astral(*c)) {
                true => Some(Val::Num(start.trunc())),
                false => self.unknown(&format!("{name}: nothing to look for")),
            };
        }
        let marks = chars.iter().any(|c| is_mark(*c));
        let any = signs.contains(&Sign::Any);
        if (!find.is_ascii() && forms_differ(find, text)) || (marks && any) {
            return self.unknown(&format!("{name}: letters composed and decomposed"));
        }
        let pairs = chars.iter().any(|c| is_astral(*c));
        if pairs && any {
            return self.unknown("SEARCH: a ? beside an emoji");
        }
        let Some((at, end)) = find_signs(&signs, &chars, from) else {
            // With pairs, the start may be nearer to the front than it is here.
            return match pairs && from > 0 && find_signs(&signs, &chars, 0).is_some() {
                true => self.unknown(&format!("{name}: a position behind an emoji")),
                false => self.sure_error("#VALUE!", &format!("{name}: not found")),
            };
        };
        if chars[..at].iter().any(|c| is_astral(*c)) {
            return self.unknown(&format!("{name}: a position behind an emoji"));
        }
        // The letter that is found has an accent behind it, so it is another one.
        if chars.get(end).is_some_and(|c| end > at && is_mark(*c)) {
            return self.unknown(&format!("{name}: a letter with an accent of its own"));
        }
        Some(Val::Num((at + 1) as f64))
    }

    /// `PROPER`: a letter behind what is no letter in upper case, any other in lower case.
    fn proper(&mut self, text: &str) -> Option<Val> {
        let mut out = String::with_capacity(text.len());
        let mut before = ' ';
        for c in text.chars() {
            if c.is_alphabetic() {
                if is_mark(before) {
                    return self.unknown("PROPER: a letter behind an accent of its own");
                }
                if !has_plain_case(c) {
                    return self.unknown("PROPER: a letter without a certain capital");
                }
                if before.is_alphabetic() {
                    out.extend(c.to_lowercase());
                } else {
                    out.extend(c.to_uppercase());
                }
            } else {
                out.push(c);
            }
            before = c;
        }
        Some(Val::Text(out))
    }

    /// An argument as a number; a range is none, also one with a single number in it.
    pub(super) fn one_num(&mut self, a: Option<&FnArg>) -> Option<f64> {
        match a {
            Some(FnArg::Scalar(v)) => self.num(v.clone()),
            Some(FnArg::Range(_)) => self.gap_error("#VALUE!", "a range where one value is needed"),
            None => self.unknown("an argument is missing"),
        }
    }

    /// An argument as text.
    pub(super) fn scalar_text(&mut self, a: Option<&FnArg>) -> Option<String> {
        match a {
            Some(FnArg::Scalar(v)) => Some(text_of(v)),
            Some(FnArg::Range(_)) => self.gap_error("#VALUE!", "a range where one value is needed"),
            None => Some(String::new()),
        }
    }
}

#[cfg(test)]
#[path = "evaluator_text_fns_tests.rs"]
mod tests;
