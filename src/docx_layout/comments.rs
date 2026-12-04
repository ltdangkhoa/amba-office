//! Comments in the page layout (WCM1): each comment of `comments.xml` with where its range is
//! in the layout's body paragraphs, for the viewer's comment margin. A range starts at
//! `w:commentRangeStart` and ends at `w:commentRangeEnd` (between paragraphs: the start of the
//! next one, the end of the previous one); a comment without markers has no place.

use serde::{Deserialize, Serialize};

use super::read::Reader;
use crate::docx::comments::CommentInfo;

/// A comment and its range (code points of the layout's paragraph texts).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutComment {
    /// The comment itself (author, text, thread, done).
    #[serde(flatten)]
    pub info: CommentInfo,
    /// Where the range starts: (paragraph, offset); None when the body has no marker.
    pub start: Option<(u32, u32)>,
    /// Where it ends.
    pub end: Option<(u32, u32)>,
}

/// Range markers met while reading the body: (comment id, paragraph, offset).
#[derive(Default)]
pub(super) struct Marks {
    starts: Vec<(String, u32, u32)>,
    ends: Vec<(String, u32, u32)>,
}

impl Reader<'_> {
    /// An inline `w:commentRangeStart` / `w:commentRangeEnd` at `offset` of the body
    /// paragraph being read.
    pub(super) fn comment_mark(&mut self, e: &crate::verifier::xml::El, offset: u32) {
        let (Some(p), Some(id)) = (self.next_para(), super::props::attr(e, "id")) else {
            return;
        };
        self.mark_at(e.local() == "commentRangeStart", id.to_string(), p, offset);
    }

    /// A marker between body paragraphs: a start goes to the next paragraph, an end to the
    /// end of the previous one.
    pub(super) fn comment_mark_between(&mut self, e: &crate::verifier::xml::El) {
        let (Some(next), Some(id)) = (self.next_para(), super::props::attr(e, "id")) else {
            return;
        };
        if e.local() == "commentRangeStart" {
            self.mark_at(true, id.to_string(), next, 0);
        } else if let Some(prev) = next.checked_sub(1) {
            let len = self
                .texts
                .get(prev as usize)
                .map_or(0, |t| t.chars().count() as u32);
            self.mark_at(false, id.to_string(), prev, len);
        }
    }

    fn mark_at(&mut self, start: bool, id: String, p: u32, offset: u32) {
        let list = if start {
            &mut self.comment_marks.starts
        } else {
            &mut self.comment_marks.ends
        };
        if list.len() < 10_000 && !list.iter().any(|m| m.0 == id) {
            list.push((id, p, offset));
        }
    }
}

/// The comments with their ranges, in the order of `comments.xml`.
pub(super) fn place(infos: Vec<CommentInfo>, marks: &Marks) -> Vec<LayoutComment> {
    let find =
        |l: &[(String, u32, u32)], id: &str| l.iter().find(|m| m.0 == id).map(|m| (m.1, m.2));
    infos
        .into_iter()
        .map(|info| {
            let start = find(&marks.starts, &info.id);
            let end = find(&marks.ends, &info.id).or(start);
            LayoutComment {
                start: start.or(end),
                end,
                info,
            }
        })
        .collect()
}
