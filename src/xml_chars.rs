//! The characters an XML 1.0 part can hold.
//!
//! One control character in a part makes the whole file unreadable for other programs, and no
//! character reference (`&#1;`) may stand for it. Text comes from places that do not know this:
//! a paste, a file in another format, a program. So every function that writes text into XML asks
//! [`held`]: no text is refused for such a character, it is left out. Tab, line feed and carriage
//! return are allowed. U+000B and U+000C are the line and the page break of other programs: they
//! become a line break where the text can have one ([`lines`]), else a space, so that two words
//! never run together.
//!
//! Text of a sheet has a way to keep them, `_x0001_`: see [`sheet_text`].

use std::borrow::Cow;
use std::fmt::Write as _;

/// Whether an XML 1.0 part can hold `c`. (The surrogates it excludes too are no `char`.)
pub(crate) fn allowed(c: char) -> bool {
    !matches!(
        c,
        '\0'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}'
    )
}

/// Whether an XML 1.0 part can hold all of `text`. Every text of a parsed part comes by here, so
/// it looks at the bytes: only U+FFFE and U+FFFF need more than one of them.
fn all_allowed(text: &str) -> bool {
    let control = |b: u8| b < 0x20 && !matches!(b, b'\t' | b'\n' | b'\r');
    !text.bytes().any(|b| control(b) || b == 0xEF) || text.chars().all(allowed)
}

/// What a part gets for `c`: itself, a space for a break XML cannot hold, else nothing.
pub(crate) fn held(c: char) -> Option<char> {
    match c {
        '\u{b}' | '\u{c}' => Some(' '),
        c => allowed(c).then_some(c),
    }
}

/// `text` as a part can hold it ([`held`]).
pub(crate) fn clean(text: &str) -> Cow<'_, str> {
    if all_allowed(text) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(text.chars().filter_map(held).collect())
}

/// [`clean`] of a text that is not needed any more: no copy when nothing has to go.
pub(crate) fn cleaned(text: String) -> String {
    if all_allowed(&text) {
        return text;
    }
    text.chars().filter_map(held).collect()
}

/// [`clean`] of text that can have line breaks: U+000B and U+000C become `\n`.
pub(crate) fn lines(text: &str) -> Cow<'_, str> {
    if all_allowed(text) {
        return Cow::Borrowed(text);
    }
    let line = |c| match c {
        '\u{b}' | '\u{c}' => Some('\n'),
        c => held(c),
    };
    Cow::Owned(text.chars().filter_map(line).collect())
}

/// Where character `at` of `text` is in [`lines`] of it.
pub(crate) fn lines_at(text: &str, at: usize) -> usize {
    let gone = |c: &char| !allowed(*c) && held(*c).is_none();
    at - text.chars().take(at).filter(gone).count()
}

/// `text` without the characters XML cannot hold, for an address: a space would break it.
pub(crate) fn address(text: &str) -> String {
    text.chars().filter(|&c| allowed(c)).collect()
}

/// `text` as a cell stores it: a character XML cannot hold is written `_xHHHH_`, which readers
/// turn back into it. So is a carriage return (`_x000D_`): XML could hold it, but readers make a
/// line feed of it. The cell that gets the text shows what the one it was copied from shows.
pub(crate) fn sheet_text(text: &str) -> Cow<'_, str> {
    if all_allowed(text) && !text.contains('\r') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        if allowed(c) && c != '\r' {
            out.push(c);
        } else {
            let _ = write!(out, "_x{:04X}_", c as u32);
        }
    }
    Cow::Owned(out)
}

#[cfg(test)]
#[path = "xml_chars_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "xml_chars_held_tests.rs"]
mod held_tests;
