//! Lines of typed text through a session: the version they belong to, what is kept between keys,
//! and that a burst of typing reads the document once.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

use amba_office::docx::target;
use amba_office::docx::test_support::{mini, mini_hf};
use amba_office::docx_layout::{TextLine, TypedRange};

use super::*;
use crate::document_format::{FormatChange, Span};
use crate::document_text::{TextPlace, TypedText};
use crate::test_store::{refusal, Desk};
use crate::{Actor, LayoutAsk, Limits, Ports, SessionEvent, WriteMeta};

const PARAGRAPHS: u32 = 60;

fn line(i: u32) -> String {
    format!("Mục {i}: doanh thu thuần tăng so với năm trước, chi phí bán hàng giảm nhẹ và lợi nhuận gộp cải thiện trong kỳ báo cáo số {i}.")
}

fn docx() -> Vec<u8> {
    let run = |t: String| format!("<w:p><w:r><w:t xml:space=\"preserve\">{t}</w:t></w:r></w:p>");
    mini(&(0..PARAGRAPHS).map(|i| run(line(i))).collect::<String>())
}

/// The document open in an editor.
fn desk(name: &str) -> Desk {
    let d = Desk::new(name, docx());
    show(&d);
    d
}

fn show(d: &Desk) -> crate::page_layout::PageLayout {
    let ask = LayoutAsk::new(false).with_lines();
    d.session.document_layout(&d.target, &ask).unwrap()
}

fn held(d: &Desk) -> ShownLayout {
    ShownLayout::new(d.version(), false).with_lines()
}

fn ask(first: u32, count: u32, texts: &[&str], (text, offset): (usize, usize)) -> TypedAsk {
    let caret = TypedPlace {
        text,
        offset: offset as u32,
        before: false,
    };
    let texts = texts.iter().map(|t| t.to_string()).collect();
    TypedAsk::new(first, count, texts, caret)
}

fn lines(d: &Desk, ask: &TypedAsk) -> TypedLines {
    match d.session.typed_lines(&d.target, &held(d), ask).unwrap() {
        TypedAnswer::Lines(lines) => *lines,
        TypedAnswer::NotAlone(why) => panic!("{why:?}"),
    }
}

fn layouts(d: &Desk) -> usize {
    let events = d.host.events.lock().unwrap();
    let laid = |e: &&SessionEvent| matches!(e, SessionEvent::DocumentLaidOut { .. });
    events.iter().filter(laid).count()
}

/// Paragraphs from `first` on have the lines of `typed` on the pages as they are now.
#[track_caller]
fn on_the_pages(d: &Desk, first: u32, typed: &TypedLines) {
    let layout = show(d);
    let page = typed.lines.decode().unwrap();
    for (k, piece) in page.pieces.iter().enumerate() {
        assert_eq!(piece.paragraph, first + k as u32, "its number on the pages");
        let mut full: Vec<(f32, TextLine)> = Vec::new();
        for i in 0..layout.page_count {
            let page = d.session.document_page_with_lines(&d.target, i, &held(d));
            let page = page.unwrap().lines.unwrap().decode().unwrap();
            for p in page
                .pieces
                .iter()
                .filter(|p| p.paragraph == first + k as u32)
            {
                full.extend(p.lines.iter().map(|l| (p.rect.x, l.clone())));
            }
        }
        assert_eq!(piece.lines.len(), full.len(), "text {k}");
        for (l, (left, f)) in piece.lines.iter().zip(&full) {
            assert_eq!((l.start, l.end, l.ending), (f.start, f.end, f.ending));
            for (a, b) in l.places.iter().zip(&f.places) {
                assert_eq!(a.offset, b.offset);
                assert!((a.x - (b.x - left)).abs() < 0.01, "{} {}", a.x, b.x - left);
            }
        }
    }
}

/// A question writes nothing: no byte of the file, no revision, no other file.
#[track_caller]
fn untouched(d: &Desk) {
    assert!(d.bytes() == d.original, "the file is as it was");
    assert!(d.host.kept.lock().unwrap().is_empty(), "revisions");
    assert!(d.host.told().is_empty(), "{:?}", d.host.told());
    assert_eq!(d.names(), [d.path.file_name().unwrap().to_str().unwrap()]);
}

