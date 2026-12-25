//! Verification gate (ADR-067 §3) for engine-A docx edits. The output must be a valid
//! package (well-formed changed parts, content types, no dangling relationships, no new
//! orphan parts, style and numbering ids that exist), open as a document, change only the
//! parts the batch declared (body, the header/footer parts it edited or created, settings
//! for a field refresh), keep every undeclared body block canonical-equal and in order, keep
//! section properties except declared header/footer references and declared page setup
//! (`w:pgSz` / `w:pgMar` of the sections `set_page` changed), add to the numbering part exactly
//! the lists the batch declared, and — for tracked changes —
//! carry only new revisions by the scope's author ([`DocScope::revision_author`]) whose
//! "accept all" equals the untracked result.

use std::collections::{BTreeMap, BTreeSet};

use crate::verifier::model_doc::{self, Block, Para};
use crate::verifier::package::{read_all, rels_path, resolve_target};
use crate::verifier::xml::{self, El, Node};
use crate::verifier::{checks, integrity, revisions};

use super::docx::ops::DocScope;
use super::gate::GateReport;

#[path = "gate_docx_lists.rs"]
mod lists;

type Parts = BTreeMap<String, Vec<u8>>;

const MAX_PROBLEMS: usize = 20;
/// Default author of tracked changes: what [`crate::edit_docx::edit_full`] and the other edit
/// functions without an author argument write. Pick another author with
/// [`crate::edit_docx::edit_full_as`] or [`crate::edit_docx::edit_docx_bytes_as`].
pub const REVISION_AUTHOR: &str = "AMBA";
/// Longest revision author accepted, in characters.
pub const MAX_AUTHOR_CHARS: usize = 255;

/// Errors unless `author` can author tracked changes: not empty after trimming, at most
/// [`MAX_AUTHOR_CHARS`] characters, no control characters.
pub fn check_author(author: &str) -> Result<(), String> {
    if author.trim().is_empty() {
        return Err("the revision author is empty".into());
    }
    if author.chars().count() > MAX_AUTHOR_CHARS {
        return Err(format!(
            "the revision author is longer than {MAX_AUTHOR_CHARS} characters"
        ));
    }
    if author.chars().any(char::is_control) {
        return Err("the revision author contains a control character".into());
    }
    Ok(())
}

fn rels(parts: &Parts, part: &str) -> Vec<(String, String, String)> {
    let Some(d) = parts.get(&rels_path(part)).and_then(|b| xml::parse(b).ok()) else {
        return vec![];
    };
    d.root
        .els()
        .map(|r| {
            let t = r.get("Target").unwrap_or("");
            let target = if r.get("TargetMode") == Some("External") {
                t.to_string()
            } else {
                resolve_target(part, t)
            };
            (
                r.get("Id").unwrap_or("").to_string(),
                r.get("Type")
                    .unwrap_or("")
                    .rsplit('/')
                    .next()
                    .unwrap_or("")
                    .to_string(),
                target,
            )
        })
        .collect()
}

fn main_part(parts: &Parts) -> String {
    rels(parts, "")
        .into_iter()
        .find(|r| r.1 == "officeDocument")
        .map(|r| r.2.trim_start_matches('/').to_string())
        .unwrap_or_else(|| "word/document.xml".into())
}

fn canon(b: &[u8]) -> Option<String> {
    xml::parse(b).ok().map(|d| xml::canonical(&d))
}

/// A body block canonicalised inside a copy of the root `holder` (namespaces).
fn canon_block(holder: &El, e: &El) -> String {
    let mut h = holder.clone();
    h.children.push(Node::El(e.clone()));
    xml::canonical(&xml::Doc {
        decl: None,
        root: h,
    })
}

type SplitBody<'a> = (Vec<&'a El>, String, El);

