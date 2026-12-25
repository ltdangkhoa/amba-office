//! The text lines of the pages: every drawn run stands on one line, the caret places are those of
//! the text, and nothing else of the layout changes when they are recorded.

use unicode_normalization::char::canonical_combining_class;
use unicode_normalization::UnicodeNormalization;

use super::fixture::{field, p, r, Fx};
use super::lines_docs::{self, para, Sample};
use super::{fonts, runs};
use crate::display::encode;
use crate::docx_layout::{
    layout_docx, layout_docx_first, CaretPlace, LayoutCache, LayoutOptions, LineEnding, PageLines,
    PagedDocument, StyleRun, TextLine, TextPiece, STORY_BASE,
};

fn options(s: &Sample, lines: bool) -> LayoutOptions {
    LayoutOptions {
        markup: s.markup,
        lines,
        ..LayoutOptions::default()
    }
}

fn lay(s: &Sample) -> PagedDocument {
    layout_docx(&s.docx, fonts(), &options(s, true)).expect(s.name)
}

fn named(name: &str) -> Sample {
    let mut all = lines_docs::all().into_iter();
    all.find(|s| s.name == name).unwrap()
}

fn body(body: String) -> Sample {
    Sample {
        name: "body",
        docx: Fx {
            body,
            ..Fx::default()
        }
        .build(),
        markup: false,
        mapped: true,
    }
}

fn pages(d: &PagedDocument) -> Vec<PageLines> {
    d.lines
        .iter()
        .map(|l| l.encoded().unwrap().decode().unwrap())
        .collect()
}

/// The composed text of a paragraph as the pages name it.
fn text(d: &PagedDocument, paragraph: u32) -> Vec<char> {
    let text = match paragraph.checked_sub(STORY_BASE) {
        Some(i) => d.stories[i as usize].text.as_str(),
        None => d.texts[paragraph as usize].as_str(),
    };
    text.nfc().collect()
}

/// The lines of a body paragraph, over all pages.
fn lines_of(d: &PagedDocument, paragraph: u32) -> Vec<TextLine> {
    let pieces = pages(d).into_iter().flat_map(|p| p.pieces);
    pieces
        .filter(|p| p.paragraph == paragraph)
        .flat_map(|p| p.lines)
        .collect()
}

fn offsets(l: &TextLine) -> Vec<u32> {
    l.places.iter().map(|p| p.offset).collect()
}

#[test]
fn a_layout_without_lines_is_the_same_layout() {
    for s in lines_docs::all() {
        let without = layout_docx(&s.docx, fonts(), &options(&s, false)).unwrap();
        let mut with = lay(&s);
        assert!(without.lines.is_empty(), "{}", s.name);
        assert_eq!(with.lines.len(), with.pages.len(), "{}", s.name);
        for (a, b) in with.pages.iter().zip(&without.pages) {
            assert!(encode(&a.list) == encode(&b.list), "{}", s.name);
        }
        with.lines.clear();
        // So are the second numbers beside the old ones.
        with.text_breaks.clear();
        let fragments = with.fragments.iter_mut().chain(&mut with.story_fragments);
        for f in fragments {
            assert!(f.text_range.take().is_some(), "{}", s.name);
            for o in &mut f.objects {
                assert!(o.text_at.take().is_some(), "{}", s.name);
            }
        }
        for r in &mut with.revisions {
            assert!(r.text_range.take().is_some(), "{}", s.name);
        }
        let without = serde_json::to_value(&without).unwrap();
        assert!(without.get("lines").is_none());
        assert!(
            serde_json::to_value(&with).unwrap() == without,
            "{}",
            s.name
        );
    }
}

