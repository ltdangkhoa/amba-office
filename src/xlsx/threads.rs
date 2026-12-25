//! Threaded comments: a cell note with replies, saved the way Excel 365 saves its comments.
//!
//! - `xl/threadedComments/threadedComment{n}.xml` (related from the sheet) holds the thread:
//!   the first `<threadedComment ref dT personId id>` and its replies (`parentId` = the first
//!   comment's `id`); `done="1"` on the first comment marks the thread resolved.
//! - `xl/persons/person.xml` (related from the workbook) lists the authors by display name.
//! - The cell keeps a legacy note too, authored `tc={id}`, whose text is the whole thread in
//!   plain text: older readers show it, and newer Excel ties it to the thread by that author.
//!
//! A reply to a cell that has only a legacy note turns the note into the first comment of a
//! thread (same author and text). [`Workbook::read_threads`] lists a sheet's threads.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::notes::MAX_NOTE_CHARS;
use super::ops::Op;
use super::scope::{EditScope, Obj};
use super::{cell_name, parse_range, EResult, Workbook, NS_MAIN, WORKBOOK};
use crate::opc::relative_target;
use crate::verifier::xml::{El, Node};

/// Namespace of threaded comments and persons.
pub const NS_THREADED: &str =
    "http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments";
pub(crate) const CT_THREADED: &str = "application/vnd.ms-excel.threadedcomments+xml";
pub(crate) const CT_PERSON: &str = "application/vnd.ms-excel.person+xml";
pub(crate) const RT_THREADED: &str =
    "http://schemas.microsoft.com/office/2017/10/relationships/threadedComment";
pub(crate) const RT_PERSON: &str =
    "http://schemas.microsoft.com/office/2017/10/relationships/person";
/// Author prefix of the legacy note that stands for a thread.
pub const THREAD_AUTHOR_PREFIX: &str = "tc=";

/// Op body of `reply_comment`: adds `text` to the thread on `cell`. A cell with a legacy note
/// gets a thread that starts with that note; a cell without a note gets a new thread.
#[derive(Debug, Clone, Deserialize)]
pub struct ReplyComment {
    /// Target sheet.
    pub sheet: String,
    /// A1 address of the cell.
    pub cell: String,
    /// The reply text.
    pub text: String,
    /// Display name of the author (default `AMBA`).
    #[serde(default)]
    pub author: Option<String>,
    /// Time stamp `YYYY-MM-DDTHH:MM:SS` (default: now, UTC).
    #[serde(default)]
    pub at: Option<String>,
}

/// Op body of `resolve_comment`: marks the thread on `cell` resolved, or open again.
#[derive(Debug, Clone, Deserialize)]
pub struct ResolveComment {
    /// Target sheet.
    pub sheet: String,
    /// A1 address of the cell.
    pub cell: String,
    /// `true` resolves (default), `false` opens the thread again.
    #[serde(default = "resolved")]
    pub done: bool,
}

fn resolved() -> bool {
    true
}

/// One comment of a thread.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ThreadEntry {
    /// Display name of the author.
    pub author: String,
    /// The text.
    pub text: String,
    /// Time stamp as written (`dT`), if any.
    pub at: Option<String>,
}

/// The thread on one cell, 0-based: the first comment, then the replies in order.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct CommentThread {
    /// Row, 0-based.
    pub row: u32,
    /// Column, 0-based.
    pub col: u32,
    /// The thread is resolved.
    pub done: bool,
    /// The first comment and the replies.
    pub entries: Vec<ThreadEntry>,
}

fn guid(seed: &str) -> String {
    let h = Sha256::digest(seed.as_bytes());
    let x: String = h.iter().take(16).map(|b| format!("{b:02X}")).collect();
    format!(
        "{{{}-{}-{}-{}-{}}}",
        &x[0..8],
        &x[8..12],
        &x[12..16],
        &x[16..20],
        &x[20..32]
    )
}

fn now() -> String {
    // Excel writes hundredths (`…T10:11:12.34`); chrono has no `%.2f`.
    let mut s = chrono::Utc::now()
        .format("%Y-%m-%dT%H:%M:%S%.3f")
        .to_string();
    s.pop();
    s
}

