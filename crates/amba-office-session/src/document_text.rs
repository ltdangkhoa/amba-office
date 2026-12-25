//! Text in a document: typed, split, joined, pasted and deleted.
//!
//! Each call is one write of one document. A paragraph is named by its number in the page view
//! ([`page_layout`](crate::page_layout)) and by its text as the caller read it: one that reads
//! differently now is refused. Offsets count characters (Unicode scalar values).
//!
//! The numbers count the paragraphs of the body. Run a call inside [`within`] to name those of a
//! header, a footer, a text box or a note instead ([`ParaTarget`]).
//!
//! ```no_run
//! use amba_office_session::document_text::{scope_of, within, ParaTarget, TextPlace};
//! use amba_office_session::{
//!     Actor, DocumentEditError, Precondition, Session, Target, Version, WriteMeta,
//! };
//!
//! /// Enter in the middle of "Page one", the first paragraph of a header or of the body.
//! fn press_enter(
//!     s: &Session,
//!     t: &Target,
//!     seen: &Version,
//!     story: &Option<ParaTarget>,
//! ) -> Result<String, DocumentEditError> {
//!     let (at, base) = (TextPlace::new(0, "Page one", 4), Precondition::Version(seen.clone()));
//!     let meta = WriteMeta::new(&Actor::Owner, "page");
//!     let split = within(&scope_of(story), || s.split_paragraph(t, &at, &base, &meta))?;
//!     Ok(split.done.second)
//! }
//! ```

use amba_office::docx::para_delete as delete;
use amba_office::docx::para_edit as edit;
use amba_office::docx::para_split as split;
use amba_office::docx::para_texts::{edit_texts, ParaText, TextsEdited};
use amba_office::docx::target::ParaScope;
use amba_office::docx_layout::TypedBreak;
use serde::{Deserialize, Serialize};

pub use amba_office::docx::owner_format::Span;
pub use amba_office::docx::owner_paste::PasteRun;
pub use amba_office::docx::para_texts::PlaceRefused;
pub use amba_office::docx::target::within;

use crate::document_typed::{typed as typed_ask, typed_to};
use crate::{
    Actor, DocumentEdit, DocumentEditError, DocumentOptions, DocumentOutcome, Precondition,
    RevisionId, Session, SessionError, Target, Version, WriteMeta,
};

/// Which paragraphs a paragraph number counts. The page view lists the ones outside the body in
/// [`PageLayout::stories`](crate::page_layout::PageLayout::stories).
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[non_exhaustive]
pub enum ParaTarget {
    /// Those of the body.
    #[default]
    Body,
    /// Those of a header or footer.
    Part {
        /// The name of the part, such as `word/header1.xml`.
        part: String,
    },
    /// Those of a text box.
    TextBox {
        /// The paragraph of the body that holds the box.
        host: u32,
        /// The box's place among the boxes of that paragraph.
        ordinal: u32,
    },
    /// Those of a footnote or endnote.
    Note {
        /// The name of the part with the notes.
        part: String,
        /// The id of the note.
        note: String,
    },
}

impl ParaTarget {
    /// The engine's name for it, for [`within`].
    pub fn scope(&self) -> ParaScope {
        match self {
            Self::Body => ParaScope::Body,
            Self::Part { part } => ParaScope::Part(part.clone()),
            Self::TextBox { host, ordinal } => ParaScope::TextBox {
                host: *host,
                ordinal: *ordinal,
            },
            Self::Note { part, note } => ParaScope::Note {
                part: part.clone(),
                id: note.clone(),
            },
        }
    }
}

/// The scope of an optional target: the body when there is none.
pub fn scope_of(target: &Option<ParaTarget>) -> ParaScope {
    target.as_ref().map_or(ParaScope::Body, ParaTarget::scope)
}

/// A place in the text, such as the caret's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextPlace<'a> {
    /// The paragraph.
    pub paragraph: u32,
    /// Its text as the caller read it.
    pub expected: &'a str,
    /// The offset in that text.
    pub offset: usize,
}

impl<'a> TextPlace<'a> {
    /// Character `offset` of paragraph `paragraph`, which was read as `expected`.
    pub fn new(paragraph: u32, expected: &'a str, offset: usize) -> TextPlace<'a> {
        TextPlace {
            paragraph,
            expected,
            offset,
        }
    }
}

/// A paragraph with new text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypedText<'a> {
    /// The paragraph.
    pub paragraph: u32,
    /// Its text as the caller read it.
    pub expected: &'a str,
    /// The new text of the whole paragraph. What stays the same keeps its format.
    pub text: &'a str,
    /// The caret in the new text, after what was typed. It tells which of two equal characters
    /// is the new one, and so which format it takes.
    pub caret: Option<usize>,
}

