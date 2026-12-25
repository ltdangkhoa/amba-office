//! The offsets of the text lines and of everything beside them (fragments, pictures, breaks,
//! tracked changes, comments) are the ones an edit counts, in text that is not shown as the file
//! has it.

use unicode_normalization::UnicodeNormalization;

use super::fixture::{anchor, field, p, position, r, txbx_graphic, Fx};
use super::lines_docs::{self, body, note_in_a_frame, sample, PAGE_BREAK, PROSE};
use super::lines_odd::joined;
use super::{fonts, runs};
use crate::display::Rect;
use crate::docx_layout::drawing::FloatContent;
use crate::docx_layout::lines::map_texts;
use crate::docx_layout::read::{self, Block, Inline};
use crate::docx_layout::{
    layout_docx, open_package, LayoutOptions, LineEnding, PageLines, PagedDocument, TextLine,
    TextPiece, STORY_BASE,
};

const CAPS: &str = "<w:caps/>";
const WHO: &str = r#"w:author="A" w:date="2026-01-01T00:00:00Z""#;

fn lay(docx: &[u8], markup: bool) -> PagedDocument {
    let options = LayoutOptions {
        markup,
        lines: true,
        ..LayoutOptions::default()
    };
    layout_docx(docx, fonts(), &options).unwrap()
}

fn lay_body(paragraphs: &[String]) -> PagedDocument {
    lay(&body(paragraphs.concat()).build(), false)
}

fn pages(d: &PagedDocument) -> Vec<PageLines> {
    d.lines
        .iter()
        .map(|l| l.encoded().unwrap().decode().unwrap())
        .collect()
}

fn pieces(d: &PagedDocument, paragraph: u32) -> Vec<TextPiece> {
    let all = pages(d).into_iter().flat_map(|p| p.pieces);
    all.filter(|p| p.paragraph == paragraph).collect()
}

fn lines(d: &PagedDocument, paragraph: u32) -> Vec<TextLine> {
    let all = pieces(d, paragraph).into_iter();
    all.flat_map(|p| p.lines).collect()
}

/// The offsets of the places of each line.
fn places(d: &PagedDocument, paragraph: u32) -> Vec<Vec<u32>> {
    let of = |l: &TextLine| l.places.iter().map(|p| p.offset).collect();
    lines(d, paragraph).iter().map(of).collect()
}

fn text(d: &PagedDocument, paragraph: u32) -> Vec<char> {
    d.texts[paragraph as usize].nfc().collect()
}

#[test]
fn a_letter_before_a_break_takes_the_accent_after_it() {
    let d = lay_body(&[
        joined(&[&r("", "Ve"), PAGE_BREAK, &r("", "\u{301}x")]),
        joined(&[&r("", "Ve"), PAGE_BREAK, &r("", "\u{301}")]),
        joined(&[&r("", "a"), PAGE_BREAK, PAGE_BREAK, &r("", "\u{323}b")]),
    ]);
    assert_eq!(text(&d, 0), ['V', 'é', 'x']);
    assert_eq!(places(&d, 0), [vec![0, 1, 2], vec![2, 3]]);
    assert_eq!(places(&d, 1), [vec![0, 1, 2], vec![2]]);
    assert_eq!(places(&d, 2), [vec![0, 1], vec![1], vec![1, 2]]);
    // The place before `x` is right of the accent the page draws first.
    let second = &lines(&d, 0)[1];
    let next = second.places[1].x - second.places[0].x;
    assert!(second.places[0].x >= 0.0 && next > 1.0);
    assert_eq!(d.breaks[..2], [(0, 2), (1, 2)]);
    assert_eq!(d.text_breaks, [(0, 2), (1, 2), (2, 1), (2, 1)]);
}

#[test]
fn a_syllable_cut_by_runs_or_a_break_is_one_character() {
    let d = lay_body(&[
        joined(&[&r("", "\u{1100}\u{1161}"), &r("<w:b/>", "\u{11A8}x")]),
        joined(&[&r("", "\u{1100}"), PAGE_BREAK, &r("", "\u{1161}\u{11A8}x")]),
    ]);
    assert_eq!(text(&d, 0), ['\u{AC01}', 'x']);
    assert_eq!(places(&d, 0), [[0, 1, 2]]);
    assert_eq!(places(&d, 1), [[0, 1], [1, 2]]);
}

