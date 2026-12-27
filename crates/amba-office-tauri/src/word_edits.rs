//! What the page writes in a text document. Each edit is a finished save and one change to undo;
//! a burst of typing is one change together. Undo is `edits::undo`.

use std::time::{SystemTime, UNIX_EPOCH};

use amba_office_session::document_format::{FormatChange, ListAction, PageFieldKind, PageSetupIn};
use amba_office_session::document_objects::{
    new_table, PastedTable, PicturePlace, SelectionEnd, TableEdit,
};
use amba_office_session::document_review::{
    review_request, Byline, CommentAction, ReplaceParagraph,
};
use amba_office_session::document_text::{
    scope_of, within, ParaTarget, PasteRun, PlaceRefused, Restore, Span, TextPlace, TypedText,
};
use amba_office_session::{
    Actor, DocumentEdit, DocumentEditError, DocumentOutcome, Precondition, RevisionId, Session,
    SessionError, Target, Version, WriteMeta,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::edits::{check_picture, fields, writing, Written, TOOL};
use crate::notes::signature;
use crate::{blocking, word, App, Office, Result};

/// A place in the text: the paragraph, its text as the page read it, and an offset in that text
/// in characters.
#[derive(Debug, Clone, Deserialize)]
pub struct At {
    pub paragraph: u32,
    pub expected: String,
    pub offset: usize,
}

impl At {
    fn place(&self) -> TextPlace<'_> {
        TextPlace::new(self.paragraph, &self.expected, self.offset)
    }
}

/// The new text of one of several paragraphs. A new line break begins a paragraph.
#[derive(Debug, Clone, Deserialize)]
pub struct Place {
    pub paragraph: u32,
    /// Its text as the page read it.
    pub expected: String,
    pub text: String,
    /// Where the typed text ends, in characters.
    pub caret: Option<usize>,
}

impl Place {
    fn typed(&self) -> TypedText<'_> {
        TypedText {
            paragraph: self.paragraph,
            expected: &self.expected,
            text: &self.text,
            caret: self.caret,
        }
    }
}

/// Why none of several texts was written: the first that does not fit, by its place in the list.
fn refused(r: &PlaceRefused) -> Value {
    // `changed`: another text stands there now.
    let reason = if r.is_changed() {
        "changed"
    } else {
        r.refusal.code()
    };
    let mut why = json!({ "place": r.place, "paragraph": r.index, "reason": reason });
    if let Some(detail) = r.refusal.detail() {
        why["detail"] = detail.into();
    }
    why
}

/// What a [`WordEdit::Replace`] answers.
fn counted(replaced: usize, tracked: usize, other: usize) -> Map<String, Value> {
    let counts = json!({
        "replaced": replaced, "skippedTracked": tracked, "skippedOther": other,
    });
    counts.as_object().cloned().unwrap_or_default()
}

/// A picture in the text: the paragraph, its text as the page read it, and which of the
/// paragraph's pictures it is, from 0.
#[derive(Debug, Clone, Deserialize)]
pub struct Picture {
    pub paragraph: u32,
    pub expected: String,
    pub index: u32,
}

impl Picture {
    fn place(&self) -> PicturePlace<'_> {
        PicturePlace {
            paragraph: self.paragraph,
            expected: &self.expected,
            index: self.index,
        }
    }
}

