//! The animations of a slide (`p:timing`) after its shapes and paragraphs changed.
//!
//! An animation names its shape by id and a paragraph by number. An edit that takes a shape away
//! takes its animations along, with the containers that become empty; an edit that adds, joins or
//! removes paragraphs moves the numbers. The edit does not hand over the tree it made: it declares
//! [`MotionStep`]s ([`DeckScope::motion`]), and the verification gate works the same steps out on
//! the original's tree.
//!
//! * An effect of a missing shape goes, and so does everything a click on it would have started:
//!   what could never appear again is simply there.
//! * A range of paragraphs grows with a new one inside it. One that lost all of them goes.
//! * A tree with something this module does not know is left as it is; the edit is made all the
//!   same, and says so where it has an answer.

use std::collections::{BTreeMap, BTreeSet};

use crate::verifier::xml::{canonical, Doc, El, Node};

use super::media::referenced_rids;
use super::ops::DeckScope;
use super::shapes::{shape_id, sp_tree};
use super::text::paragraphs;
use super::{Deck, EResult};

/// One change of a slide that its animations follow.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum MotionStep {
    /// These shapes are gone.
    Gone(BTreeSet<u32>),
    /// The paragraphs of a shape have other numbers.
    Paragraphs {
        /// The shape's id.
        shape: u32,
        /// What each old paragraph is now: the new ones `[from, to)`, none when it is gone.
        became: Vec<(u32, u32)>,
        /// How many there are now.
        now: u32,
    },
    /// The animations of an earlier version of the slide are put back.
    Back {
        /// The elements that hold them there.
        old: Vec<El>,
        /// Shapes of that version that are not on the slide.
        without: BTreeSet<u32>,
    },
}

/// The elements of a timing tree this module knows, in the namespace of `p:timing`.
const KNOWN: &[&str] = &[
    "timing",
    "tnLst",
    "bldLst",
    "extLst",
    "par",
    "seq",
    "excl",
    "cTn",
    "stCondLst",
    "endCondLst",
    "endSync",
    "iterate",
    "childTnLst",
    "subTnLst",
    "prevCondLst",
    "nextCondLst",
    "cond",
    "rtn",
    "tn",
    "tmAbs",
    "tmPct",
    "tgtEl",
    "sldTgt",
    "sndTgt",
    "spTgt",
    "inkTgt",
    "bg",
    "subSp",
    "oleChartEl",
    "txEl",
    "charRg",
    "pRg",
    "graphicEl",
    "anim",
    "animClr",
    "animEffect",
    "animMotion",
    "animRot",
    "animScale",
    "cmd",
    "set",
    "audio",
    "video",
    "cBhvr",
    "cMediaNode",
    "attrNameLst",
    "attrName",
    "tavLst",
    "tav",
    "val",
    "to",
    "from",
    "by",
    "rCtr",
    "progress",
    "bldP",
    "bldDgm",
    "bldOleChart",
    "bldGraphic",
    "bldAsOne",
    "bldSub",
    "tmplLst",
    "tmpl",
];
/// Of these, the ones that hold values and never name a shape or a time node.
const VALUES: &[&str] = &[
    "extLst",
    "val",
    "to",
    "from",
    "by",
    "progress",
    "graphicEl",
    "bldSub",
];

fn prefix(e: &El) -> &str {
    e.name.split_once(':').map_or("", |(p, _)| p)
}

/// The first element of a timing tree that is not known.
fn foreign(e: &El, own: &str) -> Option<String> {
    if prefix(e) != own || !KNOWN.contains(&e.local()) {
        return Some(e.name.clone());
    }
    if VALUES.contains(&e.local()) {
        return None;
    }
    e.els().find_map(|c| foreign(c, own))
}

/// Whether a child of the slide holds its timing: the tree itself, or one tree for newer programs
/// and one for the others.
fn is_holder(e: &El) -> bool {
    let choices = e.local() == "AlternateContent";
    e.local() == "timing" || (choices && e.els().any(|c| c.child("timing").is_some()))
}

fn holders(root: &El) -> impl Iterator<Item = &El> {
    root.els().filter(|e| is_holder(e))
}

fn is(n: &Node, local: &str) -> bool {
    matches!(n, Node::El(e) if e.local() == local)
}

fn drop_child(e: &mut El, local: &str) {
    e.children.retain(|n| !is(n, local));
}

