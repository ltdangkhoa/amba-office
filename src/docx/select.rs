//! Locating content in the body: paragraphs by block number, anchor text, heading,
//! bookmark or content control (tag / title), inside tables and block-level controls too.

use crate::verifier::xml::{El, Node};
use serde::Deserialize;

use super::styles::Styles;
use super::text::para_text;
use super::{attr, child_val, p_style, Document};
use crate::opc::EResult;

/// An element of the body: top-level block index (element children of `w:body`) and the
/// path of child indices inside that block (empty = the block itself).
#[derive(Clone, Debug, PartialEq)]
pub struct Loc {
    pub block: usize,
    pub path: Vec<usize>,
}

/// Paragraph selector (flattened into ops). Exactly one of the fields is used, in this order.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ParaSel {
    /// Block number (1-based) from document_inspect.
    #[serde(default)]
    pub block: Option<usize>,
    /// A heading's text (exact, then case-insensitive).
    #[serde(default)]
    pub heading: Option<String>,
    /// Text the paragraph contains.
    #[serde(default)]
    pub anchor: Option<String>,
    #[serde(default)]
    pub bookmark: Option<String>,
    /// Content control tag or title.
    #[serde(default)]
    pub content_control: Option<String>,
    /// Which match (1-based) when the anchor/heading occurs more than once.
    #[serde(default)]
    pub occurrence: Option<usize>,
}

impl ParaSel {
    pub fn is_empty(&self) -> bool {
        self.block.is_none()
            && self.heading.is_none()
            && self.anchor.is_none()
            && self.bookmark.is_none()
            && self.content_control.is_none()
    }
}

const NESTED: [&str; 6] = ["tbl", "tr", "tc", "sdt", "sdtContent", "customXml"];

/// Every paragraph of the body with its location (in tables and block controls too).
pub fn paragraphs(body: &El) -> Vec<(Loc, &El)> {
    fn rec<'a>(e: &'a El, block: usize, path: &mut Vec<usize>, out: &mut Vec<(Loc, &'a El)>) {
        for (ci, n) in e.children.iter().enumerate() {
            let Node::El(c) = n else { continue };
            path.push(ci);
            if c.local() == "p" {
                out.push((
                    Loc {
                        block,
                        path: path.clone(),
                    },
                    c,
                ));
            } else if NESTED.contains(&c.local()) {
                rec(c, block, path, out);
            }
            path.pop();
        }
    }
    let mut out = vec![];
    for (bi, b) in body.els().enumerate() {
        if b.local() == "p" {
            out.push((
                Loc {
                    block: bi,
                    path: vec![],
                },
                b,
            ));
        } else if NESTED.contains(&b.local()) {
            rec(b, bi, &mut vec![], &mut out);
        }
    }
    out
}

pub fn at_loc<'a>(body: &'a El, loc: &Loc) -> Option<&'a El> {
    let mut cur = body.els().nth(loc.block)?;
    for &i in &loc.path {
        match cur.children.get(i)? {
            Node::El(c) => cur = c,
            _ => return None,
        }
    }
    Some(cur)
}

fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn clip(s: &str) -> String {
    let c: String = s.chars().take(50).collect();
    if s.chars().count() > 50 {
        format!("{c}…")
    } else {
        c
    }
}

/// Heading level of a paragraph (style outline level / "Heading N", or a direct
/// `w:outlineLvl`).
pub fn heading_level(p: &El, styles: &Styles) -> Option<u32> {
    if let Some(l) = p
        .child("pPr")
        .and_then(|x| child_val(x, "outlineLvl"))
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|l| *l < 9)
    {
        return Some(l + 1);
    }
    styles.heading_level(&p_style(p)?)
}