/// Body element children, the document without its body (canonicalised), and the empty
/// root (for canonicalising a block, [`same_block`]).
fn split_body(d: &xml::Doc) -> Option<SplitBody<'_>> {
    let mut holder = El::new(&d.root.name);
    holder.attrs = d.root.attrs.clone();
    let blocks = d.root.child("body")?.els().collect();
    let mut rest = holder.clone();
    let mut emptied = false;
    for n in &d.root.children {
        rest.children.push(match n {
            Node::El(e) if !emptied && e.local() == "body" => {
                emptied = true;
                let mut b = El::new(&e.name);
                b.attrs = e.attrs.clone();
                Node::El(b)
            }
            other => other.clone(),
        });
    }
    let rest = xml::Doc {
        decl: d.decl.clone(),
        root: rest,
    };
    Some((blocks, xml::canonical(&rest), holder))
}

/// Issues of the output that the original did not have. The original's issues are worked
/// out only when the output has any: with none, nothing is new either way.
fn new_issues(out: Vec<String>, orig: impl FnOnce() -> Vec<String>) -> Vec<String> {
    if out.is_empty() {
        return out;
    }
    let before = orig();
    out.into_iter().filter(|i| !before.contains(i)).collect()
}

/// The same tree: name, attributes in order and children (canonicalising it inside the same
/// holder gives the same text).
fn same_el(a: &El, b: &El) -> bool {
    a.name == b.name
        && a.attrs == b.attrs
        && a.children.len() == b.children.len()
        && a.children
            .iter()
            .zip(&b.children)
            .all(|(x, y)| match (x, y) {
                (Node::El(x), Node::El(y)) => same_el(x, y),
                (Node::Text(x), Node::Text(y)) | (Node::Raw(x), Node::Raw(y)) => x == y,
                _ => false,
            })
}

/// Whether body block `a` (inside root `ha`) and `b` (inside `hb`) are canonical-equal. An
/// identical tree under an identical root is, without canonicalising it (office-perf: a
/// one-paragraph edit of a long document canonicalised every block of both versions).
fn same_block(ha: &El, a: &El, hb: &El, b: &El) -> bool {
    (ha.name == hb.name && ha.attrs == hb.attrs && same_el(a, b))
        || canon_block(ha, a) == canon_block(hb, b)
}

const PAGE_SETUP: [&str; 3] = ["pgSz", "pgMar", "sectPrChange"];

/// A block without the page setup of its section properties (`set_page` may change it).
fn without_page_setup(e: &El) -> El {
    let mut c = e.clone();
    let sect = if c.local() == "sectPr" {
        Some(&mut c)
    } else {
        c.child_mut("pPr").and_then(|p| p.child_mut("sectPr"))
    };
    if let Some(s) = sect {
        s.children
            .retain(|n| !matches!(n, Node::El(e) if PAGE_SETUP.contains(&e.local())));
    }
    c
}

fn sect_of(e: &El) -> Option<&El> {
    if e.local() == "sectPr" {
        Some(e)
    } else {
        e.child("pPr").and_then(|p| p.child("sectPr"))
    }
}

/// Section properties without header/footer references (and the first-page switch).
fn sect_core(s: &El, drop_title: bool) -> String {
    let mut c = s.clone();
    c.children.retain(|n| !matches!(n, Node::El(e) if matches!(e.local(), "headerReference" | "footerReference") || (drop_title && e.local() == "titlePg")));
    model_doc::props(Some(&c))
}

fn hf_refs(s: &El) -> BTreeSet<(String, String, String)> {
    s.els()
        .filter(|e| matches!(e.local(), "headerReference" | "footerReference"))
        .map(|e| {
            let ty = e
                .attrs
                .iter()
                .find(|(k, _)| xml::local(k) == "type")
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| "default".into());
            (
                e.local().to_string(),
                ty,
                super::opc::rid_attr(e).unwrap_or_default(),
            )
        })
        .collect()
}

fn settings_core(b: &[u8]) -> Option<String> {
    let mut d = xml::parse(b).ok()?;
    d.root
        .children
        .retain(|n| !matches!(n, Node::El(e) if e.local() == "updateFields"));
    Some(xml::canonical(&d))
}

type ParaKey = (String, String, String, Vec<(String, String)>, Vec<String>);