/// Keeps the elements of a list that `keep` keeps; whether it lost its last one.
fn thinned(list: &mut El, mut keep: impl FnMut(&mut El) -> bool) -> bool {
    let had = list.els().next().is_some();
    list.children.retain_mut(|n| match n {
        Node::El(e) => keep(e),
        _ => true,
    });
    had && list.els().next().is_none()
}

fn spid(e: &El) -> Option<u32> {
    e.get("spid")?.parse().ok()
}

/// The paragraphs `[first, last]` of an `a:pRg`.
fn range_of(target: &El) -> Option<(u32, u32)> {
    let r = target.child("txEl")?.child("pRg")?;
    Some((r.get("st")?.parse().ok()?, r.get("end")?.parse().ok()?))
}

/// Where a range is now; `None` when all of it is gone. One the text never had stays.
fn moved(range: (u32, u32), became: &[(u32, u32)]) -> Option<(u32, u32)> {
    let (first, last) = (range.0 as usize, range.1 as usize);
    let Some(own) = became
        .get(first..=last.max(first))
        .filter(|_| first <= last)
    else {
        return Some(range);
    };
    let left = || own.iter().filter(|(from, to)| from < to);
    let from = left().map(|r| r.0).min()?;
    Some((from, left().map(|r| r.1).max()? - 1))
}

/// One walk through a tree: what `step` takes away and moves, and what waits for the time nodes
/// `dead`, which an earlier walk took.
struct Walk<'a> {
    step: Option<&'a MotionStep>,
    dead: BTreeSet<String>,
}