/// Paragraphs to put back as they were in another state of the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Restore<'a> {
    /// That state ([`Session::document_before`]).
    pub before: &'a [u8],
    /// The first paragraph, in both states.
    pub paragraph: u32,
    /// Its text now, as the caller read it. It is replaced.
    pub expected: &'a str,
    /// How many paragraphs of `before` take its place.
    pub count: u32,
}

/// Typed text, written.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct TextTyped {
    /// The paragraph.
    pub paragraph: u32,
    /// Its text before. Writing it back undoes the edit.
    pub previous: String,
    /// Its text now.
    pub text: String,
}

/// What became of the new texts of several paragraphs.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct TextsTyped {
    /// The write; `None` when nothing was written.
    pub document: Option<DocumentOutcome>,
    /// How many texts were written. The others stood there already.
    pub written: usize,
    /// The first text that could not be written, and because of which none was.
    pub refused: Option<PlaceRefused>,
}

/// A paragraph split in two.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ParagraphSplit {
    /// The paragraph that was split. The second half is the next one.
    pub paragraph: u32,
    /// The text of the first half.
    pub first: String,
    /// The text of the second half.
    pub second: String,
}

/// Paragraphs joined.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ParagraphsJoined {
    /// The paragraph that is left.
    pub paragraph: u32,
    /// Its text.
    pub text: String,
    /// The offset at which the text of the last joined paragraph starts.
    pub junction: usize,
}

/// Lines pasted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct LinesPasted {
    /// Paragraphs the lines made, from the first of the span on.
    pub paragraphs: usize,
}

/// A page or column break deleted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct BreakDeleted {
    /// The paragraph.
    pub paragraph: u32,
    /// The paragraph held only the break and is gone with it.
    pub dropped: bool,
    /// The text of the paragraph that has the number now.
    pub text: String,
}

/// Paragraphs put back.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ParagraphsRestored {
    /// The text of the first one.
    pub text: String,
}

/// A paragraph whose text can be edited.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ParagraphCheck {
    /// The paragraph.
    pub paragraph: u32,
    /// Its links as `[start, end)` in UTF-16 units of the text. An edit across the start or the
    /// end of one is refused.
    pub links: Vec<[usize; 2]>,
    /// The results of its fields, given the same way. Text is typed around them, never into them.
    pub fields: Vec<[usize; 2]>,
}

/// `ranges` of characters of `text` in UTF-16 units, as a web page counts.
fn utf16_ranges(text: &str, ranges: &[(usize, usize)]) -> Vec<[usize; 2]> {
    let mut at = Vec::with_capacity(text.len() + 1);
    let mut u = 0usize;
    for c in text.chars() {
        at.push(u);
        u += c.len_utf16();
    }
    at.push(u);
    let of = |i: usize| at.get(i).copied().unwrap_or(u);
    ranges.iter().map(|&(a, b)| [of(a), of(b)]).collect()
}

impl Session {
    /// Whether paragraph `paragraph`, read as `expected` in version `base`, can be edited. Only
    /// an edit next to a link may still be refused. Nothing is written.
    pub fn check_paragraph(
        &self,
        t: &Target,
        paragraph: u32,
        expected: &str,
        base: &Version,
    ) -> Result<ParagraphCheck, DocumentEditError> {
        let package = self.document_package_at(t, base)?;
        let info = edit::check_paragraph(&package, paragraph, expected)?;
        Ok(ParagraphCheck {
            paragraph,
            links: utf16_ranges(&info.text, &info.links),
            fields: utf16_ranges(&info.text, &info.fields),
        })
    }

