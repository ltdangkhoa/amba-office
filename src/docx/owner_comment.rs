//! The owner's comment actions in the Word page view (W2 "Comments", WCM1): add a comment on a
//! selection, reply, resolve or reopen a thread, delete a comment. Each is one owner write
//! through the gate, written as Word writes it:
//!
//! - body: `w:commentRangeStart` before the selection, `w:commentRangeEnd` after it, then a run
//!   holding `w:commentReference` (character style `CommentReference` when the file defines
//!   it). A reply gets its own markers next to its thread's, as Word nests them.
//! - `word/comments.xml`: `w:comment` (`w:id`, `w:author`, `w:date`, `w:initials`) holding one
//!   paragraph per line, the first starting with the `w:annotationRef` mark; each paragraph has
//!   a `w14:paraId`.
//! - `word/commentsExtended.xml`: one `w15:commentEx` per comment (`w15:paraId` of its last
//!   paragraph, `w15:paraIdParent` for a reply, `w15:done`).
//! - `word/commentsIds.xml` gains a durable id when the file has that part.
//!
//! Parts the file lacks are created with their content-type override and relationship, all
//! declared in the edit's scope so the gate accepts exactly that. Deleting a thread's first
//! comment deletes its replies, as Word does; an emptied `comments.xml` stays.

use std::collections::BTreeSet;

use crate::verifier::xml::{El, Node};

use super::comments::{
    initials_of, para_id, related, CT_COMMENTS, CT_COMMENTS_EX, NS_MC, NS_W14, NS_W15,
    RT_COMMENTS_EX,
};
use super::owner_format::Span;
use super::para_edit::{boundaries, inspect, paragraph_path, LayoutText, ParaError, ParaRefusal};
use super::para_split::{at_mut, cut_index, done};
use super::text::text_run;
use super::{attr, target, Document, NS_W};
use crate::edit_docx::DocEdited;
use crate::opc::{relative_target, NS_REL};

/// Characters a comment may hold.
pub const MAX_COMMENT_CHARS: usize = 10_000;

/// A comment written: the package ready for the gate and the comment's `w:id`.
pub struct CommentWritten {
    pub edited: DocEdited,
    pub id: String,
}

/// Who writes a new comment, and when (`w:date`, ISO 8601).
pub struct Byline<'a> {
    pub author: &'a str,
    pub date: &'a str,
}

fn bad(m: impl Into<String>) -> ParaError {
    ParaError::Failed(m.into())
}

fn checked_text(text: &str) -> Result<String, ParaError> {
    let text = crate::xml_chars::lines(text);
    let t = text.trim_end();
    if t.trim().is_empty() {
        return Err(bad("a comment needs text"));
    }
    if t.chars().count() > MAX_COMMENT_CHARS {
        return Err(bad(format!(
            "a comment holds at most {MAX_COMMENT_CHARS} characters"
        )));
    }
    Ok(t.to_string())
}

/// Adds a comment of `text` on `span` (a selection, or a caret) of the body.
pub fn add_comment(
    input: &[u8],
    span: &Span,
    text: &str,
    by: &Byline,
) -> Result<CommentWritten, ParaError> {
    let text = &checked_text(text)?;
    if (span.to, span.to_offset) < (span.from, span.from_offset) {
        return Err(bad("the selection ends before it starts"));
    }
    let mut doc = Document::open(input.to_vec())?;
    if !matches!(doc.scope, target::ParaScope::Body) {
        return Err(ParaRefusal::Unsupported("comment-outside-body").into());
    }
    let blocks_before = doc.report_blocks()?;
    let mut parts = CommentParts::open(&mut doc)?;
    let id = parts.next_id(&mut doc)?;
    let reference = reference_run(&mut doc, &id)?;
    let start = El::new("w:commentRangeStart").with_attr("w:id", &id);
    let end = El::new("w:commentRangeEnd").with_attr("w:id", &id);
    if span.from == span.to && span.from_offset == span.to_offset {
        place(
            &mut doc,
            span.from,
            &span.from_text,
            span.from_offset,
            vec![start, end, reference],
        )?;
    } else {
        place(
            &mut doc,
            span.to,
            &span.to_text,
            span.to_offset,
            vec![end, reference],
        )?;
        place(
            &mut doc,
            span.from,
            &span.from_text,
            span.from_offset,
            vec![start],
        )?;
    }
    parts.push_comment(&mut doc, &id, text, by, None)?;
    finish(doc, parts, blocks_before, format!("added comment {id}"), id)
}

