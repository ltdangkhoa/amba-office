//! The numbers of a list as they stand in the source. Markdown counts on from the first item
//! whatever the others say, and reads `15. 3. 2026` as lists inside each other; a wrong number is
//! worse than a list that is not one, so each item is held to its own.

use super::signs;

/// The marker of a numbered item.
pub(super) struct Mark<'s> {
    /// The number with its point or bracket, as written.
    pub text: &'s str,
    /// Where it ends in the source.
    pub end: usize,
    /// The number when the line is an item by [`signs::numbered`], `None` when it is text.
    pub number: Option<u64>,
}

/// The marker of the numbered item the parser reports at `at`. Behind a tab the parser counts
/// columns, and the marker stands up to three bytes later.
pub(super) fn mark(source: &str, at: usize) -> Option<Mark<'_>> {
    (at..=at + 3).find_map(|start| {
        let line = source.get(start..)?.lines().next()?;
        let digits = line.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 || !line[digits..].starts_with(['.', ')']) {
            return None;
        }
        let (text, rest) = line.split_at(digits + 1);
        if !rest.is_empty() && !rest.starts_with([' ', '\t']) {
            return None;
        }
        // An empty item and a tab behind the marker are items too.
        let plain = format!("{text} {}", rest.trim_start());
        Some(Mark {
            text,
            end: start + text.len(),
            number: signs::numbered(&plain, true).map(|(n, _)| n.into()),
        })
    })
}

/// Whether item `n` goes on with the list whose last item was `last`: `1.` before every item is
/// one list too.
pub(super) fn goes_on(last: Option<u64>, n: u64) -> bool {
    last.is_some_and(|l| n == l.wrapping_add(1) || (n == 1 && l == 1))
}
