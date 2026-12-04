//! The owner's comment actions (WCM1): add, reply, resolve, reopen and delete, written as Word
//! writes them and accepted by the gate; the layout placing each comment's range.

use super::*;
use crate::docx::comments::{read_comments, CommentInfo};
use crate::docx::test_support::{mini, part_text};
use crate::docx_layout::{layout_docx, LayoutOptions};
use crate::gate_docx::verify_docx_edit;
use crate::text::FontLibrary;

const BODY: &str =
    r#"<w:p><w:r><w:t>Hello world</w:t></w:r></w:p><w:p><w:r><w:t>Second line</w:t></w:r></w:p>"#;
const BY: Byline = Byline {
    author: "Kris Luu",
    date: "2026-11-28T10:00:00Z",
};

fn gated(input: &[u8], w: &CommentWritten) -> Vec<u8> {
    let g = verify_docx_edit(input, &w.edited.bytes, &w.edited.scope, None);
    assert!(g.ok, "gate: {:?}", g.problems);
    w.edited.bytes.clone()
}

fn span(from: u32, ft: &str, fo: usize, to: u32, tt: &str, to_off: usize) -> Span {
    Span {
        from,
        from_text: ft.into(),
        from_offset: fo,
        to,
        to_text: tt.into(),
        to_offset: to_off,
    }
}

fn comments(bytes: &[u8]) -> Vec<CommentInfo> {
    let mut d = Document::open(bytes.to_vec()).unwrap();
    let main = d.main.clone();
    read_comments(&mut d, &main).unwrap()
}

fn layout(bytes: &[u8]) -> crate::docx_layout::PagedDocument {
    layout_docx(bytes, &FontLibrary::bundled(), &LayoutOptions::default()).expect("layout")
}

fn added(input: &[u8]) -> Vec<u8> {
    let s = span(0, "Hello world", 0, 0, "Hello world", 5);
    let w = add_comment(input, &s, "Check this", &BY).unwrap();
    assert_eq!(w.id, "0");
    gated(input, &w)
}