/// Adds a reply of `text` to the thread of comment `to`.
pub fn reply_comment(
    input: &[u8],
    to: &str,
    text: &str,
    by: &Byline,
) -> Result<CommentWritten, ParaError> {
    let text = &checked_text(text)?;
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.report_blocks()?;
    let mut parts = CommentParts::open(&mut doc)?;
    let root = parts.thread_root(&mut doc, to)?;
    let root_pid = parts.ensure_para_id(&mut doc, &root)?;
    let id = parts.next_id(&mut doc)?;
    let is = |name: &'static str, want: &str| {
        let want = want.to_string();
        move |e: &El| e.local() == name && attr(e, "id") == Some(want.as_str())
    };
    let new_start = El::new("w:commentRangeStart").with_attr("w:id", &id);
    let new_end = El::new("w:commentRangeEnd").with_attr("w:id", &id);
    let reference = reference_run(&mut doc, &id)?;
    insert_after(&mut doc, &is("commentRangeStart", &root), new_start)?;
    insert_after(&mut doc, &is("commentRangeEnd", &root), new_end)?;
    let root_ref = root.clone();
    let is_ref = move |e: &El| {
        e.local() == "r"
            && e.els().any(|c| {
                c.local() == "commentReference" && attr(c, "id") == Some(root_ref.as_str())
            })
    };
    if !insert_after(&mut doc, &is_ref, reference)? {
        return Err(ParaRefusal::Unsupported("comment-reference-missing").into());
    }
    parts.push_comment(&mut doc, &id, text, by, Some(&root_pid))?;
    finish(
        doc,
        parts,
        blocks_before,
        format!("replied {id} to comment {root}"),
        id,
    )
}

/// Resolves (`done`) or reopens the thread of comment `id`.
pub fn set_comment_done(input: &[u8], id: &str, done_: bool) -> Result<CommentWritten, ParaError> {
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.report_blocks()?;
    let mut parts = CommentParts::open(&mut doc)?;
    let root = parts.thread_root(&mut doc, id)?;
    let pid = parts.ensure_para_id(&mut doc, &root)?;
    let want = if done_ { "1" } else { "0" };
    let ex = parts.ex_root(&mut doc)?;
    let is_entry = |e: &El| e.local() == "commentEx" && attr(e, "paraId") == Some(pid.as_str());
    let now = ex
        .els()
        .find(|e| is_entry(e))
        .is_some_and(|e| matches!(attr(e, "done"), Some("1" | "true")));
    if now == done_ {
        return Err(ParaRefusal::NoChange.into());
    }
    let found = ex
        .els_mut()
        .find(|e| is_entry(e))
        .map(|e| e.set("w15:done", want));
    if found.is_none() {
        ex.children.push(Node::El(comment_ex(&pid, None, want)));
    }
    parts.touched_ex = true;
    let verb = if done_ { "resolved" } else { "reopened" };
    finish(
        doc,
        parts,
        blocks_before,
        format!("{verb} comment {root}"),
        root,
    )
}