/// Writes `new` over `old`, as a page does while someone types.
fn type_in(d: &Desk, paragraph: u32, old: &str, new: &str, caret: usize) {
    write_in(d, paragraph, old, new, Some(caret));
}

/// The same, with the caret only where the page says it.
fn write_in(d: &Desk, paragraph: u32, old: &str, new: &str, caret: Option<usize>) {
    let typed = TypedText {
        paragraph,
        expected: old,
        text: new,
        caret,
    };
    let (base, meta) = (Precondition::Version(d.version()), meta());
    let written = (d.session).type_paragraph(&d.target, &typed, Some("typing-1"), &base, &meta);
    written.unwrap();
}

fn meta() -> WriteMeta<'static> {
    WriteMeta::new(&Actor::Owner, "page")
}

#[test]
fn a_key_is_answered_before_it_is_written() {
    let d = desk("a.docx");
    let (old, new) = (line(7), format!("{} thêm vài chữ nữa cho dài", line(7)));
    let end = new.chars().count();
    let typed = lines(&d, &ask(7, 1, &[&new], (0, end)));
    untouched(&d);
    assert_eq!(layouts(&d), 1, "the layout that is shown serves");
    assert!(typed.caret.exact);
    assert!(typed.page().starts_with(b"AMBP"));
    type_in(&d, 7, &old, &new, end);
    on_the_pages(&d, 7, &typed);
}

#[test]
fn paragraphs_that_read_otherwise_have_no_lines() {
    let d = desk("a.docx");
    let new = format!("x{}", line(7));
    let one = |expected: &str| ask(7, 1, &[&new], (0, 1)).expecting(vec![expected.into()]);
    let answer = |ask: &TypedAsk| d.session.typed_lines(&d.target, &held(&d), ask).unwrap();
    let differs = TypedAnswer::NotAlone(TypedRefusal::Differs);
    // Read for the question, and kept from the one before.
    assert_eq!(answer(&one(&line(8))), differs);
    assert_eq!(answer(&one(&line(8))), differs);
    assert_eq!(
        lines(&d, &one(&line(7))),
        lines(&d, &ask(7, 1, &[&new], (0, 1)))
    );
    // Three paragraphs: all their texts, or the first and the last one.
    let three = |expected: &[u32]| {
        let expected = expected.iter().map(|i| line(*i)).collect();
        ask(7, 3, &["one"], (0, 3)).expecting(expected)
    };
    assert!(matches!(answer(&three(&[7, 9])), TypedAnswer::Lines(_)));
    assert!(matches!(answer(&three(&[7, 8, 9])), TypedAnswer::Lines(_)));
    for other in [&[7, 8][..], &[7, 7, 9], &[7], &[]] {
        assert_eq!(answer(&three(other)), differs, "{other:?}");
    }
    untouched(&d);
}

#[test]
fn another_version_is_a_conflict() {
    let d = desk("a.docx");
    let (before, old) = (held(&d), line(3));
    let new = format!("x{old}");
    type_in(&d, 3, &old, &new, 1);
    let late = d
        .session
        .typed_lines(&d.target, &before, &ask(3, 1, &[&new], (0, 1)));
    let Err(SessionError::Conflict { current, .. }) = late else {
        panic!("{late:?}")
    };
    assert_eq!(current, Some(d.version()));
    // Written by another program: what is kept is of the version before.
    lines(&d, &ask(3, 1, &[&new], (0, 1)));
    let other = docx();
    std::fs::write(&d.path, &other[..]).unwrap();
    let typed = lines(&d, &ask(3, 1, &[&new], (0, 1)));
    type_in(&d, 3, &old, &new, 1);
    on_the_pages(&d, 3, &typed);
}