/// End (exclusive block index) of the section under the heading at top-level block `start`:
/// up to the next heading of the same or a higher level (a heading typed as plain text:
/// the next paragraph of its style), never past the final `w:sectPr`.
pub fn section_end(body: &El, start: usize, styles: &Styles) -> usize {
    let Some(h) = body.els().nth(start) else {
        return start;
    };
    let (level, style) = (heading_level(h, styles), p_style(h));
    let mut end = start + 1;
    for (j, b) in body.els().enumerate().skip(start + 1) {
        if b.local() == "sectPr" {
            break;
        }
        if b.local() == "p" {
            let stop = match (level, heading_level(b, styles)) {
                (Some(l), Some(m)) => m <= l,
                (None, _) => p_style(b) == style,
                _ => false,
            };
            if stop {
                break;
            }
        }
        end = j + 1;
    }
    end
}

/// Paths (child indices) of the paragraphs inside a block, in order; a paragraph block
/// gives the empty path. Paragraphs in tables, cells and block-level controls count.
pub fn paragraph_paths(block: &El) -> Vec<Vec<usize>> {
    fn rec(e: &El, path: &mut Vec<usize>, out: &mut Vec<Vec<usize>>) {
        for (ci, n) in e.children.iter().enumerate() {
            let Node::El(c) = n else { continue };
            path.push(ci);
            if c.local() == "p" {
                out.push(path.clone());
            } else if NESTED.contains(&c.local()) {
                rec(c, path, out);
            }
            path.pop();
        }
    }
    match block.local() {
        "p" => vec![vec![]],
        l if NESTED.contains(&l) => {
            let mut out = vec![];
            rec(block, &mut vec![], &mut out);
            out
        }
        _ => vec![],
    }
}

