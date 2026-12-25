//! The edits of a page view: each is one write with one step to undo, and one that is refused,
//! stale or without effect leaves the file and the history alone.

use amba_office::doc::test_writer::{sample, Pieces};
use amba_office::docx::owner_page::SizeIn;
use amba_office::docx::owner_table::PasteCell;
use amba_office::docx::para_edit::ParaRefusal;
use amba_office::docx::table_edit::RowSide;
use amba_office::docx::test_support::{mini, mini_hf, part_text, table_cells, texts};
use amba_office::pptx::test_support::png;
use serde_json::json;

use crate::atomic::fault;
use crate::document_format::{FormatChange, ListAction, PageFieldKind, PageSetupIn};
use crate::document_objects::{new_table, PastedTable, PicturePlace, TableEdit};
use crate::document_review::{
    review_request, Byline, CommentAction, ReplaceParagraph, ReviewAction, ReviewTarget,
};
use crate::document_text::{within, ParaTarget, PasteRun, Restore, Span, TextPlace, TypedText};
use crate::test_store::{refusal, write_outside, Desk};
use crate::{
    Actor, DocKind, DocumentEdit, DocumentEditError, DocumentOutcome, Hash, Holder, Precondition,
    RevisionId, SessionError, Version, WriteMeta,
};

const BODY: &str = r#"<w:p><w:r><w:t>First line</w:t></w:r></w:p><w:p><w:r><w:t>Second line</w:t></w:r></w:p><w:p><w:r><w:br w:type="page"/></w:r></w:p><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Chapter</w:t></w:r></w:p>"#;
const TRACKED: &str = r#"<w:p><w:r><w:t xml:space="preserve">Pay </w:t></w:r><w:del w:id="1" w:author="A" w:date="2026-01-02T03:04:05Z"><w:r><w:delText>10</w:delText></w:r></w:del><w:ins w:id="2" w:author="A" w:date="2026-01-02T03:04:05Z"><w:r><w:t>12</w:t></w:r></w:ins></w:p>"#;
/// A table of contents that names another page than the one its heading is on.
const OLD_CONTENTS: &str = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-3" \h </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>Chapter</w:t></w:r><w:r><w:tab/></w:r><w:r><w:t>9</w:t></w:r></w:p><w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Chapter</w:t></w:r></w:p>"#;
const BY: Byline<'static> = Byline {
    author: "Writer",
    date: "2026-01-02T03:04:05Z",
};

type Written = Result<DocumentOutcome, DocumentEditError>;
type Write = Box<dyn Fn(&Desk, &Precondition) -> Written>;

fn page() -> WriteMeta<'static> {
    WriteMeta::new(&Actor::Owner, "page")
}

fn now(d: &Desk) -> Precondition {
    Precondition::Version(d.version())
}

fn plain<T>(done: Result<DocumentEdit<T>, DocumentEditError>) -> Written {
    done.map(|e| e.document)
}

fn revision(out: &DocumentOutcome) -> RevisionId {
    out.write.recorded.revision().expect("a revision").clone()
}

/// From character `a` of the first paragraph to character `b` of the second.
fn span(a: usize, b: usize) -> Span {
    Span {
        from: 0,
        from_text: "First line".into(),
        from_offset: a,
        to: 1,
        to_text: "Second line".into(),
        to_offset: b,
    }
}

fn first(offset: usize) -> TextPlace<'static> {
    TextPlace::new(0, "First line", offset)
}

fn typed(text: &str) -> TypedText<'_> {
    TypedText {
        paragraph: 0,
        expected: "First line",
        text,
        caret: None,
    }
}

fn footer() -> ParaTarget {
    ParaTarget::Part {
        part: "word/footer1.xml".into(),
    }
}

/// What `edit` makes of the document `bytes`.
fn after(bytes: Vec<u8>, edit: impl FnOnce(&Desk) -> Written) -> Vec<u8> {
    let d = Desk::new("a.docx", bytes);
    edit(&d).unwrap();
    d.bytes()
}