/// An edit of a document as the page asks for it. The session decides whether it can be made.
#[derive(Debug, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum WordEdit {
    /// The new text of a paragraph. `caret`: where the typed text ends. Texts with the same
    /// `burst` are one change to undo.
    Type {
        paragraph: u32,
        expected: String,
        text: String,
        caret: Option<usize>,
        burst: Option<String>,
    },
    /// Enter. With `text`, that is typed first, and the offset counts in it.
    Split {
        at: At,
        text: Option<String>,
        caret: Option<usize>,
    },
    /// The next paragraph, read as `expectedNext`, joins this one.
    Join {
        paragraph: u32,
        expected: String,
        expected_next: String,
    },
    Paste {
        range: Span,
        lines: Vec<Vec<PasteRun>>,
    },
    /// `drop`: the paragraph, which holds nothing else, goes too.
    DeleteBreak {
        at: At,
        drop: bool,
    },
    DeleteRange {
        range: Span,
    },
    /// Paragraphs as they were before the change `revision`, in place of one.
    Restore {
        revision: String,
        paragraph: u32,
        expected: String,
        count: u32,
    },
    /// Matches in `paragraphs` become `with`; those that cannot are skipped and counted. Or new
    /// texts of several paragraphs, `places`: all of them, or none when one does not fit, which
    /// `refused` then names.
    Replace {
        paragraphs: Vec<ReplaceParagraph>,
        with: String,
        places: Option<Vec<Place>>,
    },
    Format {
        range: Span,
        change: FormatChange,
    },
    List {
        range: Span,
        action: ListAction,
    },
    /// `action`: `accept` or `reject`; `ids`: those of the tracked changes, or `"all"`.
    Review {
        action: String,
        ids: Value,
    },
    AddComment {
        range: Span,
        text: String,
        author: String,
    },
    ReplyComment {
        id: String,
        text: String,
        author: String,
    },
    ResolveComment {
        id: String,
        done: bool,
    },
    DeleteComment {
        id: String,
    },
    /// `note`: `footnote` or `endnote`.
    InsertNote {
        at: At,
        note: String,
    },
    /// Deletes text together with the references in it and their notes; `text` is what is left.
    DeleteNoteRefs {
        paragraph: u32,
        expected: String,
        text: String,
    },
    ResizePicture {
        picture: Picture,
        width_pt: f64,
    },
    RemovePicture {
        picture: Picture,
    },
    /// An empty table of `rows` and `cols`, or a `pasted` one. `to`: the end of the selection it
    /// takes the place of.
    InsertTable {
        at: At,
        to: Option<SelectionEnd>,
        rows: Option<usize>,
        cols: Option<usize>,
        pasted: Option<PastedTable>,
    },
    PasteCells {
        table: usize,
        row: usize,
        col: usize,
        pasted: PastedTable,
    },
    EditTable {
        edit: TableEdit,
    },
    InsertPageBreak {
        at: At,
    },
    PageSetup {
        setup: PageSetupIn,
    },
    /// `part`: `header` or `footer`; `pages`: `default`, `first` or `even`; `section`: from 1,
    /// the last one when left out.
    AddHeaderFooter {
        part: String,
        pages: Option<String>,
        section: Option<usize>,
    },
    TitlePage {
        section: Option<usize>,
        on: bool,
    },
    /// `field`: `page` or `pageOfTotal`.
    InsertPageField {
        at: At,
        field: String,
        prefix: String,
    },
    UpdateToc,
    InsertToc {
        at: At,
    },
}

/// The write, unless there was nothing to write, and what the edit says of itself.
type Done = std::result::Result<(Option<DocumentOutcome>, Map<String, Value>), DocumentEditError>;

fn done<T: Serialize>(edit: std::result::Result<DocumentEdit<T>, DocumentEditError>) -> Done {
    let edit = edit?;
    Ok((Some(edit.document), fields(&edit.done)))
}

/// `at` seconds after 1970 as `2026-01-02T03:04:05Z`.
fn utc(at: u64) -> String {
    let (days, s) = (at / 86_400, at % 86_400);
    // Years that begin in March: a leap day is then the last day of its year.
    let days = days + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + u64::from(month <= 2);
    let (h, m, s) = (s / 3_600, s / 60 % 60, s % 60);
    format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}Z")
}

fn now() -> String {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    utc(since.map_or(0, |d| d.as_secs()))
}

impl WordEdit {
    fn is_typing(&self) -> bool {
        matches!(self, WordEdit::Type { .. })
    }

