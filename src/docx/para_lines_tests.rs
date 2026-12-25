//! The caret places of the layout's text lines are places of the edits: typed at any of them, a
//! letter stands there in the paragraph, and the text between two of them can be deleted.

use std::collections::BTreeMap;

use unicode_normalization::UnicodeNormalization;

use super::super::para_content::Mode;
use super::super::para_tracked::View;
use super::super::target::{within, ParaScope};
use super::super::Document;
use super::{edit_text_in, inspect_in, nth_el, paragraph_path_tracked, ParaError};
use crate::docx_layout::tests::fonts;
use crate::docx_layout::tests::lines_docs::{self, Sample};
use crate::docx_layout::{layout_docx, LayoutOptions, PagedDocument, StoryKind, STORY_BASE};
use crate::verifier::xml::El;

/// Typed between any two letters it composes with neither.
const TYPED: &str = "q";
/// Of a long document every so many places are tried.
const STEP: usize = 7;

fn lay(s: &Sample) -> PagedDocument {
    let options = LayoutOptions {
        markup: s.markup,
        lines: true,
        ..LayoutOptions::default()
    };
    layout_docx(&s.docx, fonts(), &options).unwrap()
}

/// The places of each paragraph over all its lines, without those said twice.
fn places(d: &PagedDocument) -> BTreeMap<u32, Vec<usize>> {
    let mut out: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for page in &d.lines {
        for piece in page.encoded().unwrap().decode().unwrap().pieces {
            let all = out.entry(piece.paragraph).or_default();
            let places = piece.lines.iter().flat_map(|l| &l.places);
            all.extend(places.map(|p| p.offset as usize));
        }
    }
    for all in out.values_mut() {
        all.sort_unstable();
        all.dedup();
    }
    out
}

/// How an edit names a paragraph, and its text.
fn address(d: &PagedDocument, paragraph: u32) -> (ParaScope, u32, String) {
    let Some(i) = paragraph.checked_sub(STORY_BASE) else {
        let text = d.texts[paragraph as usize].nfc().collect();
        return (ParaScope::Body, paragraph, text);
    };
    let s = &d.stories[i as usize];
    let part = || s.part.clone().unwrap();
    let scope = match s.kind {
        StoryKind::Header | StoryKind::Footer => ParaScope::Part(part()),
        StoryKind::TextBox => ParaScope::TextBox {
            host: s.host,
            ordinal: s.ordinal,
        },
        StoryKind::Footnote | StoryKind::Endnote => ParaScope::Note {
            part: part(),
            id: s.note.clone().unwrap(),
        },
    };
    (scope, s.index, s.text.nfc().collect())
}

/// Whether the paragraph at `path` reads as `text`.
fn reads(doc: &mut Document, path: &[usize], text: &str) -> bool {
    let block: &El = doc.block(path[0]).unwrap();
    let p = path[1..].iter().try_fold(block, |e, &i| nth_el(e, i));
    let p = p.unwrap();
    let view = View::of(p, text).unwrap();
    inspect_in(p, &view.text, Mode::Tracked).is_ok()
}

/// What came of the edits of one document.
#[derive(Debug, Default)]
struct Tally {
    done: usize,
    /// The places of refused edits, by code.
    refused: BTreeMap<&'static str, Vec<String>>,
}

/// All edits of one document, and what was not tried.
#[derive(Debug, Default)]
struct Report {
    typed: Tally,
    deleted: Tally,
    /// Places of a long document between those tried.
    skipped: usize,
    /// Paragraphs no edit can name, with the number of their places.
    closed: Vec<(String, usize)>,
    /// Offsets inside the text without a place: the characters on both sides.
    bare: Vec<String>,
}

/// Makes `new` of the paragraph, reads it again and puts it back.
fn try_edit(
    doc: &mut Document,
    path: &[usize],
    (index, old, new, caret): (u32, &str, &str, usize),
    tally: &mut Tally,
    at: &str,
) {
    let before = doc.block(path[0]).unwrap().clone();
    match edit_text_in(doc, index, old, new, Some(caret)) {
        Ok(_) => {
            tally.done += 1;
            assert!(
                reads(doc, path, new),
                "{at}: {old:?} did not become {new:?}"
            );
            *doc.block_mut(path[0]).unwrap() = before;
        }
        Err(ParaError::Refused(why)) => {
            let all = tally.refused.entry(why.code()).or_default();
            all.push(format!("{at}: {}", why.message()));
        }
        Err(ParaError::Failed(why)) => panic!("{at}: {why}"),
    }
}

