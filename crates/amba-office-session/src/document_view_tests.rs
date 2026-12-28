//! Text documents as pages: what is answered, what is kept, and how much work it takes. Work is
//! counted, not timed: files read and laid out, and paragraphs measured.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Barrier, Mutex};
use std::time::{Duration, Instant};

use amba_office::doc::test_writer::{sample, Pieces};
use amba_office::docx::para_edit::{edit_paragraph_text, ParaError};
use amba_office::docx::test_support::{mini, mini_hf};
use amba_office::offcrypto::{lock_new, Format, Method};
use amba_office::text::FontLibrary;

use super::*;
use crate::document_cache::SHOWN_VERSIONS;
use crate::test_dir::TestDir;
use crate::test_store::{host_session, refusal, write_outside, Desk, Host};
use crate::{
    unlock, Actor, DocumentOptions, FontSource, Limits, OpenError, Ports, Precondition,
    SessionEvent, WriteMeta,
};

const PARAGRAPHS: u32 = 300;
/// The paragraph someone types in.
const TYPED: u32 = 150;

fn line(i: u32) -> String {
    format!("Mục {i}: doanh thu thuần tăng so với năm trước, chi phí bán hàng giảm nhẹ và lợi nhuận gộp cải thiện trong kỳ báo cáo số {i}.")
}

fn paragraph(text: &str) -> String {
    format!("<w:p><w:r><w:t xml:space=\"preserve\">{text}</w:t></w:r></w:p>")
}

/// Many pages, no two paragraphs alike.
fn long_docx() -> Vec<u8> {
    let body: String = (0..PARAGRAPHS).map(|i| paragraph(&line(i))).collect();
    mini(&body)
}

/// The layouts so far: `true` for first pages only.
fn work(host: &Host) -> Vec<bool> {
    let events = host.events.lock().unwrap();
    let laid = events.iter().filter_map(|e| match e {
        SessionEvent::DocumentLaidOut { first_pages, .. } => Some(*first_pages),
        _ => None,
    });
    laid.collect()
}