impl Walk<'_> {
    /// Whether what a `p:tgtEl` names is gone; a paragraph that only moved gets its number.
    fn lost(&self, target: &mut El) -> bool {
        let mut lost = false;
        for t in target.els_mut() {
            let Some(id) = spid(t) else { continue };
            match self.step {
                Some(MotionStep::Gone(ids)) => lost |= ids.contains(&id),
                Some(MotionStep::Paragraphs { shape, became, .. }) if *shape == id => {
                    let Some(range) = range_of(t) else { continue };
                    match moved(range, became) {
                        None => lost = true,
                        Some(new) if new != range => {
                            let r = t.child_mut("txEl").and_then(|x| x.child_mut("pRg"));
                            let r = r.expect("range");
                            r.set("st", &new.0.to_string());
                            r.set("end", &new.1.to_string());
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        lost
    }

    fn keeps_cond(&self, cond: &mut El) -> bool {
        let node = cond.child("tn").and_then(|t| t.get("val"));
        !node.is_some_and(|n| self.dead.contains(n))
            && !cond.child_mut("tgtEl").is_some_and(|t| self.lost(t))
    }

    /// Whether the list `local` of `e` lost its last condition.
    fn no_cond(&self, e: &mut El, local: &str) -> bool {
        let list = e.child_mut(local);
        list.is_some_and(|l| thinned(l, |c| self.keeps_cond(c)))
    }

    /// `p:cTn`: false when nothing starts it any more or nothing is left in it.
    fn keeps_core(&self, core: &mut El) -> bool {
        if self.no_cond(core, "stCondLst") {
            return false;
        }
        if self.no_cond(core, "endCondLst") {
            drop_child(core, "endCondLst");
        }
        if core
            .child_mut("endSync")
            .is_some_and(|c| !self.keeps_cond(c))
        {
            drop_child(core, "endSync");
        }
        let empty = |core: &mut El, local: &str| {
            let list = core.child_mut(local);
            list.is_some_and(|l| thinned(l, |n| self.keeps(n)))
        };
        if empty(core, "subTnLst") {
            drop_child(core, "subTnLst");
        }
        !empty(core, "childTnLst")
    }

    /// A time node.
    fn keeps(&self, node: &mut El) -> bool {
        for c in node.els_mut() {
            let keeps = match c.local() {
                "cTn" => self.keeps_core(c),
                "cBhvr" | "cMediaNode" => {
                    !c.child_mut("tgtEl").is_some_and(|t| self.lost(t))
                        && c.child_mut("cTn").is_none_or(|t| self.keeps_core(t))
                }
                _ => true,
            };
            if !keeps {
                return false;
            }
        }
        for list in ["prevCondLst", "nextCondLst"] {
            if self.no_cond(node, list) {
                drop_child(node, list);
            }
        }
        true
    }
}

/// The ids of the time nodes of a tree.
fn node_ids(timing: &El) -> BTreeSet<String> {
    let nodes = timing.find_all("cTn");
    nodes
        .iter()
        .filter_map(|n| n.get("id").map(String::from))
        .collect()
}

/// The shapes the time nodes of a tree name.
fn shapes_in(timing: &El) -> BTreeSet<u32> {
    let mut out = BTreeSet::new();
    if let Some(list) = timing.child("tnLst") {
        list.walk(&mut |e| out.extend(spid(e)));
    }
    out
}

/// Follows `step` in a known tree; false when no animation is left in it.
fn follow(timing: &mut El, step: &MotionStep) -> bool {
    let named = shapes_in(timing);
    let mut walk = Walk {
        step: Some(step),
        dead: BTreeSet::new(),
    };
    loop {
        let before = node_ids(timing);
        let list = timing.child_mut("tnLst");
        if list.is_some_and(|l| thinned(l, |n| walk.keeps(n))) {
            return false;
        }
        let after = node_ids(timing);
        let mut newly = before.difference(&after).cloned().peekable();
        if newly.peek().is_none() {
            break;
        }
        // What waits for a node that is gone goes, too.
        walk.step = None;
        walk.dead.extend(newly);
    }
    let left = shapes_in(timing);
    let built = |e: &mut El| {
        spid(e).is_none_or(|id| {
            let gone = matches!(step, MotionStep::Gone(ids) if ids.contains(&id));
            !gone && (left.contains(&id) || !named.contains(&id))
        })
    };
    if timing
        .child_mut("bldLst")
        .is_some_and(|l| thinned(l, built))
    {
        drop_child(timing, "bldLst");
        return timing.els().next().is_some();
    }
    true
}

/// What keeps this module from following `step` in a tree.
fn obstacle(timing: &El, step: &MotionStep) -> Option<String> {
    let counts_letters = |shape: u32| {
        let targets = timing.find_all("spTgt");
        let mut own = targets.iter().filter(|t| spid(t) == Some(shape));
        own.any(|t| !t.find_all("charRg").is_empty())
    };
    foreign(timing, prefix(timing)).or_else(|| match step {
        MotionStep::Paragraphs { shape, .. } if counts_letters(*shape) => Some("charRg".into()),
        _ => None,
    })
}

/// [`follow`] in every tree of a holder; false when it holds none any more.
fn follow_in(holder: &mut El, step: &MotionStep, unknown: &mut Option<String>) -> bool {
    let mut one = |t: &mut El| match obstacle(t, step) {
        None => follow(t, step),
        what => {
            *unknown = what;
            true
        }
    };
    if holder.local() == "timing" {
        return one(holder);
    }
    for choice in holder.els_mut() {
        choice.children.retain_mut(|n| match n {
            Node::El(t) if t.local() == "timing" => one(t),
            _ => true,
        });
    }
    holder.els().any(|c| c.els().next().is_some())
}

/// Follows `step` in the slide `root`. Returns the element it does not know when it left a tree
/// as it is.
pub(crate) fn apply(root: &mut El, step: &MotionStep) -> Option<String> {
    let mut unknown = None;
    let MotionStep::Back { old, without } = step else {
        root.children.retain_mut(|n| match n {
            Node::El(e) if is_holder(e) => follow_in(e, step, &mut unknown),
            _ => true,
        });
        return unknown;
    };
    let mut trees = old.clone();
    let gone = MotionStep::Gone(without.clone());
    trees.retain_mut(|t| follow_in(t, &gone, &mut unknown));
    let holds = |n: &Node| matches!(n, Node::El(e) if is_holder(e));
    let at = root
        .children
        .iter()
        .position(|n| holds(n) || is(n, "extLst"));
    let at = at.unwrap_or(root.children.len());
    root.children.retain(|n| !holds(n));
    root.children
        .splice(at..at, trees.into_iter().map(Node::El));
    unknown
}

/// The ids the animations of a slide name.
pub(super) fn named_ids(root: &El) -> BTreeSet<u32> {
    let mut out = BTreeSet::new();
    for h in holders(root) {
        h.walk(&mut |e| out.extend(spid(e)));
    }
    out
}

/// The ids of all shapes on a slide, those in groups too.
pub(super) fn shape_ids(root: &El) -> BTreeSet<u32> {
    let mut out = BTreeSet::new();
    if let Ok(tree) = sp_tree(root) {
        tree.walk(&mut |e| {
            if e.local() == "cNvPr" {
                out.extend(e.get("id").and_then(|v| v.parse::<u32>().ok()));
            }
        });
    }
    out
}

/// The paragraphs of the shapes with an id; several shapes have one id only in a damaged file.
fn texts(root: &El) -> BTreeMap<u32, Vec<Vec<String>>> {
    let mut out: BTreeMap<u32, Vec<Vec<String>>> = BTreeMap::new();
    root.walk(&mut |e| {
        if let Some((id, tx)) = shape_id(e).zip(e.child("txBody")) {
            out.entry(id).or_default().push(paragraphs(tx));
        }
    });
    out
}

/// Every shape the animations name, with the range of paragraphs.
fn aims(root: &El) -> Vec<(u32, Option<(u32, u32)>)> {
    let mut out = vec![];
    for h in holders(root) {
        h.walk(&mut |e| out.extend(spid(e).map(|id| (id, range_of(e)))));
    }
    out
}

/// What each old paragraph is among the new ones: the one with the same text, and between two of
/// those the one with the same number.
pub(super) fn pair(old: &[String], new: &[String]) -> Vec<(u32, u32)> {
    let mut out = vec![(0, 0); old.len()];
    let (mut i, mut j) = (0, 0);
    for (a, b) in unchanged(old, new)
        .into_iter()
        .chain([(old.len(), new.len())])
    {
        for k in 0..(a - i).min(b - j) {
            out[i + k] = ((j + k) as u32, (j + k + 1) as u32);
        }
        if a < old.len() {
            out[a] = (b as u32, b as u32 + 1);
        }
        (i, j) = (a + 1, b + 1);
    }
    out
}

/// The longest row of paragraphs that are in both texts, by their numbers.
fn unchanged(old: &[String], new: &[String]) -> Vec<(usize, usize)> {
    let same = |(a, b): &(&String, &String)| a == b;
    let head = old.iter().zip(new).take_while(same).count();
    let (a, b) = (&old[head..], &new[head..]);
    let tail = a.iter().rev().zip(b.iter().rev()).take_while(same).count();
    let (a, b) = (&a[..a.len() - tail], &b[..b.len() - tail]);
    let mut out: Vec<(usize, usize)> = (0..head).map(|k| (k, k)).collect();
    // Beyond this size the paragraphs between go by number.
    if a.len().saturating_mul(b.len()) <= 1_000_000 {
        let w = b.len() + 1;
        let mut best = vec![0u32; (a.len() + 1) * w];
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                best[i * w + j] = if a[i] == b[j] {
                    best[(i + 1) * w + j + 1] + 1
                } else {
                    best[(i + 1) * w + j].max(best[i * w + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < a.len() && j < b.len() {
            if a[i] == b[j] {
                out.push((head + i, head + j));
                (i, j) = (i + 1, j + 1);
            } else if best[(i + 1) * w + j] >= best[i * w + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    let ends = (old.len() - tail, new.len() - tail);
    out.extend((0..tail).map(|k| (ends.0 + k, ends.1 + k)));
    out
}

/// A slide by its id and its part.
pub(super) type Place<'a> = (u32, &'a str);

/// What an op's answer says about the animations besides that they follow.
#[derive(Debug, Default)]
pub(super) struct Told {
    /// The element that is not known: the animations are as they were.
    unknown: Option<String>,
    /// Shapes that are there and lost an effect, for what started it is gone.
    others: Vec<u32>,
}

/// How many effects each shape has.
fn effects(root: &El) -> BTreeMap<u32, usize> {
    let mut out = BTreeMap::new();
    for h in holders(root) {
        h.walk(&mut |e| {
            if matches!(e.local(), "cBhvr" | "cMediaNode") {
                let target = e.child("tgtEl").and_then(|t| t.els().find_map(spid));
                if let Some(id) = target {
                    *out.entry(id).or_insert(0) += 1;
                }
            }
        });
    }
    out
}

/// Follows `step` on a slide of `deck` and declares it.
pub(super) fn record(
    deck: &mut Deck,
    scope: &mut DeckScope,
    (slide, part): Place,
    step: MotionStep,
) -> EResult<Told> {
    let root = &mut deck.doc(part)?.root;
    let before = effects(root);
    let unknown = apply(root, &step);
    let after = effects(root);
    let own = |id: &u32| match &step {
        MotionStep::Gone(ids) => ids.contains(id),
        MotionStep::Paragraphs { shape, .. } => shape == id,
        MotionStep::Back { .. } => true,
    };
    let fewer = |(id, n): &(u32, usize)| !own(id) && after.get(id).copied().unwrap_or(0) < *n;
    let others = before.into_iter().filter(fewer).map(|(id, _)| id).collect();
    deck.touch(part);
    scope.motion.entry(slide).or_default().push(step);
    Ok(Told { unknown, others })
}

/// [`record`]s the shapes that were on the slide (`before`, its [`shape_ids`]) and are not now.
pub(super) fn record_gone(
    deck: &mut Deck,
    scope: &mut DeckScope,
    at: Place,
    before: &BTreeSet<u32>,
) -> EResult<Told> {
    let after = shape_ids(&deck.doc(at.1)?.root);
    let gone: BTreeSet<u32> = before.difference(&after).copied().collect();
    let Some(last) = gone.last().copied() else {
        return Ok(Told::default());
    };
    deck.spend_shape_id(at.1, last);
    record(deck, scope, at, MotionStep::Gone(gone))
}

/// [`record`]s that the paragraphs `old` of a shape are the paragraphs `new` now.
pub(super) fn record_text(
    deck: &mut Deck,
    scope: &mut DeckScope,
    at: Place,
    shape: u32,
    (old, new): (&[String], &[String]),
) -> EResult<Told> {
    let became = pair(old, new);
    let same = |(k, r): (usize, &(u32, u32))| *r == (k as u32, k as u32 + 1);
    if old.len() == new.len() && became.iter().enumerate().all(same) {
        return Ok(Told::default());
    }
    let now = new.len() as u32;
    record(
        deck,
        scope,
        at,
        MotionStep::Paragraphs { shape, became, now },
    )
}

/// [`record`]s that paragraph `para` of the `count` of a shape became `n`, and that the `joined`
/// ones after it are part of it now.
pub(super) fn record_split(
    deck: &mut Deck,
    scope: &mut DeckScope,
    at: Place,
    shape: u32,
    (count, para, n, joined): (usize, usize, usize, usize),
) -> EResult<()> {
    let after = para + 1 + joined;
    let became = (0..count).map(|k| match k {
        k if k < para => (k, k + 1),
        k if k == para => (k, k + n),
        k if k < after => (0, 0),
        k => (k - after + para + n, k - after + para + n + 1),
    });
    let became = became.map(|(a, b)| (a as u32, b as u32)).collect();
    let now = (count - joined - 1 + n) as u32;
    record(
        deck,
        scope,
        at,
        MotionStep::Paragraphs { shape, became, now },
    )?;
    Ok(())
}

/// [`Told`] as the end of an op's answer.
pub(super) fn note(told: Told) -> String {
    let mut out = String::new();
    if let Some(what) = told.unknown {
        out = format!("; the slide's animations are left as they were ({what} is not known)");
    }
    if !told.others.is_empty() {
        let ids: Vec<String> = told.others.iter().map(u32::to_string).collect();
        let ids = ids.join(", ");
        out += &format!("; effects on shape {ids} went too, for what started them is gone");
    }
    out
}

/// The animations of a slide in a form to compare.
fn look(root: &El) -> String {
    let mut bare = El::new(&root.name);
    bare.attrs = root.attrs.clone();
    bare.children = holders(root).cloned().map(Node::El).collect();
    canonical(&Doc {
        decl: None,
        root: bare,
    })
}

/// The slide `pre` with its animations but without those of the shapes that are not in `there`;
/// with these shapes.
fn without_missing(pre: &El, there: &BTreeSet<u32>) -> (El, BTreeSet<u32>) {
    let named = named_ids(pre);
    let missing: BTreeSet<u32> = named.difference(there).copied().collect();
    let mut root = pre.clone();
    apply(&mut root, &MotionStep::Gone(missing.clone()));
    (root, missing)
}

/// Brings back what the animations of shape `id` were in `pre`, an earlier version of the slide
/// `at`, after its shapes and texts were put back. `was` is the slide before that and `post` the
/// version the undone write left. Only when the animations are still as that write left them, but
/// for the shapes that are missing, and the texts and sounds they name are the old ones. Returns
/// whether the shape has its animations again.
pub(super) fn bring_back(
    deck: &mut Deck,
    scope: &mut DeckScope,
    at: Place,
    id: u32,
    (pre_deck, pre_part): (&mut Deck, &str),
    (was, post): (&El, &El),
) -> EResult<bool> {
    let of_shape = |root: &El| {
        let all = aims(root).into_iter();
        all.filter(|a| a.0 == id).collect::<Vec<_>>()
    };
    let pre = pre_deck.doc(pre_part)?.root.clone();
    let now = deck.doc(at.1)?.root.clone();
    let wanted = of_shape(&pre);
    let has = of_shape(&now);
    if wanted.iter().all(|a| has.contains(a)) {
        return Ok(true);
    }
    let untouched =
        look(was) == look(post) || look(was) == look(&without_missing(&pre, &shape_ids(was)).0);
    let (back, missing) = without_missing(&pre, &shape_ids(&now));
    let (old_texts, new_texts) = (texts(&pre), texts(&now));
    let in_text = aims(&back).into_iter().filter(|a| a.1.is_some());
    let same_texts = in_text
        .map(|a| a.0)
        .all(|s| old_texts.get(&s) == new_texts.get(&s));
    let mut used = vec![];
    for h in holders(&back) {
        referenced_rids(h, &deck.r_prefix(at.1)?, &mut used);
    }
    let (theirs, ours) = (pre_deck.rels_of(pre_part)?, deck.rels_of(at.1)?);
    let same_rels = used.iter().all(|id| {
        let old = theirs.iter().find(|r| r.id == *id);
        let new = ours.iter().find(|r| r.id == *id);
        old.zip(new)
            .is_some_and(|(a, b)| (&a.kind, &a.target) == (&b.kind, &b.target))
    });
    if pre.attrs != now.attrs || !untouched || !same_texts || !same_rels {
        return Ok(false);
    }
    let old = holders(&pre).cloned().collect();
    let step = MotionStep::Back {
        old,
        without: missing,
    };
    Ok(record(deck, scope, at, step)?.unknown.is_none())
}

/// What is wrong with `steps`, or with the animations of the slide `out` they made from `orig`.
pub(crate) fn problems(orig: &El, out: &El, steps: &[MotionStep]) -> Vec<String> {
    let back = steps
        .iter()
        .rposition(|s| matches!(s, MotionStep::Back { .. }));
    if holders(orig).next().is_none() && back.is_none() {
        return vec![];
    }
    let mut wrong = vec![];
    let there = shape_ids(out);
    let (old, new) = (texts(orig), texts(out));
    // A shape without a text body has the one paragraph an edit gives it first.
    let has = |all: &BTreeMap<u32, Vec<Vec<String>>>, id: u32, n: u32| {
        all.get(&id).is_none_or(|t| {
            t.iter()
                .any(|p| p.len() as u32 == n || p.is_empty() && n == 1)
        })
    };
    let mut counts: BTreeMap<u32, u32> = BTreeMap::new();
    for (k, step) in steps.iter().enumerate() {
        match step {
            MotionStep::Gone(ids) if back.is_none_or(|b| b < k) => {
                for id in ids.intersection(&there) {
                    wrong.push(format!("shape {id} is declared as gone but is there"));
                }
            }
            MotionStep::Paragraphs { shape, became, now } => {
                let n = became.len() as u32;
                let fits = match counts.insert(*shape, *now) {
                    Some(last) => last == n,
                    None => has(&old, *shape, n),
                };
                if !fits {
                    wrong.push(format!("shape {shape} did not have {n} paragraph(s)"));
                }
            }
            _ => {}
        }
    }
    for (id, n) in counts {
        if there.contains(&id) && !has(&new, id, n) {
            wrong.push(format!("shape {id} does not have {n} paragraph(s)"));
        }
    }

    let known = holders(out).all(|h| {
        let mut trees = h.find_all("timing").into_iter();
        trees.all(|t| foreign(t, prefix(t)).is_none())
    });
    if known {
        let nowhere = |root: &El| -> BTreeSet<(u32, Option<(u32, u32)>)> {
            let (ids, texts) = (shape_ids(root), texts(root));
            let holds = |id: u32, last: u32| {
                let own = texts.get(&id);
                own.is_none_or(|t| t.iter().any(|p| (last as usize) < p.len().max(1)))
            };
            let bad = |a: &(u32, Option<(u32, u32)>)| {
                !ids.contains(&a.0) || a.1.is_some_and(|r| !holds(a.0, r.1))
            };
            aims(root).into_iter().filter(bad).collect()
        };
        // Those of the original stay.
        for (id, range) in nowhere(out).difference(&nowhere(orig)) {
            let of = range.map_or(String::new(), |(a, b)| format!(", paragraphs {a} to {b}"));
            wrong.push(format!(
                "an animation of shape {id}{of}, which is not there"
            ));
        }
    }
    wrong
}

#[cfg(test)]
#[path = "timing_tests.rs"]
mod tests;
