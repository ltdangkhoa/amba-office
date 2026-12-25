//! A page is made of the same as before only when nothing its lines are built from has changed.

use super::*;
use crate::docx_layout::tests::fonts;
use crate::docx_layout::tests::lines_docs::{self, para, Sample};
use crate::docx_layout::{layout_docx, LayoutCache, LayoutOptions, STORY_BASE};

fn lay(s: &Sample, cache: &LayoutCache) -> Vec<RecordedLines> {
    let options = LayoutOptions {
        markup: s.markup,
        lines: true,
        ..LayoutOptions::default()
    };
    let doc = cache.run(|| layout_docx(&s.docx, fonts(), &options));
    doc.expect(s.name).lines
}

fn bytes(l: &RecordedLines) -> &LineBytes {
    l.encoded().unwrap()
}

/// Each thing a piece is made from, changed alone.
#[test]
fn no_change_of_a_single_input_goes_unseen() {
    let text = format!("Một {}", "hai ba ".repeat(40));
    let texts =
        [text.as_str(), "Đoạn khác"].map(|t| para("", &format!("<w:r><w:t>{t}</w:t></w:r>")));
    let sample = lines_docs::sample("two", lines_docs::body(texts.concat()));
    let page = lay(&sample, &LayoutCache::new()).remove(0);
    let other = page.pieces.as_ref().unwrap()[1].source.laid.clone();
    type Change = Box<dyn Fn(&mut Piece)>;
    let source = |f: fn(&mut PieceSource)| -> Change { Box::new(move |p| f(&mut p.source)) };
    let changes: Vec<(&str, Change)> = vec![
        ("a paragraph before it", Box::new(|p| p.paragraph += 1)),
        ("another story", Box::new(|p| p.paragraph += STORY_BASE)),
        ("the box", Box::new(|p| p.rect.y += 1.0)),
        ("the cell", Box::new(|p| p.cell = Some(p.rect))),
        ("the text box", Box::new(|p| p.clip = Some(p.rect))),
        // Numbers of notes and list items, page numbers and fields are part of this text.
        (
            "the text shown",
            Box::new(move |p| p.source.laid = other.clone()),
        ),
        ("a run that is a picture", source(|s| s.hidden[0].push(0))),
        ("the lines on this page", source(|s| s.lines.truncate(1))),
        ("the characters", source(|s| s.lines[0].chars.1 += 1)),
        ("a picture's height", source(|s| s.lines[1].rise += 1.0)),
        ("x", source(|s| s.x += 1.0)),
        ("top", source(|s| s.top += 1.0)),
        (
            "the text of a field in the file",
            source(|s| s.offsets = TextOffsets::moved_for_tests(2)),
        ),
        (
            "the look of typed text",
            source(|s| s.typed = Some(LineStyle::default())),
        ),
        ("capitals", source(|s| s.capitals = [(true, false)].into())),
        (
            "a page break after it",
            source(|s| s.closing = Some(LineEnding::PageBreak)),
        ),
    ];
    assert!(page.same_source(&page.clone()));
    for (what, change) in changes {
        let mut changed = page.clone();
        change(&mut changed.pieces.as_mut().unwrap()[0]);
        assert!(!page.same_source(&changed), "{what}");
        assert!(!changed.same_source(&page), "{what}");
    }
    let mut fewer = page.clone();
    fewer.pieces.as_mut().unwrap().pop();
    assert!(!page.same_source(&fewer) && !fewer.same_source(&page));
}

/// A second layout with the same cache is made of the same; one without it has equal lines, which
/// only the bytes tell.
#[test]
fn a_second_layout_is_made_of_the_same() {
    for s in lines_docs::all() {
        let cache = LayoutCache::new();
        let first = lay(&s, &cache);
        let again = lay(&s, &cache);
        assert_eq!(first.len(), again.len());
        for (i, (a, b)) in first.iter().zip(&again).enumerate() {
            assert!(a.same_source(b), "{} page {i}", s.name);
            assert!(!a.is_encoded() && !b.is_encoded(), "nothing was built");
            assert!(bytes(a) == bytes(b), "{} page {i}", s.name);
        }
        assert!(first == lay(&s, &LayoutCache::new()), "{}", s.name);
    }
}

#[test]
fn released_lines_compare_and_keep_no_text() {
    let s = lines_docs::sample(
        "one",
        lines_docs::body(para("", "<w:r><w:t>Một</w:t></w:r>")),
    );
    let cache = LayoutCache::new();
    let mut old = lay(&s, &cache);
    bytes(&old[0]);
    let kept = old.clone();
    old[0].release();
    assert!(old[0].encoded().is_none() && !old[0].is_encoded());
    assert!(old[0].same_source(&kept[0]) && kept[0].same_source(&old[0]));
    let new = lay(&s, &cache);
    assert!(old[0].same_source(&new[0]) && new[0].same_source(&old[0]));
    assert!(serde_json::to_string(&old[0]).is_err());

    drop((cache, kept, new));
    let Shaped::Released(text) = &old[0].pieces.as_ref().unwrap()[0].source.laid[0] else {
        panic!("released")
    };
    assert!(text.upgrade().is_none(), "nothing keeps the paragraph");
    let new = lay(&s, &LayoutCache::new());
    assert!(!old[0].same_source(&new[0]), "not known to be the same");
}

#[test]
fn lines_read_from_bytes_are_equal_to_those_written() {
    let s = lines_docs::sample(
        "one",
        lines_docs::body(para("", "<w:r><w:t>Một</w:t></w:r>")),
    );
    let page = lay(&s, &LayoutCache::new()).remove(0);
    let text = serde_json::to_string(&page).unwrap();
    let read: RecordedLines = serde_json::from_str(&text).unwrap();
    assert!(read == page && !read.same_source(&page));
    assert!(bytes(&read) == bytes(&page));
}