/// Deletes comment `id` (with its replies when it starts a thread) and its body markers.
pub fn delete_comment(input: &[u8], id: &str) -> Result<CommentWritten, ParaError> {
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.report_blocks()?;
    let mut parts = CommentParts::open(&mut doc)?;
    let all = super::comments::read_comments(&mut doc, &parts.main)?;
    if !all.iter().any(|c| c.id == id) {
        return Err(ParaRefusal::NotFound.into());
    }
    let ids: BTreeSet<String> = all
        .iter()
        .filter(|c| c.id == id || c.parent.as_deref() == Some(id))
        .map(|c| c.id.clone())
        .collect();
    // Paragraph ids of the removed comments (threads, durable ids).
    let pids: BTreeSet<String> = {
        let root = &doc.doc(&parts.comments)?.root;
        root.els()
            .filter(|c| c.local() == "comment" && attr(c, "id").is_some_and(|i| ids.contains(i)))
            .filter_map(para_id)
            .collect()
    };
    let d = doc.doc(&parts.comments)?;
    d.root.children.retain(|n| {
        !matches!(n, Node::El(c) if c.local() == "comment" && attr(c, "id").is_some_and(|i| ids.contains(i)))
    });
    let comments = parts.comments.clone();
    doc.touch(&comments);
    if let Some(ex) = parts.ex.clone() {
        let root = &mut doc.doc(&ex)?.root;
        let before = root.children.len();
        root.children.retain(
            |n| !matches!(n, Node::El(e) if attr(e, "paraId").is_some_and(|p| pids.contains(p))),
        );
        if root.children.len() != before {
            doc.touch(&ex);
            parts.touched_ex = true;
        }
    }
    if let Some(cid) = parts.ids.clone() {
        let root = &mut doc.doc(&cid)?.root;
        let before = root.children.len();
        root.children.retain(
            |n| !matches!(n, Node::El(e) if attr(e, "paraId").is_some_and(|p| pids.contains(p))),
        );
        if root.children.len() != before {
            doc.touch(&cid);
            parts.touched_ids = true;
        }
    }
    remove_markers(&mut doc, &ids)?;
    finish(
        doc,
        parts,
        blocks_before,
        format!("deleted comment {id}"),
        id.to_string(),
    )
}

/// The comment parts of the document: found, or created on first use.
struct CommentParts {
    main: String,
    comments: String,
    created_comments: bool,
    ex: Option<String>,
    created_ex: bool,
    touched_ex: bool,
    /// `word/commentsIds.xml` (Word 2016) when the file has it.
    ids: Option<String>,
    touched_ids: bool,
}

impl CommentParts {
    fn open(doc: &mut Document) -> Result<Self, ParaError> {
        let main = doc.main.clone();
        let (comments, created_comments) = match related(doc, &main, "comments")? {
            Some(p) => (p, false),
            None => (create_comments(doc, &main)?, true),
        };
        Ok(Self {
            ex: related(doc, &main, "commentsExtended")?,
            ids: related(doc, &main, "commentsIds")?,
            main,
            comments,
            created_comments,
            created_ex: false,
            touched_ex: false,
            touched_ids: false,
        })
    }

