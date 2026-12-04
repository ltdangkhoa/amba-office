//! Text replacement across runs: the runs around the replaced characters are split, the
//! replaced runs removed (tracked: deleted) and the new text inserted with the properties of
//! the first replaced run. A match may span runs, hyperlinks and inline controls; it never
//! cuts through a field.

use crate::verifier::xml::{El, Node};

use super::revise::Rev;
use super::text::{
    at_path_mut, clear_marks, path_ref, run_has, segments, t_el, text_run, Seg, SPECIAL, TEXTUAL,
};

/// Outcome of one replacement attempt.
pub enum Found {
    /// Replaced; continue searching from this character position.
    Done(usize),
    /// An occurrence that crosses a hyperlink, field or control boundary: skipped.
    Skipped(usize),
    None,
}

/// Splits the run at `container.children[ci]` before (`item`, `off`); returns true when a
/// new run was inserted at `ci + 1` (the part from the split point on).
pub(crate) fn split_run(container: &mut El, ci: usize, item: usize, off: usize) -> bool {
    let Node::El(run) = &container.children[ci] else {
        return false;
    };
    let rpr = run.child("rPr").cloned();
    let (mut left, mut right): (Vec<Node>, Vec<Node>) = (vec![], vec![]);
    for (ii, n) in run.children.iter().enumerate() {
        if matches!(n, Node::El(e) if e.local() == "rPr") {
            continue;
        }
        if ii < item {
            left.push(n.clone());
        } else if ii > item {
            right.push(n.clone());
        } else {
            match n {
                Node::El(t) if t.local() == "t" => {
                    let chars: Vec<char> = t.text().chars().collect();
                    let (a, b): (String, String) = (
                        chars[..off.min(chars.len())].iter().collect(),
                        chars[off.min(chars.len())..].iter().collect(),
                    );
                    if !a.is_empty() {
                        left.push(Node::El(t_el(&a)));
                    }
                    if !b.is_empty() {
                        right.push(Node::El(t_el(&b)));
                    }
                }
                other if off == 0 => right.push(other.clone()),
                other => left.push(other.clone()),
            }
        }
    }
    let has = |v: &[Node]| v.iter().any(|n| matches!(n, Node::El(_)));
    if !has(&left) || !has(&right) {
        return false;
    }
    let mk = |content: Vec<Node>| {
        let mut r = El {
            name: run.name.clone(),
            attrs: run.attrs.clone(),
            children: vec![],
        };
        if let Some(p) = &rpr {
            r.children.push(Node::El(p.clone()));
        }
        r.children.extend(content);
        r
    };
    let (l, r) = (mk(left), mk(right));
    container.children[ci] = Node::El(l);
    container.children.insert(ci + 1, Node::El(r));
    true
}

/// Replaces `container.children[start..=end]` (runs and markers) with `new_runs`. Runs that
/// carry pictures or note/comment references stay; markers (bookmarks, comment ranges)
/// stay; spell-check marks go. Tracked: the old runs are deleted, the new ones inserted.
pub fn replace_children(
    container: &mut El,
    start: usize,
    end: usize,
    new_runs: Vec<El>,
    rev: Option<&mut Rev>,
) {
    let drained: Vec<Node> = container.children.drain(start..=end).collect();
    let mut keep: Vec<Node> = vec![];
    let mut old: Vec<El> = vec![];
    for n in drained {
        match n {
            Node::El(r) if r.local() == "r" => {
                if run_has(&r, &SPECIAL) {
                    let mut k = r.clone();
                    k.children
                        .retain(|x| !matches!(x, Node::El(e) if TEXTUAL.contains(&e.local())));
                    keep.push(Node::El(k));
                    let mut t = r;
                    t.children
                        .retain(|x| !matches!(x, Node::El(e) if SPECIAL.contains(&e.local())));
                    if t.els().any(|e| e.local() != "rPr") {
                        old.push(t);
                    }
                } else {
                    old.push(r);
                }
            }
            Node::El(e) if e.local() == "proofErr" => {}
            Node::El(e) => keep.push(Node::El(e)),
            Node::Text(t) if !t.trim().is_empty() => keep.push(Node::Text(t)),
            _ => {}
        }
    }
    // New text first (where the replaced text began), then what stays.
    let mut insert: Vec<Node> = vec![];
    match rev {
        Some(rev) => {
            if !old.is_empty() {
                insert.push(Node::El(rev.del(old)));
            }
            if !new_runs.is_empty() {
                insert.push(Node::El(rev.ins(new_runs)));
            }
        }
        None => insert.extend(new_runs.into_iter().map(Node::El)),
    }
    insert.extend(keep);
    for (k, n) in insert.into_iter().enumerate() {
        container.children.insert(start + k, n);
    }
}

/// Character position of the first occurrence of `needle` at or after `from`.
pub fn find_from(chars: &[char], needle: &[char], from: usize) -> Option<usize> {
    if needle.is_empty() || chars.len() < needle.len() || from > chars.len() - needle.len() {
        return None;
    }
    (from..=chars.len() - needle.len()).find(|&i| chars[i..i + needle.len()] == *needle)
}

