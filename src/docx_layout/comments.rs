//! Comments in the page layout (WCM1): each comment of `comments.xml` with where its range is
//! in the layout's body paragraphs, for the viewer's comment margin. A range starts at
//! `w:commentRangeStart` and ends at `w:commentRangeEnd` (between paragraphs: the start of the
//! next one, the end of the previous one); a comment without markers has no place.

use serde::{Deserialize, Serialize};

use super::read::Reader;
use super::revisions::Spot;
use crate::docx::comments::CommentInfo;

/// A comment and its range (code points of the layout's paragraph texts).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct LayoutComment {
    /// The comment itself (author, text, thread, done).
    #[serde(flatten)]
    pub info: CommentInfo,
    /// Where the range starts: (paragraph, offset); None when the body has no marker.
    pub start: Option<(u32, u32)>,
    /// Where it ends.
    pub end: Option<(u32, u32)>,
    /// The start as the text lines count ([`super::LayoutOptions::lines`] only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_start: Option<(u32, u32)>,
    /// The end so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_end: Option<(u32, u32)>,
}

/// Range markers met while reading the body: (comment id, paragraph, place in it).
#[derive(Default)]
pub(super) struct Marks {
    starts: Vec<(String, u32, Spot)>,
    ends: Vec<(String, u32, Spot)>,
}

impl Reader<'_> {
    /// An inline `w:commentRangeStart` / `w:commentRangeEnd` at `spot` of the body
    /// paragraph being read.
    pub(super) fn comment_mark(&mut self, e: &crate::verifier::xml::El, spot: Spot) {
        let (Some(p), Some(id)) = (self.next_para(), super::props::attr(e, "id")) else {
            return;
        };
        self.mark_at(e.local() == "commentRangeStart", id.to_string(), p, spot);
    }

    /// A marker between body paragraphs: a start goes to the next paragraph, an end to the
    /// end of the previous one.
    pub(super) fn comment_mark_between(&mut self, e: &crate::verifier::xml::El) {
        let (Some(next), Some(id)) = (self.next_para(), super::props::attr(e, "id")) else {
            return;
        };
        if e.local() == "commentRangeStart" {
            self.mark_at(true, id.to_string(), next, Spot::default());
        } else if let Some(prev) = next.checked_sub(1) {
            let len = self
                .texts
                .get(prev as usize)
                .map_or(0, |t| t.chars().count() as u32);
            // After every note reference.
            let (chars, notes) = (len, u32::MAX);
            self.mark_at(false, id.to_string(), prev, Spot { chars, notes });
        }
    }

    fn mark_at(&mut self, start: bool, id: String, p: u32, spot: Spot) {
        let list = if start {
            &mut self.comment_marks.starts
        } else {
            &mut self.comment_marks.ends
        };
        if list.len() < 10_000 && !list.iter().any(|m| m.0 == id) {
            list.push((id, p, spot));
        }
    }
}

/// The comments with their ranges, in the order of `comments.xml`, and where each starts and
/// ends in its paragraph.
pub(super) fn place(
    infos: Vec<CommentInfo>,
    marks: &Marks,
) -> (Vec<LayoutComment>, Vec<(Spot, Spot)>) {
    let find =
        |l: &[(String, u32, Spot)], id: &str| l.iter().find(|m| m.0 == id).map(|m| (m.1, m.2));
    let of = |info: CommentInfo| {
        let start = find(&marks.starts, &info.id);
        let end = find(&marks.ends, &info.id).or(start);
        let start = start.or(end);
        let old = |at: Option<(u32, Spot)>| at.map(|(p, s)| (p, s.chars));
        let spot = |at: Option<(u32, Spot)>| at.map_or(Spot::default(), |a| a.1);
        let comment = LayoutComment {
            start: old(start),
            end: old(end),
            text_start: None,
            text_end: None,
            info,
        };
        (comment, (spot(start), spot(end)))
    };
    infos.into_iter().map(of).unzip()
}