fn cell_of(reff: &str) -> Option<(u32, u32)> {
    parse_range(reff).ok().map(|(a, _)| (a.row, a.col))
}

fn check_text(text: &str) -> EResult<()> {
    if crate::xml_chars::clean(text).trim().is_empty() {
        return Err("the reply is empty".into());
    }
    if text.chars().count() > MAX_NOTE_CHARS {
        return Err(format!(
            "the reply is longer than {MAX_NOTE_CHARS} characters"
        ));
    }
    Ok(())
}

/// The legacy-note text that stands for a thread.
fn fallback_text(entries: &[ThreadEntry]) -> String {
    let mut s =
        String::from("[Threaded comment]\n\nA newer Excel shows this comment with its replies.\n");
    for (i, e) in entries.iter().enumerate() {
        let label = if i == 0 { "Comment" } else { "Reply" };
        let body = e.text.replace('\n', "\n    ");
        s.push_str(&format!("\n{label} ({}):\n    {body}", e.author));
    }
    s.chars().take(MAX_NOTE_CHARS).collect()
}

impl Workbook {
    /// The threaded-comments part of worksheet `part`, if any.
    pub(crate) fn thread_part(&mut self, part: &str) -> EResult<Option<String>> {
        Ok(self
            .rels_of(part)?
            .into_iter()
            .find(|r| r.kind == "threadedComment" && !r.external)
            .map(|r| r.target))
    }

    fn persons_part(&mut self, create: bool) -> EResult<Option<String>> {
        if let Some(p) = self
            .rels_of(WORKBOOK)?
            .into_iter()
            .find(|r| r.kind == "person" && !r.external)
        {
            return Ok(Some(p.target));
        }
        if !create {
            return Ok(None);
        }
        let pp = "xl/persons/person.xml".to_string();
        let root = El::new("personList")
            .with_attr("xmlns", NS_THREADED)
            .with_attr("xmlns:x", NS_MAIN);
        self.put_new(&pp, root);
        self.add_content_type(&pp, CT_PERSON)?;
        self.add_rel_typed(WORKBOOK, RT_PERSON, &relative_target(WORKBOOK, &pp))?;
        Ok(Some(pp))
    }

    /// The persons part as written (`None` when the workbook has none).
    #[cfg_attr(not(feature = "legacy"), allow(dead_code))]
    pub(crate) fn persons_raw(&mut self) -> EResult<Option<Vec<u8>>> {
        match self.persons_part(false)? {
            Some(pp) => self.read_raw(&pp).map(Some),
            None => Ok(None),
        }
    }

    /// The threaded-comments part of worksheet `part` as written, if any.
    #[cfg_attr(not(feature = "legacy"), allow(dead_code))]
    pub(crate) fn thread_raw(&mut self, part: &str) -> EResult<Option<Vec<u8>>> {
        match self.thread_part(part)? {
            Some(tp) => self.read_raw(&tp).map(Some),
            None => Ok(None),
        }
    }

    /// Takes a threaded-comments part (`raw`, read from another package of the same
    /// workbook) as the thread part of worksheet `part`, which has none yet.
    #[cfg_attr(not(feature = "legacy"), allow(dead_code))]
    pub(crate) fn carry_thread_part(&mut self, part: &str, raw: &[u8]) -> EResult<()> {
        let doc = crate::verifier::xml::parse(raw).map_err(|e| format!("threads: {e}"))?;
        if doc.root.local() != "ThreadedComments" || self.thread_part(part)?.is_some() {
            return Err("threads: not a threaded comments part".into());
        }
        let (_, tp) = self.next_part("xl/threadedComments/threadedComment", ".xml");
        self.put_doc(&tp, doc);
        self.add_content_type(&tp, CT_THREADED)?;
        self.add_rel_typed(part, RT_THREADED, &relative_target(part, &tp))?;
        Ok(())
    }