/// Whether a line of `s` may say no place at offset `at` of its text.
fn known_gap(s: &Sample, l: &TextLine, text: &[char], at: usize) -> bool {
    if !s.mapped {
        let in_number = |n: &&str| {
            let n: Vec<char> = n.chars().collect();
            let mut starts = (at + 1).saturating_sub(n.len())..at;
            starts.any(|from| text[from..].starts_with(&n))
        };
        let notes = s.name.starts_with("notes-");
        return notes && lines_docs::NUMBERS.iter().any(in_number);
    }
    let (before, after) = (text[at - 1], text[at]);
    let turned = |c: char| matches!(c, '\u{590}'..='\u{6FF}');
    let picture = |c: char| matches!(c, '\u{200D}' | '\u{1F3FB}'..='\u{1F3FF}');
    // Between the letters of a right-to-left word, inside a picture of several characters, in
    // front of an accent, and in a field that shows another number.
    (l.gaps && (turned(before) || turned(after)))
        || before == '\u{200D}'
        || picture(after)
        || canonical_combining_class(after) != 0
        || (before.is_ascii_digit() && after.is_ascii_digit())
}

/// Lines and places in order and inside their text, and a place at every offset but the known
/// ones.
fn check_piece(at: &str, piece: &TextPiece, text: &[char], s: &Sample) {
    assert!(!piece.lines.is_empty(), "{at}");
    let mut before: Option<&TextLine> = None;
    for l in &piece.lines {
        let at = format!("{at} line {}..{}", l.start, l.end);
        if let Some(b) = before {
            assert_eq!(b.end, l.start, "{at}: a gap");
            assert!(l.top >= b.top - 0.01, "{at}: above the line before");
        }
        before = Some(l);
        assert!(l.top < l.bottom, "{at}: {l:?}");
        assert_eq!(l.places[0].offset, l.start, "{at}: first place");
        for w in l.places.windows(2) {
            assert!(w[0].offset < w[1].offset && w[0].x <= w[1].x, "{at}");
        }
        let last = l.places.last().unwrap().offset;
        if l.ending == LineEnding::Break {
            assert_eq!(text[l.end as usize - 1], '\n', "{at}");
            assert_eq!(last, l.end - 1, "{at}: the last place is before the break");
        } else {
            assert_eq!(last, l.end, "{at}: last place");
        }
        let missing: Vec<u32> = (l.start..=last)
            .filter(|o| l.places.binary_search_by_key(o, |p| p.offset).is_err())
            .collect();
        for &o in &missing {
            let known = known_gap(s, l, text, o as usize);
            assert!(known, "{at}: no place at {o}");
        }
        assert!(!l.gaps || !missing.is_empty(), "{at}: gaps without one");
        if l.ending == LineEnding::End {
            assert_eq!(l.end as usize, text.len(), "{at}: the end");
        }
        assert!(!l.styles.is_empty(), "{at}: a line has a look");
        let mut end = l.start;
        for r in &l.styles {
            assert!(r.start >= end && r.end <= l.end, "{at}: styles");
            // Without a look: pictures and line breaks.
            let bare = &text[end as usize..r.start as usize];
            let picture = |c: &char| matches!(*c, '\u{FFFC}' | '\n');
            assert!(s.mapped || bare.iter().all(picture), "{at}: {bare:?}");
            end = r.end;
        }
    }
}

#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn lines_cover_the_text_of_every_fragment() {
    for s in lines_docs::all() {
        let d = lay(&s);
        for (n, page) in pages(&d).iter().enumerate() {
            let body = d.fragments.iter().filter(|f| f.page as usize == n);
            let story = d.story_fragments.iter().filter(|f| f.page as usize == n);
            let fragments: Vec<_> = body.chain(story).collect();
            assert_eq!(page.pieces.len(), fragments.len(), "{} page {n}", s.name);
            for (piece, f) in page.pieces.iter().zip(fragments) {
                let at = format!("{} page {n} paragraph {}", s.name, piece.paragraph);
                assert_eq!(
                    (piece.paragraph, piece.rect, piece.cell),
                    (f.paragraph, f.rect, f.cell),
                    "{at}"
                );
                check_piece(&at, piece, &text(&d, piece.paragraph), &s);
                let (first, last) = (&piece.lines[0], piece.lines.last().unwrap());
                let text = text(&d, piece.paragraph);
                assert_eq!(f.text_range, Some((first.start, last.end)), "{at}");
                for o in &f.objects {
                    let place = o.text_at.unwrap();
                    assert_eq!(text[place as usize], '\u{FFFC}', "{at}");
                    let mut places = piece.lines.iter().flat_map(|l| &l.places);
                    let here = places.find(|p| p.offset == place).unwrap();
                    assert!((here.x - o.x0).abs() < 0.02, "{at}: a picture's place");
                }
                // The old numbers count what is shown.
                if !s.mapped && s.name != "decomposed" {
                    assert_eq!((first.start, last.end), (f.start, f.end), "{at}");
                }
                if let (Some(x), Some(label)) = (f.text_x, &first.label) {
                    assert!((label.x1 - x).abs() < 0.01, "{at}: the text's start");
                }
                assert!((last.bottom - f.rect.bottom()).abs() < 0.01, "{at}: bottom");
            }
        }
    }
}

