//! The gate's check of the numbering part: a batch may add the `w:num` and `w:abstractNum`
//! elements it declared ([`NewLists`]) and nothing else. Each is compared with what its
//! declaration says, and each must be used.

use std::collections::BTreeSet;

use crate::docx::attr;
use crate::docx::list_kinds::NumberKind;
use crate::docx::new_lists::{definition_copy, overrides, used_nums, NewDefinition};
use crate::docx::ops::DocScope;
use crate::docx::owner_list::bullet_abstract;
use crate::verifier::xml::{self, El, Node};

use super::{canon_block, Parts};

/// The id of a `w:num` or `w:abstractNum`.
fn id_of(e: &El) -> Option<(&'static str, &str)> {
    match e.local() {
        "num" => Some(("num", attr(e, "numId")?)),
        "abstractNum" => Some(("abstractNum", attr(e, "abstractNumId")?)),
        _ => None,
    }
}

pub(super) fn check(orig: &Parts, out: &Parts, main: &str, scope: &DocScope, p: &mut Vec<String>) {
    let lists = &scope.lists;
    let parse = |parts: &Parts, k: &str| {
        parts
            .get(k)
            .and_then(|b| xml::parse(b).ok())
            .map(|d| d.root)
    };
    let Some(after) = parse(out, &lists.part) else {
        p.push(format!("lists: {} is unreadable", lists.part));
        return;
    };
    let before = match parse(orig, &lists.part) {
        Some(r) => r,
        None if orig.contains_key(&lists.part) => {
            p.push(format!("lists: the original {} is unreadable", lists.part));
            return;
        }
        None => {
            let mut empty = El::new(&after.name);
            empty.attrs = after.attrs.clone();
            empty
        }
    };
    let canonical = |root: &El| {
        xml::canonical(&xml::Doc {
            decl: None,
            root: root.clone(),
        })
    };
    let find = |root: &El, kind: &str, id: &str| -> Vec<El> {
        root.els()
            .filter(|e| id_of(e) == Some((kind, id)))
            .cloned()
            .collect()
    };
    let mut declared: BTreeSet<(&str, &str)> = BTreeSet::new();
    declared.extend(lists.nums.iter().map(|n| ("num", n.id.as_str())));
    declared.extend(
        lists
            .definitions
            .iter()
            .map(|d| ("abstractNum", d.0.as_str())),
    );

    // Without the declared elements the part is the original.
    let mut rest = after.clone();
    rest.children
        .retain(|n| !matches!(n, Node::El(e) if id_of(e).is_some_and(|id| declared.contains(&id))));
    if canonical(&rest) != canonical(&before) {
        p.push(format!(
            "outside the requested change: {} changed beyond the new lists",
            lists.part
        ));
    }
    for (kind, id) in &declared {
        if !find(&before, kind, id).is_empty() || find(&after, kind, id).len() != 1 {
            p.push(format!("lists: {kind} {id} is not one new list"));
        }
    }

    // The schema's order: definitions, lists, `w:numIdMacAtCleanup`.
    let rank = |e: &El| match e.local() {
        "abstractNum" => 1,
        "num" => 2,
        "numIdMacAtCleanup" => 3,
        _ => 0,
    };
    let all: Vec<&El> = after.els().collect();
    for (i, e) in all.iter().enumerate() {
        let Some((kind, id)) = id_of(e).filter(|id| declared.contains(id)) else {
            continue;
        };
        if all[..i].iter().any(|x| rank(x) > rank(e))
            || all[i + 1..].iter().any(|x| (1..rank(e)).contains(&rank(x)))
        {
            p.push(format!("lists: {kind} {id} is in the wrong place"));
        }
    }

    // Each declared element is what its declaration says.
    let mut same = |kind: &str, id: &str, want: Option<El>| {
        let got = find(&after, kind, id);
        let fits = want.is_some_and(|w| {
            got.len() == 1 && canon_block(&after, &got[0]) == canon_block(&after, &w)
        });
        if !fits {
            p.push(format!("lists: {kind} {id} is not the declared one"));
        }
    };
    for (id, from) in &lists.definitions {
        let number = id.parse::<u32>().ok();
        let want = match from {
            NewDefinition::Bullets => number.map(bullet_abstract),
            NewDefinition::Numbers => number.map(|n| NumberKind::Decimal.abstract_num(n)),
            NewDefinition::CopyOf(d) => find(&before, "abstractNum", d)
                .first()
                .map(|e| definition_copy(e, id)),
        };
        same("abstractNum", id, want);
    }
    for n in &lists.nums {
        let like = n
            .like
            .as_deref()
            .and_then(|id| find(&after, "num", id).into_iter().next());
        let mut want = El::new("w:num")
            .with_attr("w:numId", &n.id)
            .with_child(El::new("w:abstractNumId").with_attr("w:val", &n.abstract_id));
        want.children
            .extend(overrides(like.as_ref(), n.start).into_iter().map(Node::El));
        same("num", &n.id, Some(want));
    }

    // Nothing is added that no paragraph uses.
    let mut used = BTreeSet::new();
    for k in std::iter::once(main).chain(
        scope
            .stories
            .iter()
            .chain(&scope.new_parts)
            .map(String::as_str),
    ) {
        if k.ends_with(".xml") && *k != lists.part {
            used.extend(parse(out, k).map(|r| used_nums(&r)).unwrap_or_default());
        }
    }
    for n in &lists.nums {
        if !used.contains(&n.id) {
            p.push(format!("lists: no paragraph uses the new list {}", n.id));
        }
        if find(&after, "abstractNum", &n.abstract_id).is_empty() {
            p.push(format!("lists: list {} has no definition", n.id));
        }
    }
    for (id, _) in &lists.definitions {
        if !lists.nums.iter().any(|n| n.abstract_id == *id) {
            p.push(format!("lists: no list uses the new definition {id}"));
        }
    }
}