/// `n` revisions that lead without a gap from the first content to the file, and nothing left in
/// the folder.
fn check(d: &Desk, n: usize) {
    let kept = d.host.kept.lock().unwrap();
    assert_eq!(kept.len(), n, "revisions");
    let mut at = Hash::of(&d.original);
    for k in &*kept {
        assert_eq!(k.info.kind, DocKind::Document);
        assert_eq!(k.info.before_hash, at);
        at = k.info.after_hash.unwrap();
    }
    assert_eq!(at, Hash::of(&d.bytes()), "the last revision is the file");
    assert_eq!(d.names().len(), 1, "no temporary file");
}

fn untouched(d: &Desk) {
    assert!(d.bytes() == d.original, "the file is as it was");
    check(d, 0);
}

/// Every kind of edit, with a document it applies to.
fn writes() -> Vec<(&'static str, Vec<u8>, Write)> {
    fn w(f: impl Fn(&Desk, &Precondition) -> Written + 'static) -> Write {
        Box::new(f)
    }
    let body = || mini(BODY);
    let picture = after(body(), |d| {
        plain(
            d.session
                .insert_document_picture(&d.target, &first(5), &png(), &now(d), &page()),
        )
    });
    let noted = after(body(), |d| {
        plain(
            d.session
                .insert_document_note(&d.target, &first(5), "footnote", &now(d), &page()),
        )
    });
    let table = after(body(), |d| {
        let t = new_table(None, Some(2), Some(3)).unwrap();
        plain(
            d.session
                .insert_document_table(&d.target, &first(5), None, &t, &now(d), &page()),
        )
    });
    let commented = after(body(), |d| {
        let (span, text) = (&span(0, 3), "Check this");
        let add = CommentAction::Add { span, text };
        plain(
            d.session
                .comment_document(&d.target, &add, &BY, &now(d), &page()),
        )
    });
    let comment = |action: CommentAction<'static>| {
        w(move |d, base| {
            plain(
                d.session
                    .comment_document(&d.target, &action, &BY, base, &page()),
            )
        })
    };
    let picture_at = PicturePlace {
        paragraph: 1,
        expected: "\u{FFFC}",
        index: 0,
    };
    vec![
        (
            "type",
            body(),
            w(|d, base| {
                let typed = typed("First new line");
                plain(
                    d.session
                        .type_paragraph(&d.target, &typed, None, base, &page()),
                )
            }),
        ),
        (
            "split",
            body(),
            w(|d, base| {
                plain(
                    d.session
                        .split_paragraph(&d.target, &first(5), base, &page()),
                )
            }),
        ),
        (
            "type and split",
            body(),
            w(|d, base| {
                let typed = typed("First new line");
                plain(
                    d.session
                        .split_typed_paragraph(&d.target, &typed, 5, base, &page()),
                )
            }),
        ),
        (
            "join",
            body(),
            w(|d, base| {
                let read = ("First line", "Second line");
                plain(d.session.join_paragraphs(&d.target, 0, read, base, &page()))
            }),
        ),
        (
            "paste",
            body(),
            w(|d, base| {
                let line = |text: &str| {
                    vec![PasteRun {
                        text: text.into(),
                        ..PasteRun::default()
                    }]
                };
                let lines = [line("one"), line("two")];
                plain(
                    d.session
                        .paste_paragraphs(&d.target, &span(3, 3), &lines, base, &page()),
                )
            }),
        ),
        (
            "delete a break",
            body(),
            w(|d, base| {
                let at = TextPlace::new(2, "", 0);
                plain(d.session.delete_break(&d.target, &at, true, base, &page()))
            }),
        ),
        (
            "delete a range",
            body(),
            w(|d, base| {
                plain(
                    d.session
                        .delete_text_range(&d.target, &span(3, 3), base, &page()),
                )
            }),
        ),
        (
            "restore",
            body(),
            w(|d, base| {
                let before = mini("<w:p><w:r><w:t>Older line</w:t></w:r></w:p>");
                let r = Restore {
                    before: &before,
                    paragraph: 0,
                    expected: "First line",
                    count: 1,
                };
                plain(d.session.restore_paragraphs(&d.target, &r, base, &page()))
            }),
        ),
        (
            "format",
            body(),
            w(|d, base| {
                let bold = FormatChange {
                    bold: Some(true),
                    ..FormatChange::default()
                };
                plain(
                    d.session
                        .format_document(&d.target, &span(0, 3), &bold, base, &page()),
                )
            }),
        ),
        (
            "list",
            body(),
            w(|d, base| {
                let (span, action) = (span(0, 3), ListAction::Bullet);
                plain(
                    d.session
                        .edit_document_list(&d.target, &span, action, base, &page()),
                )
            }),
        ),
        (
            "header",
            body(),
            w(|d, base| {
                let which = ("header", "default");
                plain(
                    d.session
                        .add_header_footer(&d.target, which, None, base, &page()),
                )
            }),
        ),
        (
            "title page",
            body(),
            w(|d, base| {
                plain(
                    d.session
                        .set_title_page(&d.target, None, true, base, &page()),
                )
            }),
        ),
        (
            "page number",
            mini_hf(
                BODY,
                "<w:p><w:r><w:t>Head</w:t></w:r></w:p>",
                "<w:p><w:r><w:t>Foot</w:t></w:r></w:p>",
            ),
            w(|d, base| {
                let (at, kind) = (TextPlace::new(0, "Foot", 4), PageFieldKind::PageOfTotal);
                within(&footer().scope(), || {
                    plain(d.session.insert_page_number(
                        &d.target,
                        &at,
                        kind,
                        "Page ",
                        base,
                        &page(),
                    ))
                })
            }),
        ),
        (
            "page setup",
            body(),
            w(|d, base| {
                let a5 = PageSetupIn {
                    size: Some(SizeIn::Named("A5".into())),
                    ..PageSetupIn::default()
                };
                plain(d.session.set_document_page(&d.target, &a5, base, &page()))
            }),
        ),
        (
            "insert a table of contents",
            body(),
            w(|d, base| {
                let at = TextPlace::new(1, "Second line", 0);
                plain(d.session.insert_toc(&d.target, &at, base, &page()))
            }),
        ),
        (
            "update the table of contents",
            mini(OLD_CONTENTS),
            w(|d, base| plain(d.session.update_toc(&d.target, base, &page()))),
        ),
        (
            "insert a picture",
            body(),
            w(|d, base| {
                plain(d.session.insert_document_picture(
                    &d.target,
                    &first(5),
                    &png(),
                    base,
                    &page(),
                ))
            }),
        ),
        (
            "resize a picture",
            picture.clone(),
            w(move |d, base| {
                plain(d.session.resize_document_picture(
                    &d.target,
                    &picture_at,
                    144.0,
                    base,
                    &page(),
                ))
            }),
        ),
        (
            "remove a picture",
            picture,
            w(move |d, base| {
                plain(
                    d.session
                        .remove_document_picture(&d.target, &picture_at, base, &page()),
                )
            }),
        ),
        (
            "insert a table",
            body(),
            w(|d, base| {
                let t = new_table(None, Some(2), Some(3)).unwrap();
                plain(d.session.insert_document_table(
                    &d.target,
                    &first(5),
                    None,
                    &t,
                    base,
                    &page(),
                ))
            }),
        ),
        (
            "fill a table",
            table.clone(),
            w(|d, base| {
                let pasted = cells(&[&["a", "b"]]);
                plain(
                    d.session
                        .fill_document_table(&d.target, 0, (1, 1), &pasted, base, &page()),
                )
            }),
        ),
        (
            "edit a table",
            table,
            w(|d, base| {
                let edit = TableEdit::InsertRows {
                    table: 0,
                    at: 0,
                    count: 1,
                    side: RowSide::Below,
                };
                plain(
                    d.session
                        .edit_document_table(&d.target, &edit, base, &page()),
                )
            }),
        ),
        (
            "page break",
            body(),
            w(|d, base| {
                plain(
                    d.session
                        .insert_page_break(&d.target, &first(5), base, &page()),
                )
            }),
        ),
        (
            "insert a note",
            body(),
            w(|d, base| {
                plain(d.session.insert_document_note(
                    &d.target,
                    &first(5),
                    "footnote",
                    base,
                    &page(),
                ))
            }),
        ),
        (
            "delete a note",
            noted,
            w(|d, base| {
                let read = ("First1 line", "First line");
                plain(
                    d.session
                        .delete_document_note_refs(&d.target, 0, read, base, &page()),
                )
            }),
        ),
        (
            "comment",
            body(),
            w(|d, base| {
                let (span, text) = (&span(0, 3), "Check this");
                let add = CommentAction::Add { span, text };
                plain(
                    d.session
                        .comment_document(&d.target, &add, &BY, base, &page()),
                )
            }),
        ),
        (
            "reply",
            commented.clone(),
            comment(CommentAction::Reply {
                to: "0",
                text: "Done",
            }),
        ),
        (
            "resolve",
            commented.clone(),
            comment(CommentAction::Done {
                id: "0",
                done: true,
            }),
        ),
        (
            "delete a comment",
            commented,
            comment(CommentAction::Delete { id: "0" }),
        ),
        (
            "review",
            mini(TRACKED),
            w(|d, base| {
                let (action, all) = (ReviewAction::Accept, ReviewTarget::All);
                plain(
                    d.session
                        .review_document(&d.target, action, &all, base, &page()),
                )
            }),
        ),
        (
            "replace",
            body(),
            w(|d, base| {
                let done =
                    d.session
                        .replace_in_document(&d.target, &lines(), "row", base, &page())?;
                Ok(done.document.expect("a write"))
            }),
        ),
        (
            "type in several paragraphs",
            body(),
            w(|d, base| {
                let s = &d.session;
                let done = s.type_paragraphs(&d.target, &both(), base, &page())?;
                Ok(done.document.expect("a write"))
            }),
        ),
    ]
}