    /// Writes the new text of a paragraph. The writes of one `burst` of typing are one step to
    /// undo ([`typing_burst`](crate::typing_burst)).
    pub fn type_paragraph(
        &self,
        t: &Target,
        typed: &TypedText<'_>,
        burst: Option<&str>,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<TextTyped>, DocumentEditError> {
        let options = DocumentOptions {
            burst,
            ..DocumentOptions::default()
        };
        let TypedText {
            paragraph,
            expected,
            text,
            caret,
        } = *typed;
        let written = self.write_document_edit(t, base, options, m, |package| {
            let e = edit::edit_paragraph_text_at(package, paragraph, expected, text, caret)?;
            let done = TextTyped {
                paragraph,
                previous: e.previous,
                text: e.text,
            };
            Ok((e.edited, done))
        })?;
        // The text written can be shorter than the one asked for; the caret counts in that one.
        let now = written.done.text.as_str();
        let caret = caret.filter(|_| now == text);
        let caret = caret.unwrap_or_else(|| typed_to(expected, now));
        let ask = typed_ask(paragraph, 1, &[now], (0, caret));
        self.follow_typed(t, base, &[expected], &ask, &written.document);
        Ok(written)
    }

    /// Writes the new texts of several paragraphs in one write: all of them or none. Each is named
    /// once, by its number before the write. A line break that is new begins a paragraph, as in
    /// [`paste_paragraphs`](Session::paste_paragraphs).
    pub fn type_paragraphs(
        &self,
        t: &Target,
        texts: &[TypedText<'_>],
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<TextsTyped, DocumentEditError> {
        let mut list = Vec::with_capacity(texts.len());
        for p in texts {
            list.push(ParaText {
                index: p.paragraph,
                expected: p.expected,
                text: p.text,
                caret: p.caret,
            });
        }
        // Why the edit stopped without a write: a refused text, or none that is new.
        let mut stopped: Option<Option<PlaceRefused>> = None;
        let options = DocumentOptions::default();
        let done = self.write_document_edit(t, base, options, m, |package| {
            let (why, refusal) = match edit_texts(package, &list)? {
                TextsEdited::Written { edited, written } => return Ok((*edited, written)),
                TextsEdited::Unchanged => (None, edit::ParaRefusal::NoChange),
                TextsEdited::Refused(r) => (Some(r), r.refusal),
            };
            stopped = Some(why);
            Err(refusal.into())
        });
        match (done, stopped) {
            (Ok(w), _) => Ok(TextsTyped {
                document: Some(w.document),
                written: w.done,
                refused: None,
            }),
            (Err(DocumentEditError::Refused(_)), Some(refused)) => Ok(TextsTyped {
                document: None,
                written: 0,
                refused,
            }),
            (Err(e), _) => Err(e),
        }
    }

    /// Splits a paragraph at `at`, as Enter does.
    pub fn split_paragraph(
        &self,
        t: &Target,
        at: &TextPlace<'_>,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<ParagraphSplit>, DocumentEditError> {
        let options = DocumentOptions::default();
        let written = self.write_document_edit(t, base, options, m, |package| {
            let e = split::split_paragraph(package, at.paragraph, at.expected, at.offset)?;
            let done = ParagraphSplit {
                paragraph: at.paragraph,
                first: e.first,
                second: e.second,
            };
            Ok((e.edited, done))
        })?;
        let halves = [written.done.first.as_str(), written.done.second.as_str()];
        let ask = typed_ask(at.paragraph, 1, &halves, (1, 0));
        self.follow_typed(t, base, &[at.expected], &ask, &written.document);
        Ok(written)
    }

    /// Writes the new text of a paragraph and splits it at character `at` of that text, in one
    /// write: Enter while typed text is not written yet.
    pub fn split_typed_paragraph(
        &self,
        t: &Target,
        typed: &TypedText<'_>,
        at: usize,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<ParagraphSplit>, DocumentEditError> {
        let TypedText {
            paragraph,
            expected,
            text,
            caret,
        } = *typed;
        let options = DocumentOptions::default();
        let written = self.write_document_edit(t, base, options, m, |package| {
            let e = split::split_paragraph_typed(package, paragraph, expected, text, caret, at)?;
            let done = ParagraphSplit {
                paragraph,
                first: e.first,
                second: e.second,
            };
            Ok((e.edited, done))
        })?;
        let halves = [written.done.first.as_str(), written.done.second.as_str()];
        // As in `type_paragraph`.
        let now = halves.concat();
        let caret = caret.filter(|_| now == text);
        let caret = caret.unwrap_or_else(|| typed_to(expected, &now));
        let first = halves[0].chars().count();
        let caret = match caret <= first {
            true => (0, caret),
            false => (1, caret - first),
        };
        let ask = typed_ask(paragraph, 1, &halves, caret);
        self.follow_typed(t, base, &[expected], &ask, &written.document);
        Ok(written)
    }

    /// Joins paragraph `paragraph`, read as `expected`, with the next one, read as `next`.
    pub fn join_paragraphs(
        &self,
        t: &Target,
        paragraph: u32,
        (expected, next): (&str, &str),
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<ParagraphsJoined>, DocumentEditError> {
        let options = DocumentOptions::default();
        let written = self.write_document_edit(t, base, options, m, |package| {
            let e = split::merge_paragraphs(package, paragraph, expected, next)?;
            let done = ParagraphsJoined {
                paragraph,
                text: e.text,
                junction: e.junction,
            };
            Ok((e.edited, done))
        })?;
        let caret = (0, written.done.junction);
        let ask = typed_ask(paragraph, 2, &[&written.done.text], caret);
        self.follow_typed(t, base, &[expected, next], &ask, &written.document);
        Ok(written)
    }

    /// Pastes two or more lines, each a list of runs, at the caret or over the text of `span`.
    pub fn paste_paragraphs(
        &self,
        t: &Target,
        span: &Span,
        lines: &[Vec<PasteRun>],
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<LinesPasted>, DocumentEditError> {
        let options = DocumentOptions::default();
        self.write_document_edit(t, base, options, m, |package| {
            let e = amba_office::docx::owner_paste::paste_paragraphs(package, span, lines)?;
            let done = LinesPasted {
                paragraphs: e.paragraphs,
            };
            Ok((e.edited, done))
        })
    }

    /// Deletes the page or column break at `at`. With `drop`, a paragraph that holds nothing else
    /// goes too.
    pub fn delete_break(
        &self,
        t: &Target,
        at: &TextPlace<'_>,
        drop: bool,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<BreakDeleted>, DocumentEditError> {
        let options = DocumentOptions::default();
        let written = self.write_document_edit(t, base, options, m, |package| {
            let e = delete::delete_break(package, at.paragraph, at.expected, at.offset, drop)?;
            let done = BreakDeleted {
                paragraph: at.paragraph,
                dropped: e.dropped,
                text: e.text,
            };
            Ok((e.edited, done))
        })?;
        let (text, gone) = (written.done.text.as_str(), written.done.dropped);
        let (old, caret) = match gone {
            true => (vec![at.expected, text], 0),
            false => (vec![at.expected], at.offset),
        };
        let gone = TypedBreak {
            paragraph: 0,
            offset: at.offset as u32,
            drop: gone,
        };
        let ask = typed_ask(at.paragraph, old.len(), &[text], (0, caret)).without_break(gone);
        self.follow_typed(t, base, &old, &ask, &written.document);
        Ok(written)
    }

    /// Deletes the text of `span`, which reaches over several paragraphs, and joins its ends.
    pub fn delete_text_range(
        &self,
        t: &Target,
        span: &Span,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<ParagraphsJoined>, DocumentEditError> {
        let options = DocumentOptions::default();
        let written = self.write_document_edit(t, base, options, m, |package| {
            let e = delete::delete_range(
                package,
                span.from,
                &span.from_text,
                span.from_offset,
                span.to,
                &span.to_text,
                span.to_offset,
            )?;
            let done = ParagraphsJoined {
                paragraph: span.from,
                text: e.text,
                junction: e.junction,
            };
            Ok((e.edited, done))
        })?;
        if span.from < span.to {
            let count = (span.to - span.from) as usize + 1;
            let caret = (0, written.done.junction);
            let ask = typed_ask(span.from, count, &[&written.done.text], caret);
            let ends = [span.from_text.as_str(), span.to_text.as_str()];
            self.follow_typed(t, base, &ends, &ask, &written.document);
        }
        Ok(written)
    }

    /// The text that [`delete_text_range`](Session::delete_text_range) would leave in the joined
    /// paragraph, or its refusal, for the document at version `base`. Nothing is written.
    pub fn check_text_range(
        &self,
        t: &Target,
        span: &Span,
        base: &Version,
    ) -> Result<String, DocumentEditError> {
        let package = self.document_package_at(t, base)?;
        let text = delete::check_range(
            &package,
            span.from,
            &span.from_text,
            span.from_offset,
            span.to,
            &span.to_text,
            span.to_offset,
        )?;
        Ok(text)
    }

    /// The document as it was before the change that `by` made with revision `rev`, as a `.docx`
    /// package. Undoing a deletion takes its paragraphs from there
    /// ([`restore_paragraphs`](Session::restore_paragraphs)), so that what was typed since stays.
    /// Someone else's revision is refused with the code `not_yours`.
    pub fn document_before(
        &self,
        t: &Target,
        rev: &RevisionId,
        by: &Actor,
    ) -> Result<Vec<u8>, SessionError> {
        crate::document::package_of(&t.path, self.bytes_before(t, rev, by)?)
    }

    /// Puts paragraphs back as they were, in place of one.
    pub fn restore_paragraphs(
        &self,
        t: &Target,
        r: &Restore<'_>,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<DocumentEdit<ParagraphsRestored>, DocumentEditError> {
        let options = DocumentOptions::default();
        self.write_document_edit(t, base, options, m, |package| {
            let e =
                delete::restore_paragraphs(package, r.before, r.paragraph, r.expected, r.count)?;
            Ok((e.edited, ParagraphsRestored { text: e.text }))
        })
    }
}