fn pick(hits: Vec<(Loc, String)>, occurrence: Option<usize>, what: &str) -> EResult<Loc> {
    match (occurrence, hits.len()) {
        (_, 0) => Err(format!("no paragraph {what}")),
        (Some(n), len) if n >= 1 && n <= len => Ok(hits[n - 1].0.clone()),
        (Some(n), len) => Err(format!(
            "occurrence {n} of the paragraph {what} does not exist (found {len})"
        )),
        (None, 1) => Ok(hits[0].0.clone()),
        (None, len) => Err(format!(
            "{len} paragraphs {what} (blocks {}); give 'occurrence' or a more specific anchor",
            hits.iter()
                .take(6)
                .map(|(l, t)| format!("{} '{}'", l.block + 1, clip(t)))
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// Resolves a selector to a paragraph (or, with `block`, to any block; with
/// `content_control`, to the `w:sdt` element).
pub fn find(doc: &mut Document, sel: &ParaSel) -> EResult<Loc> {
    let styles = doc.styles()?.clone();
    let body = doc.body()?;
    if let Some(n) = sel.block {
        let count = body.els().filter(|e| e.local() != "sectPr").count();
        if n == 0 || n > count {
            return Err(format!(
                "block {n} does not exist (the body has {count} blocks)"
            ));
        }
        return Ok(Loc {
            block: n - 1,
            path: vec![],
        });
    }
    let paras = paragraphs(body);
    if let Some(h) = &sel.heading {
        let heads: Vec<(Loc, String)> = paras
            .iter()
            .filter(|(_, p)| heading_level(p, &styles).is_some())
            .map(|(l, p)| (l.clone(), para_text(p).trim().to_string()))
            .collect();
        let mut hits: Vec<(Loc, String)> = heads
            .iter()
            .filter(|(_, t)| t == h.trim())
            .cloned()
            .collect();
        if hits.is_empty() {
            hits = heads
                .iter()
                .filter(|(_, t)| norm(t) == norm(h))
                .cloned()
                .collect();
        }
        if hits.is_empty() {
            // Headings typed as bold Normal text: the paragraph whose whole text is the heading.
            hits = paras
                .iter()
                .map(|(l, p)| (l.clone(), para_text(p)))
                .filter(|(_, t)| norm(t) == norm(h))
                .collect();
        }
        if hits.is_empty() {
            let list: Vec<String> = heads
                .iter()
                .take(20)
                .map(|(_, t)| format!("'{}'", clip(t)))
                .collect();
            return Err(format!(
                "no heading '{h}' (headings: {})",
                if list.is_empty() {
                    "none".into()
                } else {
                    list.join(", ")
                }
            ));
        }
        return pick(hits, sel.occurrence, &format!("with heading '{h}'"));
    }
    if let Some(a) = &sel.anchor {
        let texts: Vec<(Loc, String)> = paras
            .iter()
            .map(|(l, p)| (l.clone(), para_text(p)))
            .collect();
        let mut hits: Vec<(Loc, String)> = texts
            .iter()
            .filter(|(_, t)| t.contains(a.as_str()))
            .cloned()
            .collect();
        if hits.is_empty() {
            hits = texts
                .iter()
                .filter(|(_, t)| norm(t).contains(&norm(a)))
                .cloned()
                .collect();
        }
        return pick(hits, sel.occurrence, &format!("containing '{a}'"));
    }
    if let Some(b) = &sel.bookmark {
        let hits: Vec<(Loc, String)> = paras
            .iter()
            .filter(|(_, p)| {
                p.find_all("bookmarkStart")
                    .iter()
                    .any(|s| attr(s, "name") == Some(b.as_str()))
            })
            .map(|(l, p)| (l.clone(), para_text(p)))
            .collect();
        if hits.is_empty() {
            let mut names = vec![];
            body.walk(&mut |e| {
                if e.local() == "bookmarkStart" {
                    if let Some(n) = attr(e, "name").filter(|n| !n.starts_with('_')) {
                        names.push(n.to_string());
                    }
                }
            });
            return Err(format!(
                "no bookmark '{b}' (bookmarks: {})",
                if names.is_empty() {
                    "none".into()
                } else {
                    names.join(", ")
                }
            ));
        }
        return Ok(hits[0].0.clone());
    }
    if let Some(c) = &sel.content_control {
        let all = controls(body);
        let hits: Vec<&(Loc, String, String, bool)> = all
            .iter()
            .filter(|(_, tag, alias, _)| tag == c || alias == c)
            .collect();
        return match (sel.occurrence, hits.len()) {
            (_, 0) => Err(format!(
                "no content control '{c}' (controls: {})",
                if all.is_empty() {
                    "none".into()
                } else {
                    all.iter()
                        .map(|x| format!("'{}'", if x.1.is_empty() { &x.2 } else { &x.1 }))
                        .collect::<Vec<_>>()
                        .join(", ")
                }
            )),
            (Some(n), len) if n >= 1 && n <= len => Ok(hits[n - 1].0.clone()),
            (None, _) => Ok(hits[0].0.clone()),
            (Some(n), len) => Err(format!(
                "occurrence {n} of content control '{c}' does not exist (found {len})"
            )),
        };
    }
    Err("give one of block, heading, anchor, bookmark or content_control".into())
}

/// Content controls (`w:sdt`) of the body: location, tag, title (alias), block-level (its
/// content is paragraphs or tables rather than runs).
pub fn controls(body: &El) -> Vec<(Loc, String, String, bool)> {
    fn entry(c: &El, loc: Loc) -> (Loc, String, String, bool) {
        let pr = c.child("sdtPr");
        let block_level = c
            .child("sdtContent")
            .is_some_and(|x| x.els().any(|e| matches!(e.local(), "p" | "tbl" | "sdt")));
        (
            loc,
            pr.and_then(|p| child_val(p, "tag")).unwrap_or_default(),
            pr.and_then(|p| child_val(p, "alias")).unwrap_or_default(),
            block_level,
        )
    }
    fn rec(
        e: &El,
        block: usize,
        path: &mut Vec<usize>,
        out: &mut Vec<(Loc, String, String, bool)>,
    ) {
        for (ci, n) in e.children.iter().enumerate() {
            let Node::El(c) = n else { continue };
            path.push(ci);
            if c.local() == "sdt" {
                out.push(entry(
                    c,
                    Loc {
                        block,
                        path: path.clone(),
                    },
                ));
            }
            rec(c, block, path, out);
            path.pop();
        }
    }
    let mut out = vec![];
    for (bi, b) in body.els().enumerate() {
        if b.local() == "sdt" {
            out.push(entry(
                b,
                Loc {
                    block: bi,
                    path: vec![],
                },
            ));
        }
        rec(b, bi, &mut vec![], &mut out);
    }
    out
}