/// New text for the first two paragraphs, the first with an Enter.
fn both() -> [TypedText<'static>; 2] {
    let second = TypedText {
        paragraph: 1,
        expected: "Second line",
        ..typed("Second row")
    };
    [typed("First line\nand more"), second]
}

/// The word "line" in the first two paragraphs.
fn lines() -> [ReplaceParagraph; 2] {
    let of = |paragraph, expected: &str, at| ReplaceParagraph {
        paragraph,
        expected: expected.into(),
        ranges: vec![[at, at + 4]],
    };
    [of(0, "First line", 6), of(1, "Second line", 7)]
}

fn cells(rows: &[&[&str]]) -> PastedTable {
    let cell = |text: &&str| PasteCell {
        text: text.to_string(),
        ..PasteCell::default()
    };
    PastedTable {
        rows: rows.iter().map(|r| r.iter().map(cell).collect()).collect(),
        ..PastedTable::default()
    }
}

#[test]
fn every_edit_is_one_step_undone_byte_for_byte() {
    for (name, original, write) in writes() {
        let d = Desk::new("a.docx", original);
        let out = write(&d, &now(&d)).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(d.bytes() != d.original, "{name}");
        assert_eq!(out.write.version, Some(d.version()), "{name}");
        check(&d, 1);
        let rev = revision(&out);
        d.session
            .undo(&d.target, &rev, &d.version(), &page())
            .unwrap();
        assert!(d.bytes() == d.original, "{name}");
    }
}