#[test]
fn adds_a_comment_with_its_parts_as_word_does() {
    let input = mini(BODY);
    let out = added(&input);
    let doc = part_text(&out, "word/document.xml");
    assert!(
        doc.contains(r#"<w:commentRangeStart w:id="0"/><w:r><w:t xml:space="preserve">Hello</w:t></w:r><w:commentRangeEnd w:id="0"/><w:r><w:commentReference w:id="0"/></w:r>"#),
        "{doc}"
    );
    let c = part_text(&out, "word/comments.xml");
    assert!(c.contains(r#"<w:comment w:id="0" w:author="Kris Luu" w:date="2026-11-28T10:00:00Z" w:initials="KL">"#), "{c}");
    assert!(c.contains("<w:annotationRef/>") && c.contains("Check this"));
    let ex = part_text(&out, "word/commentsExtended.xml");
    assert!(ex.contains(r#"w15:done="0""#), "{ex}");
    let ct = part_text(&out, "[Content_Types].xml");
    assert!(ct.contains(CT_COMMENTS) && ct.contains(CT_COMMENTS_EX));
    let rels = part_text(&out, "word/_rels/document.xml.rels");
    assert!(rels.contains(r#"Target="comments.xml""#) && rels.contains(RT_COMMENTS_EX));
    let list = comments(&out);
    assert_eq!(list.len(), 1);
    assert_eq!(
        (
            list[0].text.as_str(),
            list[0].done,
            list[0].parent.as_deref()
        ),
        ("Check this", false, None)
    );
    // The page layout places the range.
    let l = layout(&out);
    assert_eq!(l.comments[0].start, Some((0, 0)));
    assert_eq!(l.comments[0].end, Some((0, 5)));
}

#[test]
fn a_comment_spans_paragraphs_and_keeps_lines() {
    let input = mini(BODY);
    let s = span(0, "Hello world", 6, 1, "Second line", 6);
    let w = add_comment(&input, &s, "one\ntwo", &BY).unwrap();
    let out = gated(&input, &w);
    let l = layout(&out);
    assert_eq!(
        (l.comments[0].start, l.comments[0].end),
        (Some((0, 6)), Some((1, 6)))
    );
    assert_eq!(comments(&out)[0].text, "one\ntwo");
    // The texts did not change.
    assert_eq!(
        l.texts,
        vec!["Hello world".to_string(), "Second line".to_string()]
    );
}

#[test]
fn reply_resolve_reopen_and_delete_a_thread() {
    let input = mini(BODY);
    let one = added(&input);
    let w = reply_comment(&one, "0", "Done", &BY).unwrap();
    assert_eq!(w.id, "1");
    let two = gated(&one, &w);
    let list = comments(&two);
    assert_eq!(list[1].parent.as_deref(), Some("0"));
    let doc = part_text(&two, "word/document.xml");
    assert!(
        doc.contains(r#"<w:commentRangeStart w:id="0"/><w:commentRangeStart w:id="1"/>"#),
        "{doc}"
    );
    assert!(doc.contains(r#"<w:commentRangeEnd w:id="0"/><w:commentRangeEnd w:id="1"/>"#));
    assert!(doc.contains(
        r#"<w:commentReference w:id="0"/></w:r><w:r><w:commentReference w:id="1"/></w:r>"#
    ));
    let ex = part_text(&two, "word/commentsExtended.xml");
    let root_pid = crate::docx::comments::para_id(
        &crate::verifier::xml::parse(part_text(&two, "word/comments.xml").as_bytes())
            .unwrap()
            .root
            .els()
            .next()
            .unwrap()
            .clone(),
    )
    .unwrap();
    assert!(
        ex.contains(&format!(r#"w15:paraIdParent="{root_pid}""#)),
        "{ex}"
    );

    // Resolving a reply resolves its thread.
    let w = set_comment_done(&two, "1", true).unwrap();
    let three = gated(&two, &w);
    assert!(comments(&three).iter().all(|c| c.done));
    assert!(matches!(
        set_comment_done(&three, "0", true),
        Err(ParaError::Refused(ParaRefusal::NoChange))
    ));
    let w = set_comment_done(&three, "0", false).unwrap();
    let four = gated(&three, &w);
    assert!(comments(&four).iter().all(|c| !c.done));
    // Reopened, the extended part reads as Word writes it.
    assert_eq!(
        part_text(&four, "word/commentsExtended.xml"),
        part_text(&two, "word/commentsExtended.xml")
    );

    // Deleting the thread's first comment deletes the reply and every marker.
    let w = delete_comment(&four, "0").unwrap();
    let five = gated(&four, &w);
    assert!(comments(&five).is_empty());
    let doc = part_text(&five, "word/document.xml");
    assert!(!doc.contains("comment"), "{doc}");
    assert!(doc.contains(r#"<w:t xml:space="preserve">Hello</w:t>"#));
    assert!(part_text(&five, "word/commentsExtended.xml").contains("commentsEx"));
}

#[test]
fn deleting_a_reply_keeps_its_thread() {
    let input = mini(BODY);
    let one = added(&input);
    let two = gated(&one, &reply_comment(&one, "0", "r", &BY).unwrap());
    let three = gated(&two, &delete_comment(&two, "1").unwrap());
    let list = comments(&three);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, "0");
    assert!(part_text(&three, "word/document.xml").contains(r#"<w:commentReference w:id="0"/>"#));
}

const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:w14="http://schemas.microsoft.com/office/word/2010/wordml""#;

/// A file Word wrote: two comments, the second a reply of the first, then a third one,
/// resolved, on the second paragraph (markers between paragraphs).
fn word_file() -> Vec<u8> {
    let body = r#"<w:p><w:r><w:t xml:space="preserve">Hello </w:t></w:r><w:commentRangeStart w:id="3"/><w:commentRangeStart w:id="4"/><w:r><w:t>world</w:t></w:r><w:commentRangeEnd w:id="3"/><w:r><w:commentReference w:id="3"/></w:r><w:commentRangeEnd w:id="4"/><w:r><w:commentReference w:id="4"/></w:r></w:p><w:commentRangeStart w:id="7"/><w:p><w:r><w:t>Second line</w:t></w:r></w:p><w:commentRangeEnd w:id="7"/><w:p><w:r><w:commentReference w:id="7"/></w:r></w:p>"#;
    let comments = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:comments {W}><w:comment w:id="3" w:author="An" w:date="2026-11-01T08:00:00Z" w:initials="A"><w:p w14:paraId="0A000001"><w:r><w:annotationRef/></w:r><w:r><w:t>Why?</w:t></w:r></w:p></w:comment><w:comment w:id="4" w:author="Binh Tran"><w:p w14:paraId="0A000002"><w:r><w:t>Because.</w:t></w:r></w:p></w:comment><w:comment w:id="7" w:author="An"><w:p w14:paraId="0A000003"><w:r><w:t>Fixed</w:t></w:r></w:p></w:comment></w:comments>"#
    );
    let ex = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w15:commentsEx xmlns:w15="http://schemas.microsoft.com/office/word/2012/wordml"><w15:commentEx w15:paraId="0A000001" w15:done="0"/><w15:commentEx w15:paraId="0A000002" w15:paraIdParent="0A000001" w15:done="0"/><w15:commentEx w15:paraId="0A000003" w15:done="1"/></w15:commentsEx>"#;
    crate::docx::test_support::with_parts(
        &mini(body),
        &[
            (
                "word/comments.xml",
                &comments,
                CT_COMMENTS,
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments",
            ),
            (
                "word/commentsExtended.xml",
                ex,
                CT_COMMENTS_EX,
                RT_COMMENTS_EX,
            ),
        ],
    )
}

#[test]
fn reads_threads_done_and_ranges_of_a_word_file() {
    let f = word_file();
    let l = layout(&f);
    let c = &l.comments;
    assert_eq!(c.len(), 3);
    assert_eq!(
        (c[0].info.author.as_str(), c[0].info.text.as_str()),
        ("An", "Why?")
    );
    assert_eq!(c[1].info.parent.as_deref(), Some("3"));
    assert_eq!(c[1].info.initials, "BT");
    assert_eq!((c[0].start, c[0].end), (Some((0, 6)), Some((0, 11))));
    assert!(c[2].info.done && !c[0].info.done);
    assert_eq!((c[2].start, c[2].end), (Some((1, 0)), Some((1, 11))));
    // A reply on the Word file goes after the thread's markers and is gated.
    let w = reply_comment(&f, "4", "ok", &BY).unwrap();
    assert_eq!(w.id, "8");
    let out = gated(&f, &w);
    assert_eq!(comments(&out)[3].parent.as_deref(), Some("3"));
    // Deleting the comment whose markers sit between paragraphs.
    let out = gated(&f, &delete_comment(&f, "7").unwrap());
    assert!(!part_text(&out, "word/document.xml").contains(r#"w:id="7""#));
}

#[test]
fn refuses_empty_text_and_unknown_comments() {
    let input = mini(BODY);
    let s = span(0, "Hello world", 0, 0, "Hello world", 5);
    assert!(add_comment(&input, &s, "  \n", &BY).is_err());
    assert!(matches!(
        reply_comment(&input, "9", "x", &BY),
        Err(ParaError::Refused(ParaRefusal::NotFound))
    ));
    assert!(delete_comment(&input, "0").is_err());
    let stale = span(0, "Hello there", 0, 0, "Hello there", 5);
    assert!(add_comment(&input, &stale, "x", &BY).is_err());
}