#[test]
fn the_lines_of_a_paragraph_join_over_pages_and_columns() {
    for s in lines_docs::all() {
        let d = lay(&s);
        let mut lines: Vec<Vec<TextLine>> = vec![Vec::new(); d.texts.len()];
        for piece in pages(&d).into_iter().flat_map(|p| p.pieces) {
            if piece.paragraph < STORY_BASE {
                lines[piece.paragraph as usize].extend(piece.lines);
            }
        }
        for (paragraph, lines) in lines.iter().enumerate() {
            let mut at = 0;
            for l in lines {
                // The header row of a table stands on each of its pages.
                if l.start == 0 {
                    at = 0;
                }
                assert_eq!(l.start, at, "{} paragraph {paragraph}", s.name);
                at = l.end;
            }
            // The paragraphs of a cell merged into the one above are not drawn.
            let drawn = d
                .fragments
                .iter()
                .any(|f| f.paragraph as usize == paragraph);
            assert_eq!(drawn, !lines.is_empty(), "{} {paragraph}", s.name);
            if !drawn {
                continue;
            }
            let end = lines.last().map(|l| l.ending);
            // Nothing is drawn after a break that ends its paragraph.
            let whole = at as usize == text(&d, paragraph as u32).len();
            let ends = end == Some(LineEnding::End) || end == Some(LineEnding::PageBreak);
            assert!(whole && ends, "{} {paragraph}: {end:?}", s.name);
        }
    }
}

#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn every_drawn_run_stands_on_one_line_at_its_place() {
    for s in lines_docs::all() {
        let d = lay(&s);
        for (n, page) in pages(&d).iter().enumerate() {
            for run in runs(&d.pages[n].list) {
                let at = format!("{} page {n} {:?} {},{}", s.name, run.text, run.x, run.y);
                let on = |l: &TextLine| {
                    let left = l.label.as_ref().map_or(l.places[0].x, |b| b.x0);
                    // The end of a letter that starts before a break has its place after it.
                    let left = if s.name == "split" { left - 20.0 } else { left };
                    let right = l.places.last().unwrap().x;
                    let mut looks = l.styles.iter().map(|r| r.style);
                    let label = l.label.as_ref().map(|b| b.style);
                    let level = |i: u32| {
                        let shift = page.styles[i as usize].shift;
                        (l.baseline + shift - run.y).abs() < 0.05
                    };
                    let inside = run.x > left - 0.1 && run.x <= right + 0.1;
                    inside && (looks.any(level) || label.is_some_and(level))
                };
                let lines = page.pieces.iter();
                let lines = lines.flat_map(|p| p.lines.iter().map(move |l| (p, l)));
                let found: Vec<_> = lines.filter(|(_, l)| on(l)).collect();
                if s.name == "boxes" && run.text == super::lines_odd::NESTED {
                    assert!(found.is_empty(), "{at}");
                    continue;
                }
                assert_eq!(found.len(), 1, "{at}: the number of lines it is on");
                let (piece, l) = found[0];
                // Leaders and labels are drawn, but are no text.
                let leader = run.text.len() > 1 && run.text.chars().all(|c| c == '.');
                let label = l.label.as_ref().is_some_and(|b| run.x < b.x1 - 0.1);
                if leader || label {
                    continue;
                }
                if s.mapped {
                    // What is drawn is not the text, but it starts at a place, or, where one
                    // letter of the text is drawn in several runs, inside that letter. So does
                    // a number the file has no text for: its one place is behind it.
                    let near = l.places.iter().any(|p| (p.x - run.x).abs() < 0.02);
                    let letter = |w: &[CaretPlace]| {
                        w[0].x < run.x && run.x < w[1].x && w[1].offset - w[0].offset == 1
                    };
                    let inside = run.x < l.places[0].x || l.places.windows(2).any(letter);
                    let cut = ["split", "capitals", "mapped"].contains(&s.name);
                    assert!(near || (cut && inside), "{at}: starts at no place");
                    continue;
                }
                let text = text(&d, piece.paragraph);
                let drawn: Vec<char> = run.text.chars().collect();
                let here = l.places.iter().filter(|p| (p.x - run.x).abs() < 0.02);
                let mut same = here.filter(|p| text[p.offset as usize..].starts_with(&drawn));
                let place = same.next();
                let place = place.unwrap_or_else(|| panic!("{at}: no place of this text"));
                let look = l.styles.iter();
                let look = look.filter(|r| (r.start..r.end).contains(&place.offset));
                let look: Vec<_> = look.map(|r| &page.styles[r.style as usize]).collect();
                assert_eq!(look.len(), 1, "{at}: looks");
                let look = (look[0].size, look[0].color);
                assert_eq!(look, (run.size, run.color), "{at}");
            }
        }
    }
}