#[test]
fn an_edit_of_another_version_or_a_busy_file_writes_nothing() {
    for (name, original, write) in writes() {
        let d = Desk::new("a.docx", original);
        let stale = write(&d, &Precondition::Version(Version::from("old")));
        assert!(
            matches!(
                stale,
                Err(DocumentEditError::Session(SessionError::Conflict { .. }))
            ),
            "{name}: {stale:?}"
        );
        d.host.on_check(|_, _| Err(Holder::named("agent")));
        let busy = write(&d, &now(&d));
        assert!(
            matches!(
                busy,
                Err(DocumentEditError::Session(SessionError::Busy { .. }))
            ),
            "{name}: {busy:?}"
        );
        untouched(&d);
    }
}

#[test]
fn a_file_changed_just_before_the_swap_is_kept() {
    for (name, original, write) in writes() {
        let d = Desk::new("a.docx", original);
        let theirs = mini("<w:p><w:r><w:t>Someone else</w:t></w:r></w:p>");
        let (path, bytes) = (d.path.clone(), theirs.clone());
        fault::on_rename(move || write_outside(&path, bytes));
        let lost = write(&d, &now(&d));
        assert!(
            matches!(
                lost,
                Err(DocumentEditError::Session(SessionError::Conflict { .. }))
            ),
            "{name}: {lost:?}"
        );
        assert!(d.bytes() == theirs, "{name}");
        assert!(d.host.kept.lock().unwrap().is_empty(), "{name}");
    }
}