    /// `commentsExtended.xml`, created when the file has none.
    fn ex_root<'d>(&mut self, doc: &'d mut Document) -> Result<&'d mut El, ParaError> {
        let part = match self.ex.clone() {
            Some(p) => p,
            None => {
                let p = free_part(doc, "word/commentsExtended");
                let root = El::new("w15:commentsEx")
                    .with_attr("xmlns:mc", NS_MC)
                    .with_attr("xmlns:w15", NS_W15)
                    .with_attr("mc:Ignorable", "w15");
                doc.put_new(&p, root);
                doc.add_content_type(&p, CT_COMMENTS_EX)?;
                let main = self.main.clone();
                doc.add_rel_typed(&main, RT_COMMENTS_EX, &relative_target(&main, &p))?;
                self.ex = Some(p.clone());
                self.created_ex = true;
                p
            }
        };
        doc.touch(&part);
        Ok(&mut doc.doc(&part)?.root)
    }

    /// One more than the largest comment id of the file (body markers included), from 0.
    fn next_id(&self, doc: &mut Document) -> Result<String, ParaError> {
        let mut max: i64 = -1;
        let mut see = |e: &El| {
            if matches!(
                e.local(),
                "comment" | "commentRangeStart" | "commentRangeEnd" | "commentReference"
            ) {
                if let Some(v) = attr(e, "id").and_then(|v| v.trim().parse::<i64>().ok()) {
                    max = max.max(v);
                }
            }
        };
        doc.doc(&self.comments)?.root.walk(&mut see);
        let main = self.main.clone();
        doc.doc(&main)?.root.walk(&mut see);
        Ok((max + 1).to_string())
    }

    /// The first comment of the thread `id` belongs to.
    fn thread_root(&self, doc: &mut Document, id: &str) -> Result<String, ParaError> {
        let all = super::comments::read_comments(doc, &self.main)?;
        let c = all
            .iter()
            .find(|c| c.id == id)
            .ok_or(ParaRefusal::NotFound)?;
        Ok(c.parent.clone().unwrap_or_else(|| c.id.clone()))
    }

    /// The paragraph id of comment `id`, given to its last paragraph when it has none.
    fn ensure_para_id(&mut self, doc: &mut Document, id: &str) -> Result<String, ParaError> {
        let taken = taken_ids(doc, &self.main)?;
        let comments = self.comments.clone();
        let root = &mut doc.doc(&comments)?.root;
        let c = root
            .els_mut()
            .find(|c| c.local() == "comment" && attr(c, "id") == Some(id))
            .ok_or(ParaRefusal::NotFound)?;
        if let Some(pid) = para_id(c) {
            return Ok(pid);
        }
        let pid = fresh_hex(&taken, seed(id));
        let p = c
            .els_mut()
            .filter(|p| p.local() == "p")
            .last()
            .ok_or_else(|| bad("the comment has no paragraph"))?;
        p.set("w14:paraId", &pid);
        p.set("w14:textId", "77777777");
        declare_ns(root, "w14", NS_W14);
        doc.touch(&comments);
        Ok(pid)
    }

    /// Appends comment `id` to `comments.xml`, its `commentEx` (a reply of the thread whose
    /// paragraph id is `parent`) and its durable id.
    fn push_comment(
        &mut self,
        doc: &mut Document,
        id: &str,
        text: &str,
        by: &Byline,
        parent: Option<&str>,
    ) -> Result<(), ParaError> {
        let mut taken = taken_ids(doc, &self.main)?;
        let para_style = doc.styles()?.resolve("CommentText", "paragraph").ok();
        let mark_style = doc.styles()?.resolve("CommentReference", "character").ok();
        let mut c = El::new("w:comment")
            .with_attr("w:id", id)
            .with_attr("w:author", by.author)
            .with_attr("w:date", by.date)
            .with_attr("w:initials", &initials_of(by.author));
        let mut last = String::new();
        for (k, line) in text.split('\n').enumerate() {
            let pid = fresh_hex(&taken, seed(&format!("{id}:{k}:{line}")));
            taken.insert(pid.clone());
            let mut p = El::new("w:p")
                .with_attr("w14:paraId", &pid)
                .with_attr("w14:textId", "77777777");
            if let Some(s) = &para_style {
                p = p.with_child(
                    El::new("w:pPr").with_child(El::new("w:pStyle").with_attr("w:val", s)),
                );
            }
            if k == 0 {
                let mut mark = El::new("w:r");
                if let Some(s) = &mark_style {
                    mark = mark.with_child(
                        El::new("w:rPr").with_child(El::new("w:rStyle").with_attr("w:val", s)),
                    );
                }
                p = p.with_child(mark.with_child(El::new("w:annotationRef")));
            }
            if !line.is_empty() {
                p = p.with_child(text_run(None, line));
            }
            c.children.push(Node::El(p));
            last = pid;
        }
        let comments = self.comments.clone();
        let root = &mut doc.doc(&comments)?.root;
        declare_ns(root, "w14", NS_W14);
        root.children.push(Node::El(c));
        doc.touch(&comments);
        let ex = self.ex_root(doc)?;
        ex.children.push(Node::El(comment_ex(&last, parent, "0")));
        self.touched_ex = true;
        if let Some(cid) = self.ids.clone() {
            let durable = fresh_hex(&taken, seed(&format!("durable:{id}:{}", by.date)));
            let root = &mut doc.doc(&cid)?.root;
            let prefix = root.name.split(':').next().unwrap_or("w16cid").to_string();
            root.children.push(Node::El(
                El::new(&format!("{prefix}:commentId"))
                    .with_attr(&format!("{prefix}:paraId"), &last)
                    .with_attr(&format!("{prefix}:durableId"), &durable),
            ));
            doc.touch(&cid);
            self.touched_ids = true;
        }
        Ok(())
    }
}

