//! What changed between two texts when it is more than one place.
//!
//! An editor hands over the whole new text of a paragraph, and what the user typed in between
//! may lie far apart. Taken as one range, everything between the first and the last change would
//! be written again in one format. [`text_changes`] keeps what both texts share, so that only
//! the changed characters take a format, and a field between them stays a field.
//!
//! Letters that two unrelated texts happen to share are not worth keeping: a shared stretch
//! that is no longer than the change on each side of it belongs to one larger change. A whole
//! line that stays between two changed ones is always kept, and so is a field.
//!
//! Whole lines are compared first, then the characters of the lines between them, so a long text
//! put in at one place does not hide a small change at another.

use unicode_segmentation::UnicodeSegmentation;

use crate::docx::para_edit::text_diff;

/// The characters `[a, b)` of the old text and the text in their place.
pub(crate) type Change = (usize, usize, String);

/// A stretch both texts have: its place in the old and in the new one, and its length.
type Stretch = (usize, usize, usize);

/// Most insertions and deletions that are looked for in one comparison: of lines, of the
/// characters between two lines that stay, and of their words when it is more characters.
const MAX_STEPS: usize = 1_000;

/// A change in graphemes: `[a, b)` of the old text is `[c, d)` of the new one.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Range {
    a: usize,
    b: usize,
    c: usize,
    d: usize,
}

impl Range {
    fn size(&self) -> usize {
        (self.b - self.a).max(self.d - self.c)
    }
}

/// The changes that make `new` of `old`, in order and never touching each other. A single one is
/// that of [`text_diff`]. Every end is on a grapheme boundary of both texts. `fields` are the
/// character ranges of the fields of `old`, in order.
pub(crate) fn text_changes(old: &str, new: &str, fields: &[(usize, usize)]) -> Vec<Change> {
    let one = text_diff(old, new);
    if one.0 == one.1 || one.2.is_empty() {
        return vec![one];
    }
    let o: Vec<&str> = old.graphemes(true).collect();
    let n: Vec<&str> = new.graphemes(true).collect();
    // The changes are in `head..oe` and `head..ne`.
    let head = o.iter().zip(&n).take_while(|(x, y)| x == y).count();
    let rest = o[head..].iter().rev().zip(n[head..].iter().rev());
    let tail = rest.take_while(|(x, y)| x == y).count();
    let (oe, ne) = (o.len() - tail, n.len() - tail);
    let kept = kept(&o[head..oe], &n[head..ne]);
    let mut at = Vec::with_capacity(o.len() + 1);
    let mut chars = 0;
    for g in &o {
        at.push(chars);
        chars += g.chars().count();
    }
    at.push(chars);
    let fields: Vec<(usize, usize)> = fields
        .iter()
        .filter(|(s, e)| s < e)
        .map(|(s, e)| {
            let start = at.partition_point(|c| c <= s) - 1;
            (start, at.partition_point(|c| c < e))
        })
        .collect();
    let mut ranges = Vec::with_capacity(kept.len() + 1);
    let (mut a, mut c) = (head, head);
    for (x, y, len) in kept {
        push_range(&mut ranges, (a, head + x), (c, head + y));
        (a, c) = (head + x + len, head + y + len);
    }
    push_range(&mut ranges, (a, oe), (c, ne));
    let mut ranges = joined(&o, &fields, ranges);
    if ranges.len() < 2 {
        return vec![one];
    }
    settle(&o, &n, &mut ranges);
    ranges
        .iter()
        .map(|r| (at[r.a], at[r.b], n[r.c..r.d].concat()))
        .collect()
}

fn push_range(out: &mut Vec<Range>, (a, b): (usize, usize), (c, d): (usize, usize)) {
    if a < b || c < d {
        out.push(Range { a, b, c, d });
    }
}

/// What stays of `o` in `n`: whole lines, and what the lines between them share.
fn kept(o: &[&str], n: &[&str]) -> Vec<Stretch> {
    let blank = |g: &str| g.trim().is_empty();
    let lines = common_pieces(o, n, |before, _| before == "\n");
    between(o, n, lines, |o, n| {
        common(o, n).unwrap_or_else(|| {
            let words = common_pieces(o, n, |before, g| blank(before) && !blank(g));
            between(o, n, words, ends)
        })
    })
}