    /// Takes a persons part (`raw`) as the workbook's, which has none yet.
    #[cfg_attr(not(feature = "legacy"), allow(dead_code))]
    pub(crate) fn carry_persons(&mut self, raw: &[u8]) -> EResult<()> {
        let doc = crate::verifier::xml::parse(raw).map_err(|e| format!("persons: {e}"))?;
        if doc.root.local() != "personList" || self.persons_part(false)?.is_some() {
            return Err("persons: not a person list".into());
        }
        let pp = "xl/persons/person.xml".to_string();
        self.put_doc(&pp, doc);
        self.add_content_type(&pp, CT_PERSON)?;
        self.add_rel_typed(WORKBOOK, RT_PERSON, &relative_target(WORKBOOK, &pp))?;
        Ok(())
    }

    /// Display names of the persons by id.
    fn persons(&mut self) -> EResult<Vec<(String, String)>> {
        let Some(pp) = self.persons_part(false)? else {
            return Ok(vec![]);
        };
        Ok(self
            .doc(&pp)?
            .root
            .els()
            .filter(|p| p.local() == "person")
            .map(|p| {
                let id = p.get("id").unwrap_or("").to_string();
                (id, p.get("displayName").unwrap_or("").to_string())
            })
            .collect())
    }

    fn person_id(&mut self, name: &str) -> EResult<String> {
        let pp = self.persons_part(true)?.expect("created");
        let d = self.doc(&pp)?;
        if let Some(p) = d
            .root
            .els()
            .find(|p| p.local() == "person" && p.get("displayName") == Some(name))
        {
            return Ok(p.get("id").unwrap_or("").to_string());
        }
        let id = guid(&format!("person:{name}"));
        d.root.children.push(Node::El(
            El::new("person")
                .with_attr("displayName", name)
                .with_attr("id", &id)
                .with_attr("userId", name)
                .with_attr("providerId", "None"),
        ));
        self.touch(&pp);
        Ok(id)
    }

    fn ensure_thread_part(&mut self, part: &str) -> EResult<String> {
        if let Some(tp) = self.thread_part(part)? {
            return Ok(tp);
        }
        let (_, tp) = self.next_part("xl/threadedComments/threadedComment", ".xml");
        let root = El::new("ThreadedComments")
            .with_attr("xmlns", NS_THREADED)
            .with_attr("xmlns:x", NS_MAIN);
        self.put_new(&tp, root);
        self.add_content_type(&tp, CT_THREADED)?;
        self.add_rel_typed(part, RT_THREADED, &relative_target(part, &tp))?;
        Ok(tp)
    }

    /// The threads of worksheet `part`, in the order of their first comments.
    pub fn read_threads(&mut self, part: &str) -> EResult<Vec<CommentThread>> {
        let Some(tp) = self.thread_part(part)? else {
            return Ok(vec![]);
        };
        let persons = self.persons()?;
        let name = |id: &str| {
            persons
                .iter()
                .find(|(p, _)| p == id)
                .map(|(_, n)| n.clone())
                .unwrap_or_default()
        };
        let d = self.doc(&tp)?;
        let mut out: Vec<(String, CommentThread)> = Vec::new();
        let items: Vec<&El> = d
            .root
            .els()
            .filter(|e| e.local() == "threadedComment")
            .collect();
        for e in &items {
            let Some((row, col)) = e.get("ref").and_then(cell_of) else {
                continue;
            };
            let entry = ThreadEntry {
                author: name(e.get("personId").unwrap_or("")),
                text: e.child("text").map(El::text).unwrap_or_default(),
                at: e.get("dT").map(String::from),
            };
            match e.get("parentId") {
                None => out.push((
                    e.get("id").unwrap_or("").to_string(),
                    CommentThread {
                        row,
                        col,
                        done: e.get("done") == Some("1"),
                        entries: vec![entry],
                    },
                )),
                Some(parent) => {
                    if let Some((_, t)) = out.iter_mut().find(|(id, _)| id == parent) {
                        t.entries.push(entry);
                    }
                }
            }
        }
        Ok(out.into_iter().map(|(_, t)| t).collect())
    }