/// Typing, Enter, more typing and Backspace: only the first key reads the document.
#[test]
fn a_burst_of_typing_goes_on_without_a_layout() {
    let d = desk("a.docx");
    let old = line(20);
    lines(&d, &ask(20, 1, &[&old], (0, 0)));
    assert_eq!(layouts(&d), 1);
    let mut text = old;
    for n in 1..=5 {
        let new = format!("{}{text}", "chữ ");
        type_in(&d, 20, &text, &new, 4);
        text = new;
        let next = format!("{}{text}", "k".repeat(n));
        lines(&d, &ask(20, 1, &[&next], (0, n)));
    }
    let base = Precondition::Version(d.version());
    let at = TextPlace::new(20, &text, 8);
    let split = d.session.split_paragraph(&d.target, &at, &base, &meta());
    let split = split.unwrap().done;
    let second = format!("Mới {}", split.second);
    let typed = lines(&d, &ask(21, 1, &[&second], (0, 4)));
    type_in(&d, 21, &split.second, &second, 4);

    let texts = (split.first.as_str(), second.as_str());
    let joined = split.first.clone() + &second;
    let both = lines(&d, &ask(20, 2, &[&joined], (0, 8)));
    assert_eq!(layouts(&d), 1, "nothing was laid out for all this");
    on_the_pages(&d, 21, &typed);
    assert_eq!(layouts(&d), 2);

    let base = Precondition::Version(d.version());
    let done = d
        .session
        .join_paragraphs(&d.target, 20, texts, &base, &meta());
    assert_eq!(done.unwrap().done.text, joined);
    let same = lines(&d, &ask(20, 1, &[&joined], (0, 8)));
    assert_eq!((layouts(&d), &same.lines), (2, &both.lines));
    assert_eq!(same.grows(), 0.0);
    on_the_pages(&d, 20, &both);
}

/// A page says where the caret stands only when that moves the text: most writes have none. What is
/// kept goes on after those too, and answers as a new reading does.
#[test]
fn typing_without_a_caret_goes_on_without_a_layout() {
    let bold = "<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>đậm</w:t></w:r><w:r><w:t xml:space=\"preserve\"> thường aab</w:t></w:r></w:p>";
    for checked in [false, true] {
        let d = Desk::new("a.docx", mini(bold));
        show(&d);
        d.session.documents().verify_layouts(checked);
        let mut text = "đậm thường aab".to_string();
        lines(&d, &ask(0, 1, &[&text], (0, 0)));
        let before = layouts(&d);
        // At the end of the bold run, in a row of the same letters, taken back, and replaced.
        for new in [
            "đậmx thường aab",
            "đậmx thường aaab",
            "đậmx thường aab",
            "đậmx thương lượng aab",
            "đậm đậmx thương lượng aab",
        ] {
            write_in(&d, 0, &text, new, None);
            text = new.to_string();
            let next = format!("{text}.");
            let typed = lines(&d, &ask(0, 1, &[&next], (0, next.chars().count())));
            assert!(typed.exact);
            // The checks lay out themselves.
            assert!(checked || layouts(&d) == before, "{new}: was laid out");
        }
        let next = format!("{text}. Mới");
        let end = text.chars().count() + 1;
        let typed = TypedText {
            paragraph: 0,
            expected: &text,
            text: &next,
            caret: None,
        };
        let base = Precondition::Version(d.version());
        let split = (d.session).split_typed_paragraph(&d.target, &typed, end, &base, &meta());
        assert_eq!(split.unwrap().done.second, " Mới");
        let last = lines(&d, &ask(1, 1, &[" Mới hơn"], (0, 8)));
        assert!(checked || layouts(&d) == before, "Enter was laid out");
        write_in(&d, 1, " Mới", " Mới hơn", None);
        d.session.documents().verify_layouts(false);
        on_the_pages(&d, 1, &last);
    }
}

/// The file has the text without the characters it cannot hold, and so has what is kept.
#[test]
fn a_text_written_in_part_goes_on_as_it_is_in_the_file() {
    let d = desk("a.docx");
    let old = line(3);
    lines(&d, &ask(3, 1, &[&old], (0, 0)));
    let before = layouts(&d);
    write_in(&d, 3, &old, &format!("Mới\u{1} {old}"), Some(5));
    let written = format!("Mới {old}");
    let read = ask(3, 1, &[&written], (0, 4)).expecting(vec![written.clone()]);
    let typed = lines(&d, &read);
    assert_eq!(layouts(&d), before, "was laid out");
    on_the_pages(&d, 3, &typed);
}