/// The stretches `known`, with those that `find` finds between them.
fn between(
    o: &[&str],
    n: &[&str],
    known: Option<Vec<Stretch>>,
    find: impl Fn(&[&str], &[&str]) -> Vec<Stretch>,
) -> Vec<Stretch> {
    let mut out = Vec::new();
    let (mut a, mut c) = (0, 0);
    let last = (o.len(), n.len(), 0);
    for (x, y, len) in known.into_iter().flatten().chain([last]) {
        let found = find(&o[a..x], &n[c..y]);
        out.extend(found.into_iter().map(|(i, k, len)| (a + i, c + k, len)));
        if len > 0 {
            out.push((x, y, len));
        }
        (a, c) = (x + len, y + len);
    }
    out
}

/// What both start with and what both end with.
fn ends(o: &[&str], n: &[&str]) -> Vec<Stretch> {
    let head = o.iter().zip(n).take_while(|(x, y)| x == y).count();
    let rest = o[head..].iter().rev().zip(n[head..].iter().rev());
    let tail = rest.take_while(|(x, y)| x == y).count();
    let both = [(0, 0, head), (o.len() - tail, n.len() - tail, tail)];
    both.into_iter().filter(|s| s.2 > 0).collect()
}

/// [`common`] of the pieces that `cut` makes: it says whether one ends between two graphemes.
fn common_pieces(o: &[&str], n: &[&str], cut: impl Fn(&str, &str) -> bool) -> Option<Vec<Stretch>> {
    let bounds = |s: &[&str]| -> Vec<usize> {
        let inner = (1..s.len()).filter(|&i| cut(s[i - 1], s[i]));
        let last = (!s.is_empty()).then_some(s.len());
        std::iter::once(0).chain(inner).chain(last).collect()
    };
    let (oe, ne) = (bounds(o), bounds(n));
    let op: Vec<&[&str]> = oe.windows(2).map(|w| &o[w[0]..w[1]]).collect();
    let np: Vec<&[&str]> = ne.windows(2).map(|w| &n[w[0]..w[1]]).collect();
    let stretch = |(x, y, len): Stretch| (oe[x], ne[y], oe[x + len] - oe[x]);
    Some(common(&op, &np)?.into_iter().map(stretch).collect())
}

/// The stretches a shortest edit script keeps; `None` when it takes more than [`MAX_STEPS`]
/// steps. The greedy algorithm of Myers (1986).
fn common<T: PartialEq>(o: &[T], n: &[T]) -> Option<Vec<Stretch>> {
    let (ol, nl) = (o.len() as isize, n.len() as isize);
    let most = (o.len() + n.len()).min(MAX_STEPS) as isize;
    let mid = most + 1;
    // The furthest place in `o` on each diagonal (`x - y`), before every step.
    let mut far = vec![0isize; (2 * most + 3) as usize];
    let mut steps: Vec<Vec<isize>> = Vec::new();
    let from = |far: &[isize], mid: isize, k: isize, d: isize| {
        let at = |k: isize| far[(mid + k) as usize];
        if k == -d || (k != d && at(k - 1) < at(k + 1)) {
            k + 1
        } else {
            k - 1
        }
    };
    let mut found = None;
    'steps: for d in 0..=most {
        steps.push(far[(mid - d - 1) as usize..=(mid + d + 1) as usize].to_vec());
        for k in (-d..=d).step_by(2) {
            let prev = from(&far, mid, k, d);
            let mut x = far[(mid + prev) as usize] + isize::from(prev < k);
            while x < ol && x - k < nl && o[x as usize] == n[(x - k) as usize] {
                x += 1;
            }
            far[(mid + k) as usize] = x;
            if x >= ol && x - k >= nl {
                found = Some(d);
                break 'steps;
            }
        }
    }
    let mut out = Vec::new();
    let (mut x, mut y) = (ol, nl);
    for d in (1..=found?).rev() {
        let far = &steps[d as usize];
        let k = x - y;
        let prev = from(far, d + 1, k, d);
        let px = far[(d + 1 + prev) as usize];
        // Where the step ended, and the kept stretch after it.
        let sx = px + isize::from(prev < k);
        if x > sx {
            out.push((sx as usize, (sx - k) as usize, (x - sx) as usize));
        }
        (x, y) = (px, px - prev);
    }
    if x > 0 {
        out.push((0, 0, x as usize));
    }
    out.reverse();
    Some(out)
}