#[test]
fn an_empty_paragraph_has_one_line_with_one_place() {
    let mark = r#"<w:rPr><w:b/><w:sz w:val="40"/></w:rPr>"#;
    let d = lay(&body([para("", ""), para(mark, "")].concat()));
    let page = &pages(&d)[0];
    assert_eq!(page.pieces.len(), 2);
    for piece in &page.pieces {
        let [l] = &piece.lines[..] else {
            panic!("{piece:?}")
        };
        assert_eq!((l.start, l.end, l.ending), (0, 0, LineEnding::End));
        assert_eq!(offsets(l), [0]);
        assert!((l.places[0].x - piece.rect.x).abs() < 0.01);
        let [look] = l.styles[..] else {
            panic!("{l:?}")
        };
        assert_eq!((look.start, look.end), (0, 0));
    }
    let look = page.pieces[1].lines[0].styles[0].style;
    let style = &page.styles[look as usize];
    assert_eq!(style.size, 20.0);
    assert!(style.font.starts_with("700 20px"), "{}", style.font);
}

#[test]
fn a_line_break_is_the_last_character_of_its_line() {
    let br = "<w:r><w:br/></w:r>";
    let one = para("", &[&r("", "ab"), br, &r("", "c"), br].concat());
    let d = lay(&body([one, para("", br)].concat()));
    let ends = |p: u32| -> Vec<_> {
        let lines = lines_of(&d, p);
        let of = |l: &TextLine| (offsets(l), l.end, l.ending);
        lines.iter().map(of).collect()
    };
    let (brk, end) = (LineEnding::Break, LineEnding::End);
    let want = [
        (vec![0, 1, 2], 3, brk),
        (vec![3, 4], 5, brk),
        (vec![5], 5, end),
    ];
    assert_eq!(ends(0), want);
    assert_eq!(ends(1), [(vec![0], 1, brk), (vec![1], 1, end)]);
}

#[test]
fn a_page_break_inside_a_paragraph_is_no_character() {
    let br = r#"<w:r><w:br w:type="page"/></w:r>"#;
    // Decomposed before the break: a letter and its accents are one character of the text.
    let nfd: String = "Việt ".nfd().collect();
    assert!(nfd.chars().count() > 5);
    let d = lay(&body(para("", &[&r("", &nfd), br, &r("", "Nam")].concat())));
    let lines = lines_of(&d, 0);
    assert_eq!(lines.len(), 2);
    assert_eq!(offsets(&lines[0]), [0, 1, 2, 3, 4, 5]);
    assert_eq!(lines[0].ending, LineEnding::PageBreak);
    assert_eq!(offsets(&lines[1]), [5, 6, 7, 8]);
    assert_eq!(lines[1].ending, LineEnding::End);
}