fn para_key(p: &Para) -> ParaKey {
    (
        p.style.clone(),
        p.ppr.clone(),
        p.text.clone(),
        p.runs.clone(),
        p.fields.clone(),
    )
}

fn block_key(b: &Block) -> String {
    match b {
        Block::P(p) => format!("{:?}", para_key(p)),
        Block::Table { tblpr, rows } => {
            let r: Vec<Vec<(String, Vec<ParaKey>)>> = rows
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|c| (c.0.clone(), c.1.iter().map(para_key).collect()))
                        .collect()
                })
                .collect();
            format!("table {tblpr} {r:?}")
        }
        Block::Other(o) => o.clone(),
    }
}

/// "Accept all" of the tracked output must read like the untracked output.
fn accept_all_matches(tracked: &Parts, untracked: &Parts, p: &mut Vec<String>) {
    let (a, b) = (
        model_doc::load_docx(&revisions::accept_all(tracked)),
        model_doc::load_docx(&revisions::accept_all(untracked)),
    );
    let (Ok(a), Ok(b)) = (a, b) else {
        p.push("tracked changes: the accepted document does not load".into());
        return;
    };
    let (ka, kb): (Vec<String>, Vec<String>) = (
        a.blocks.iter().map(block_key).collect(),
        b.blocks.iter().map(block_key).collect(),
    );
    if ka != kb {
        let at = ka
            .iter()
            .zip(&kb)
            .position(|(x, y)| x != y)
            .unwrap_or(ka.len().min(kb.len()));
        p.push(format!("tracked changes: accepting all does not give the requested result (first difference at block {})", at + 1));
    }
    let hf = |m: &model_doc::DocxModel| {
        let mut v: Vec<(String, Vec<ParaKey>)> =
            m.hf.iter()
                .map(|(k, ps)| (k.clone(), ps.iter().map(para_key).collect()))
                .collect();
        v.sort();
        v
    };
    if hf(&a) != hf(&b) {
        p.push("tracked changes: accepting all does not give the requested headers/footers".into());
    }
}

fn authors(parts: &Parts) -> BTreeMap<String, usize> {
    let mut m = BTreeMap::new();
    for mk in revisions::marks(parts) {
        *m.entry(mk.author).or_insert(0) += 1;
    }
    m
}