/// The ranges with those made one that only chance keeps apart, or that change one field.
fn joined(o: &[&str], fields: &[(usize, usize)], ranges: Vec<Range>) -> Vec<Range> {
    let mut out: Vec<Range> = Vec::with_capacity(ranges.len());
    let mut rest: Vec<Range> = ranges.into_iter().rev().collect();
    while let Some(mut r) = rest.pop() {
        while let Some(last) = out.last().copied() {
            let len = r.a - last.b;
            let chance = len <= last.size().min(r.size())
                && !holds_line(&o[last.b..r.a])
                && !holds_field(fields, last.b, r.a);
            if !chance && !in_field(fields, last.b, r.a) {
                break;
            }
            r = Range {
                a: last.a,
                c: last.c,
                ..r
            };
            out.pop();
        }
        out.push(r);
    }
    out
}

/// Whether a whole field is in `[a, b)`.
fn holds_field(fields: &[(usize, usize)], a: usize, b: usize) -> bool {
    let next = fields.partition_point(|f| f.0 < a);
    fields.get(next).is_some_and(|f| f.1 <= b)
}

/// Whether `[a, b)` is inside one field, with some of it on both sides.
fn in_field(fields: &[(usize, usize)], a: usize, b: usize) -> bool {
    let next = fields.partition_point(|f| f.0 < a);
    next > 0 && b < fields[next - 1].1
}

/// Whether a line with text stands whole in the kept stretch `s`.
fn holds_line(s: &[&str]) -> bool {
    let mut ends = s.iter().enumerate().filter(|(_, g)| **g == "\n");
    let Some((mut from, _)) = ends.next() else {
        return false;
    };
    ends.any(|(to, _)| {
        let line = &s[from + 1..to];
        from = to;
        line.iter().any(|g| !g.trim().is_empty())
    })
}