#[test]
fn a_refused_edit_and_one_without_effect_write_nothing() {
    let d = Desk::new("a.docx", mini(BODY));
    let (s, t, base) = (&d.session, &d.target, now(&d));
    let same = s.type_paragraph(t, &typed("First line"), None, &base, &page());
    assert_eq!(
        same.unwrap_err(),
        DocumentEditError::Refused(ParaRefusal::NoChange)
    );
    let missing = TextPlace::new(99, "First line", 0);
    let missing = s.split_paragraph(t, &missing, &base, &page());
    let missing = missing.unwrap_err();
    assert_eq!(missing, DocumentEditError::Refused(ParaRefusal::NotFound));
    // For a caller that knows only session errors: the same code and words.
    let (code, message) = refusal::<()>(Err(missing.into()));
    assert_eq!(code, "notFound");
    assert_eq!(message, ParaRefusal::NotFound.message());
    let page_number = s.insert_page_number(t, &first(0), PageFieldKind::Page, "", &base, &page());
    assert!(
        matches!(page_number, Err(DocumentEditError::Refused(_))),
        "{page_number:?}"
    );
    let picture = s.insert_document_picture(t, &first(5), b"not a picture", &base, &page());
    assert!(picture.is_err());
    let bad = s.type_paragraph(t, &typed("x"), Some("not an id!"), &base, &page());
    let Err(DocumentEditError::Session(bad)) = bad else {
        panic!("{bad:?}")
    };
    assert_eq!(refusal::<()>(Err(bad)).0, "bad_burst");
    untouched(&d);
}

#[test]
fn edits_say_what_they_did() {
    let d = Desk::new("a.docx", mini(BODY));
    let (s, t) = (&d.session, &d.target);
    let done = s
        .type_paragraph(t, &typed("First new line"), None, &now(&d), &page())
        .unwrap();
    assert_eq!(
        serde_json::to_value(&done.done).unwrap(),
        json!({ "paragraph": 0, "previous": "First line", "text": "First new line" })
    );
    let at = TextPlace::new(0, "First new line", 5);
    let done = s.split_paragraph(t, &at, &now(&d), &page()).unwrap().done;
    assert_eq!((&*done.first, &*done.second), ("First", " new line"));
    let read = ("First", " new line");
    let done = s.join_paragraphs(t, 0, read, &now(&d), &page()).unwrap();
    assert_eq!(
        serde_json::to_value(&done.done).unwrap(),
        json!({ "paragraph": 0, "text": "First new line", "junction": 5 })
    );
    let table = new_table(Some(cells(&[&["a", "b"], &["c", "d"]])), None, None).unwrap();
    s.insert_document_table(t, &at, None, &table, &now(&d), &page())
        .unwrap();
    let more = cells(&[&["x", "y", "z"], &["v", "w", "u"]]);
    let done = s
        .fill_document_table(t, 0, (1, 0), &more, &now(&d), &page())
        .unwrap()
        .done;
    assert_eq!((done.rows, done.cols, done.added_rows), (3, 2, 1));
    assert_eq!((done.clipped_cols, done.clipped_rows), (1, 0));
    assert_eq!(
        table_cells(&d.bytes(), 0),
        [["a", "b"], ["x", "y"], ["v", "w"]]
    );
    check(&d, 5);
}

#[test]
fn typing_in_one_go_is_one_step() {
    let d = Desk::new("a.docx", mini(BODY));
    let mut last = None;
    let mut read = String::from("First line");
    for more in ["s", " ", "x"] {
        let text = format!("{read}{more}");
        let typed = TypedText {
            paragraph: 0,
            expected: &read,
            text: &text,
            caret: Some(text.chars().count()),
        };
        let out = d
            .session
            .type_paragraph(&d.target, &typed, Some("b1"), &now(&d), &page())
            .unwrap();
        last = Some(revision(&out.document));
        read = text;
    }
    check(&d, 1);
    d.session
        .undo(&d.target, &last.unwrap(), &d.version(), &page())
        .unwrap();
    assert!(d.bytes() == d.original);
}