#[test]
fn an_accent_no_letter_is_composed_with_has_no_place_before_it() {
    let d = lay_body(&[joined(&[&r("", "q"), &r("<w:b/>", "\u{302}bc")])]);
    assert_eq!(text(&d, 0).len(), 4);
    assert_eq!(places(&d, 0), [[0, 2, 3, 4]]);
}

#[test]
fn a_letter_with_fewer_capitals_loses_only_its_own_places() {
    let d = lay_body(&[
        joined(&[&r(CAPS, "ai\u{307}b"), &r("", "c")]),
        joined(&[&r(CAPS, "aßi\u{307}ŉb")]),
    ]);
    // `AİBC`: one capital for the two characters after `a`.
    assert_eq!(places(&d, 0), [[0, 1, 3, 4, 5]]);
    // `ASSİʼNB`.
    assert_eq!(places(&d, 1), [[0, 1, 2, 4, 5, 6]]);
}

#[test]
fn breaks_count_like_the_lines_around_them() {
    let nfd: String = "Việt ".nfd().collect();
    let d = lay_body(&[
        joined(&[&r("", &nfd), PAGE_BREAK, &r("", "Nam")]),
        joined(&[&r("", "a "), &field("PAGE", "345"), PAGE_BREAK, &r("", "b")]),
        joined(&[&r(CAPS, "straße"), PAGE_BREAK, &r("", "b")]),
    ]);
    assert_eq!(d.text_breaks, [(0, 5), (1, 5), (2, 6)]);
    assert_eq!(d.breaks[0], (0, 7), "the old number stays");
    // Everywhere: a line ends at each break, or the paragraph starts with it.
    for s in lines_docs::all() {
        let d = lay(&s.docx, s.markup);
        assert_eq!(d.text_breaks.len(), d.breaks.len(), "{}", s.name);
        for &(paragraph, at) in &d.text_breaks {
            let lines = lines(&d, paragraph);
            let ends = |l: &TextLine| l.ending == LineEnding::PageBreak && l.end == at;
            assert!(lines.iter().any(ends), "{} {paragraph} {at}", s.name);
        }
    }
}

#[test]
fn a_fragment_after_a_field_and_capitals_names_its_text() {
    let nfd: String = PROSE.nfd().collect();
    let text_run = r(CAPS, &nfd.repeat(30));
    let page = field("PAGE", "1000");
    let d = lay_body(&[joined(&[&text_run, &page, &r(CAPS, "straße "), &text_run])]);
    assert!(d.fragments.len() > 1, "over two pages");
    let mut at = 0;
    for f in &d.fragments {
        let (start, end) = f.text_range.unwrap();
        assert_eq!(start, at);
        at = end;
    }
    assert_eq!(at as usize, text(&d, 0).len());
    let last = d.fragments.last().unwrap();
    assert_ne!(last.end, at, "the old number counts what is shown");
}