    fn write(&self, s: &Session, t: &Target, base: &Precondition, m: &WriteMeta<'_>) -> Done {
        let comment = |action: CommentAction<'_>, author: &str| {
            let date = now();
            let date = &date;
            done(s.comment_document(t, &action, &Byline { author, date }, base, m))
        };
        match self {
            WordEdit::Type {
                paragraph,
                expected,
                text,
                caret,
                burst,
            } => {
                let typed = TypedText {
                    paragraph: *paragraph,
                    expected,
                    text,
                    caret: *caret,
                };
                done(s.type_paragraph(t, &typed, burst.as_deref(), base, m))
            }
            WordEdit::Split {
                at,
                text: None,
                caret: _,
            } => done(s.split_paragraph(t, &at.place(), base, m)),
            WordEdit::Split {
                at,
                text: Some(text),
                caret,
            } => {
                let typed = TypedText {
                    paragraph: at.paragraph,
                    expected: &at.expected,
                    text,
                    caret: *caret,
                };
                done(s.split_typed_paragraph(t, &typed, at.offset, base, m))
            }
            WordEdit::Join {
                paragraph,
                expected,
                expected_next,
            } => done(s.join_paragraphs(t, *paragraph, (expected, expected_next), base, m)),
            WordEdit::Paste { range, lines } => done(s.paste_paragraphs(t, range, lines, base, m)),
            WordEdit::DeleteBreak { at, drop } => {
                done(s.delete_break(t, &at.place(), *drop, base, m))
            }
            WordEdit::DeleteRange { range } => done(s.delete_text_range(t, range, base, m)),
            WordEdit::Restore {
                revision,
                paragraph,
                expected,
                count,
            } => {
                let before = s.document_before(t, &RevisionId::new(revision.as_str()), m.actor);
                let before = before.map_err(|e| match e {
                    SessionError::NotFound => SessionError::invalid(
                        "undo_gone",
                        "the copy to undo with is no longer kept",
                    ),
                    e => e,
                })?;
                let r = Restore {
                    before: &before,
                    paragraph: *paragraph,
                    expected,
                    count: *count,
                };
                done(s.restore_paragraphs(t, &r, base, m))
            }
            WordEdit::Replace {
                paragraphs,
                with,
                places: None,
            } => {
                let out = s.replace_in_document(t, paragraphs, with, base, m)?;
                let c = out.counts;
                let counts = counted(c.replaced, c.skipped_tracked, c.skipped_other);
                Ok((out.document, counts))
            }
            WordEdit::Replace {
                paragraphs,
                with: _,
                places: Some(places),
            } => {
                if !paragraphs.is_empty() {
                    let why = "either matches or places";
                    return Err(SessionError::invalid("bad_request", why).into());
                }
                let texts: Vec<_> = places.iter().map(Place::typed).collect();
                let out = s.type_paragraphs(t, &texts, base, m)?;
                let mut said = counted(out.written, 0, 0);
                if let Some(r) = &out.refused {
                    said.insert("refused".into(), refused(r));
                }
                Ok((out.document, said))
            }
            WordEdit::Format { range, change } => {
                done(s.format_document(t, range, change, base, m))
            }
            WordEdit::List { range, action } => {
                done(s.edit_document_list(t, range, *action, base, m))
            }
            WordEdit::Review { action, ids } => {
                let (action, changes) = review_request(action, ids)?;
                done(s.review_document(t, action, &changes, base, m))
            }
            WordEdit::AddComment {
                range: span,
                text,
                author,
            } => comment(CommentAction::Add { span, text }, author),
            WordEdit::ReplyComment {
                id: to,
                text,
                author,
            } => comment(CommentAction::Reply { to, text }, author),
            WordEdit::ResolveComment { id, done } => {
                comment(CommentAction::Done { id, done: *done }, "")
            }
            WordEdit::DeleteComment { id } => comment(CommentAction::Delete { id }, ""),
            WordEdit::InsertNote { at, note } => {
                done(s.insert_document_note(t, &at.place(), note, base, m))
            }
            WordEdit::DeleteNoteRefs {
                paragraph,
                expected,
                text,
            } => done(s.delete_document_note_refs(t, *paragraph, (expected, text), base, m)),
            WordEdit::ResizePicture { picture, width_pt } => {
                done(s.resize_document_picture(t, &picture.place(), *width_pt, base, m))
            }
            WordEdit::RemovePicture { picture } => {
                done(s.remove_document_picture(t, &picture.place(), base, m))
            }
            WordEdit::InsertTable {
                at,
                to,
                rows,
                cols,
                pasted,
            } => {
                let table = new_table(pasted.clone(), *rows, *cols)?;
                done(s.insert_document_table(t, &at.place(), to.as_ref(), &table, base, m))
            }
            WordEdit::PasteCells {
                table,
                row,
                col,
                pasted,
            } => done(s.fill_document_table(t, *table, (*row, *col), pasted, base, m)),
            WordEdit::EditTable { edit } => done(s.edit_document_table(t, edit, base, m)),
            WordEdit::InsertPageBreak { at } => done(s.insert_page_break(t, &at.place(), base, m)),
            WordEdit::PageSetup { setup } => done(s.set_document_page(t, setup, base, m)),
            WordEdit::AddHeaderFooter {
                part,
                pages,
                section,
            } => {
                let pages = pages.as_deref().unwrap_or("default");
                done(s.add_header_footer(t, (part, pages), *section, base, m))
            }
            WordEdit::TitlePage { section, on } => {
                done(s.set_title_page(t, *section, *on, base, m))
            }
            WordEdit::InsertPageField { at, field, prefix } => {
                let field = PageFieldKind::parse(field)?;
                done(s.insert_page_number(t, &at.place(), field, prefix, base, m))
            }
            WordEdit::UpdateToc => done(s.update_toc(t, base, m)),
            WordEdit::InsertToc { at } => done(s.insert_toc(t, &at.place(), base, m)),
        }
    }
}