/// A letter typed at every `step`th place of `s` and at the last of each paragraph, and the text
/// up to the next place deleted.
fn check(s: &Sample, d: &PagedDocument, step: usize) -> Report {
    let mut out = Report::default();
    for (paragraph, places) in places(d) {
        let (scope, index, text) = address(d, paragraph);
        let chars: Vec<char> = text.chars().collect();
        for at in (1..chars.len()).filter(|at| places.binary_search(at).is_err()) {
            let sides = (chars[at - 1], chars[at]);
            out.bare
                .push(format!("{} {paragraph} at {at} {sides:?}", s.name));
        }
        let open = || Document::open(s.docx.clone()).unwrap();
        let mut doc = within(&scope, open);
        let Ok((path, _)) = paragraph_path_tracked(&mut doc, index) else {
            out.closed
                .push((format!("{scope:?} {index}"), places.len()));
            continue;
        };
        let last = places.len() - 1;
        for (i, &at) in places.iter().enumerate() {
            if i % step != 0 && i != last {
                out.skipped += 1;
                continue;
            }
            let name = format!("{} paragraph {paragraph} at {at}", s.name);
            assert!(at <= chars.len(), "{name}: after the end");
            let (before, after) = chars.split_at(at);
            let around = |middle: &str, after: &[char]| -> String {
                let all = before.iter().copied().chain(middle.chars());
                all.chain(after.iter().copied()).nfc().collect()
            };
            let new = around(TYPED, after);
            let change = (index, text.as_str(), new.as_str(), at + 1);
            try_edit(&mut doc, &path, change, &mut out.typed, &name);
            if let Some(next) = places.get(i + 1) {
                let new = around("", &chars[*next..]);
                let change = (index, text.as_str(), new.as_str(), at);
                try_edit(&mut doc, &path, change, &mut out.deleted, &name);
            }
        }
    }
    out
}

/// Refused edits: their code and how many there are.
type Refused = &'static [(&'static str, usize)];

/// What is refused in a document when every place is tried, typing and deleting, and how many
/// offsets have no place.
fn known(name: &str) -> (Refused, Refused, usize) {
    match name {
        // An IF field of three letters.
        "wrapped" => (&[("field", 2)], &[("field", 3)], 4),
        // 29 characters that are deleted already.
        "tracked-markup" => (&[("trackedInside", 28)], &[("trackedInside", 29)], 0),
        // A note's number is never deleted with the text: once where the text names the note,
        // once in the note. The offsets are those inside the numbers.
        "stories" => (&[], &[("note", 4)], 0),
        "sample-notes" => (&[], &[("note", 8)], 0),
        "notes-12" => (&[], &[("note", 4)], 8),
        "notes-100" => (&[], &[("note", 6)], 14),
        // Letters with a break or hidden text inside; accents that stay characters.
        "split" => (&[], &[("unsupported", 6)], 2),
        "capitals" => (&[], &[], 3),
        "emoji" => (&[], &[], 5),
        // Fields that show another number.
        "mapped" => (&[], &[], 2),
        "long-mapped" => (&[], &[], 12),
        // Between the letters.
        "right-to-left" => (&[], &[], 356),
        _ => (&[], &[], 0),
    }
}

/// Everything is done but what is [`known`] to be refused, and nothing is left out unseen.
fn check_report(s: &Sample, r: &Report) {
    let (typed, deleted, bare) = known(s.name);
    for (what, t, known) in [("type", &r.typed, typed), ("delete", &r.deleted, deleted)] {
        assert!(t.done > 0, "{} {what}", s.name);
        let refused = t.refused.iter().map(|(code, all)| (*code, all.len()));
        let refused: Vec<(&str, usize)> = refused.collect();
        let within =
            |(code, n): &(&str, usize)| known.iter().any(|(c, most)| c == code && n <= most);
        let same = match r.skipped {
            0 => refused.as_slice() == known,
            // A part of the places only.
            _ => refused.iter().all(within),
        };
        assert!(same, "{} {what}: {:?}", s.name, t.refused);
    }
    let tried = r.typed.done + r.typed.refused.values().map(Vec::len).sum::<usize>();
    assert!(
        r.skipped < STEP * tried,
        "{}: {} skipped",
        s.name,
        r.skipped
    );
    assert_eq!(r.bare.len(), bare, "{}: {:?}", s.name, r.bare);
    assert!(r.closed.is_empty(), "{}: {:?}", s.name, r.closed);
}

