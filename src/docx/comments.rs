//! Comments of a Word file (W2 "Comments", WCM1): reading `word/comments.xml` with the threads
//! and the done state of `word/commentsExtended.xml` (Word 2013's `w15:commentEx`: a reply
//! names its parent by the parent's last paragraph id, `w15:paraIdParent`), and the parts'
//! names, content types and relationships the owner's comment writes ([`super::owner_comment`])
//! create as Word does.

use crate::verifier::xml::El;
use serde::Serialize;

use super::attr;
use crate::opc::{EResult, Parts};

pub const CT_COMMENTS: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml";
pub const CT_COMMENTS_EX: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.commentsExtended+xml";
pub const RT_COMMENTS_EX: &str =
    "http://schemas.microsoft.com/office/2011/relationships/commentsExtended";
pub const NS_W14: &str = "http://schemas.microsoft.com/office/word/2010/wordml";
pub const NS_W15: &str = "http://schemas.microsoft.com/office/word/2012/wordml";
pub const NS_W16CID: &str = "http://schemas.microsoft.com/office/word/2016/wordml/cid";
pub const NS_MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";

/// One comment as the margin shows it.
#[derive(Clone, Debug, PartialEq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentInfo {
    /// `w:id`: what the body's range markers and the owner's actions address.
    pub id: String,
    pub author: String,
    pub initials: String,
    /// `w:date` as written, if any.
    pub date: Option<String>,
    /// The comment's paragraphs joined by line breaks.
    pub text: String,
    /// The comment this one replies to (`w:id`), from `commentsExtended.xml`.
    pub parent: Option<String>,
    /// Resolved (`w15:done="1"`; a reply follows its thread).
    pub done: bool,
}

/// The main part's related part of relationship kind `kind`, when it exists.
pub(crate) fn related(parts: &mut Parts, main: &str, kind: &str) -> EResult<Option<String>> {
    Ok(parts
        .rels_of(main)?
        .into_iter()
        .find(|r| r.kind == kind && !r.external)
        .map(|r| r.target)
        .filter(|p| parts.has_part(p)))
}

/// The comment's paragraph id (`w14:paraId` of its last paragraph): what threads address.
pub(crate) fn para_id(c: &El) -> Option<String> {
    c.els()
        .filter(|p| p.local() == "p")
        .last()
        .and_then(|p| attr(p, "paraId"))
        .map(str::to_string)
}

/// The text of a comment: its paragraphs, tabs and breaks.
pub(crate) fn comment_text(c: &El) -> String {
    fn walk(e: &El, out: &mut String) {
        for k in e.els() {
            match k.local() {
                "t" => out.push_str(&k.text()),
                "tab" => out.push('\t'),
                "br" | "cr" => out.push('\n'),
                "delText" | "instrText" => {}
                _ => walk(k, out),
            }
        }
    }
    let mut paras = Vec::new();
    for p in c.els().filter(|p| p.local() == "p") {
        let mut s = String::new();
        walk(p, &mut s);
        paras.push(s);
    }
    paras.join("\n")
}

/// Initials of an author name (Word's default: the first letter of each word).
pub fn initials_of(author: &str) -> String {
    author
        .split_whitespace()
        .filter_map(|w| w.chars().next())
        .flat_map(char::to_uppercase)
        .take(3)
        .collect()
}

/// Thread and done state by paragraph id: `(paraId, paraIdParent, done)`.
fn extended(root: &El) -> Vec<(String, Option<String>, bool)> {
    root.els()
        .filter(|e| e.local() == "commentEx")
        .filter_map(|e| {
            let id = attr(e, "paraId")?.to_string();
            let parent = attr(e, "paraIdParent").map(str::to_string);
            let done = matches!(attr(e, "done"), Some("1" | "true"));
            Some((id, parent, done))
        })
        .collect()
}

/// The comments of the document's main part `main`, in the order of `comments.xml`.
pub fn read_comments(parts: &mut Parts, main: &str) -> EResult<Vec<CommentInfo>> {
    let Some(part) = related(parts, main, "comments")? else {
        return Ok(Vec::new());
    };
    let root = parts.doc(&part)?.root.clone();
    let ex = match related(parts, main, "commentsExtended")? {
        Some(p) => extended(&parts.doc(&p)?.root),
        None => Vec::new(),
    };
    let mut out = Vec::new();
    let mut pids = Vec::new();
    for c in root.els().filter(|e| e.local() == "comment") {
        let Some(id) = attr(c, "id") else { continue };
        let author = attr(c, "author").unwrap_or_default().to_string();
        let initials = attr(c, "initials")
            .map(str::to_string)
            .unwrap_or_else(|| initials_of(&author));
        pids.push(para_id(c));
        out.push(CommentInfo {
            id: id.to_string(),
            author,
            initials,
            date: attr(c, "date").map(str::to_string),
            text: comment_text(c),
            parent: None,
            done: false,
        });
    }
    let by_pid = |pid: &str| pids.iter().position(|p| p.as_deref() == Some(pid));
    for i in 0..out.len() {
        let Some(pid) = pids[i].clone() else { continue };
        if let Some((_, parent, done)) = ex.iter().find(|x| x.0 == pid) {
            out[i].done = *done;
            out[i].parent = parent
                .as_deref()
                .and_then(by_pid)
                .filter(|&k| k != i)
                .map(|k| out[k].id.clone());
        }
    }
    // A reply is done when its thread is.
    for i in 0..out.len() {
        if let Some(p) = out[i].parent.clone() {
            if out.iter().any(|c| c.id == p && c.done) {
                out[i].done = true;
            }
        }
    }
    Ok(out)
}