/// Splits the runs around paragraph characters [a, b) and replaces them (in each
/// container they span) — the new text goes where the first replaced run was, with its
/// properties. Fields are never cut: a range touching field characters is refused.
pub(crate) fn replace_range(
    c: &mut El,
    segs: &[Seg],
    a: usize,
    b: usize,
    text: &str,
    clear: bool,
    mut rev: Option<&mut Rev>,
) -> bool {
    let in_seg = |s: &Seg, pos: usize| pos >= s.start && pos < s.start + s.len;
    let (Some(sa), Some(sb)) = (
        segs.iter().position(|s| in_seg(s, a)),
        segs.iter().position(|s| in_seg(s, b - 1)),
    ) else {
        return false;
    };
    // Groups of consecutive segments in the same container.
    let mut groups: Vec<(usize, usize)> = vec![];
    for k in sa..=sb {
        match groups.last_mut() {
            Some(g) if segs[g.0].path == segs[k].path => g.1 = k,
            _ => groups.push((k, k)),
        }
    }
    for &(f, l) in &groups {
        let container = path_ref(c, &segs[f].path);
        if container.children[segs[f].run..=segs[l].run].iter().any(|n| matches!(n, Node::El(r) if r.local() == "r" && run_has(r, &["fldChar", "instrText"]))) {
            return false;
        }
    }
    let rpr = match &path_ref(c, &segs[sa].path).children[segs[sa].run] {
        Node::El(r) => r.child("rPr").cloned(),
        _ => None,
    };
    let rpr = if clear { clear_marks(rpr) } else { rpr };
    for (gi, &(f, l)) in groups.iter().enumerate().rev() {
        let (x, y) = (&segs[f], &segs[l]);
        let container = at_path_mut(c, &x.path);
        let off_b = if l == sb && y.is_text {
            b - y.start
        } else if y.is_text {
            y.len
        } else {
            1
        };
        split_run(container, y.run, y.item, off_b);
        let off_a = if f == sa && x.is_text { a - x.start } else { 0 };
        let (first, last) = if split_run(container, x.run, x.item, off_a) {
            (x.run + 1, y.run + 1)
        } else {
            (x.run, y.run)
        };
        let new = if gi == 0 && !text.is_empty() {
            vec![text_run(rpr.as_ref(), text)]
        } else {
            vec![]
        };
        replace_children(container, first, last, new, rev.as_deref_mut());
    }
    true
}

/// Inserts text at paragraph character `at`: after the character before it (in that run's
/// container, with its properties), or before the first character.
pub(crate) fn insert_text(
    c: &mut El,
    segs: &[Seg],
    at: usize,
    text: &str,
    clear: bool,
    rev: Option<&mut Rev>,
) -> bool {
    let (seg, after) = match segs
        .iter()
        .position(|s| at > s.start && at - 1 < s.start + s.len)
    {
        Some(k) => (segs[k].clone(), true),
        None => match segs.iter().find(|s| at >= s.start && at < s.start + s.len) {
            Some(s) => (s.clone(), false),
            None => return false,
        },
    };
    let container = at_path_mut(c, &seg.path);
    let Node::El(run) = &container.children[seg.run] else {
        return false;
    };
    if run_has(run, &["fldChar", "instrText"]) {
        return false;
    }
    let rpr = run.child("rPr").cloned();
    let rpr = if clear { clear_marks(rpr) } else { rpr };
    let off = if seg.is_text {
        at - seg.start
    } else if after {
        1
    } else {
        0
    };
    let pos = if split_run(container, seg.run, seg.item, off) || after {
        seg.run + 1
    } else {
        seg.run
    };
    let new = text_run(rpr.as_ref(), text);
    let node = match rev {
        Some(r) => r.ins(vec![new]),
        None => new,
    };
    container.children.insert(pos, Node::El(node));
    true
}

/// Replaces the first occurrence of `find` at or after character `from`. Only the part
/// that differs is edited (a shared prefix/suffix of `find` and `repl` stays as it is), so
/// formatting and links of the unchanged text survive and revisions stay minimal. `clear`
/// drops highlighting and shading from the new text.
pub fn replace_once(
    c: &mut El,
    find: &str,
    repl: &str,
    from: usize,
    clear: bool,
    rev: Option<&mut Rev>,
) -> Found {
    let (chars, segs) = segments(c);
    let needle: Vec<char> = find.chars().collect();
    let Some(start) = find_from(&chars, &needle, from) else {
        return Found::None;
    };
    let end = start + needle.len();
    let r: Vec<char> = repl.chars().collect();
    let p = needle.iter().zip(&r).take_while(|(x, y)| x == y).count();
    let s = needle[p..]
        .iter()
        .rev()
        .zip(r[p..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (a, b) = (start + p, end - s);
    let text: String = r[p..r.len() - s].iter().collect();
    let ok = if a == b {
        text.is_empty() || insert_text(c, &segs, a, &text, clear, rev)
    } else {
        replace_range(c, &segs, a, b, &text, clear, rev)
    };
    if ok {
        Found::Done(start + r.len())
    } else {
        Found::Skipped(end)
    }
}

/// Replaces occurrences in one container; `skip` occurrences are passed over first, at
/// most `max` replaced. Returns (replaced, skipped across boundaries).
pub fn replace_in(
    c: &mut El,
    find: &str,
    repl: &str,
    skip: &mut usize,
    max: &mut usize,
    clear: bool,
    mut rev: Option<&mut Rev>,
) -> (usize, usize) {
    let (mut done, mut skipped, mut from) = (0, 0, 0);
    while *max > 0 {
        if *skip > 0 {
            // Count an occurrence without changing it.
            let needle: Vec<char> = find.chars().collect();
            let Some(i) = find_from(&segments(c).0, &needle, from) else {
                break;
            };
            *skip -= 1;
            from = i + needle.len();
            continue;
        }
        match replace_once(c, find, repl, from, clear, rev.as_deref_mut()) {
            Found::Done(next) => {
                done += 1;
                *max -= 1;
                from = next;
            }
            Found::Skipped(next) => {
                skipped += 1;
                from = next;
            }
            Found::None => break,
        }
    }
    (done, skipped)
}