#[test]
fn tracked_changes_and_comments_count_like_the_lines() {
    let nfd: String = "tiếng".nfd().collect();
    let mark = |kind: &str, id: u32| format!(r#"<w:commentRange{kind} w:id="{id}"/>"#);
    let change = format!(r#"<w:ins w:id="7" {WHO}>{}</w:ins>"#, r("", "mới"));
    let accent = format!(r#"<w:ins w:id="8" {WHO}>{}</w:ins>"#, r("", "\u{301}x"));
    let fx = Fx {
        footnotes: super::fixture::note("footnote", 1, &["Chú thích"]),
        ..body(
            [
                joined(&[
                    &r("", &nfd),
                    &super::fixture::note_ref("footnote", 1),
                    &r("", " "),
                    &change,
                    &r("", " sau"),
                ]),
                joined(&[&r("", "Ve"), &accent, &r("", " sau")]),
            ]
            .concat(),
        )
    };
    let d = lay(&fx.build(), false);
    let ranges: Vec<_> = d.revisions.iter().map(|r| r.text_range.unwrap()).collect();
    // `tiếng1 mới sau`: the note's number is a character, the letters are composed.
    assert_eq!(text(&d, 0)[7..10], ['m', 'ớ', 'i']);
    assert_eq!(ranges[0], (7, 10));
    // An accent alone was inserted: the whole letter.
    assert_eq!(ranges[1], (1, 3));

    // Comments: their marks count so too, over two paragraphs.
    let commented = [
        joined(&[
            &r("", &nfd),
            &mark("Start", 1),
            &r("", " b"),
            &mark("End", 1),
            &mark("Start", 2),
            &r("", "c"),
        ]),
        joined(&[&r("", "e"), &mark("End", 2), &r("", "\u{301}x")]),
    ];
    let docx = with_comments(&body(commented.concat()).build(), &[1, 2]);
    let d = lay(&docx, false);
    let of = |i: usize| (d.comments[i].text_start, d.comments[i].text_end);
    assert_eq!(d.comments[0].start, Some((0, 7)), "the old number stays");
    assert_eq!(of(0), (Some((0, 5)), Some((0, 7))));
    assert_eq!(of(1), (Some((0, 7)), Some((1, 1))));
}

#[test]
fn a_note_number_has_places_only_before_and_after_it() {
    let named = |name: &str| {
        let s = lines_docs::all().into_iter().find(|s| s.name == name);
        lay(&s.unwrap().docx, false)
    };
    let check = |d: &PagedDocument, numbers: &[&str]| {
        let shown: String = text(d, 0).iter().collect();
        let mut inside = Vec::new();
        for n in numbers {
            let at = shown.find(n).unwrap_or_else(|| panic!("{n} in {shown}"));
            let at = shown[..at].chars().count() as u32;
            inside.extend(at + 1..at + n.len() as u32);
        }
        let end = shown.chars().count() as u32;
        let want: Vec<u32> = (0..=end).filter(|o| !inside.contains(o)).collect();
        assert_eq!(places(d, 0), [want], "{shown}");
        assert!(!lines(d, 0)[0].gaps, "nothing is right to left");
    };
    check(&named("notes-12"), &["12", "viii"]);
    check(&named("notes-100"), &["99", "100", "xviii"]);
    // The number a note starts with.
    let d = named("notes-100");
    let own = d.stories.iter().position(|s| s.text.starts_with("100"));
    let own = STORY_BASE + own.expect("the note's own number") as u32;
    assert_eq!(places(&d, own)[0][..3], [0, 3, 4]);
}

#[test]
fn a_note_in_a_frame_counts_in_every_number() {
    let change = format!(r#"<w:ins w:id="7" {WHO}>{}</w:ins>"#, r("", "def"));
    let d = lay(&note_in_a_frame(&change).build(), false);
    assert_eq!(d.texts[0], "abc1def");
    assert_eq!(places(&d, 0), [[0, 1, 2, 3, 4, 5, 6, 7]]);
    let framed = d.fragments.iter().find(|f| f.paragraph == 0).unwrap();
    assert_eq!(framed.text_range, Some((0, 7)));
    assert_eq!(d.revisions[0].text_range, Some((4, 7)));
}

/// The paragraphs of `blocks` that are prepared for lines, and all of them.
fn prepared(blocks: &[Block]) -> (usize, usize) {
    let mut sum = (0, 0);
    let mut add = |(asked, all): (usize, usize)| sum = (sum.0 + asked, sum.1 + all);
    for b in blocks {
        match b {
            Block::Para(p) => {
                add((usize::from(p.text_map.asked()), 1));
                for i in &p.inlines {
                    let Inline::Float(f) = i else { continue };
                    if let FloatContent::TextBox(inner, _) = &f.content {
                        add(prepared(inner));
                    }
                }
            }
            Block::Table(t) => {
                for c in t.rows.iter().flat_map(|r| &r.cells) {
                    add(prepared(&c.blocks));
                }
            }
        }
    }
    sum
}

/// Reading a document composes no text; for the lines every paragraph a page draws is prepared.
#[test]
fn the_texts_are_composed_only_for_lines() {
    for name in ["stories", "boxes", "tables", "notes-12"] {
        let s = lines_docs::all().into_iter().find(|s| s.name == name);
        let limits = crate::zip_limits::Limits::default();
        let (mut parts, main) = open_package(&s.unwrap().docx, &limits).unwrap();
        let mut model = read::read(&mut parts, &main, false, fonts()).unwrap();
        let counts = |model: &read::DocModel| {
            let notes = model.notes.iter().map(|n| &n.blocks);
            let others = model.stories.values().chain(notes);
            let all = others.map(|b| prepared(b));
            all.fold(prepared(&model.body), |a, b| (a.0 + b.0, a.1 + b.1))
        };
        let (asked, all) = counts(&model);
        assert!(asked == 0 && all > 0, "{name}");
        map_texts(&mut model);
        assert_eq!(counts(&model), (all, all), "{name}");
    }
}

/// `docx` with a comments part that has these comments.
fn with_comments(docx: &[u8], ids: &[u32]) -> Vec<u8> {
    use std::io::{Read, Write};
    let one = |id: &u32| {
        let text = p(None, "", "Góp ý");
        format!(r#"<w:comment w:id="{id}" {WHO} w:initials="A">{text}</w:comment>"#)
    };
    let all: String = ids.iter().map(one).collect();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(docx)).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).unwrap();
        let name = file.name().unwrap().to_string();
        let mut content = Vec::new();
        file.read_to_end(&mut content).unwrap();
        // Pictures stay as they are.
        let Ok(content) = String::from_utf8(content.clone()) else {
            out.start_file(name, options).unwrap();
            out.write_all(&content).unwrap();
            continue;
        };
        let content = match name.as_str() {
            "[Content_Types].xml" => content.replace("</Types>", r#"<Override PartName="/word/comments.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml"/></Types>"#),
            "word/_rels/document.xml.rels" => content.replace("</Relationships>", r#"<Relationship Id="rIdC" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments" Target="comments.xml"/></Relationships>"#),
            _ => content,
        };
        out.start_file(name, options).unwrap();
        out.write_all(content.as_bytes()).unwrap();
    }
    out.start_file("word/comments.xml", options).unwrap();
    let w = super::fixture::W;
    out.write_all(format!("<w:comments {w}>{all}</w:comments>").as_bytes())
        .unwrap();
    out.finish().unwrap().into_inner()
}

/// With the bundled fonts: which words are drawn alone depends on the face that has their letters.
#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn text_written_right_to_left_has_places_at_its_ends_only() {
    let d = lay_body(&[
        p(None, "", "a שלום עולם 12 b"),
        p(None, "", "שלום"),
        p(None, "", &"שלום עולם ".repeat(40)),
        p(None, "", "chỉ chữ thường 12"),
    ]);
    let first = &lines(&d, 0)[0];
    assert!(first.gaps);
    // The space between the two words is of another font: each word is drawn, and turned, alone.
    assert_eq!(places(&d, 0), [[0, 1, 2, 6, 7, 11, 12, 13, 14, 15, 16]]);
    let drawn = runs(&d.pages[0].list);
    for word in ["שלום", "עולם"] {
        assert!(drawn.iter().any(|run| run.text == word), "{word}");
    }
    assert_eq!(places(&d, 1), [[0, 4]]);
    // Each line can be typed at both ends, and the lines join.
    let long = lines(&d, 2);
    assert!(long.len() > 1);
    for l in &long {
        assert!(l.gaps && l.places[0].offset == l.start);
        assert_eq!(l.places.last().unwrap().offset, l.end);
    }
    assert!(lines(&d, 3).iter().all(|l| !l.gaps));
}

/// In a font that has the letters and the signs all is drawn as one, and the viewer turns the
/// signs that belong to the text with it.
#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn signs_turned_with_right_to_left_text_have_no_place_before_them() {
    let one = |text: &str| {
        let font = r#"<w:rFonts w:ascii="Arial" w:hAnsi="Arial"/>"#;
        let d = lay_body(&[joined(&[&r(font, text)])]);
        let drawn = runs(&d.pages[0].list);
        assert_eq!(drawn.len(), 1, "{text} is one run");
        assert_eq!(drawn[0].text, text);
        assert!(lines(&d, 0)[0].gaps, "{text}");
        places(&d, 0).remove(0)
    };
    assert_eq!(one("a שלום (עולם) 5% b"), [0, 1, 2, 16, 17, 18]);
    assert_eq!(one("שלום (עולם)"), [0, 11]);
    assert_eq!(one("שלום 5%"), [0, 7]);
    assert_eq!(one("שלום 5₪."), [0, 7, 8]);
    // Opened before the letters, the bracket stands where it is written.
    assert_eq!(one("(שלום)"), [0, 1, 5, 6]);
}

#[test]
fn the_ends_of_right_to_left_text_are_those_of_the_run_a_page_draws() {
    let d = lay_body(&[p(None, "", "שלום")]);
    let drawn = runs(&d.pages[0].list);
    let l = &lines(&d, 0)[0];
    assert_eq!(drawn.len(), 1);
    assert_eq!(drawn[0].text, "שלום", "one run, which the viewer turns");
    assert!((drawn[0].x - l.places[0].x).abs() < 0.02);
    assert!(l.places[1].x > l.places[0].x + 5.0);
}

#[test]
fn characters_outside_the_first_plane_count_once() {
    let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
    let d = lay_body(&[joined(&[&r("", &format!("a😀b{family}c𝒳"))])]);
    assert_eq!(places(&d, 0), [[0, 1, 2, 3, 8, 9, 10]]);
}

#[test]
fn text_in_a_box_says_where_the_box_ends() {
    let name = "boxes";
    let s = lines_docs::all().into_iter().find(|s| s.name == name);
    let d = lay(&s.unwrap().docx, false);
    let story = |p: &TextPiece| p.paragraph >= STORY_BASE;
    let all: Vec<_> = pages(&d).into_iter().flat_map(|p| p.pieces).collect();
    assert!(all.iter().all(|p| story(p) == p.clip.is_some()), "{all:?}");
    let low = all.iter().filter(|p| story(p)).find(|p| {
        let clip = p.clip.unwrap();
        p.lines.last().unwrap().bottom > clip.bottom() + 1.0
    });
    let low = low.expect("a box lower than its text");
    assert!(low.lines[0].top >= low.clip.unwrap().y);
}

/// The text of a box in a box is drawn, but no edit names it.
#[test]
fn a_box_in_a_box_has_no_lines() {
    let boxed = |w: f32, h: f32, inner: &str| {
        let at = position("margin", 100.0, "margin", 30.0);
        anchor(&format!("{at}<wp:wrapNone/>"), w, h, &txbx_graphic(inner))
    };
    let inner = boxed(200.0, 90.0, &p(None, "", "Trong"));
    let outer = boxed(150.0, 60.0, &joined(&[&inner, &r("", "Ngoài")]));
    let d = lay_body(&[joined(&[&outer])]);
    let clips: Vec<Rect> = pages(&d)[0].pieces.iter().filter_map(|p| p.clip).collect();
    assert_eq!(clips.len(), 1, "only the outer one");
    assert!((clips[0].w - 150.0).abs() < 0.1 && (clips[0].h - 60.0).abs() < 0.1);
}

/// Many tabs with underlined spaces at the ends: the looks are read once for each run.
#[test]
fn a_line_break_after_every_tab_keeps_the_looks() {
    let u = r#"<w:u w:val="single"/>"#;
    let runs: String = (0..400)
        .map(|_| r(u, "\t ") + "<w:r><w:br/></w:r>")
        .collect();
    let d = lay(&sample("tabs", body(joined(&[&runs]))).docx, false);
    let page = &pages(&d)[0];
    let looks = page.pieces[0].lines.iter().flat_map(|l| &l.styles);
    assert!(looks.count() >= page.pieces[0].lines.len());
    let first = &page.pieces[0].lines[0].styles[0];
    assert!(page.styles[first.style as usize].underline);
}