fn comment_ex(pid: &str, parent: Option<&str>, done: &str) -> El {
    let mut e = El::new("w15:commentEx").with_attr("w15:paraId", pid);
    if let Some(p) = parent {
        e = e.with_attr("w15:paraIdParent", p);
    }
    e.with_attr("w15:done", done)
}

/// A new `comments.xml` with its content type and relationship.
fn create_comments(doc: &mut Document, main: &str) -> Result<String, ParaError> {
    let part = free_part(doc, "word/comments");
    let root = El::new("w:comments")
        .with_attr("xmlns:mc", NS_MC)
        .with_attr("xmlns:w", NS_W)
        .with_attr("xmlns:r", NS_REL)
        .with_attr("xmlns:w14", NS_W14)
        .with_attr("mc:Ignorable", "w14");
    doc.put_new(&part, root);
    doc.add_content_type(&part, CT_COMMENTS)?;
    doc.add_rel(main, "comments", &relative_target(main, &part))?;
    Ok(part)
}

fn free_part(doc: &mut Document, stem: &str) -> String {
    let base = format!("{stem}.xml");
    if doc.has_part(&base) {
        doc.next_part(stem, ".xml").1
    } else {
        base
    }
}

/// Declares namespace `prefix` on `root` (and marks it ignorable, as Word does) when missing.
fn declare_ns(root: &mut El, prefix: &str, uri: &str) {
    let key = format!("xmlns:{prefix}");
    if root.get(&key).is_some() {
        return;
    }
    root.set(&key, uri);
    if root.get("xmlns:mc").is_none() {
        root.set("xmlns:mc", NS_MC);
    }
    let ign = root.get("mc:Ignorable").unwrap_or_default().to_string();
    if !ign.split_whitespace().any(|p| p == prefix) {
        let v = if ign.is_empty() {
            prefix.to_string()
        } else {
            format!("{ign} {prefix}")
        };
        root.set("mc:Ignorable", &v);
    }
}

/// Paragraph and durable ids in use (the body's and the comment parts').
fn taken_ids(doc: &mut Document, main: &str) -> Result<BTreeSet<String>, ParaError> {
    let mut parts = vec![main.to_string()];
    for kind in ["comments", "commentsExtended", "commentsIds"] {
        if let Some(p) = related(doc, main, kind)? {
            parts.push(p);
        }
    }
    let mut out = BTreeSet::new();
    for p in parts {
        doc.doc(&p)?.root.walk(&mut |e| {
            for (k, v) in &e.attrs {
                let l = crate::verifier::xml::local(k);
                if matches!(l, "paraId" | "durableId") && !k.starts_with("xmlns") {
                    out.insert(v.to_ascii_uppercase());
                }
            }
        });
    }
    Ok(out)
}

fn seed(s: &str) -> u64 {
    // FNV-1a: ids stay the same for the same input, so tests and reruns compare.
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    })
}

/// An 8-digit hex id below 0x80000000 (Word's range) not in `taken`.
fn fresh_hex(taken: &BTreeSet<String>, mut x: u64) -> String {
    loop {
        let v = (x >> 16) % 0x7FFF_FFFE + 1;
        let s = format!("{v:08X}");
        if !taken.contains(&s) {
            return s;
        }
        x = x
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
    }
}

/// The run holding the reference mark of comment `id`.
fn reference_run(doc: &mut Document, id: &str) -> Result<El, ParaError> {
    let mut r = El::new("w:r");
    if let Ok(s) = doc.styles()?.resolve("CommentReference", "character") {
        r = r.with_child(El::new("w:rPr").with_child(El::new("w:rStyle").with_attr("w:val", &s)));
    }
    Ok(r.with_child(El::new("w:commentReference").with_attr("w:id", id)))
}