/// A question that has to read the document does not keep a write waiting.
#[test]
fn a_write_does_not_wait_for_a_question() {
    let d = Desk::new("a.docx", docx());
    let kept = d.session.documents().typed(&d.path, false);
    let (seen, free) = (Arc::new(AtomicUsize::new(0)), kept.clone());
    let told = seen.clone();
    d.host.on_event(move |e| {
        if matches!(e, SessionEvent::DocumentLaidOut { .. }) {
            assert!(free.known.try_lock().is_ok(), "a write could go on now");
            told.fetch_add(1, Ordering::Relaxed);
        }
    });
    let (old, new) = (line(3), format!("x{}", line(3)));
    lines(&d, &ask(3, 1, &[&new], (0, 1)));
    assert_eq!(seen.load(Ordering::Relaxed), 1);
    // As if the next question was still reading.
    let turn = kept.turn();
    write_in(&d, 3, &old, &new, None);
    drop(turn);
    let typed = lines(&d, &ask(3, 1, &[&new], (0, 1)));
    assert_eq!(typed.grows(), 0.0);
    assert_eq!(seen.load(Ordering::Relaxed), 1);
}

/// Fonts that stop who asks for them for the `stop`th time, until the test says go.
struct StoppingFonts {
    fonts: FontLibrary,
    stop: AtomicUsize,
    stopped: Mutex<Sender<()>>,
    go: Mutex<Receiver<()>>,
}

impl crate::FontSource for StoppingFonts {
    fn fonts(&self) -> &FontLibrary {
        // It wraps after that, so it stops once.
        if self.stop.fetch_sub(1, Ordering::SeqCst) == 1 {
            self.stopped.lock().unwrap().send(()).unwrap();
            self.go.lock().unwrap().recv().unwrap();
        }
        &self.fonts
    }
}

/// Writes that come while a question lays the document out, or reads it with the layout ready: what
/// the question read goes on with them, and the next key needs no layout.
#[test]
fn writes_while_a_question_reads_are_not_lost() {
    const LAYOUT: usize = 2;
    const READING: usize = 3;
    // `other`: the last write is another program's. Then, and after too many, all is read again.
    for (stop, writes, other, laid) in [
        (LAYOUT, 1, false, 1),
        (LAYOUT, 3, false, 1),
        (READING, 1, false, 1),
        (READING, 3, false, 1),
        (READING, 1, true, 2),
        (READING, MAX_STEPS + 1, false, 2),
    ] {
        let case = format!("stop {stop}, {writes} writes, another program: {other}");
        let mut d = Desk::new("a.docx", docx());
        let (stopped, waits) = channel();
        let (go, wait) = channel();
        let fonts = StoppingFonts {
            fonts: FontLibrary::bundled(),
            stop: AtomicUsize::new(stop),
            stopped: Mutex::new(stopped),
            go: Mutex::new(wait),
        };
        let ports = Ports::new(fonts)
            .with_events(d.host.clone())
            .with_revisions(d.host.clone())
            .with_busy(d.host.clone());
        d.session = Session::new(ports, Limits::default());
        let d = &d;
        let mut text = line(3);
        std::thread::scope(|scope| {
            // Dropped when a check below fails, which ends the wait.
            let go = go;
            let first = ask(3, 1, &[&text], (0, 0));
            let question = scope.spawn(move || lines(d, &first));
            waits.recv_timeout(Duration::from_secs(60)).expect(&case);
            assert_eq!(layouts(d), usize::from(stop == READING), "{case}");
            for _ in 0..writes {
                let new = format!("x{text}");
                write_in(d, 3, &text, &new, Some(1));
                text = new;
            }
            if other {
                text = line(3);
                std::fs::write(&d.path, docx()).unwrap();
            }
            go.send(()).unwrap();
            assert_eq!(question.join().unwrap().grows(), 0.0, "{case}");
        });
        let next = format!("mới {text}");
        let read = ask(3, 1, &[&next], (0, 4)).expecting(vec![text.clone()]);
        let typed = lines(d, &read);
        assert_eq!(layouts(d), laid, "{case}");
        write_in(d, 3, &text, &next, Some(4));
        on_the_pages(d, 3, &typed);
    }
}