    /// The id of the first comment of the thread on (`row`, `col`), if any.
    fn thread_top(&mut self, part: &str, row: u32, col: u32) -> EResult<Option<String>> {
        let Some(tp) = self.thread_part(part)? else {
            return Ok(None);
        };
        Ok(self
            .doc(&tp)?
            .root
            .els()
            .find(|e| {
                e.local() == "threadedComment"
                    && e.get("parentId").is_none()
                    && e.get("ref").and_then(cell_of) == Some((row, col))
            })
            .and_then(|e| e.get("id").map(String::from)))
    }

    /// Whether (`row`, `col`) holds a thread.
    pub(crate) fn has_thread(&mut self, part: &str, row: u32, col: u32) -> EResult<bool> {
        Ok(self.thread_top(part, row, col)?.is_some())
    }

    #[allow(clippy::too_many_arguments)]
    fn push_comment(
        &mut self,
        part: &str,
        row: u32,
        col: u32,
        text: &str,
        author: &str,
        at: Option<&str>,
        parent: Option<&str>,
    ) -> EResult<String> {
        let person = self.person_id(author)?;
        let tp = self.ensure_thread_part(part)?;
        let d = self.doc(&tp)?;
        let n = d.root.els().count();
        let id = guid(&format!("{tp}:{row}:{col}:{n}:{author}:{text}"));
        let mut e = El::new("threadedComment")
            .with_attr("ref", &cell_name(row, col))
            .with_attr("dT", &at.map(String::from).unwrap_or_else(now))
            .with_attr("personId", &person)
            .with_attr("id", &id);
        if let Some(p) = parent {
            e.set("parentId", p);
        }
        e.children.push(Node::El(El::new("text").with_text(text)));
        d.root.children.push(Node::El(e));
        self.touch(&tp);
        Ok(id)
    }

    /// Rewrites the legacy note that stands for the thread on (`row`, `col`).
    fn sync_fallback(&mut self, part: &str, row: u32, col: u32) -> EResult<()> {
        let Some(top) = self.thread_top(part, row, col)? else {
            return Ok(());
        };
        let entries = self
            .read_threads(part)?
            .into_iter()
            .find(|t| (t.row, t.col) == (row, col))
            .map(|t| t.entries)
            .unwrap_or_default();
        let author = format!("{THREAD_AUTHOR_PREFIX}{top}");
        self.put_legacy_note(part, row, col, &fallback_text(&entries), &author)
    }

    /// Adds `text` by `author` to the thread on (`row`, `col`) (see [`ReplyComment`]).
    pub fn reply_comment(
        &mut self,
        part: &str,
        row: u32,
        col: u32,
        text: &str,
        author: &str,
        at: Option<&str>,
    ) -> EResult<()> {
        check_text(text)?;
        let text = &*crate::xml_chars::lines(text);
        let top = match self.thread_top(part, row, col)? {
            Some(top) => Some(top),
            None => {
                let legacy = self
                    .read_notes(part)?
                    .comments
                    .into_iter()
                    .find(|c| (c.row, c.col) == (row, col));
                match legacy {
                    Some(c) => {
                        let first =
                            self.push_comment(part, row, col, &c.text, &c.author, None, None)?;
                        Some(first)
                    }
                    None => None,
                }
            }
        };
        self.push_comment(part, row, col, text, author, at, top.as_deref())?;
        self.sync_fallback(part, row, col)
    }

    /// Replaces the text and author of the first comment of the thread on (`row`, `col`).
    pub(crate) fn set_thread_top(
        &mut self,
        part: &str,
        row: u32,
        col: u32,
        text: &str,
        author: &str,
    ) -> EResult<()> {
        let Some(top) = self.thread_top(part, row, col)? else {
            return Err("the cell has no thread".into());
        };
        let person = self.person_id(author)?;
        let tp = self.thread_part(part)?.expect("thread part");
        let d = self.doc(&tp)?;
        if let Some(e) = d
            .root
            .els_mut()
            .find(|e| e.local() == "threadedComment" && e.get("id") == Some(top.as_str()))
        {
            e.set("personId", &person);
            match e.child_mut("text") {
                Some(t) => t.set_text(text),
                None => e
                    .children
                    .insert(0, Node::El(El::new("text").with_text(text))),
            }
        }
        self.touch(&tp);
        self.sync_fallback(part, row, col)
    }