/// Puts `marks` at character `at` (a grapheme boundary of the viewer's text) of body
/// paragraph `index`, read as `expected`; runs are cut there as Enter cuts them.
fn place(
    doc: &mut Document,
    index: u32,
    expected: &str,
    at: usize,
    marks: Vec<El>,
) -> Result<(), ParaError> {
    if !boundaries(expected).contains(&at) {
        return Err(ParaRefusal::BadText.into());
    }
    let path = paragraph_path(doc, index)?;
    let block = doc.block_mut(path[0])?;
    let p = at_mut(block, &path[1..])?;
    inspect(p, expected)?;
    let fit = super::para_notes::fit_para(p, expected)?;
    let inner = super::para_notes::inner_at(&fit, at)?;
    let lt = LayoutText::of(p);
    let mut ci = cut_index(p, lt.at(inner), lt.run_len)?;
    if let Some(pp) = p
        .children
        .iter()
        .position(|n| matches!(n, Node::El(e) if e.local() == "pPr"))
    {
        ci = ci.max(pp + 1);
    }
    for (k, m) in marks.into_iter().enumerate() {
        p.children.insert(ci + k, Node::El(m));
    }
    Ok(())
}

/// Inserts `new` right after the first body element matching `is` (at any depth); false when
/// none matches.
fn insert_after(doc: &mut Document, is: &dyn Fn(&El) -> bool, new: El) -> Result<bool, ParaError> {
    fn rec(e: &mut El, is: &dyn Fn(&El) -> bool, new: &mut Option<El>) -> bool {
        let at = e
            .children
            .iter()
            .position(|n| matches!(n, Node::El(c) if is(c)));
        if let Some(i) = at {
            e.children
                .insert(i + 1, Node::El(new.take().expect("once")));
            return true;
        }
        e.els_mut().any(|c| rec(c, is, new))
    }
    let n = doc.content_blocks()?;
    for i in 0..n {
        let b = doc.block(i)?;
        if is(b) {
            doc.insert_block(i + 1, new)?;
            return Ok(true);
        }
        let mut hit = false;
        b.walk(&mut |e| hit |= is(e));
        if hit {
            let mut new = Some(new);
            return Ok(rec(doc.block_mut(i)?, is, &mut new));
        }
    }
    Ok(false)
}

/// Removes the range markers and reference marks of comments `ids` from the body.
fn remove_markers(doc: &mut Document, ids: &BTreeSet<String>) -> Result<(), ParaError> {
    let marker = |e: &El| {
        matches!(
            e.local(),
            "commentRangeStart" | "commentRangeEnd" | "commentReference"
        ) && attr(e, "id").is_some_and(|i| ids.contains(i))
    };
    fn strip(e: &mut El, marker: &dyn Fn(&El) -> bool) {
        e.children
            .retain(|n| !matches!(n, Node::El(c) if marker(c)));
        // A run that held only a removed reference mark (and its properties) goes too.
        e.children.retain_mut(|n| match n {
            Node::El(c) if c.local() == "r" && c.els().any(marker) => {
                c.children
                    .retain(|k| !matches!(k, Node::El(x) if marker(x)));
                c.els().any(|k| k.local() != "rPr")
            }
            _ => true,
        });
        for c in e.els_mut() {
            strip(c, marker);
        }
    }
    let mut i = 0;
    while i < doc.content_blocks()? {
        let b = doc.block(i)?;
        if marker(b) {
            doc.remove_block(i)?;
            continue;
        }
        let mut hit = false;
        b.walk(&mut |e| hit |= marker(e));
        if hit {
            strip(doc.block_mut(i)?, &marker);
        }
        i += 1;
    }
    Ok(())
}

fn finish(
    mut doc: Document,
    parts: CommentParts,
    blocks_before: usize,
    applied: String,
    id: String,
) -> Result<CommentWritten, ParaError> {
    let mut edited = done(&mut doc, blocks_before, applied)?;
    let s = &mut edited.scope;
    let mut declare = |part: &str, created: bool| {
        if created {
            s.new_parts.insert(part.to_string());
        } else {
            s.stories.insert(part.to_string());
        }
    };
    if doc.is_dirty(&parts.comments) || parts.created_comments {
        declare(&parts.comments, parts.created_comments);
    }
    if let Some(ex) = &parts.ex {
        if parts.touched_ex {
            declare(ex, parts.created_ex);
        }
    }
    if let (Some(cid), true) = (&parts.ids, parts.touched_ids) {
        declare(cid, false);
    }
    edited.bytes = doc.save()?;
    Ok(CommentWritten { edited, id })
}

#[cfg(test)]
#[path = "owner_comment_tests.rs"]
mod tests;
