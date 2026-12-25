//! One thing of a document changes, and the pages it reaches are not taken for the ones before.

use super::fixture::{anchor, field, note, note_ref, p, position, r, tc, txbx_graphic, Fx, A4};
use super::fonts;
use super::lines_docs::{body, para};
use crate::docx_layout::{layout_docx, LayoutCache, LayoutOptions, PagedDocument, RecordedLines};
use crate::text::FontLibrary;

fn lay(fx: &Fx, cache: &LayoutCache) -> PagedDocument {
    let options = LayoutOptions {
        lines: true,
        ..LayoutOptions::default()
    };
    cache
        .run(|| layout_docx(&fx.build(), fonts(), &options))
        .unwrap()
}

/// Lays out both with the paragraphs kept. Page `at` is another one, and every page taken for the
/// one before has the lines of a new layout.
fn seen(what: &str, before: &Fx, after: &Fx, at: usize) {
    let cache = LayoutCache::new();
    let (old, new) = (lay(before, &cache), lay(after, &cache));
    let whole = lay(after, &LayoutCache::new());
    assert_eq!(new.pages.len(), whole.pages.len(), "{what}");
    for (i, (a, b)) in old.lines.iter().zip(&new.lines).enumerate() {
        assert!(b.encoded() == whole.lines[i].encoded(), "{what}: page {i}");
        let same = a.same_source(b);
        assert!(!same || a.encoded() == b.encoded(), "{what}: page {i}");
        assert!(i != at || !same, "{what}: page {i} is another one");
        assert!(i != at || a.encoded() != b.encoded(), "{what}: no change");
    }
}

fn next_page(text: &str) -> String {
    p(None, "<w:pageBreakBefore/>", text)
}

#[test]
fn a_paragraph_added_before_moves_the_numbers() {
    let last = next_page("Trang sau");
    let one = body([p(None, "", "Một"), last.clone()].concat());
    let two = body([p(None, "", "Một"), p(None, "", "Hai"), last].concat());
    seen("paragraph numbers", &one, &two, 1);
}