    /// Marks the thread on (`row`, `col`) resolved (`done`) or open; false when the cell has
    /// neither a thread nor a note. Resolving a plain note turns it into a thread first (the
    /// legacy format has no resolved state); reopening a plain note changes nothing.
    pub fn resolve_comment(&mut self, part: &str, row: u32, col: u32, done: bool) -> EResult<bool> {
        let top = match self.thread_top(part, row, col)? {
            Some(top) => top,
            None => {
                let legacy = self
                    .read_notes(part)?
                    .comments
                    .into_iter()
                    .find(|c| (c.row, c.col) == (row, col));
                let Some(c) = legacy else {
                    return Ok(false);
                };
                if !done {
                    return Ok(true);
                }
                let top = self.push_comment(part, row, col, &c.text, &c.author, None, None)?;
                self.sync_fallback(part, row, col)?;
                top
            }
        };
        let tp = self.thread_part(part)?.expect("thread part");
        let d = self.doc(&tp)?;
        if let Some(e) = d
            .root
            .els_mut()
            .find(|e| e.local() == "threadedComment" && e.get("id") == Some(top.as_str()))
        {
            if done {
                e.set("done", "1");
            } else {
                e.remove("done");
            }
        }
        self.touch(&tp);
        Ok(true)
    }

    /// Applies a `reply_comment` or `resolve_comment` op.
    pub(crate) fn apply_thread_op(&mut self, op: &Op, scope: &mut EditScope) -> EResult<String> {
        let (sheet, cell) = match op {
            Op::ReplyComment(r) => (&r.sheet, &r.cell),
            Op::ResolveComment(r) => (&r.sheet, &r.cell),
            _ => return Err("not a comment thread op".into()),
        };
        let name = self.sheet(sheet)?.name;
        let part = self.sheet_part(&name)?;
        let (row, col) = parse_range(&cell.trim().replace('$', "").to_ascii_uppercase())
            .ok()
            .filter(|(a, b)| a == b)
            .map(|(a, _)| (a.row, a.col))
            .ok_or_else(|| format!("bad cell reference '{cell}'"))?;
        let msg = match op {
            Op::ReplyComment(r) => {
                let author = r.author.as_deref().unwrap_or("AMBA");
                self.reply_comment(&part, row, col, &r.text, author, r.at.as_deref())?;
                format!("{name}: comment on {cell}")
            }
            Op::ResolveComment(r) => {
                if !self.resolve_comment(&part, row, col, r.done)? {
                    return Err(format!("{name}!{cell} has no comment thread"));
                }
                format!(
                    "{name}: {} the comment on {cell}",
                    if r.done { "resolved" } else { "reopened" }
                )
            }
            _ => unreachable!(),
        };
        scope.object(&name, Obj::Comments);
        Ok(msg)
    }

    /// Removes the thread on (`row`, `col`), and the part when no thread is left; false when
    /// the cell had none. The legacy note is the caller's.
    pub(crate) fn delete_thread(&mut self, part: &str, row: u32, col: u32) -> EResult<bool> {
        let Some(tp) = self.thread_part(part)? else {
            return Ok(false);
        };
        let (removed, left) = {
            let d = self.doc(&tp)?;
            let before = d.root.children.len();
            d.root.children.retain(|n| {
                !matches!(n, Node::El(e) if e.local() == "threadedComment" && e.get("ref").and_then(cell_of) == Some((row, col)))
            });
            let left = d.root.els().any(|e| e.local() == "threadedComment");
            (d.root.children.len() != before, left)
        };
        if !removed {
            return Ok(false);
        }
        self.touch(&tp);
        if !left {
            for r in self.rels_of(part)?.iter().filter(|r| r.target == tp) {
                self.remove_rel(part, &r.id)?;
            }
            self.remove_part(&tp)?;
        }
        Ok(true)
    }
}

#[cfg(test)]
#[path = "threads_tests.rs"]
mod tests;