#[test]
fn a_wrapped_line_keeps_its_spaces_and_shares_its_end_with_the_next() {
    let d = lay(&body(p(None, "", &"từ ngữ ".repeat(60))));
    let lines = lines_of(&d, 0);
    assert!(lines.len() > 3);
    let text = text(&d, 0);
    for w in lines.windows(2) {
        assert_eq!(w[0].ending, LineEnding::Wrap);
        assert_eq!(text[w[0].end as usize - 1], ' ');
        assert_eq!(w[0].places.last().unwrap().offset, w[1].places[0].offset);
    }
}

#[test]
fn a_tall_picture_raises_its_line_and_has_a_place_on_each_side() {
    let d = lay(&named("pictures"));
    let raised = &lines_of(&d, 2)[0];
    let mut pairs = raised.places.windows(2);
    let at = pairs.find(|w| w[0].offset == 6).unwrap();
    assert!(
        (at[1].x - at[0].x - 40.0).abs() < 0.02,
        "the picture's width"
    );
    // The text stands at the bottom, and its own height does not count the picture.
    assert!(raised.baseline - raised.top > 59.0 && raised.ascent < 20.0);
    let alone = &lines_of(&d, 3)[0];
    assert_eq!(offsets(alone), [0, 1]);
    assert!((alone.ascent - 30.0).abs() < 0.01 && alone.descent == 0.0);
    assert_eq!(alone.styles.len(), 1);
    // Beside a floating picture the text starts to its right, below it at the margin.
    let beside = lines_of(&d, 0);
    let (first, last) = (&beside[0], beside.last().unwrap());
    assert!(first.places[0].x > last.places[0].x + 90.0);
}

#[test]
fn a_label_stands_in_front_of_the_first_line_only() {
    let d = lay(&named("lists"));
    let label = |p: u32| {
        let lines = lines_of(&d, p);
        assert!(lines[1..].iter().all(|l| l.label.is_none()));
        let first = lines[0].places[0];
        assert_eq!(first.offset, 0);
        let label = lines[0].label.clone()?;
        assert!(label.x0 < label.x1 && (label.x1 - first.x).abs() < 0.01);
        Some(label.text.trim().to_string())
    };
    let labels: Vec<_> = (0..6).filter_map(label).collect();
    assert_eq!(labels, ["Điều 1.", "1.1.", "1.1.1.", "1.1.2.", "1.2."]);
}

#[test]
fn places_name_the_characters_of_the_text_not_those_shown() {
    let caps = "<w:caps/>";
    let page = |cached: &str| {
        let runs = [r("", "n"), field("PAGE", cached), r("", "z")];
        para("", &runs.concat())
    };
    let nfd: String = "ệt".nfd().collect();
    let d = lay(&body(
        [
            para("", &r(caps, "aßb")),
            page("345"),
            page(""),
            page("7"),
            para("", &[r("", "e"), r("<w:b/>", "\u{323}\u{302}t")].concat()),
            para("", &r(caps, &nfd)),
        ]
        .concat(),
    ));
    let places = |p: u32| offsets(&lines_of(&d, p)[0]);
    // `ASSB`: none between the two letters of the ß.
    assert_eq!(places(0), [0, 1, 2, 3]);
    // Three digits in the file, one shown.
    assert_eq!(places(1), [0, 1, 4, 5]);
    // A shown number that the file has no digits for: the caret stands after it.
    assert_eq!(places(2), [0, 1, 2]);
    assert_eq!(places(3), [0, 1, 2, 3]);
    assert_eq!(places(4), [0, 1, 2]);
    assert_eq!(places(5), [0, 1, 2]);
    // `n`, the shown `1`, `z`: the first place after `n` stands behind the number.
    let l = &lines_of(&d, 2)[0];
    assert!(l.places[1].x - l.places[0].x > 1.5 * (l.places[2].x - l.places[1].x));
}