/// Runs a write of the document `id`, which the page read as `base`.
fn save(
    s: &Office,
    id: &str,
    base: &str,
    target: &Option<ParaTarget>,
    write: impl FnOnce(&Session, &Target, &Precondition, &WriteMeta<'_>) -> Done,
) -> Result<Written> {
    let t = s.files.writable(id)?;
    let version = Version::from(base);
    let (document, done) = writing(s, &t, &version, || {
        let meta = WriteMeta::new(&Actor::Owner, TOOL);
        let base = Precondition::Version(version.clone());
        within(&scope_of(target), || write(&s.session, &t, &base, &meta))
    })?;
    let write = document.as_ref().map(|d| &d.write);
    Ok(Written::of(base, write, done))
}

pub fn edit(
    s: &Office,
    id: &str,
    mut edit: WordEdit,
    base: &str,
    target: &Option<ParaTarget>,
) -> Result<Written> {
    if let WordEdit::AddComment { author, .. } | WordEdit::ReplyComment { author, .. } = &mut edit {
        *author = signature(author)?;
    }
    save(s, id, base, target, |s, t, base, m| {
        edit.write(s, t, base, m)
    })
}

/// Puts the PNG, JPEG or GIF picture `bytes` into the text.
pub fn insert_picture(
    s: &Office,
    id: &str,
    at: &At,
    bytes: &[u8],
    base: &str,
    target: &Option<ParaTarget>,
) -> Result<Written> {
    check_picture(bytes)?;
    save(s, id, base, target, |s, t, base, m| {
        done(s.insert_document_picture(t, &at.place(), bytes, base, m))
    })
}

#[tauri::command(async, rename = "word_edit")]
pub async fn word_edit_command(
    app: App<'_>,
    id: String,
    edit: WordEdit,
    base: String,
    target: Option<ParaTarget>,
) -> Result<Written> {
    let office = std::sync::Arc::clone(&app);
    let (file, typing) = (id.clone(), edit.is_typing());
    let saved = blocking(app, move |s| self::edit(s, &id, edit, &base, &target)).await?;
    if typing {
        // The page asks for the new layout after a pause. Nobody waits for this.
        let version = saved.file_version.clone();
        tauri::async_runtime::spawn_blocking(move || word::prepare(&office, &file, &version));
    }
    Ok(saved)
}

/// Apart from the other edits, whose JSON would hold the bytes twice.
#[tauri::command(async, rename = "word_insert_picture")]
pub async fn word_insert_picture_command(
    app: App<'_>,
    id: String,
    at: At,
    bytes: Vec<u8>,
    base: String,
    target: Option<ParaTarget>,
) -> Result<Written> {
    blocking(app, move |s| {
        insert_picture(s, &id, &at, &bytes, &base, &target)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::utc;

    #[test]
    fn a_time_is_written_as_a_date_of_the_calendar() {
        for (at, text) in [
            (0, "1970-01-01T00:00:00Z"),
            (951_782_399, "2000-02-28T23:59:59Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (951_868_800, "2000-03-01T00:00:00Z"),
            (1_767_323_045, "2026-01-02T03:04:05Z"),
            (1_798_761_599, "2026-12-31T23:59:59Z"),
            (4_107_542_400, "2100-03-01T00:00:00Z"),
        ] {
            assert_eq!(utc(at), text);
        }
    }
}
