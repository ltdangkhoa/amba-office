//! Work on a document someone wrote: comments, tracked changes, and find and replace.
//!
//! Each call is one write of one document. Paragraphs are named as in
//! [`document_text`](crate::document_text).

use amba_office::docx::owner_comment::{
    add_comment, delete_comment, reply_comment, set_comment_done,
};
use amba_office::docx::para_edit::{ParaError, ParaRefusal};
use amba_office::docx::para_replace::{replace_matches, ParaMatches};
use amba_office::docx::review::review_changes;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use amba_office::docx::owner_comment::Byline;
pub use amba_office::docx::owner_format::Span;
pub use amba_office::docx::para_replace::ReplaceCounts;
pub use amba_office::docx::review::{ReviewAction, ReviewTarget};

use crate::{
    DocumentEdit, DocumentEditError, DocumentOptions, DocumentOutcome, Precondition, Session,
    SessionError, Target, WriteMeta,
};

/// The most tracked changes one request names.
pub const MAX_REVIEW_IDS: usize = 5000;

/// What to do with a comment.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub enum CommentAction<'a> {
    /// A new comment on text of the body.
    Add {
        /// The text it is on.
        span: &'a Span,
        /// What it says.
        text: &'a str,
    },
    /// An answer in a thread.
    Reply {
        /// The id of a comment of the thread.
        to: &'a str,
        /// What it says.
        text: &'a str,
    },
    /// A thread resolved, or opened again.
    Done {
        /// The id of a comment of the thread.
        id: &'a str,
        /// Whether it is resolved.
        done: bool,
    },
    /// A comment deleted, with its answers when it starts a thread.
    Delete {
        /// The id of the comment.
        id: &'a str,
    },
}

/// A comment, written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct CommentWritten {
    /// The id of the new comment, or of the one the action was on.
    pub id: String,
}

/// Tracked changes, accepted or rejected.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ChangesReviewed {
    /// How many.
    pub count: usize,
}

/// The matches of a search in one paragraph.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceParagraph {
    /// The paragraph.
    pub paragraph: u32,
    /// Its text as the caller read it.
    pub expected: String,
    /// The matches as `[start, end)` offsets in that text.
    pub ranges: Vec<[usize; 2]>,
}

/// What a replacement did.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ReplaceOutcome {
    /// The write; `None` when no match could be replaced, and so nothing was written.
    pub document: Option<DocumentOutcome>,
    /// The matches replaced and skipped.
    pub counts: ReplaceCounts,
}

/// A request to `accept` or `reject` tracked changes: `ids` is a list of their ids, or `"all"`.
/// Anything else is refused.
pub fn review_request(
    action: &str,
    ids: &Value,
) -> Result<(ReviewAction, ReviewTarget), SessionError> {
    let refused = |m: String| SessionError::invalid("review_request", m);
    let action = match action {
        "accept" => ReviewAction::Accept,
        "reject" => ReviewAction::Reject,
        other => {
            return Err(refused(format!(
                "action must be accept or reject, not {other}"
            )))
        }
    };
    let id = |v: &Value| {
        let id = v.as_str().filter(|s| !s.is_empty() && s.len() <= 32);
        id.map(String::from)
    };
    let target = match ids {
        Value::String(s) if s == "all" => ReviewTarget::All,
        Value::Array(a) if !a.is_empty() && a.len() <= MAX_REVIEW_IDS => {
            let ids = a.iter().map(id).collect::<Option<Vec<_>>>();
            ReviewTarget::Ids(ids.ok_or_else(|| refused("ids must be revision ids".into()))?)
        }
        _ => {
            return Err(refused(format!(
                "ids must be \"all\" or 1–{MAX_REVIEW_IDS} revision ids"
            )))
        }
    };
    Ok((action, target))
}

impl Session {
    /// Adds, answers, resolves or deletes a comment. New text is signed `by`.
    pub fn comment_document(
        &self,
        t: &Target,
        action: &CommentAction<'_>,
        by: &Byline<'_>,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<CommentWritten>, DocumentEditError> {
        let options = DocumentOptions::default();
        self.write_document_edit(t, base, options, m, |package| {
            let e = match *action {
                CommentAction::Add { span, text } => add_comment(package, span, text, by)?,
                CommentAction::Reply { to, text } => reply_comment(package, to, text, by)?,
                CommentAction::Done { id, done } => set_comment_done(package, id, done)?,
                CommentAction::Delete { id } => delete_comment(package, id)?,
            };
            Ok((e.edited, CommentWritten { id: e.id }))
        })
    }

    /// Accepts or rejects tracked changes of the body. When the file has none of them any more,
    /// that is refused with the code `unknown_change`.
    pub fn review_document(
        &self,
        t: &Target,
        action: ReviewAction,
        changes: &ReviewTarget,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<ChangesReviewed>, DocumentEditError> {
        let options = DocumentOptions::default();
        let written = self.write_document_edit(t, base, options, m, |package| {
            let e = review_changes(package, action, changes)?;
            Ok((e.edited, ChangesReviewed { count: e.count }))
        });
        written.map_err(|e| match e {
            DocumentEditError::Refused(_) => DocumentEditError::Session(SessionError::invalid(
                "unknown_change",
                "the file has no such tracked change (any more)",
            )),
            e => e,
        })
    }

    /// Writes `with` over the matches in `paragraphs`, in one write. Matches in tracked changes,
    /// fields, links and the like are skipped and counted.
    pub fn replace_in_document(
        &self,
        t: &Target,
        paragraphs: &[ReplaceParagraph],
        with: &str,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<ReplaceOutcome, DocumentEditError> {
        let matches = |p: &ReplaceParagraph| ParaMatches {
            index: p.paragraph,
            expected: p.expected.clone(),
            ranges: p.ranges.iter().map(|&[a, b]| (a, b)).collect(),
        };
        let paragraphs: Vec<ParaMatches> = paragraphs.iter().map(matches).collect();
        let mut counts = ReplaceCounts::default();
        let options = DocumentOptions::default();
        let written = self.write_document_edit(t, base, options, m, |package| {
            let (edited, c) = replace_matches(package, &paragraphs, with)?;
            counts = c;
            let edited = edited.ok_or(ParaError::Refused(ParaRefusal::NoChange))?;
            Ok((edited, ()))
        });
        let document = match written {
            Ok(w) => Some(w.document),
            Err(DocumentEditError::Refused(ParaRefusal::NoChange)) => None,
            Err(e) => return Err(e),
        };
        Ok(ReplaceOutcome { document, counts })
    }
}