/// A line has the letters of the file, so its looks say which are drawn as capitals.
#[test]
fn looks_say_which_letters_are_drawn_as_capitals() {
    let (caps, small) = ("<w:caps/>", "<w:smallCaps/>");
    let label = "A B";
    let runs = [r("", "n "), r(caps, "aßS"), r(small, "đ "), r("", label)];
    let mark = "<w:p><w:pPr><w:rPr><w:caps/></w:rPr></w:pPr></w:p>";
    let same = |rp: &str| para("", &r(rp, label));
    let texts = [para("", &runs.concat()), mark.into(), same(""), same(caps)];
    let d = lay(&body(texts.concat()));
    let page = &pages(&d)[0];
    let looks = |p: u32| -> Vec<(u32, u32, bool, bool)> {
        let l = &lines_of(&d, p)[0];
        let look = |s: &StyleRun| {
            let look = &page.styles[s.style as usize];
            (s.start, s.end, look.caps, look.small_caps)
        };
        l.styles.iter().map(look).collect()
    };
    let of_the_first = [
        (0, 2, false, false),
        (2, 5, true, false),
        (5, 7, false, true),
        (7, 10, false, false),
    ];
    assert_eq!(looks(0), of_the_first);
    // Text typed into an empty paragraph, and text that is written in capitals.
    assert_eq!(looks(1), [(0, 0, true, false)]);
    assert_eq!(looks(2), [(0, 3, false, false)]);
    assert_eq!(looks(3), [(0, 3, true, false)]);
    // The place after `ß` stands after both its capitals: the letter is as wide as two `S`.
    let x = |i: usize| lines_of(&d, 0)[0].places[i].x;
    assert!((x(4) - x(3) - 2.0 * (x(5) - x(4))).abs() < 0.02);
}

#[test]
fn spaces_at_the_end_keep_the_look_of_their_run() {
    let u = r#"<w:u w:val="single"/>"#;
    let d = lay(&body(para("", &[r("", "không "), r(u, "gạch ")].concat())));
    let page = &pages(&d)[0];
    let looks = page.pieces[0].lines[0].styles.iter();
    let looks: Vec<_> = looks
        .map(|r| (r.start, r.end, page.styles[r.style as usize].underline))
        .collect();
    assert_eq!(looks, [(0, 6, false), (6, 11, true)]);
}

#[test]
fn a_cached_layout_and_the_first_pages_have_the_same_lines() {
    let s = named("long");
    let full = lay(&s);
    let cache = LayoutCache::default();
    for _ in 0..2 {
        assert!(cache.run(|| lay(&s)).lines == full.lines);
    }
    let first = layout_docx_first(&s.docx, fonts(), &options(&s, true), 2);
    let first = first.unwrap().expect("a document without a page count");
    assert!(!first.complete && first.doc.pages.len() == 2);
    assert!(first.doc.lines[..] == full.lines[..2]);
}

/// The room the lines take, in numbers (`--ignored --nocapture`).
#[test]
#[ignore = "prints sizes"]
fn sizes() {
    let long = Sample {
        name: "perf",
        docx: super::perf_doc::perf_docx(),
        markup: false,
        mapped: false,
    };
    for s in lines_docs::all().iter().chain([&long]) {
        let d = lay(s);
        let of = |f: &dyn Fn(usize) -> usize| -> (usize, usize) {
            let all: Vec<_> = (0..d.pages.len()).map(f).collect();
            let most = all.iter().copied().max().unwrap();
            (all.iter().sum::<usize>() / all.len(), most)
        };
        let lines = of(&|i| d.lines[i].encoded().unwrap().as_bytes().len());
        let page = of(&|i| encode(&d.pages[i].list).len());
        let places = of(&|i| {
            let l = d.lines[i].encoded().unwrap().decode().unwrap();
            let lines = l.pieces.iter().flat_map(|p| &p.lines);
            lines.map(|l| l.places.len()).sum()
        });
        println!(
            "{:16} {:4} pages; mean, most: lines {lines:?} B, page {page:?} B, places {places:?}",
            s.name,
            d.pages.len()
        );
    }
}