/// Takes what both sides share off the ends of each range, and moves a pure insertion or
/// deletion as far to the end as it reads the same, as [`text_diff`] does.
fn settle(o: &[&str], n: &[&str], ranges: &mut [Range]) {
    for i in 0..ranges.len() {
        let limit = ranges.get(i + 1).map_or(o.len(), |r| r.a - 1);
        let r = &mut ranges[i];
        while r.a < r.b && r.c < r.d && o[r.a] == n[r.c] {
            (r.a, r.c) = (r.a + 1, r.c + 1);
        }
        while r.a < r.b && r.c < r.d && o[r.b - 1] == n[r.d - 1] {
            (r.b, r.d) = (r.b - 1, r.d - 1);
        }
        while r.b < limit && ((r.a == r.b && o[r.a] == n[r.c]) || (r.c == r.d && o[r.a] == o[r.b]))
        {
            *r = Range {
                a: r.a + 1,
                b: r.b + 1,
                c: r.c + 1,
                d: r.d + 1,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn applied(old: &str, changes: &[Change]) -> String {
        let o: Vec<char> = old.chars().collect();
        let (mut out, mut at) = (String::new(), 0);
        for (i, (a, b, ins)) in changes.iter().enumerate() {
            assert!(a <= b && (i == 0 || at < *a), "{changes:?}");
            out.extend(&o[at..*a]);
            out.push_str(ins);
            at = *b;
        }
        out.extend(&o[at..]);
        out
    }

    fn changes(old: &str, new: &str) -> Vec<Change> {
        changes_with(old, new, &[])
    }

    fn changes_with(old: &str, new: &str, fields: &[(usize, usize)]) -> Vec<Change> {
        let c = text_changes(old, new, fields);
        assert_eq!(applied(old, &c), new, "{old:?} {c:?}");
        c
    }

    fn change(a: usize, b: usize, ins: &str) -> Change {
        (a, b, ins.to_string())
    }

    #[test]
    fn changes_far_apart_stay_apart() {
        assert_eq!(
            changes("Report 2026 Q3", "xReport 2026 Q3x"),
            vec![change(0, 0, "x"), change(14, 14, "x")]
        );
        assert_eq!(
            changes("one two three four", "on two three  fourth"),
            vec![change(2, 3, ""), change(14, 14, " "), change(18, 18, "th")]
        );
        assert_eq!(changes("Báo cáo năm", "Báo cáo quý").len(), 1);
    }

    #[test]
    fn letters_shared_by_chance_do_not_cut_a_change() {
        for (old, new) in [
            ("cat", "bad"),
            ("the old plan of the team", "a new idea for that group"),
            ("Hello big world", "Hello XXrld"),
            ("", "abc"),
            ("abc", ""),
        ] {
            assert_eq!(changes(old, new), vec![text_diff(old, new)], "{old}");
        }
    }

    #[test]
    fn a_letter_keeps_its_marks() {
        let old = "e\u{302} giữa hai e\u{302}";
        let c = changes(old, "e\u{302}\u{301} giữa hai e\u{302}\u{301}");
        assert_eq!(
            c,
            vec![
                change(0, 2, "e\u{302}\u{301}"),
                change(12, 14, "e\u{302}\u{301}")
            ]
        );
    }

    #[test]
    fn a_line_between_two_rewritten_ones_is_kept() {
        let c = changes(
            "first line of the text\nok\nthird line of the text",
            "quite another beginning\nok\nand some other end",
        );
        assert!(c.iter().all(|(a, b, _)| *b <= 22 || *a >= 26), "{c:?}");
    }

    #[test]
    fn a_field_between_two_rewritten_words_is_kept() {
        let (old, new) = ("Slide 3 overview", "Trang 3 tổng quan");
        assert_eq!(changes(old, new).len(), 1);
        assert_eq!(
            changes_with(old, new, &[(6, 7)]),
            vec![change(0, 5, "Trang"), change(8, 16, "tổng quan")]
        );
    }

    #[test]
    fn two_changes_in_one_field_are_one() {
        let (old, new) = ("Day 20/11 and the end", "Day 21/12 and then end");
        assert_eq!(changes(old, new).len(), 3);
        assert_eq!(
            changes_with(old, new, &[(4, 9)]),
            vec![change(5, 9, "1/12"), change(17, 17, "n")]
        );
    }

    #[test]
    fn a_long_text_put_in_does_not_hide_another_change() {
        let long = "một đoạn mới ".repeat(200);
        let old = "First lime\nsecond line\nthird line";
        let new = format!("First line\nsecond line\nthird line\n{long}");
        assert_eq!(
            changes(old, &new),
            vec![change(8, 9, "n"), change(33, 33, &format!("\n{long}"))]
        );
        // In the same line, by its words.
        let new = format!("First line of all {long}the text");
        assert_eq!(
            changes("First lime of all the text", &new),
            vec![change(8, 9, "n"), change(18, 18, &long)]
        );
    }

    #[test]
    fn texts_far_apart_are_one_change() {
        let old = "ab ".repeat(2_000);
        let new = "cd-".repeat(2_000);
        assert_eq!(changes(&old, &new).len(), 1);
    }

    /// Any two short texts of three letters: the changes always make the new text.
    #[test]
    fn the_changes_make_the_new_text() {
        let text = |mut n: usize| {
            let mut s = String::new();
            while n > 0 {
                s.push(['a', 'b', '\n'][n % 3]);
                n /= 3;
            }
            s
        };
        for i in 0..243 {
            for k in 0..243 {
                let old = text(i);
                changes(&old, &text(k));
                if old.chars().count() > 3 {
                    changes_with(&old, &text(k), &[(1, 3)]);
                }
            }
        }
    }
}