/// A question about a header may be the first to lay a version out. The pages everybody gets then
/// have the table of contents of the body.
#[test]
fn a_question_from_a_header_lays_out_the_whole_document() {
    let contents = r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> TOC \o "1-3" \h </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>Chapter</w:t></w:r><w:r><w:tab/></w:r><w:r><w:t>9</w:t></w:r></w:p><w:p><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Chapter</w:t></w:r></w:p>"#;
    let bytes = mini_hf(contents, "<w:p/>", "<w:p/>");
    let other = Desk::new("b.docx", bytes.clone());
    let right = other.session.laid_document(&other.target, false).unwrap();
    assert_eq!(right.toc.count, 1);
    assert_ne!(right.doc.texts[0], "Chapter\t9");

    let d = Desk::new("a.docx", bytes);
    let scope = target::ParaScope::Part("word/header1.xml".into());
    target::within(&scope, || lines(&d, &ask(0, 1, &["Đầu"], (0, 3))));
    assert_eq!(layouts(&d), 1);
    let laid = d.session.laid_document(&d.target, false).unwrap();
    assert_eq!(layouts(&d), 1, "the layout of the question");
    assert_eq!((laid.toc, &laid.doc.texts), (right.toc, &right.doc.texts));
}

/// Enter while typed text is not written yet, with every answer checked against a new reading.
#[test]
fn what_is_kept_answers_as_a_new_reading() {
    let d = desk("a.docx");
    d.session.documents().verify_layouts(true);
    let old = line(10);
    let text = format!("Hai chữ {old}");
    lines(&d, &ask(10, 1, &[&text], (0, 8)));
    let typed = TypedText {
        paragraph: 10,
        expected: &old,
        text: &text,
        caret: Some(8),
    };
    let base = Precondition::Version(d.version());
    let split = d
        .session
        .split_typed_paragraph(&d.target, &typed, 8, &base, &meta());
    let split = split.unwrap().done;
    for first in [10, 11] {
        let now = [&split.first, &split.second][first as usize - 10];
        let new = format!("{now}.");
        let typed = lines(&d, &ask(first, 1, &[&new], (0, new.chars().count())));
        type_in(&d, first, now, &new, new.chars().count());
        lines(&d, &ask(first, 1, &[&new], (0, 0)));
        on_the_pages(&d, first, &typed);
    }
}

#[test]
fn what_is_kept_is_bounded_and_goes_with_the_file() {
    let d = desk("a.docx");
    let docs = d.session.documents();
    let before = docs.held_for(&d.path);
    let text = line(1);
    for first in [1, 2, 3, 40] {
        lines(&d, &ask(first, 1, &[&text], (0, 0)));
    }
    assert_eq!(docs.held_for(&d.path), before + 1, "one place for a view");
    // More documents than are kept open.
    let max = crate::Limits::default().open_documents;
    let others = (0..max).map(|i| {
        let name = format!("b{i}.docx");
        Target::without_revisions(d.dir.file(&name, &docx()))
    });
    let others: Vec<Target> = others.collect();
    for t in &others {
        let version = d.session.document_layout(t, &LayoutAsk::new(false));
        let held = ShownLayout::from(&version.unwrap());
        d.session
            .typed_lines(t, &held, &ask(1, 1, &[&text], (0, 0)))
            .unwrap();
    }
    assert!(docs.typed_views(&d.path).is_empty());
    assert_eq!(docs.typed_views(&others[0].path).len(), 1);
    d.session.close(&others[0]);
    assert_eq!(docs.held_for(&others[0].path), 0);
}

