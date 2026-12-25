//! What the signs of a text mean, for the Word, slide and PDF writers: where bold and italics
//! open and close, and which lines begin a numbered item. The rules are Markdown's, stricter
//! where the text may be a product, a formula, a blank to fill in or a date: in doubt a sign
//! stays in the text, because a missing format shows and a lost sign does not.

/// Bold in the slide and PDF writers.
pub const BOLD: &[char] = &['*', '*'];

/// The run of equal signs around `i`: its length, and the characters before and behind it.
fn run(chars: &[char], i: usize) -> (usize, Option<char>, Option<char>) {
    let before = chars[..i]
        .iter()
        .rev()
        .take_while(|c| **c == chars[i])
        .count();
    let behind = chars[i..].iter().take_while(|c| **c == chars[i]).count();
    let start = i - before;
    (
        before + behind,
        start.checked_sub(1).map(|p| chars[p]),
        chars.get(i + behind).copied(),
    )
}

/// Scripts written without spaces between words, where a format opens and closes inside text.
fn unspaced(c: char) -> bool {
    matches!(c as u32, 0x0E00..=0x0EFF | 0x1000..=0x109F | 0x1100..=0x11FF | 0x1780..=0x17FF
        | 0x3040..=0x30FF | 0x3130..=0x318F | 0x31F0..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF)
}

/// Whether the sign of `n` characters at `i` can open a format.
pub fn opens(chars: &[char], i: usize, n: usize) -> bool {
    let (len, before, Some(next)) = run(chars, i) else {
        return false;
    };
    if len > 3 || next.is_whitespace() {
        return false;
    }
    let Some(p) = before.filter(|p| !p.is_whitespace()) else {
        return n != 1 || (len == 1 && !".,;:!?)]}%".contains(next));
    };
    let bracket = "([{<«“‘\"'*_~|".contains(p);
    let inside = p.is_alphanumeric() || ")]}%$°²³".contains(p);
    match n {
        1 => len == 1 && !inside && p != '=' && p != '+' && (bracket || next.is_alphanumeric()),
        _ if chars[i] == '~' => true,
        _ => !inside || (chars[i] == '*' && (unspaced(p) || unspaced(next))),
    }
}

/// Whether the sign of `n` characters at `i` can close a format that is open.
pub fn closes(chars: &[char], i: usize, n: usize) -> bool {
    let (len, before, next) = run(chars, i);
    let space = |c: Option<char>| c.is_none_or(char::is_whitespace);
    if len > 3 || (space(before) && next.is_some_and(char::is_whitespace)) {
        return false;
    }
    match n {
        1 => {
            let digit_behind = chars.get(i + 2).is_some_and(char::is_ascii_digit);
            len != 2
                && !space(before)
                && !before.is_some_and(|p| "([{<«“‘".contains(p))
                && (space(next)
                    || next.is_some_and(|x| {
                        ".,;:!?)]}>»”’\"'_~|/…–—".contains(x) || (x == '-' && !digit_behind)
                    }))
        }
        _ => chars[i] != '_' || (!space(before) && !next.is_some_and(char::is_alphanumeric)),
    }
}

/// Where the partner of `sign` is, from `from` on: not behind a `\` and not inside code.
pub fn partner(chars: &[char], from: usize, sign: &[char]) -> Option<usize> {
    let mut i = from;
    while i < chars.len() {
        if chars[i] == '\\' {
            i += 2;
            continue;
        }
        if chars[i] == '`' {
            if let Some(end) = chars[i + 1..].iter().position(|c| *c == '`') {
                i += end + 2;
                continue;
            }
        }
        if chars[i..].starts_with(sign) && closes(chars, i, sign.len()) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// The number at the start of a line and the text behind it: `3. Payment`, and `3) Payment` with
/// `bracket`. Numbers of more than three digits, and a number followed by another one with a point
/// (`15. 3. 2026`), are text.
pub fn numbered(line: &str, bracket: bool) -> Option<(u32, &str)> {
    let digits = |t: &str| t.bytes().take_while(u8::is_ascii_digit).count();
    let n = digits(line);
    let rest = &line[n..];
    let text = rest
        .strip_prefix(". ")
        .or_else(|| rest.strip_prefix(") ").filter(|_| bracket))?;
    let next = text.trim_start();
    let second = digits(next);
    if !(1..=3).contains(&n) || (second > 0 && next[second..].starts_with('.')) {
        return None;
    }
    Some((line[..n].parse().ok()?, text))
}