#[test]
fn a_part_outside_the_body_is_edited_within_its_scope() {
    let story = "<w:p><w:r><w:t>First line</w:t></w:r></w:p>";
    let d = Desk::new("a.docx", mini_hf(BODY, story, story));
    within(&footer().scope(), || {
        d.session
            .type_paragraph(&d.target, &typed("Stand"), None, &now(&d), &page())
    })
    .unwrap();
    assert!(part_text(&d.bytes(), "word/footer1.xml").contains(">Stand<"));
    for name in ["word/header1.xml", "word/document.xml"] {
        assert_eq!(
            part_text(&d.bytes(), name),
            part_text(&d.original, name),
            "{name}"
        );
    }
    check(&d, 1);
}

#[test]
fn a_doc_is_edited_and_read_in_its_own_format() {
    let d = Desk::new("a.doc", sample(Pieces::Unicode));
    let read = "Báo cáo quý";
    let info = d
        .session
        .check_paragraph(&d.target, 0, read, &d.version())
        .unwrap();
    assert_eq!((info.paragraph, info.links.len()), (0, 0));
    let typed = TypedText {
        paragraph: 0,
        expected: read,
        text: "Báo cáo năm",
        caret: None,
    };
    let out = d
        .session
        .type_paragraph(&d.target, &typed, None, &now(&d), &page())
        .unwrap();
    assert!(d.bytes().starts_with(&[0xD0, 0xCF, 0x11, 0xE0]));
    let rev = revision(&out.document);
    let before = d.session.document_before(&d.target, &rev, &Actor::Owner);
    assert!(texts(&before.unwrap()).contains(read));
    check(&d, 1);
}

#[test]
fn reading_checks_the_version_and_writes_nothing() {
    let d = Desk::new("a.docx", mini(BODY));
    let (s, t) = (&d.session, &d.target);
    let old = Version::from("old");
    let stale = [
        s.check_paragraph(t, 0, "First line", &old).unwrap_err(),
        s.check_text_range(t, &span(3, 3), &old).unwrap_err(),
    ];
    for e in stale {
        assert!(
            matches!(e, DocumentEditError::Session(SessionError::Conflict { .. })),
            "{e:?}"
        );
    }
    let joined = s.check_text_range(t, &span(3, 3), &d.version()).unwrap();
    assert_eq!(joined, "Firond line");
    let other = s.check_paragraph(t, 0, "Other text", &d.version());
    assert!(
        matches!(other, Err(DocumentEditError::Refused(_))),
        "{other:?}"
    );
    s.document_format(t, &span(0, 3)).unwrap();
    assert_eq!(s.document_page_setup(t, None).unwrap().sections, 1);
    untouched(&d);

    std::fs::remove_file(&d.path).unwrap();
    let gone = s.document_format(t, &span(0, 3));
    assert_eq!(
        gone.unwrap_err(),
        DocumentEditError::Session(SessionError::NotFound)
    );
}

#[test]
fn links_are_placed_as_a_web_page_counts() {
    let link = r#"<w:p><w:r><w:t xml:space="preserve">😀 see </w:t></w:r><w:hyperlink w:anchor="x"><w:r><w:t>here</w:t></w:r></w:hyperlink></w:p>"#;
    let d = Desk::new("a.docx", mini(link));
    let info = d
        .session
        .check_paragraph(&d.target, 0, "😀 see here", &d.version())
        .unwrap();
    assert_eq!(info.links, [[7, 11]]);
}

#[test]
fn a_deletion_is_taken_back_around_what_was_typed_since() {
    let d = Desk::new("a.docx", mini(BODY));
    let (s, t) = (&d.session, &d.target);
    let gone = s
        .delete_text_range(t, &span(3, 3), &now(&d), &page())
        .unwrap();
    assert_eq!((&*gone.done.text, gone.done.junction), ("Firond line", 3));
    let heading = TypedText {
        paragraph: 2,
        expected: "Chapter",
        text: "Chapter one",
        caret: None,
    };
    s.type_paragraph(t, &heading, None, &now(&d), &page())
        .unwrap();
    let rev = revision(&gone.document);
    let agent = Actor::agent("agent", None);
    let not_yours = s.document_before(t, &rev, &agent);
    assert_eq!(refusal(not_yours).0, "not_yours");
    let unknown = s.document_before(t, &RevisionId::new("r0"), &Actor::Owner);
    assert_eq!(unknown, Err(SessionError::NotFound));
    let before = s.document_before(t, &rev, &Actor::Owner).unwrap();
    assert!(before == d.original);
    let r = Restore {
        before: &before,
        paragraph: 0,
        expected: "Firond line",
        count: 2,
    };
    let back = s.restore_paragraphs(t, &r, &now(&d), &page()).unwrap();
    assert_eq!(back.done.text, "First line");
    let text = texts(&d.bytes());
    for part in ["First line", "Second line", "Chapter one"] {
        assert!(text.contains(part), "{part}: {text}");
    }
    check(&d, 3);
}