/// Waits for the thread that lays out the rest.
fn wait_for_layouts(host: &Host, n: usize) {
    let end = Instant::now() + Duration::from_secs(60);
    while work(host).len() < n {
        assert!(Instant::now() < end, "the rest is laid out");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Saves `new` over `old` in the paragraph [`TYPED`], as a page does while someone types.
fn type_over(d: &Desk, old: &str, new: &str) {
    type_in(d, TYPED, old, new);
}

fn type_in(d: &Desk, paragraph: u32, old: &str, new: &str) {
    let base = Precondition::Version(d.version());
    let options = DocumentOptions::default().with_burst("typing-1");
    let meta = WriteMeta::new(&Actor::Owner, "page");
    let edit = |package: &[u8]| match edit_paragraph_text(package, paragraph, old, new) {
        Ok(done) => Ok(done.edited),
        Err(ParaError::Refused(r)) => Err(SessionError::invalid(r.code(), r.message())),
        Err(ParaError::Failed(m)) => Err(SessionError::invalid("edit", m)),
    };
    d.session
        .edit_document(&d.target, &base, options, &meta, edit)
        .unwrap();
}

fn viewer() -> LayoutAsk {
    LayoutAsk::new(false).with_updates()
}

#[test]
fn a_typed_key_costs_one_layout_and_one_paragraph() {
    let d = Desk::new("dài.docx", long_docx());
    let mut held = d.session.document_layout(&d.target, &viewer()).unwrap();
    assert!(held.page_count > 5, "{} pages", held.page_count);
    let docs = d.session.documents();
    let mut text = line(TYPED);
    for n in 1..=5 {
        let measured = docs.paragraph_stats(&d.path, false).misses;
        // As long as before, so that no line is added.
        let typed = format!("{}{n}", &text[..text.len() - 1]);
        type_over(&d, &text, &typed);
        text = typed;
        let version = d.version();
        // Laid out ahead, then asked for by the viewer: one layout serves both.
        d.session.prepare_document(&d.target, &version);
        let base = ShownLayout::from(&held);
        let update = d.session.document_update(&d.target, &base).unwrap();
        assert_eq!(work(&d.host), vec![false; n + 1], "one read and layout");
        assert_eq!(docs.paragraph_stats(&d.path, false).misses, measured + 1);
        let PageUpdate::Delta { changed, .. } = &update else {
            panic!("a difference from the layout held")
        };
        assert_eq!(changed.len(), 1, "{changed:?}");

        held = update.apply(&held);
        let whole = d.session.document_layout(&d.target, &LayoutAsk::new(false));
        assert!(held == whole.unwrap(), "the update leads to the layout");
        let now = ShownLayout::from(&held);
        for page in 0..held.page_count {
            d.session.document_page(&d.target, page, &now).unwrap();
        }
        assert_eq!(work(&d.host).len(), n + 1, "pages need no layout");
    }
    assert_eq!(docs.len(), 1, "older versions go");
}

/// The same version is answered from memory: the file has other bytes now, of the same size and
/// time.
#[test]
fn an_unchanged_file_is_not_read_again() {
    let d = Desk::new("a.docx", long_docx());
    let l = d.session.document_layout(&d.target, &viewer()).unwrap();
    let time = std::fs::metadata(&d.path).unwrap().modified().unwrap();
    std::fs::write(&d.path, vec![0u8; d.original.len()]).unwrap();
    let file = std::fs::File::options().write(true).open(&d.path).unwrap();
    file.set_modified(time).unwrap();
    drop(file);
    assert_eq!(d.version().as_str(), l.file_version);

    let again = d.session.document_layout(&d.target, &viewer().first(3));
    assert!(again.unwrap() == l);
    let held = ShownLayout::from(&l);
    d.session.document_page(&d.target, 1, &held).unwrap();
    d.session.laid_document(&d.target, false).unwrap();
    let same = d.session.document_update(&d.target, &held).unwrap();
    assert!(matches!(same, PageUpdate::Delta { ref changed, .. } if changed.is_empty()));
    assert_eq!(work(&d.host), [false]);
}

#[test]
fn the_first_pages_come_at_once_and_the_rest_as_an_update() {
    let d = Desk::new("a.docx", long_docx());
    let first = d
        .session
        .document_layout(&d.target, &LayoutAsk::new(false).first(3))
        .unwrap();
    assert_eq!(first.page_count, 3);
    assert!(first.partial.as_ref().unwrap().estimate > 3);
    let held = ShownLayout::from(&first);
    assert!(held.partial);
    let page = d.session.document_page(&d.target, 2, &held).unwrap();
    wait_for_layouts(&d.host, 2);
    assert_eq!(work(&d.host), [true, false], "each once");

    let update = d.session.document_update(&d.target, &held).unwrap();
    let PageUpdate::Delta { changed, .. } = &update else {
        panic!("a difference from the first pages")
    };
    assert_eq!(changed[0], 3, "the first pages stay");
    let whole = d.session.document_layout(&d.target, &viewer()).unwrap();
    assert!(update.apply(&first) == whole && whole.partial.is_none());
    let held = ShownLayout::from(&whole);
    assert!(d.session.document_page(&d.target, 2, &held).unwrap() == page);
    assert_eq!(work(&d.host).len(), 2);
}

/// The lines belong to the version shown, and asking for them changes nothing of the page.
#[test]
fn a_page_brings_its_text_lines_when_they_are_asked_for() {
    let d = Desk::new("a.docx", long_docx());
    let l = d
        .session
        .document_layout(&d.target, &viewer().with_lines())
        .unwrap();
    let held = ShownLayout::from(&l);
    let plain = d.session.document_page(&d.target, 1, &held).unwrap();
    assert!(plain.lines.is_none());
    let page = d.session.document_page_with_lines(&d.target, 1, &held);
    let page = page.unwrap();
    assert!(page.drawing == plain.drawing);
    let lines = page.lines.as_ref().unwrap().decode().unwrap();
    let fragments: Vec<_> = l.fragments.iter().filter(|f| f.page == 1).collect();
    assert_eq!(lines.pieces.len(), fragments.len());
    for (piece, f) in lines.pieces.iter().zip(fragments) {
        assert_eq!(piece.paragraph, f.paragraph);
        let ends = (piece.lines[0].start, piece.lines.last().unwrap().end);
        assert_eq!(f.text_range, Some(ends));
        assert!(f.own_text.is_none(), "the text is the one shown");
    }
    let drawing = plain.drawing.clone();
    assert!(plain.into_bytes() == drawing, "the drawing alone");
    assert!(page.into_bytes().ends_with(&drawing));
    assert_eq!(work(&d.host), [false], "one layout for both");

    let text = line(TYPED);
    type_over(&d, &text, &format!("{text} thêm"));
    let late = d.session.document_page_with_lines(&d.target, 1, &held);
    assert!(matches!(late, Err(SessionError::Conflict { .. })));
}

/// A viewer that never asks for lines has none laid out. The first page with lines asked for
/// costs one more layout, and no paragraph.
#[test]
fn lines_are_laid_out_only_for_an_editor() {
    let d = Desk::new("a.docx", long_docx());
    let docs = d.session.documents();
    let l = d.session.document_layout(&d.target, &viewer()).unwrap();
    assert!(l.fragments.iter().all(|f| f.text_range.is_none()));
    let held = ShownLayout::from(&l);
    let laid = || docs.get(&d.path, &d.version(), false).unwrap();
    assert!(!laid().lines.are_here());

    let measured = docs.paragraph_stats(&d.path, false).misses;
    for page in [1, 2] {
        let page = d.session.document_page_with_lines(&d.target, page, &held);
        assert!(page.unwrap().lines.is_some());
    }
    assert_eq!(work(&d.host), [false, false], "one more for all pages");
    assert_eq!(docs.paragraph_stats(&d.path, false).misses, measured);
    // From now on every version has them, until the file is closed.
    let text = line(TYPED);
    type_over(&d, &text, &format!("{text} thêm"));
    assert!(laid().lines.are_here());
    assert!(laid().doc.lines.is_empty(), "kept once");
    docs.release(&d.path);
    assert!(!laid().lines.are_here());
}

#[test]
fn first_pages_have_lines_too() {
    let d = Desk::new("a.docx", long_docx());
    let ask = LayoutAsk::new(false).first(3).with_lines();
    let first = d.session.document_layout(&d.target, &ask).unwrap();
    let held = ShownLayout::from(&first);
    assert!(held.partial && first.fragments[0].text_range.is_some());
    let page = d.session.document_page_with_lines(&d.target, 2, &held);
    let page = page.unwrap().lines.unwrap();
    wait_for_layouts(&d.host, 2);
    assert_eq!(work(&d.host), [true, false], "each once");
    let update = d.session.document_update(&d.target, &held).unwrap();
    let PageUpdate::Delta { changed, .. } = &update else {
        panic!("a difference from the first pages")
    };
    assert_eq!(changed[0], 3, "the first pages stay");
    let held = ShownLayout::from(&update.apply(&first));
    let again = d.session.document_page_with_lines(&d.target, 2, &held);
    assert!(again.unwrap().lines.unwrap() == page);
}

/// An older version keeps what tells its lines apart, not the lines; the update from it is the
/// same.
#[test]
fn older_versions_keep_no_lines() {
    let d = Desk::new("a.docx", long_docx());
    let docs = d.session.documents();
    let ask = viewer().with_lines();
    let old = d.session.document_layout(&d.target, &ask).unwrap();
    let base = docs.get(&d.path, &d.version(), false).unwrap();
    assert!(base.lines.are_here());
    let text = line(TYPED);
    type_over(&d, &text, &format!("{}5", &text[..text.len() - 1]));
    let update = d
        .session
        .document_update(&d.target, &ShownLayout::from(&old));
    let PageUpdate::Delta { changed, .. } = update.unwrap() else {
        panic!("a difference from the layout held")
    };
    assert!(!base.lines.are_here());
    assert_eq!(changed.len(), 1, "{changed:?}");
}

/// Writes the document as another program does, and answers the update from `held`.
fn write_and_update(d: &Desk, bytes: Vec<u8>, held: &PageLayout) -> (PageLayout, Vec<u32>) {
    write_outside(&d.path, bytes);
    let base = ShownLayout::from(held);
    let update = d.session.document_update(&d.target, &base).unwrap();
    let PageUpdate::Delta { changed, .. } = &update else {
        panic!("a difference from the layout held")
    };
    (update.apply(held), changed.clone())
}

/// The page and its lines as they are sent.
fn page_with_lines(d: &Desk, held: &PageLayout, page: u32) -> Vec<u8> {
    let held = ShownLayout::from(held);
    let page = d.session.document_page_with_lines(&d.target, page, &held);
    page.unwrap().into_bytes()
}

/// A burst of typing builds the lines of the pages somebody asks for, and of no other.
#[test]
fn a_burst_builds_the_lines_of_the_pages_asked_for() {
    let d = Desk::new("a.docx", long_docx());
    let docs = d.session.documents();
    let ask = viewer().with_lines();
    let mut held = d.session.document_layout(&d.target, &ask).unwrap();
    let laid = || docs.get(&d.path, &d.version(), false).unwrap();
    assert!(laid().lines.built().is_empty(), "opened");
    page_with_lines(&d, &held, 0);
    assert_eq!(laid().lines.built(), [0]);
    let mut text = line(TYPED);
    for n in 0..3 {
        let typed = format!("{}{n}", &text[..text.len() - 1]);
        type_over(&d, &text, &typed);
        text = typed;
        let base = ShownLayout::from(&held);
        let update = d.session.document_update(&d.target, &base).unwrap();
        let PageUpdate::Delta { changed, .. } = &update else {
            panic!("a difference from the layout held")
        };
        let changed = changed.clone();
        assert_eq!(changed.len(), 1, "{changed:?}");
        held = update.apply(&held);
        assert!(laid().lines.built().is_empty(), "the update builds none");
        page_with_lines(&d, &held, changed[0]);
        assert_eq!(laid().lines.built(), [changed[0] as usize]);
    }
}

/// An edit on the first page reaches the last one: each page the viewer holds, asked for again or
/// kept because the update does not name it, is the page of a whole new layout.
#[test]
fn an_edit_on_the_first_page_leaves_right_lines_on_the_last() {
    let cached = |n: &str| {
        let mark = |kind: &str| format!(r#"<w:r><w:fldChar w:fldCharType="{kind}"/></w:r>"#);
        let instr = "<w:r><w:instrText> PAGE </w:instrText></w:r>";
        let run = format!("<w:r><w:t>{n}</w:t></w:r>");
        let end = "<w:r><w:t xml:space=\"preserve\"> cuối</w:t></w:r>";
        let field = [
            &mark("begin"),
            instr,
            &mark("separate"),
            &run,
            &mark("end"),
            end,
        ];
        format!("<w:p>{}</w:p>", field.concat())
    };
    let doc = |first: &[&str], last: &str| {
        let first: String = first.iter().map(|t| paragraph(t)).collect();
        let rest: String = (1..PARAGRAPHS - 1).map(|i| paragraph(&line(i))).collect();
        // On the page of the last one, wherever that begins.
        let near = paragraph(&line(PARAGRAPHS - 1));
        let near = near.replace("<w:p>", "<w:p><w:pPr><w:keepNext/></w:pPr>");
        mini(&format!("{first}{rest}{near}{}", cached(last)))
    };
    let long = line(0).repeat(12);
    // The same height, a line more, many lines more, a paragraph more, one less, and another
    // number in the file of a field that shows the same.
    let edits: [(&[&str], &str); 6] = [
        (&["Một x"], "7"),
        (&[&line(0)], "7"),
        (&[&long], "7"),
        (&[&long, "Hai"], "7"),
        (&["Hai"], "7"),
        (&["Hai"], "1234"),
    ];
    let d = Desk::new("a.docx", doc(&["Một"], "7"));
    let ask = viewer().with_lines();
    let mut held = d.session.document_layout(&d.target, &ask).unwrap();
    let mut pages: Vec<_> = (0..held.page_count)
        .map(|i| page_with_lines(&d, &held, i))
        .collect();
    let mut kept = 0;
    for (n, (first, last)) in edits.iter().enumerate() {
        let (now, changed) = write_and_update(&d, doc(first, last), &held);
        held = now;
        pages.resize(held.page_count as usize, Vec::new());
        for &i in &changed {
            pages[i as usize] = page_with_lines(&d, &held, i);
        }
        kept += pages.len() - changed.len();
        let fresh = Desk::new("b.docx", std::fs::read(&d.path).unwrap());
        let whole = fresh.session.document_layout(&fresh.target, &ask).unwrap();
        assert_eq!(whole.page_count, held.page_count);
        for i in 0..whole.page_count {
            let new = page_with_lines(&fresh, &whole, i);
            assert!(pages[i as usize] == new, "edit {n}, page {i}, {changed:?}");
        }
    }
    assert!(kept > 5, "some pages were not sent again: {kept}");

    // A letter typed at a place the last page's lines name stands there in the file.
    let last = held.page_count - 1;
    let shown = ShownLayout::from(&held);
    let page = d.session.document_page_with_lines(&d.target, last, &shown);
    let lines = page.unwrap().lines.unwrap().decode().unwrap();
    let piece = &lines.pieces[lines.pieces.len() - 2];
    let at = piece.lines.last().unwrap().places[3].offset as usize;
    let old = line(PARAGRAPHS - 1);
    let mut new: Vec<char> = old.chars().collect();
    new.insert(at, 'q');
    let new: String = new.into_iter().collect();
    let package = std::fs::read(&d.path).unwrap();
    let done = edit_paragraph_text(&package, piece.paragraph, &old, &new).unwrap();
    let (_, changed) = write_and_update(&d, done.edited.bytes, &held);
    assert_eq!(changed, [last]);
    let laid = d.session.laid_document(&d.target, false).unwrap();
    assert_eq!(laid.doc.texts[piece.paragraph as usize], new);
}

/// After many bursts only the newest version has lines.
#[test]
fn many_bursts_keep_the_lines_of_one_version() {
    let d = Desk::new("a.docx", long_docx());
    let docs = d.session.documents();
    let ask = viewer().with_lines();
    let mut held = d.session.document_layout(&d.target, &ask).unwrap();
    let mut versions = Vec::new();
    let mut text = line(TYPED);
    for n in 0..40 {
        let laid = docs.get(&d.path, &d.version(), false).unwrap();
        versions.push(std::sync::Arc::downgrade(&laid));
        drop(laid);
        let typed = format!("{}{}", &text[..text.len() - 1], n % 10);
        type_over(&d, &text, &typed);
        text = typed;
        let base = ShownLayout::from(&held);
        let update = d.session.document_update(&d.target, &base).unwrap();
        held = update.apply(&held);
    }
    let alive: Vec<_> = versions.iter().filter_map(|v| v.upgrade()).collect();
    assert!(alive.len() <= SHOWN_VERSIONS, "{} versions", alive.len());
    assert!(alive.iter().all(|l| !l.lines.are_here()));
}

/// A document pushed out by others keeps no text for its viewer. Its pages come again from the
/// next layout, and an update from what the viewer holds is right.
#[test]
fn a_document_pushed_out_keeps_no_text() {
    let dir = TestDir::new();
    let (s, _) = host_session(Limits::default());
    let ask = viewer().with_lines();
    let files: Vec<Target> = (0..=Limits::default().open_documents)
        .map(|i| dir.file(&format!("{i}.docx"), &long_docx()))
        .map(Target::without_revisions)
        .collect();
    let gone = &files[0];
    let held = s.document_layout(gone, &ask).unwrap();
    let shown = ShownLayout::from(&held);
    let read = || s.document_page_with_lines(gone, 1, &shown).unwrap();
    let page = read();
    let first = s.laid_document(gone, false).unwrap();
    for t in &files[1..] {
        assert!(first.lines.are_here(), "others are pushed out first");
        s.document_layout(t, &ask).unwrap();
    }
    let docs = s.documents();
    assert_eq!(docs.paragraph_stats(&gone.path, false).entries, 0);
    assert!(!first.lines.are_here(), "its text is still in memory");
    for t in &files[1..] {
        assert!(s.laid_document(t, false).unwrap().lines.are_here());
    }

    assert!(read() == page);
    let update = s.document_update(gone, &shown).unwrap();
    assert!(matches!(update, PageUpdate::Delta { .. }));
    assert!(update.apply(&held) == held);
}

/// Sets the flag when the test ends, also by a failure.
struct Stop<'a>(&'a AtomicBool);

impl Drop for Stop<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// Pages read by several threads while versions come and go: what is answered for a version is
/// what a new session answers for it, or a conflict.
#[test]
fn pages_are_right_while_someone_types() {
    let d = Desk::new("a.docx", long_docx());
    let ask = viewer().with_lines();
    let first = d.session.document_layout(&d.target, &ask).unwrap();
    let stop = AtomicBool::new(false);
    let seen: Mutex<HashSet<(Version, u32, Vec<u8>)>> = Mutex::default();
    let mut files = vec![(d.version(), d.bytes())];
    std::thread::scope(|scope| {
        let _stop = Stop(&stop);
        for t in 0..3 {
            let (d, stop, seen) = (&d, &stop, &seen);
            scope.spawn(move || {
                let mut n = t;
                while !stop.load(Ordering::SeqCst) {
                    let held = ShownLayout::new(d.version(), false);
                    n = (n + 1) % 5;
                    match d.session.document_page_with_lines(&d.target, n, &held) {
                        Ok(p) => {
                            let page = (held.version, n, p.into_bytes());
                            seen.lock().unwrap().insert(page);
                        }
                        Err(SessionError::Conflict { .. }) => {}
                        Err(e) => panic!("{e:?}"),
                    }
                }
            });
        }
        let (mut held, mut text) = (first, line(TYPED));
        for n in 0..20 {
            let typed = format!("{text}{n}");
            type_over(&d, &text, &typed);
            text = typed;
            files.push((d.version(), d.bytes()));
            let base = ShownLayout::from(&held);
            let update = d.session.document_update(&d.target, &base).unwrap();
            held = update.apply(&held);
        }
    });
    let seen = seen.into_inner().unwrap();
    assert!(!seen.is_empty());
    for (version, bytes) in files {
        let fresh = Desk::new("b.docx", bytes);
        let whole = fresh.session.document_layout(&fresh.target, &ask).unwrap();
        for (_, page, got) in seen.iter().filter(|(v, ..)| *v == version) {
            let right = page_with_lines(&fresh, &whole, *page) == *got;
            assert!(right, "{version} page {page}");
        }
    }
}

/// A file written between the question for its version and its reading is laid out as it is now,
/// and never kept under the version it had.
#[test]
fn a_layout_has_the_version_that_was_read() {
    let d = Desk::new("a.docx", mini(&paragraph("Một")));
    let old = d.version();
    let docs = d.session.documents();
    write_outside(&d.path, long_docx());
    let now = d.version();
    assert_ne!(now, old);

    let first = docs.first(&d.path, &old, false, 1).unwrap().unwrap();
    assert!(first.first.is_some(), "only the first pages");
    assert_eq!(first.version, now);
    let laid = docs.get(&d.path, &old, false).unwrap();
    assert_eq!(laid.version, now);
    assert!(docs.cached(&d.path, &old, false).is_none());
    // Asked for with either version, it is laid out once.
    for version in [&old, &now] {
        let again = docs.get(&d.path, version, false).unwrap();
        assert!(Arc::ptr_eq(&laid, &again));
    }
    assert_eq!(work(&d.host), [true, false]);
}

/// The page looks the same, and its text is another one: a field shows the page's number, whatever
/// the file has for it.
#[test]
fn a_page_whose_lines_alone_changed_is_a_changed_page() {
    let page = |cached: &str| {
        let mark = |kind: &str| format!(r#"<w:r><w:fldChar w:fldCharType="{kind}"/></w:r>"#);
        let run = |inner: &str| format!("<w:r>{inner}</w:r>");
        let field = [
            mark("begin"),
            run("<w:instrText> PAGE </w:instrText>"),
            mark("separate"),
            run(&format!("<w:t>{cached}</w:t>")),
            mark("end"),
            run("<w:t>x</w:t>"),
        ];
        mini(&format!(
            "<w:p>{}</w:p>{}",
            field.concat(),
            paragraph("sau")
        ))
    };
    let d = Desk::new("a.docx", page("345"));
    let ask = viewer().with_lines();
    let old = d.session.document_layout(&d.target, &ask).unwrap();
    assert_eq!(old.fragments[0].text_range, Some((0, 4)));
    assert_eq!(old.fragments[0].own_text.as_deref(), Some("345x"));
    let held = ShownLayout::from(&old);
    write_outside(&d.path, page("34567"));
    let update = d.session.document_update(&d.target, &held).unwrap();
    let PageUpdate::Delta { changed, .. } = &update else {
        panic!("a difference from the layout held")
    };
    assert_eq!(changed, &[0]);
    assert_eq!(update.apply(&old).fragments[0].text_range, Some((0, 6)));
}

/// Widow control is on unless a document says otherwise, so a page names only paragraphs without it.
#[test]
fn a_page_names_the_paragraphs_without_widow_control() {
    let para = |ppr: &str| format!("<w:p><w:pPr>{ppr}</w:pPr><w:r><w:t>x</w:t></w:r></w:p>");
    let off = para(r#"<w:widowControl w:val="0"/>"#);
    let d = Desk::new(
        "a.docx",
        mini(&format!("{}{}{off}", para(""), para("<w:widowControl/>"))),
    );
    let layout = d.session.document_layout(&d.target, &viewer()).unwrap();
    let json = serde_json::to_value(&layout).unwrap();
    let fragments = json["fragments"].as_array().unwrap().iter();
    let named: Vec<_> = fragments
        .map(|f| f.get("loneLines").map(|v| v.as_bool().unwrap()))
        .collect();
    assert_eq!(named, [None, None, Some(true)]);
}

/// A page names a paragraph's "keep" settings only where it has them. A change of one alone, which
/// moves nothing, is a changed page.
#[test]
fn a_page_names_what_is_kept_together() {
    let page = |first: &str| {
        let para = |ppr: &str| format!("<w:p><w:pPr>{ppr}</w:pPr><w:r><w:t>x</w:t></w:r></w:p>");
        mini(&format!("{}{}", para(first), para("<w:keepNext/>")))
    };
    let d = Desk::new("a.docx", page(""));
    let old = d.session.document_layout(&d.target, &viewer()).unwrap();
    let named = |l: &PageLayout| -> Vec<(Option<bool>, Option<bool>)> {
        let json = serde_json::to_value(l).unwrap();
        let of = |f: &serde_json::Value, key: &str| f.get(key).map(|v| v.as_bool().unwrap());
        let fragments = json["fragments"].as_array().unwrap().iter();
        fragments
            .map(|f| (of(f, "keepLines"), of(f, "keepNext")))
            .collect()
    };
    assert_eq!(named(&old), [(None, None), (None, Some(true))]);
    let held = ShownLayout::from(&old);
    write_outside(&d.path, page("<w:keepLines/>"));
    let update = d.session.document_update(&d.target, &held).unwrap();
    let PageUpdate::Delta { changed, .. } = &update else {
        panic!("a difference from the layout held")
    };
    assert_eq!(changed, &[0]);
    let new = update.apply(&old);
    assert_eq!(named(&new), [(Some(true), None), (None, Some(true))]);
}

/// Every other version is answered from a base that is still asked from; a base nobody asks
/// from is forgotten after a few versions.
#[test]
fn a_base_stays_known_while_it_is_asked_from() {
    let d = Desk::new("a.docx", long_docx());
    let first = d.session.document_layout(&d.target, &viewer()).unwrap();
    let base = ShownLayout::from(&first);
    let mut text = line(TYPED);
    let mut key = |ask: &ShownLayout| {
        let typed = format!("{text}x");
        type_over(&d, &text, &typed);
        text = typed;
        d.session.document_update(&d.target, ask).unwrap()
    };
    for _ in 0..SHOWN_VERSIONS + 2 {
        assert!(matches!(key(&base), PageUpdate::Delta { .. }));
    }
    let mut held = base.clone();
    for _ in 0..SHOWN_VERSIONS {
        key(&held);
        held.version = d.version();
    }
    assert!(matches!(key(&base), PageUpdate::Full { .. }), "forgotten");
}

#[test]
fn updates_and_layouts_pass_the_full_check() {
    let d = Desk::new("a.docx", long_docx());
    d.session.documents().verify_layouts(true);
    for markup in [false, true] {
        let ask = LayoutAsk::new(markup).first(2);
        let first = d.session.document_layout(&d.target, &ask).unwrap();
        let old = d.session.laid_document(&d.target, markup).unwrap();
        let held = ShownLayout::from(&first);
        let text = old.doc.texts[TYPED as usize].clone();
        type_over(&d, &text, &format!("{text} thêm"));
        d.session.document_update(&d.target, &held).unwrap();
    }
}

#[test]
fn a_file_changed_outside_is_a_conflict_and_then_laid_out_again() {
    let d = Desk::new("a.docx", long_docx());
    let old = d.session.document_layout(&d.target, &viewer()).unwrap();
    let held = ShownLayout::from(&old);
    write_outside(&d.path, mini(&paragraph("Nội dung khác")));
    match d.session.document_page(&d.target, 0, &held) {
        Err(SessionError::Conflict { current, .. }) => assert_eq!(current, Some(d.version())),
        other => panic!("{other:?}"),
    }
    let update = d.session.document_update(&d.target, &held).unwrap();
    let new = update.apply(&old);
    assert_eq!(new.file_version, d.version().as_str());
    assert_eq!(new.page_count, 1);
    assert_eq!(new.fragments[0].text, "Nội dung khác");
}

#[test]
fn a_file_deleted_while_open_is_not_found_and_can_come_back() {
    let d = Desk::new("a.docx", long_docx());
    let l = d.session.document_layout(&d.target, &viewer()).unwrap();
    let held = ShownLayout::from(&l);
    std::fs::remove_file(&d.path).unwrap();
    let s = &d.session;
    let gone = SessionError::NotFound;
    assert_eq!(s.document_layout(&d.target, &viewer()).unwrap_err(), gone);
    assert_eq!(s.document_page(&d.target, 0, &held).unwrap_err(), gone);
    assert_eq!(s.document_update(&d.target, &held).unwrap_err(), gone);
    s.prepare_document(&d.target, &held.version);
    std::fs::write(&d.path, &d.original).unwrap();
    let again = s.document_update(&d.target, &held).unwrap();
    assert!(matches!(again, PageUpdate::Delta { ref changed, .. } if changed.is_empty()));
}

#[test]
fn a_doc_is_laid_out_through_its_docx_form_and_a_protected_one_needs_its_password() {
    let plain = sample(Pieces::Complex);
    let password = "session-view-1";
    let locked = lock_new(&plain, Method::CryptoApi, password).unwrap();
    let a = Desk::new("cũ.doc", plain);
    let l = a.session.document_layout(&a.target, &viewer()).unwrap();
    assert_eq!(l.page_count, 2);

    let b = Desk::new("khoá.doc", locked);
    let refused = b.session.document_layout(&b.target, &viewer());
    let want = SessionError::Open(OpenError::Locked(Format::Doc));
    assert_eq!(refused.unwrap_err(), want);
    unlock::try_password(&b.original, password).unwrap();
    let open = b.session.document_layout(&b.target, &viewer()).unwrap();
    assert!(open.fragments == l.fragments && open.pages == l.pages);
}

#[test]
fn refusals_say_why() {
    let dir = TestDir::new();
    let (s, _) = host_session(Limits::default().with_document_bytes(2 * 1024 * 1024));
    let target = |name: &str, bytes: &[u8]| Target::without_revisions(dir.file(name, bytes));
    let ask = |t: &Target| s.document_layout(t, &viewer());

    let (code, text) = refusal(ask(&target("a.TXT", b"x")));
    assert_eq!(code, "unsupported_format");
    assert_eq!(text, "Page view is only available for docx files, not .txt");
    let (code, text) = refusal(ask(&target("big.docx", &vec![0; 3 * 1024 * 1024])));
    assert_eq!(code, "too_large");
    let want = "This file is 3.0 MB; the page view opens documents up to 2 MB";
    assert_eq!(text, want);
    let broken = ask(&target("broken.docx", b"not a zip")).unwrap_err();
    assert!(matches!(
        broken,
        SessionError::Open(OpenError::Unreadable(_))
    ));
    let broken = ask(&target("broken.doc", b"not a compound file")).unwrap_err();
    assert!(
        broken.to_string().starts_with("doc_not_word97: "),
        "{broken}"
    );

    let one = target("one.docx", &mini(&paragraph("Một trang")));
    let held = ShownLayout::from(&ask(&one).unwrap());
    let (code, text) = refusal(s.document_page(&one, 7, &held));
    assert_eq!(code, "no_page");
    assert_eq!(text, "No page 7: the document has 1 pages");
}

#[test]
fn only_a_document_that_was_shown_is_prepared() {
    let d = Desk::new("a.docx", long_docx());
    d.session.prepare_document(&d.target, &d.version());
    assert!(work(&d.host).is_empty(), "nobody has shown it");
    let ask = LayoutAsk::new(true);
    d.session.document_layout(&d.target, &ask).unwrap();
    d.session.documents().invalidate(&d.path);
    d.session.prepare_document(&d.target, &Version::from("0:0"));
    assert_eq!(work(&d.host).len(), 1, "it is at another version");
    d.session.prepare_document(&d.target, &d.version());
    assert_eq!(work(&d.host).len(), 2);
    d.session.document_layout(&d.target, &ask).unwrap();
    assert_eq!(work(&d.host).len(), 2, "in the view it was shown in");
}

#[test]
fn closing_drops_everything_kept_for_a_file_and_only_for_it() {
    let d = Desk::new("a.docx", long_docx());
    let other = Target::without_revisions(d.dir.file("b.docx", &mini(&paragraph("Khác"))));
    let opened = d.session.open(&d.target).unwrap();
    assert_eq!(opened.version, d.version());
    assert!(opened.sheet_names.is_empty());
    assert!(work(&d.host).is_empty(), "opening does not lay out");
    for markup in [true, false] {
        let ask = LayoutAsk::new(markup).with_updates();
        d.session.document_layout(&d.target, &ask).unwrap();
    }
    d.session.document_layout(&other, &viewer()).unwrap();
    let docs = d.session.documents();
    let weak = Arc::downgrade(&d.session.laid_document(&d.target, false).unwrap());
    assert!(docs.held_for(&d.path) > 3);

    d.session.close(&d.target);
    assert_eq!(docs.held_for(&d.path), 0);
    assert!(weak.upgrade().is_none(), "the pages are freed");
    assert!(docs.held_for(&other.path) > 0, "the other file stays");
    d.session.prepare_document(&d.target, &d.version());
    assert_eq!(docs.held_for(&d.path), 0, "a closed file is not prepared");
    let events = d.host.events.lock().unwrap();
    let ends = events.iter().filter_map(|e| match e {
        SessionEvent::Opened { .. } => Some("opened"),
        SessionEvent::Closed { .. } => Some("closed"),
        _ => None,
    });
    assert_eq!(ends.collect::<Vec<_>>(), ["opened", "closed"]);
}

#[test]
fn only_a_few_documents_are_kept() {
    let dir = TestDir::new();
    let (s, _) = host_session(Limits::default());
    let max = Limits::default().open_documents;
    assert_eq!(max, 4);
    let files: Vec<Target> = (0..max + 2)
        .map(|i| dir.file(&format!("{i}.docx"), &mini(&paragraph(&line(i as u32)))))
        .map(Target::without_revisions)
        .collect();
    for t in &files {
        s.document_layout(t, &LayoutAsk::new(false)).unwrap();
    }
    assert_eq!(s.documents().len(), max);
    let gone = &files[0].path;
    assert_eq!(s.documents().paragraph_stats(gone, false).entries, 0);
}

#[test]
fn callers_that_ask_together_share_one_layout() {
    let d = Desk::new("a.docx", long_docx());
    let together = Barrier::new(4);
    let laid: Vec<_> = std::thread::scope(|scope| {
        let ask = || {
            together.wait();
            d.session.laid_document(&d.target, false).unwrap()
        };
        let all: Vec<_> = (0..4).map(|_| scope.spawn(ask)).collect();
        all.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert!(laid.iter().all(|l| Arc::ptr_eq(l, &laid[0])));
    assert_eq!(work(&d.host), [false]);
}

/// Fonts that take as long to load as the test wants, for one thread.
struct SlowFonts {
    fonts: FontLibrary,
    slow: AtomicBool,
    asked: Mutex<Sender<()>>,
    go: Mutex<Receiver<()>>,
}

impl FontSource for SlowFonts {
    fn fonts(&self) -> &FontLibrary {
        if self.slow.swap(false, Ordering::SeqCst) {
            self.asked.lock().unwrap().send(()).unwrap();
            self.go.lock().unwrap().recv().unwrap();
        }
        &self.fonts
    }
}

#[test]
fn a_long_layout_holds_nobody_else_up() {
    let dir = TestDir::new();
    let (asked, layout_runs) = channel();
    let (go, wait) = channel();
    let fonts = SlowFonts {
        fonts: FontLibrary::bundled(),
        slow: AtomicBool::new(true),
        asked: Mutex::new(asked),
        go: Mutex::new(wait),
    };
    let s = Session::new(Ports::new(fonts), Limits::default());
    let file = |name: &str| Target::without_revisions(dir.file(name, &long_docx()));
    let (slow, other) = (file("a.docx"), file("b.docx"));
    std::thread::scope(|scope| {
        // Dropped when a check below fails, which ends the wait.
        let go = go;
        let long = scope.spawn(|| s.document_layout(&slow, &viewer()).unwrap());
        layout_runs.recv().unwrap();
        // While the first layout stands still:
        let l = s.document_layout(&other, &viewer()).unwrap();
        let held = ShownLayout::from(&l);
        s.document_page(&other, 0, &held).unwrap();
        s.document_update(&other, &held).unwrap();
        s.close(&other);
        s.documents().invalidate(&slow.path);
        go.send(()).unwrap();
        assert!(long.join().unwrap().page_count > 5);
    });
}

/// The text of every page of `docx`, and the caret model they make.
fn text_pages(docx: Vec<u8>) -> (Vec<amba_office_view::Page>, amba_office_view::TextModel) {
    let d = Desk::new("a.docx", docx);
    let ask = LayoutAsk::new(false).with_lines();
    let held = d.session.document_layout(&d.target, &ask).unwrap();
    let shown = ShownLayout::from(&held);
    let text = |n| d.session.document_text_page(&d.target, n, &shown).unwrap();
    let pages: Vec<_> = (0..held.page_count).map(text).collect();
    assert_eq!(work(&d.host), [false], "the layout has the lines");
    let mut model = amba_office_view::TextModel::new(held.page_count);
    for (n, page) in pages.iter().enumerate() {
        assert_eq!(page.height, held.pages[n].height);
        model.set_page(n as u32, page.clone());
    }
    let past = d
        .session
        .document_text_page(&d.target, held.page_count, &shown);
    assert!(matches!(past, Err(SessionError::Invalid { .. })));
    (pages, model)
}

/// A header row drawn again is told from the parts of a paragraph, also of one that starts with a
/// page break.
#[test]
fn a_page_of_text_fills_a_caret_model() {
    use amba_office_view::{Dir, Range, Story};

    let row = |props: &str, text: &str| {
        let text = paragraph(text);
        format!("<w:tr><w:trPr>{props}</w:trPr><w:tc><w:tcPr><w:tcW w:w=\"4000\" w:type=\"dxa\"/></w:tcPr>{text}</w:tc></w:tr>")
    };
    let rows: String = (0..80).map(|i| row("", &format!("Hàng {i}"))).collect();
    let head = row("<w:tblHeader/>", "Đầu bảng");
    let table = format!(
        "<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w=\"4000\"/></w:tblGrid>{head}{rows}</w:tbl>"
    );
    let broken = "<w:p><w:r><w:br w:type=\"page\"/></w:r><w:r><w:t>sau ngắt</w:t></w:r></w:p>";
    // Decomposed in the file.
    let first = paragraph("Tie\u{302}\u{301}ng Vie\u{323}\u{302}t");
    let (pages, model) = text_pages(mini(&[first.as_str(), &table, broken].concat()));

    let drawn = |paragraph: u32| {
        let pieces = pages.iter().flat_map(|p| &p.pieces);
        let own = pieces.filter(|p| p.paragraph == paragraph);
        own.map(|p| (p.text.as_str(), p.repeated))
            .collect::<Vec<_>>()
    };
    assert_eq!(drawn(0), [("Tiếng Việt", false)]);
    let heads = drawn(1);
    assert!(heads.len() > 1, "{heads:?}");
    for (i, head) in heads.iter().enumerate() {
        assert_eq!(*head, ("Đầu bảng", i > 0));
    }
    assert_eq!(drawn(82), [("", false), ("sau ngắt", false)]);
    let all = pages.iter().flat_map(|p| &p.pieces);
    assert!(all.clone().all(|p| p.story == Story::Body));

    let edge = |dir| model.document_edge(dir).unwrap();
    let text = model.text_of(Range::new(edge(Dir::Back), edge(Dir::Forward)));
    let rows: String = (0..80).map(|i| format!("Hàng {i}\n")).collect();
    let whole = format!("Tiếng Việt\nĐầu bảng\n{rows}\nsau ngắt");
    assert_eq!(text.unwrap(), whole);
}

/// Each header, note and text box is a story of its own, with the same number on every page.
#[test]
fn a_page_of_text_names_the_stories() {
    use amba_office_view::Story;

    let body: String = (0..60).map(|i| paragraph(&line(i))).collect();
    let header = [paragraph("Đầu trang"), paragraph("dòng hai")].concat();
    let docx = mini_hf(&body, &header, &paragraph("Chân trang"));
    let (pages, _) = text_pages(docx);
    assert!(pages.len() > 1);
    for page in &pages {
        let stories = page.pieces.iter().filter(|p| p.story != Story::Body);
        let stories: Vec<_> = stories
            .map(|p| (p.story, p.text.as_str(), p.repeated))
            .collect();
        let mut named = stories.clone();
        named.sort_by_key(|s| s.1);
        let (Story::Footer(foot), Story::Header(head)) = (named[0].0, named[1].0) else {
            panic!("{stories:?}")
        };
        assert_ne!(foot, head);
        let expected = [
            (Story::Footer(foot), "Chân trang", false),
            (Story::Header(head), "dòng hai", false),
            (Story::Header(head), "Đầu trang", false),
        ];
        assert_eq!(named, expected);
        let first = |p: &&amba_office_view::Piece| matches!(p.story, Story::Header(_));
        let first = pages[0].pieces.iter().find(first).unwrap();
        assert_eq!(first.story, Story::Header(head));
    }
}

/// A click in a cell of a positioned table names the paragraph an edit then changes, also when
/// that table stands in a cell.
#[test]
fn an_edit_in_a_positioned_table_writes_to_the_paragraph_that_was_clicked() {
    use amba_office_view::{Area, TextModel};

    let cell = |text: &str| {
        let text = paragraph(text);
        format!("<w:tc><w:tcPr><w:tcW w:w=\"3000\" w:type=\"dxa\"/></w:tcPr>{text}</w:tc>")
    };
    let table = |props: &str, cells: &[String]| {
        let grid = "<w:gridCol w:w=\"3000\"/>".repeat(cells.len());
        let cells = cells.concat();
        format!("<w:tbl><w:tblPr>{props}</w:tblPr><w:tblGrid>{grid}</w:tblGrid><w:tr>{cells}</w:tr></w:tbl>")
    };
    let at = r#"<w:tblpPr w:vertAnchor="text" w:horzAnchor="text" w:tblpX="0" w:tblpY="1200"/>"#;
    let desk = |outer: &str, inner: &str| {
        let inner = table(inner, &[cell("Lồng một"), cell("Lồng hai")]);
        let holds_inner =
            cell("Ô phải").replace("</w:tc>", &format!("{inner}{}</w:tc>", paragraph("")));
        let outer = table(outer, &[cell("Ô trái"), holds_inner]);
        Desk::new(
            "a.docx",
            mini(&[paragraph("Trước").as_str(), &outer, &paragraph("Sau")].concat()),
        )
    };
    let edits = [("Ô trái", "Ô trái mới"), ("Lồng hai", "Lồng khác")];
    let all = [desk(at, ""), desk("", at)];
    for (d, (old, new)) in all.iter().flat_map(|d| edits.map(|e| (d, e))) {
        let ask = LayoutAsk::new(false).with_lines();
        let held = d.session.document_layout(&d.target, &ask).unwrap();
        let shown = ShownLayout::from(&held);
        let page = d.session.document_text_page(&d.target, 0, &shown).unwrap();
        let drawn = page.pieces.iter().find(|p| p.text == old);
        let (line, own) = drawn.map(|p| (p.lines[0].clone(), p.paragraph)).unwrap();
        let mut model = TextModel::new(held.page_count);
        model.set_page(0, page);
        let (x, y) = (line.places[2].x, (line.top + line.bottom) / 2.0);
        let clicked = model.hit(0, x, y, Area::Text).unwrap();
        assert_eq!((clicked.paragraph, clicked.offset), (own, 2));

        let before = d.session.laid_document(&d.target, false).unwrap();
        type_in(d, clicked.paragraph, old, new);
        let after = d.session.laid_document(&d.target, false).unwrap();
        let mut expected = before.doc.texts.clone();
        assert_eq!(expected[own as usize], old);
        expected[own as usize] = new.to_string();
        assert_eq!(after.doc.texts, expected);
    }
}

/// Page for page what the viewer shows, from its layout.
#[cfg(feature = "pdf")]
#[test]
fn a_pdf_has_the_pages_of_the_viewer_and_costs_no_second_layout() {
    let d = Desk::new("a.docx", long_docx());
    let laid = d.session.laid_document(&d.target, false).unwrap();
    let layouts = work(&d.host).len();
    let options = PdfOptions::default().with_title("a").with_lang("vi");
    let pdf = d.session.document_pdf(&d.target, false, &options).unwrap();
    assert!(laid.doc.pages.len() > 1);
    let alone = laid.doc.to_pdf(&FontLibrary::bundled(), &options).unwrap();
    assert!(pdf == alone, "the bytes the engine makes");
    assert_eq!(work(&d.host).len(), layouts);
    let gone = Target::without_revisions(d.path.with_file_name("none.docx"));
    assert!(d.session.document_pdf(&gone, false, &options).is_err());
}