/// The format chosen for typed text, a deleted range and a deleted break are followed too.
#[test]
fn other_edits_of_typed_text_are_followed() {
    let run = |t: &str| format!("<w:p><w:r><w:t xml:space=\"preserve\">{t}</w:t></w:r></w:p>");
    let broken = r#"<w:p><w:r><w:t>một</w:t><w:br w:type="page"/><w:t>hai</w:t></w:r></w:p>"#;
    let d = Desk::new(
        "a.docx",
        mini(&[run("đầu"), broken.into(), run("ba bốn")].concat()),
    );
    show(&d);
    d.session.documents().verify_layouts(true);
    lines(&d, &ask(0, 3, &["đầu", "mộthai", "ba bốn"], (0, 3)));
    let before = layouts(&d);
    let followed = |first: u32, text: &str| {
        let kept = d.session.documents().typed_views(&d.path);
        let known = kept[0].lock();
        let Known::Ready(version, base) = &*known else {
            panic!("nothing is kept");
        };
        assert_eq!(*version, d.version());
        assert!(
            base.reads(&ask(first, 1, &[text], (0, 0)), &[text]),
            "{text}"
        );
    };

    let bold = FormatChange {
        bold: Some(true),
        ..FormatChange::default()
    };
    let span = |from: (u32, &str, usize), to: (u32, &str, usize)| Span {
        from: from.0,
        from_text: from.1.into(),
        from_offset: from.2,
        to: to.0,
        to_text: to.1.into(),
        to_offset: to.2,
    };
    let base = Precondition::Version(d.version());
    let typed = span((0, "đầu", 1), (0, "đầu", 3));
    let done = (d.session).format_document(&d.target, &typed, &bold, &base, &meta());
    done.unwrap();
    followed(0, "đầu");

    let base = Precondition::Version(d.version());
    let at = TextPlace::new(1, "mộthai", 3);
    let done = d
        .session
        .delete_break(&d.target, &at, false, &base, &meta());
    done.unwrap();
    followed(1, "mộthai");

    let base = Precondition::Version(d.version());
    let range = span((0, "đầu", 3), (2, "ba bốn", 2));
    let done = d
        .session
        .delete_text_range(&d.target, &range, &base, &meta());
    assert_eq!(done.unwrap().done.text, "đầu bốn");
    followed(0, "đầu bốn");
    assert_eq!(layouts(&d), before, "nothing was laid out for all this");
}

/// A header is typed in as the body, within its scope.
#[test]
fn a_header_is_followed_within_its_scope() {
    let body = "<w:p><w:r><w:t>Thân</w:t></w:r></w:p>";
    let d = Desk::new("a.docx", mini_hf(body, "<w:p/>", "<w:p/>"));
    show(&d);
    let scope = target::ParaScope::Part("word/header1.xml".into());
    target::within(&scope, || {
        let typed = lines(&d, &ask(0, 1, &["Đầu trang"], (0, 9)));
        assert!(typed.exact);
        let before = layouts(&d);
        type_in(&d, 0, "", "Đầu trang", 9);
        let same = lines(&d, &ask(0, 1, &["Đầu trang"], (0, 9)));
        assert_eq!((layouts(&d), &same.lines), (before, &typed.lines));
    });
    // The body has a paragraph of that number too.
    let typed = lines(&d, &ask(0, 1, &["Thân"], (0, 0)));
    assert_eq!(typed.grows(), 0.0);
}

#[test]
fn what_depends_on_the_pages_says_so_and_what_is_refused_too() {
    let field = r#"<w:p><w:fldSimple w:instr=" PAGE "><w:r><w:t>1</w:t></w:r></w:fldSimple></w:p>"#;
    let d = Desk::new("a.docx", mini(field));
    // Laid out for a viewer: the first question gets the lines.
    d.session
        .document_layout(&d.target, &LayoutAsk::new(false))
        .unwrap();
    let text = d.session.laid_document(&d.target, false).unwrap().doc.texts[0].clone();
    let typed = lines(&d, &ask(0, 1, &[&text], (0, 0)));
    assert!(!typed.exact);

    let d = desk("b.docx");
    let answer = |ask: &TypedAsk| d.session.typed_lines(&d.target, &held(&d), ask);
    let bad = answer(&ask(2, 1, &["a\u{7}"], (0, 0))).unwrap();
    assert!(matches!(bad, TypedAnswer::NotAlone(TypedRefusal::Edit(_))));
    let nowhere = [
        ask(PARAGRAPHS, 1, &["a"], (0, 0)),
        ask(2, 1, &["a"], (0, 2)),
    ];
    for wrong in nowhere {
        assert_eq!(refusal(answer(&wrong)).0, "typed_lines");
    }
    let composing = TypedRange {
        text: 0,
        start: 0,
        end: 3,
    };
    let typed = answer(&ask(2, 1, &["abc"], (0, 3)).with_composing(composing)).unwrap();
    let TypedAnswer::Lines(typed) = typed else {
        panic!("{typed:?}")
    };
    assert_eq!(typed.composing.len(), 1);
    untouched(&d);
}