#[test]
fn a_replacement_counts_and_writes_only_when_something_is_replaced() {
    let d = Desk::new("a.docx", mini(BODY));
    let (s, t) = (&d.session, &d.target);
    let none = s
        .replace_in_document(t, &[], "row", &now(&d), &page())
        .unwrap();
    assert!(none.document.is_none());
    assert_eq!(none.counts.replaced, 0);
    untouched(&d);
    let done = s
        .replace_in_document(t, &lines(), "row", &now(&d), &page())
        .unwrap();
    assert_eq!(done.counts.replaced, 2);
    assert!(texts(&d.bytes()).contains("Second row"));
    check(&d, 1);
}

#[test]
fn a_review_names_changes_the_file_has() {
    let d = Desk::new("a.docx", mini(TRACKED));
    let (action, target) = review_request("reject", &json!(["77"])).unwrap();
    let unknown = d
        .session
        .review_document(&d.target, action, &target, &now(&d), &page());
    let Err(DocumentEditError::Session(e)) = unknown else {
        panic!("{unknown:?}")
    };
    assert_eq!(
        refusal::<()>(Err(e)),
        (
            "unknown_change".into(),
            "the file has no such tracked change (any more)".into()
        )
    );
    untouched(&d);
    let (action, target) = review_request("reject", &json!("all")).unwrap();
    let done = d
        .session
        .review_document(&d.target, action, &target, &now(&d), &page())
        .unwrap();
    assert_eq!(done.done.count, 2);
    assert!(texts(&d.bytes()).contains("Pay 10"));
}

#[test]
fn requests_are_checked_in_the_words_of_the_page_view() {
    let ids = |n: usize| json!(vec!["1"; n]);
    let text = |action: &str, ids| refusal(review_request(action, &ids)).1;
    assert_eq!(
        text("undo", ids(1)),
        "action must be accept or reject, not undo"
    );
    assert_eq!(text("accept", json!([1])), "ids must be revision ids");
    assert_eq!(text("accept", json!([""])), "ids must be revision ids");
    let range = "ids must be \"all\" or 1–5000 revision ids";
    for bad in [json!([]), json!("some"), json!(null), ids(5001)] {
        assert_eq!(text("accept", bad), range);
    }
    assert!(review_request("accept", &ids(5000)).is_ok());

    let size = "give a pasted range or a size within 500 rows and 63 columns";
    for (rows, cols) in [
        (None, Some(1)),
        (Some(0), Some(1)),
        (Some(501), Some(1)),
        (Some(1), Some(64)),
    ] {
        assert_eq!(refusal(new_table(None, rows, cols)).1, size);
    }
    assert_eq!(
        new_table(None, Some(500), Some(63)).unwrap().rows.len(),
        500
    );
}

#[test]
fn texts_of_several_paragraphs_are_written_together_or_not_at_all() {
    let d = Desk::new("a.docx", mini(BODY));
    let put = |texts: &[TypedText<'_>]| {
        let s = &d.session;
        s.type_paragraphs(&d.target, texts, &now(&d), &page())
    };
    // Someone else's text stands in the second paragraph.
    let mut other = both();
    other[1].expected = "Another line";
    let done = put(&other).unwrap();
    let first = done.refused.expect("a refused text");
    assert_eq!((first.place, first.index), (1, 1));
    assert!(first.is_changed() && done.document.is_none() && done.written == 0);
    untouched(&d);
    // Nothing is new.
    for texts in [&[][..], &[typed("First line")]] {
        let done = put(texts).unwrap();
        assert!(done.document.is_none() && done.refused.is_none());
        untouched(&d);
    }

    let done = put(&both()).unwrap();
    assert_eq!(done.written, 2);
    assert!(done.refused.is_none());
    let text = texts(&d.bytes());
    assert!(
        text.starts_with("First line\nand more\nSecond row\n"),
        "{text}"
    );
    check(&d, 1);
}