#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn an_edit_at_every_place_of_the_lines_lands_there() {
    for s in lines_docs::all() {
        let d = lay(&s);
        // Of long documents a part; the next test tries all.
        let long = places(&d).values().map(Vec::len).sum::<usize>() > 3000;
        let r = check(&s, &d, if long { STEP } else { 1 });
        assert_eq!(r.skipped > 0, long, "{}", s.name);
        check_report(&s, &r);
    }
}

#[test]
fn an_edit_lands_after_a_note_in_a_frame() {
    let last = "<w:r><w:t>def</w:t></w:r>";
    let s = lines_docs::sample("frame", lines_docs::note_in_a_frame(last));
    let d = lay(&s);
    assert_eq!(address(&d, 0).2, "abc1def");
    assert_eq!(places(&d)[&0], [0, 1, 2, 3, 4, 5, 6, 7]);
    let r = check(&s, &d, 1);
    assert!(r.typed.refused.is_empty(), "{:?}", r.typed);
    // The number itself, here and in the note.
    let refused: Vec<&str> = r.deleted.refused.keys().copied().collect();
    assert_eq!(refused, ["note"], "{:?}", r.deleted);
    assert!(r.closed.is_empty() && r.bare.is_empty(), "{r:?}");
}

#[test]
#[ignore = "takes minutes; prints what is refused and which offsets have no place"]
fn an_edit_at_every_place_of_every_document() {
    for s in lines_docs::all() {
        let d = lay(&s);
        let r = check(&s, &d, 1);
        let count = |t: &Tally| t.refused.values().map(Vec::len).sum::<usize>();
        println!(
            "SUM {}: typed {} refused {}, deleted {} refused {}, skipped {}, closed {:?}, no place {}",
            s.name,
            r.typed.done,
            count(&r.typed),
            r.deleted.done,
            count(&r.deleted),
            r.skipped,
            r.closed,
            r.bare.len()
        );
        for (what, t) in [("type", &r.typed), ("delete", &r.deleted)] {
            for at in t
                .refused
                .iter()
                .flat_map(|(c, all)| all.iter().map(move |a| (c, a)))
            {
                println!("REFUSED {what} {} {}", at.0, at.1);
            }
        }
        for at in &r.bare {
            println!("BARE {at}");
        }
        check_report(&s, &r);
    }
}

/// What a page can do with such text today stays possible: type at both ends, delete, and read
/// the letters back in the order they were typed.
#[test]
fn text_written_right_to_left_is_typed_and_deleted_at_its_ends() {
    let all = lines_docs::all();
    let s = all.iter().find(|s| s.name == "right-to-left").unwrap();
    let mut doc = Document::open(s.docx.clone()).unwrap();
    let old = "שלום עולם ";
    for (new, caret) in [
        ("בשלום עולם ", 1),
        ("שלום עולם ב", 11),
        ("לום עולם ", 0),
        ("שלום עולם", 9),
        // Inside, where the lines have no place: an edit by the keyboard still names it.
        ("שלבום עולם ", 3),
    ] {
        let (path, _) = paragraph_path_tracked(&mut doc, 0).unwrap();
        let before = doc.block(path[0]).unwrap().clone();
        edit_text_in(&mut doc, 0, old, new, Some(caret)).unwrap();
        assert!(reads(&mut doc, &path, new), "{new}");
        *doc.block_mut(path[0]).unwrap() = before;
    }
    edit_text_in(&mut doc, 0, old, "בשלום עולם ", Some(1)).unwrap();
    let saved = doc.save().unwrap();
    let again = layout_docx(&saved, fonts(), &LayoutOptions::default()).unwrap();
    assert_eq!(again.texts[0], "בשלום עולם ");
}