#[test]
fn what_stands_before_moves_the_rest() {
    let page = |space: u32| {
        let first = format!(r#"<w:spacing w:before="{space}"/>"#);
        body(
            [
                p(None, "", "Đầu"),
                p(None, &first, "Một"),
                p(None, "", "Hai"),
            ]
            .concat(),
        )
    };
    seen("places on the page", &page(100), &page(400), 0);
}

#[test]
fn a_field_with_another_text_in_the_file() {
    let page = |cached: &str| body(para("", &[field("PAGE", cached), r("", "x")].concat()));
    seen(
        "a field's text in the file",
        &page("345"),
        &page("34567"),
        0,
    );
}

#[test]
fn a_page_number_that_moved_on() {
    // Of two digits: the letter after it stands elsewhere.
    let page = |start: u32| Fx {
        sect: format!(r#"{A4}<w:pgNumType w:start="{start}"/>"#),
        ..body(para(
            "",
            &[r("", "Trang "), field("PAGE", "1"), r("", " x")].concat(),
        ))
    };
    seen("the page's number", &page(1), &page(12), 0);
}

#[test]
fn a_note_added_before_moves_the_note_numbers() {
    let with = |first: &str| Fx {
        footnotes: [
            note("footnote", 1, &["Chú một"]),
            note("footnote", 2, &["Chú hai"]),
        ]
        .concat(),
        ..body(
            [
                para("", &[r("", "Một"), first.into()].concat()),
                para(
                    "<w:pageBreakBefore/>",
                    &[r("", "Hai"), note_ref("footnote", 2)].concat(),
                ),
            ]
            .concat(),
        )
    };
    seen(
        "note numbers",
        &with(""),
        &with(&note_ref("footnote", 1)),
        1,
    );
}

/// The second paragraph's text, place and look stay; the number of its look on the page does not.
#[test]
fn a_look_that_is_counted_anew_on_the_page() {
    let blue = r#"<w:color w:val="0000FF"/>"#;
    let page = |rpr: &str| {
        let second = para("", &r(blue, "Hai"));
        body([para("", &r(rpr, "Một")), second].concat())
    };
    seen("the looks of a page", &page(""), &page(blue), 0);
}

/// The mark of an empty paragraph draws nothing and says how typed text looks.
#[test]
fn the_look_of_an_empty_paragraph() {
    let page = |color: &str| {
        let mark = format!(r#"<w:rPr><w:color w:val="{color}"/></w:rPr>"#);
        body([p(None, "", "Một"), para(&mark, "")].concat())
    };
    seen("an empty paragraph", &page("FF0000"), &page("0000FF"), 0);
}

#[test]
fn a_text_box_that_cuts_elsewhere() {
    let page = |h: f32| {
        let text = txbx_graphic(&p(None, "", "Trong hộp"));
        let at = position("page", 100.0, "page", 100.0) + "<wp:wrapNone/>";
        body(para(
            "",
            &[r("", "Một"), anchor(&at, 150.0, h, &text)].concat(),
        ))
    };
    seen("the box of a text box", &page(60.0), &page(90.0), 0);
}

#[test]
fn a_header_is_not_the_body() {
    let page = |header: &str| Fx {
        headers: vec![p(None, "", header)],
        sect: format!(r#"<w:headerReference w:type="default" r:id="rIdH1"/>{A4}"#),
        ..body(p(None, "", "Một"))
    };
    seen("a header", &page("Đầu"), &page("Đầu trang"), 0);
}

/// Lays out the versions one after another with the paragraphs kept, each older one released as a
/// session does. Every page has the lines of a new layout, and so has every page taken for the one
/// before; between two versions some page changed when `changes`.
fn versions(what: &str, versions: &[Fx], changes: bool) {
    let cache = LayoutCache::new();
    let mut before: Option<(Vec<RecordedLines>, PagedDocument)> = None;
    for (n, fx) in versions.iter().enumerate() {
        let new = lay(fx, &cache);
        let whole = lay(fx, &LayoutCache::new());
        assert_eq!(new.lines.len(), whole.lines.len(), "{what} {n}");
        for (i, l) in new.lines.iter().enumerate() {
            let right = whole.lines[i].encoded();
            assert!(l.encoded() == right, "{what} {n}: page {i}");
        }
        if let Some((released, old)) = &before {
            for (i, (a, b)) in released.iter().zip(&new.lines).enumerate() {
                let right = !a.same_source(b) || old.lines[i].encoded() == b.encoded();
                assert!(right, "{what} {n}: page {i} is taken for another");
            }
            assert!(!changes || old.lines != new.lines, "{what} {n}: no change");
        }
        // The lines of a new layout to compare with: they keep no paragraph of `cache`.
        let mut released = new.lines;
        released.iter_mut().for_each(RecordedLines::release);
        before = Some((released, whole));
    }
}

/// No paragraph is added: only the number on the second page goes from 9 to 10, and back.
#[test]
fn a_list_number_on_a_later_page() {
    let list = r#"<w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="9"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>"#;
    let item = r#"<w:numPr><w:ilvl w:val="0"/><w:numId w:val="1"/></w:numPr>"#;
    let doc = |first: &str| {
        let second = format!("<w:pageBreakBefore/>{item}");
        Fx {
            numbering: list.into(),
            ..body([p(None, first, "Một"), p(None, &second, "Hai")].concat())
        }
    };
    versions("a list", &[doc(""), doc(item), doc("")], true);
}

/// 9 pages become 10 at the end: every page that shows the count changes, in the text and in the
/// footer.
#[test]
fn the_page_count() {
    let doc = |pages: usize, in_body: bool| {
        let count = [
            field("PAGE", "1"),
            r("", " / "),
            field("NUMPAGES", "9"),
            r("", " trang"),
        ]
        .concat();
        let first = match in_body {
            true => para("", &count),
            false => p(None, "", "Một"),
        };
        let rest: String = (1..pages)
            .map(|i| next_page(&format!("Trang {i}")))
            .collect();
        Fx {
            footers: vec![para("", &count)],
            sect: format!(r#"<w:footerReference w:type="default" r:id="rIdF1"/>{A4}"#),
            ..body(first + &rest)
        }
    };
    for in_body in [false, true] {
        let docs = [9, 10, 9].map(|pages| doc(pages, in_body));
        versions("the page count", &docs, true);
    }
}

/// Which header a page has: that of the first page, of even pages or of all, with one text too.
#[test]
fn headers_of_the_first_and_even_pages() {
    let doc = |title: bool, even: bool, texts: [&str; 3]| {
        let refer =
            |kind: &str, n: u32| format!(r#"<w:headerReference w:type="{kind}" r:id="rIdH{n}"/>"#);
        let title = if title { "<w:titlePg/>" } else { "" };
        let settings = if even { "<w:evenAndOddHeaders/>" } else { "" };
        Fx {
            headers: texts.iter().map(|t| p(None, "", t)).collect(),
            settings: settings.into(),
            sect: refer("default", 1) + &refer("first", 2) + &refer("even", 3) + A4 + title,
            ..body([p(None, "", "Một"), next_page("Hai"), next_page("Ba")].concat())
        }
    };
    for (texts, changes) in [
        (["Mọi", "Đầu", "Chẵn"], true),
        (["Cùng", "Cùng", "Cùng"], false),
    ] {
        let kinds = [
            (false, false),
            (true, false),
            (true, true),
            (false, true),
            (false, false),
        ];
        let docs = kinds.map(|(title, even)| doc(title, even, texts));
        versions("headers", &docs, changes);
    }
}

/// Lines added before it take the mark of a note, and the note with it, to the next page.
#[test]
fn a_note_that_goes_to_another_page() {
    let doc = |lines: usize| {
        let fill: String = (0..lines)
            .map(|i| p(None, "", &format!("Dòng {i}")))
            .collect();
        let marked = para("", &[r("", "Có chú"), note_ref("footnote", 1)].concat());
        Fx {
            footnotes: note("footnote", 1, &["Chú thích dài", "đoạn hai"]),
            ..body([fill, marked, p(None, "", "Sau")].concat())
        }
    };
    let pages = |lines: usize| lay(&doc(lines), &LayoutCache::new()).pages.len();
    assert_eq!((pages(20), pages(44)), (1, 2), "the note goes over");
    let docs: Vec<Fx> = (20..45).chain((20..44).rev()).map(doc).collect();
    versions("a note", &docs, true);
}

/// Rows that go over pages, with a header row that is repeated on each.
#[test]
fn a_table_over_pages() {
    let doc = |words: usize, rows: usize| {
        let row = |i: usize| {
            let text = "hai ba ".repeat(if i == 1 { words } else { 60 });
            let first = tc("", &[&format!("Dòng {i}")]);
            format!("<w:tr>{first}{}</w:tr>", tc("", &[&text]))
        };
        let head = format!(
            "<w:tr><w:trPr><w:tblHeader/></w:trPr>{}{}</w:tr>",
            tc("", &["Mục"]),
            tc("", &["Nội dung"])
        );
        let grid = r#"<w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="4000"/></w:tblGrid>"#;
        let rows: String = (0..rows).map(row).collect();
        let after = p(None, "", "Sau bảng");
        body(format!("<w:tbl>{grid}{head}{rows}</w:tbl>{after}"))
    };
    assert!(lay(&doc(60, 12), &LayoutCache::new()).pages.len() > 1);
    let sizes = [(60, 12), (75, 12), (400, 12), (60, 12), (60, 13), (60, 12)];
    let docs = sizes.map(|(words, rows)| doc(words, rows));
    versions("a table", &docs, true);
}

/// Text that is a tracked insertion, then a deletion, then plain. The changes are not shown.
#[test]
fn tracked_text() {
    let doc = |inner: &str| {
        let text = para("", &[inner, &r("", " còn lại")].concat());
        body([text, next_page("Sau")].concat())
    };
    let who = r#"w:id="7" w:author="A" w:date="2026-01-01T00:00:00Z""#;
    let ins = format!("<w:ins {who}>{}</w:ins>", r("", "Chèn"));
    let gone = r("", "Xoá")
        .replace("<w:t ", "<w:delText ")
        .replace("</w:t>", "</w:delText>");
    let del = format!("<w:del {who}>{gone}</w:del>");
    let plain = r("", "Gốc");
    let docs = [&plain, &ins, &del, &plain].map(|inner| doc(inner));
    versions("tracked text", &docs, true);
}

/// The same text in another font, laid out with the paragraphs kept: none is taken over.
#[test]
fn a_font_that_comes_later() {
    let docx = body(p(None, "", "Chữ")).build();
    let options = LayoutOptions {
        lines: true,
        ..LayoutOptions::default()
    };
    let cache = LayoutCache::new();
    let mut library = FontLibrary::bundled();
    let lay = |fonts: &FontLibrary| cache.run(|| layout_docx(&docx, fonts, &options)).unwrap();
    let old = lay(&library);
    library.set_metric_alias("Calibri", "Fira Mono");
    let new = lay(&library);
    let whole = layout_docx(&docx, &library, &options).unwrap();
    assert!(!old.lines[0].same_source(&new.lines[0]));
    assert!(old.lines[0].encoded() != new.lines[0].encoded());
    assert!(new.lines[0].encoded() == whole.lines[0].encoded());
}