/// Checks an edited document against the original and the batch's declared `scope` (see the
/// module docs for the rules). `untracked` is the same batch applied without tracked changes
/// ([`crate::edit_docx::DocEdited::untracked`]); when given, the tracked output's "accept
/// all" must equal it. Write the output only when the report is `ok`.
pub fn verify_docx_edit(
    orig_bytes: &[u8],
    out_bytes: &[u8],
    scope: &DocScope,
    untracked: Option<&[u8]>,
) -> GateReport {
    let mut r = GateReport::default();
    let (orig, out) = match (read_all(orig_bytes), read_all(out_bytes)) {
        (Ok(o), Ok(a)) => (o, a),
        (Err(e), _) => {
            r.problems
                .push(format!("original is not a zip package: {e}"));
            return r;
        }
        (_, Err(e)) => {
            r.problems.push(format!("output is not a zip package: {e}"));
            return r;
        }
    };
    // Byte comparison only: every changed part is checked below.
    r.parts_total = orig.len();
    r.parts_identical = orig.iter().filter(|(k, v)| out.get(*k) == Some(*v)).count();
    r.parts_changed = orig
        .iter()
        .filter(|(k, v)| out.get(*k).is_some_and(|o| o != *v))
        .map(|(k, _)| k.clone())
        .collect();
    r.parts_added = out
        .keys()
        .filter(|k| !orig.contains_key(*k))
        .cloned()
        .collect();
    r.parts_removed = orig
        .keys()
        .filter(|k| !out.contains_key(*k))
        .cloned()
        .collect();
    let p = &mut r.problems;

    for name in r.parts_changed.iter().chain(&r.parts_added) {
        if crate::verifier::wellformed::is_xml_part(name) {
            if let Err(e) = crate::verifier::wellformed::check_written(name, &out[name], &orig) {
                p.push(format!("package: ill-formed XML in {name}: {e}"));
            }
        }
    }
    // The main document, the largest part, is parsed once per side and shared by the checks.
    let main = main_part(&orig);
    let parse_main = |parts: &Parts| parts.get(&main).and_then(|b| xml::parse(b).ok());
    let (doc_o, doc_a) = std::thread::scope(|s| {
        let o = s.spawn(|| parse_main(&orig));
        let a = parse_main(&out);
        (o.join().unwrap_or(None), a)
    });
    // The integrity checks read `word/document.xml` by name.
    let is_word = main == "word/document.xml";
    let (word_o, word_a) = (
        doc_o.as_ref().filter(|_| is_word),
        doc_a.as_ref().filter(|_| is_word),
    );
    p.extend(
        new_issues(checks::structure_issues(&out), || {
            checks::structure_issues(&orig)
        })
        .into_iter()
        .map(|i| format!("package: {i}")),
    );
    let loaded = match word_a {
        Some(d) => model_doc::load_docx_parsed(&out, d),
        None => model_doc::load_docx(&out),
    };
    if let Err(e) = loaded {
        p.push(format!("the edited document does not open: {e}"));
    }
    p.extend(
        new_issues(integrity::docx_issues_parsed(&out, word_a), || {
            integrity::docx_issues_parsed(&orig, word_o)
        })
        .into_iter()
        .map(|i| format!("integrity: {i}")),
    );
    p.extend(
        new_issues(integrity::orphan_parts(&out), || {
            integrity::orphan_parts(&orig)
        })
        .into_iter()
        .map(|o| format!("orphan part left in the package: {o}")),
    );

    // Which parts may change at all.
    let settings = rels(&orig, &main)
        .into_iter()
        .find(|x| x.1 == "settings")
        .map(|x| x.2);
    let mut allowed: BTreeSet<String> = [main.clone()].into();
    allowed.extend(scope.stories.iter().cloned());
    if !scope.new_parts.is_empty() || !scope.rel_targets.is_empty() {
        allowed.insert(rels_path(&main));
        allowed.insert("[Content_Types].xml".into());
    }
    if scope.converted_template {
        allowed.insert("[Content_Types].xml".into());
    }
    if !scope.lists.nums.is_empty() {
        lists::check(&orig, &out, &main, scope, p);
        allowed.insert(scope.lists.part.clone());
    }
    for k in &r.parts_changed {
        if Some(k) == settings.as_ref() && scope.update_fields {
            if settings_core(&orig[k]) != settings_core(&out[k]) {
                p.push(format!(
                    "outside the requested change: {k} changed beyond the field refresh"
                ));
            }
            continue;
        }
        if !allowed.contains(k) && canon(&orig[k]) != canon(&out[k]) {
            p.push(format!("outside the requested change: part {k} changed"));
        }
    }
    for k in &r.parts_removed {
        p.push(format!("outside the requested change: part {k} removed"));
    }
    for k in &r.parts_added {
        if !scope.new_parts.contains(k) {
            p.push(format!("outside the requested change: part {k} added"));
        }
    }
    // The main document's relationships may only gain the new header/footer parts, pictures
    // and links of the new content.
    let (ro, ra) = (rels(&orig, &main), rels(&out, &main));
    for x in &ro {
        if !ra.contains(x) {
            p.push(format!(
                "outside the requested change: relationship {} of the document changed",
                x.0
            ));
        }
    }
    for x in ra.iter().filter(|x| !ro.contains(x)) {
        if !scope.new_parts.contains(&x.2) && !scope.rel_targets.contains(&x.2) {
            p.push(format!(
                "outside the requested change: relationship {} → {} added",
                x.0, x.2
            ));
        }
    }

    // Body blocks: undeclared ones unchanged and in order; section properties kept.
    match (
        doc_o.as_ref().and_then(split_body),
        doc_a.as_ref().and_then(split_body),
    ) {
        (Some((bo, resto, ho)), Some((ba, resta, ha))) => {
            if resto != resta {
                p.push(
                    "outside the requested change: document properties outside the body changed"
                        .into(),
                );
            }
            if scope.body_map.len() != ba.len() {
                p.push(format!(
                    "the edit declared {} body blocks but the output has {}",
                    scope.body_map.len(),
                    ba.len()
                ));
            } else {
                let mut last: Option<usize> = None;
                let mut seen = BTreeSet::new();
                for (k, origin) in scope.body_map.iter().enumerate() {
                    let Some(o) = *origin else { continue };
                    if last.is_some_and(|l| o <= l) || o >= bo.len() {
                        p.push(format!("block {}: blocks were reordered", k + 1));
                    }
                    last = Some(o);
                    seen.insert(o);
                    let page = scope.page_setup.contains(&o);
                    let same = match bo.get(o) {
                        None => false,
                        Some(x) if page => {
                            canon_block(&ho, &without_page_setup(x))
                                == canon_block(&ha, &without_page_setup(ba[k]))
                        }
                        Some(x) => same_block(&ho, x, &ha, ba[k]),
                    };
                    if !scope.changed.contains(&o) && !same {
                        p.push(format!(
                            "outside the requested change: block {} changed",
                            o + 1
                        ));
                    }
                    if let (Some(so), Some(sa)) =
                        (bo.get(o).copied().and_then(sect_of), sect_of(ba[k]))
                    {
                        let hf_declared = scope.new_parts.iter().any(|n| {
                            !n.starts_with("word/media/")
                                && !n.starts_with("word/numbering")
                                && !n.starts_with("word/_rels/")
                        });
                        let (so, sa) = if page {
                            (without_page_setup(so), without_page_setup(sa))
                        } else {
                            (so.clone(), sa.clone())
                        };
                        let (so, sa) = (&so, &sa);
                        if sect_core(so, scope.title_page) != sect_core(sa, scope.title_page)
                            || (!hf_declared && hf_refs(so) != hf_refs(sa))
                        {
                            p.push(format!("outside the requested change: section properties of block {} changed", o + 1));
                        }
                        if !hf_refs(so).is_subset(&hf_refs(sa)) {
                            p.push(format!(
                                "block {}: a header/footer reference was removed",
                                o + 1
                            ));
                        }
                        for (_, _, rid) in hf_refs(sa) {
                            if !ra.iter().any(|x| x.0 == rid && out.contains_key(&x.2)) {
                                p.push(format!(
                                    "block {}: header/footer reference {rid} does not resolve",
                                    o + 1
                                ));
                            }
                        }
                    } else if bo.get(o).copied().and_then(sect_of).is_some() {
                        p.push(format!(
                            "outside the requested change: block {} lost its section properties",
                            o + 1
                        ));
                    }
                }
                for o in 0..bo.len() {
                    if !seen.contains(&o) && !scope.changed.contains(&o) {
                        p.push(format!(
                            "outside the requested change: block {} removed",
                            o + 1
                        ));
                    }
                }
                for (k, x) in ba.iter().enumerate() {
                    if scope.body_map[k].is_none() && sect_of(x).is_some() {
                        p.push(format!(
                            "block {}: a new block carries section properties",
                            k + 1
                        ));
                    }
                }
            }
        }
        _ => p.push("the document body is unreadable".into()),
    }

    if scope.tracked {
        let (ao, aa) = (authors(&orig), authors(&out));
        let author = scope.revision_author();
        for (who, n) in &aa {
            if who != author && *n > ao.get(who).copied().unwrap_or(0) {
                p.push(format!(
                    "tracked changes: new revisions by '{who}', expected only '{author}'"
                ));
            }
        }
        if let Some(u) = untracked.and_then(|b| read_all(b).ok()) {
            accept_all_matches(&out, &u, p);
        }
    }

    if p.len() > MAX_PROBLEMS {
        let n = p.len() - MAX_PROBLEMS;
        p.truncate(MAX_PROBLEMS);
        p.push(format!("… {n} more"));
    }
    r.ok = r.problems.is_empty();
    r
}
