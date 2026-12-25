//! Which stars and underscores of the source are a format. Markdown makes `102030` of
//! `10*20*30`; a figure that is gone is worse than a format that is, so a pair of signs that is
//! none by [`signs`] is given back as the text it stands for. The parser has settled what is code
//! or an address before: nothing is changed there.

use std::ops::Range;

use pulldown_cmark::{Event, Tag, TagEnd};

use super::signs;

/// Holds the emphasis events of one source to the signs they come from.
#[derive(Default)]
pub(super) struct Signs {
    /// Whether each open format is one.
    open: Vec<bool>,
}

/// The characters around byte `at`, and which of them stands there. Enough of them for
/// [`signs`], which tells a run of up to three signs from a longer one.
fn around(source: &str, at: usize) -> Option<(Vec<char>, usize)> {
    let (before, behind) = source.split_at_checked(at)?;
    let mut chars: Vec<char> = before.chars().rev().take(5).collect();
    chars.reverse();
    let i = chars.len();
    chars.extend(behind.chars().take(6));
    Some((chars, i))
}

/// The length [`signs`] takes the sign of `n` characters at `i` for: `***` is one sign.
fn sign_len(chars: &[char], i: usize, n: usize) -> usize {
    let same = |c: &&char| **c == chars[i];
    let run = chars[..i].iter().rev().take_while(same).count()
        + chars[i..].iter().take_while(same).count();
    if run == 3 {
        3
    } else {
        n
    }
}

fn is_format(source: &str, range: &Range<usize>, n: usize) -> bool {
    let holds = |at: usize, check: fn(&[char], usize, usize) -> bool| {
        around(source, at)
            .is_some_and(|(chars, i)| i < chars.len() && check(&chars, i, sign_len(&chars, i, n)))
    };
    holds(range.start, signs::opens) && holds(range.end.saturating_sub(n), signs::closes)
}

impl Signs {
    /// `event`, or the text it stands for: a sign that is no format, and a line to fill in
    /// (`____`), which Markdown takes for a rule across the page.
    pub(super) fn read<'a>(
        &mut self,
        source: &'a str,
        event: Event<'a>,
        range: &Range<usize>,
    ) -> Event<'a> {
        let text = |from: usize, to: usize| source.get(from..to).unwrap_or("");
        match &event {
            Event::Start(tag @ (Tag::Emphasis | Tag::Strong)) => {
                let n = if matches!(tag, Tag::Strong) { 2 } else { 1 };
                let format = is_format(source, range, n);
                self.open.push(format);
                if !format {
                    return Event::Text(text(range.start, range.start + n).into());
                }
            }
            Event::End(tag @ (TagEnd::Emphasis | TagEnd::Strong)) => {
                let n = if matches!(tag, TagEnd::Strong) { 2 } else { 1 };
                if !self.open.pop().unwrap_or(true) {
                    return Event::Text(text(range.end.saturating_sub(n), range.end).into());
                }
            }
            Event::Rule => {
                let line = text(range.start, range.end).trim();
                if line.starts_with("____") {
                    return Event::Text(line.into());
                }
            }
            _ => {}
        }
        event
    }
}
