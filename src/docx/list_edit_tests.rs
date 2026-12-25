//! Text edits inside list items keep the list (W-list-fix): typing, deleting, Enter, joins
//! and formatting leave every paragraph's list label and number as Word shows them. Each edit
//! is checked against a fresh layout of the file as it should be: the same labels, and the
//! items after it numbered on.

use std::io::{Read, Write};
use std::sync::OnceLock;

use super::owner_format::{format_span, FormatChange, Span};
use super::owner_list::{list_edit, ListAction};
use super::para_delete::delete_range;
use super::para_edit::edit_paragraph_text;
use super::para_split::{merge_paragraphs, split_paragraph};
use super::test_support::mini;
use crate::docx_layout::{layout_docx, LayoutOptions};
use crate::text::FontLibrary;

const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;

fn lvl(i: u32, fmt: &str, text: &str) -> String {
    format!(
        r#"<w:lvl w:ilvl="{i}"><w:start w:val="1"/><w:numFmt w:val="{fmt}"/><w:lvlText w:val="{text}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="{}" w:hanging="360"/></w:pPr></w:lvl>"#,
        720 * (i + 1)
    )
}

/// Bullets (numId 5), multi-level decimal (6), a start override at 5 (7) and a restart at 1
/// (8) of the same definition, and a `ListNumber` style that numbers with list 6.
fn numbering() -> String {
    let bullets = lvl(0, "bullet", "•") + &lvl(1, "bullet", "o") + &lvl(2, "bullet", "▪");
    let decimal =
        lvl(0, "decimal", "%1.") + &lvl(1, "decimal", "%1.%2.") + &lvl(2, "decimal", "%1.%2.%3.");
    let over = |id: u32, start: u32| {
        format!(
            r#"<w:num w:numId="{id}"><w:abstractNumId w:val="11"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="{start}"/></w:lvlOverride></w:num>"#
        )
    };
    format!(
        r#"<w:numbering {W}><w:abstractNum w:abstractNumId="10">{bullets}</w:abstractNum><w:abstractNum w:abstractNumId="11">{decimal}</w:abstractNum><w:num w:numId="5"><w:abstractNumId w:val="10"/></w:num><w:num w:numId="6"><w:abstractNumId w:val="11"/></w:num>{}{}</w:numbering>"#,
        over(7, 5),
        over(8, 1)
    )
}

const LIST_NUMBER: &str = r#"<w:style w:type="paragraph" w:styleId="ListNumber"><w:name w:val="List Number"/><w:basedOn w:val="Normal"/><w:pPr><w:numPr><w:numId w:val="6"/></w:numPr></w:pPr></w:style><w:style w:type="paragraph" w:styleId="ListNumber2"><w:name w:val="List Number 2"/><w:basedOn w:val="Normal"/><w:pPr><w:numPr><w:ilvl w:val="1"/><w:numId w:val="6"/></w:numPr></w:pPr></w:style>"#;

/// `mini(body)` with [`numbering`] and the styles `ListNumber` and `ListNumber2` (level 1 of the same list).
pub(super) fn doc(body: &str) -> Vec<u8> {
    let src = mini(body);
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(src)).unwrap();
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut out = zip::ZipWriter::new(&mut buf);
    let o = zip::write::SimpleFileOptions::default().last_modified_time(zip::DateTime::default());
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let name = f.name().unwrap().to_string();
        let mut s = String::new();
        f.read_to_string(&mut s).unwrap();
        if name == "word/numbering.xml" {
            s = numbering();
        } else if name == "word/styles.xml" {
            s = s.replace("</w:styles>", &format!("{LIST_NUMBER}</w:styles>"));
        }
        out.start_file(name, o).unwrap();
        out.write_all(s.as_bytes()).unwrap();
    }
    out.finish().unwrap();
    buf.into_inner()
}

pub(super) fn item(num: u32, ilvl: u32, text: &str) -> String {
    format!(
        r#"<w:p><w:pPr><w:numPr><w:ilvl w:val="{ilvl}"/><w:numId w:val="{num}"/></w:numPr></w:pPr><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#
    )
}

pub(super) fn styled(text: &str) -> String {
    format!(
        r#"<w:p><w:pPr><w:pStyle w:val="ListNumber"/></w:pPr><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#
    )
}

/// The test body: (paragraph XML maker, text) per item, so an expectation can change one text.
fn body(texts: &[&str]) -> String {
    let make: [&dyn Fn(&str) -> String; 11] = [
        &|t| item(5, 0, t),
        &|t| item(5, 1, t),
        &|t| item(5, 2, t),
        &|t| item(6, 0, t),
        &|t| item(6, 1, t),
        &|t| item(6, 0, t),
        &|t| styled(t),
        &|t| styled(t),
        &|t| item(7, 0, t),
        &|t| item(7, 0, t),
        &|t| item(8, 0, t),
    ];
    make.iter().zip(texts).map(|(f, t)| f(t)).collect()
}

const TEXTS: [&str; 11] = [
    "Alpha",
    "Beta",
    "Gamma",
    "One",
    "Two",
    "Three",
    "Styled",
    "Styled two",
    "Over",
    "Over two",
    "Restart",
];

fn fonts() -> &'static FontLibrary {
    static F: OnceLock<FontLibrary> = OnceLock::new();
    F.get_or_init(FontLibrary::bundled)
}

/// Every glyph drawn on the pages, labels included, in drawing order.
pub(super) fn shown(bytes: &[u8]) -> String {
    let d = layout_docx(bytes, fonts(), &LayoutOptions::default()).expect("layout");
    d.pages
        .iter()
        .flat_map(|p| p.list.items.iter())
        .filter_map(|i| match i {
            crate::display::Item::Glyphs(g) => Some(g.text.as_str()),
            _ => None,
        })
        .collect()
}

fn texts_with(k: usize, t: &str) -> Vec<&str> {
    let mut v = TEXTS.to_vec();
    v[k] = t;
    v
}

fn span(k: u32, text: &str, a: usize, b: usize) -> Span {
    Span {
        from: k,
        from_text: text.into(),
        from_offset: a,
        to: k,
        to_text: text.into(),
        to_offset: b,
    }
}

#[test]
fn the_fixture_shows_every_label() {
    let s = shown(&doc(&body(&TEXTS)));
    for want in [
        "•Alpha",
        "oBeta",
        "▪Gamma",
        "1.One",
        "1.1.Two",
        "2.Three",
        "3.Styled",
        "4.Styled two",
        "5.Over",
        "6.Over two",
        "1.Restart",
    ] {
        assert!(s.contains(want), "{want} in {s}");
    }
}

#[test]
fn typing_and_deleting_inside_an_item_keep_its_label() {
    let input = doc(&body(&TEXTS));
    for (k, new) in [
        (1usize, "BeXta"),
        (1, "Bta"),
        (1, ""),
        (4, "Two and more"),
        (6, "Styledd"),
        (6, ""),
        (9, "Over"),
        (10, "Restar"),
    ] {
        let out = edit_paragraph_text(&input, k as u32, TEXTS[k], new).unwrap();
        let want = doc(&body(&texts_with(k, new)));
        assert_eq!(
            shown(&out.edited.bytes),
            shown(&want),
            "paragraph {k} to {new:?}"
        );
    }
}

#[test]
fn enter_inside_an_item_makes_two_items_of_the_same_list() {
    for (k, at) in [
        (1usize, 2usize),
        (1, 4),
        (1, 0),
        (3, 1),
        (4, 3),
        (6, 3),
        (6, 6),
        (6, 0),
        (8, 4),
        (10, 7),
    ] {
        let input = doc(&body(&TEXTS));
        let text = TEXTS[k];
        let out = split_paragraph(&input, k as u32, text, at).unwrap();
        let (a, b): (String, String) = (
            text.chars().take(at).collect(),
            text.chars().skip(at).collect(),
        );
        // The new item is the same kind of paragraph as the one split.
        let mut want_body = String::new();
        let full = body(&TEXTS);
        let one = body(&texts_with(k, "\u{1}"));
        let start = one.find("\u{1}").unwrap();
        let p_start = one[..start].rfind("<w:p>").unwrap();
        let p_end = start + one[start..].find("</w:p>").unwrap() + "</w:p>".len();
        let tmpl = &one[p_start..p_end];
        want_body += &one[..p_start];
        want_body += &tmpl.replace('\u{1}', &a);
        want_body += &tmpl.replace('\u{1}', &b);
        want_body += &one[p_end..];
        assert_ne!(want_body, full);
        assert_eq!(
            shown(&out.edited.bytes),
            shown(&doc(&want_body)),
            "paragraph {k} split at {at}"
        );
    }
}

#[test]
fn joining_items_keeps_the_first_items_label_and_renumbers_the_rest() {
    for k in [0usize, 1, 3, 4, 6, 8] {
        let input = doc(&body(&TEXTS));
        let out = merge_paragraphs(&input, k as u32, TEXTS[k], TEXTS[k + 1]).unwrap();
        let joined = format!("{}{}", TEXTS[k], TEXTS[k + 1]);
        let one = body(&texts_with(k, &joined));
        // Drop paragraph k + 1.
        let paras: Vec<&str> = one.split_inclusive("</w:p>").collect();
        let want: String = paras
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != k + 1)
            .map(|(_, p)| *p)
            .collect();
        assert_eq!(
            shown(&out.edited.bytes),
            shown(&doc(&want)),
            "join {k} and {}",
            k + 1
        );
        let out =
            delete_range(&input, k as u32, TEXTS[k], 2, k as u32 + 1, TEXTS[k + 1], 1).unwrap();
        let joined = format!("{}{}", &TEXTS[k][..2], &TEXTS[k + 1][1..]);
        let one = body(&texts_with(k, &joined));
        let paras: Vec<&str> = one.split_inclusive("</w:p>").collect();
        let want: String = paras
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != k + 1)
            .map(|(_, p)| *p)
            .collect();
        assert_eq!(
            shown(&out.edited.bytes),
            shown(&doc(&want)),
            "delete across {k} and {}",
            k + 1
        );
    }
}

#[test]
fn formatting_an_item_keeps_its_label() {
    let input = doc(&body(&TEXTS));
    for k in [1usize, 4, 6, 9] {
        let text = TEXTS[k];
        let n = text.chars().count();
        for (a, b) in [(0, n), (1, 3), (0, 0)] {
            let change = FormatChange {
                bold: Some(true),
                ..Default::default()
            };
            let Ok(out) = format_span(&input, &span(k as u32, text, a, b), &change) else {
                continue;
            };
            let s = shown(&out.edited.bytes);
            assert_eq!(s, shown(&input), "bold {a}..{b} of paragraph {k}");
        }
        let change = FormatChange {
            align: Some("center".into()),
            ..Default::default()
        };
        let out = format_span(&input, &span(k as u32, text, 0, 0), &change).unwrap();
        assert_eq!(
            shown(&out.edited.bytes),
            shown(&input),
            "centre paragraph {k}"
        );
    }
}

/// The paragraph properties of every body paragraph, in order.
fn pprs(bytes: &[u8]) -> Vec<String> {
    let xml = super::test_support::part_text(bytes, "word/document.xml");
    xml.split("<w:p>")
        .skip(1)
        .map(|p| p.split("</w:pPr>").next().unwrap_or("").to_string())
        .collect()
}

#[test]
fn undoing_enter_and_typing_gives_the_same_items_back() {
    let input = doc(&body(&TEXTS));
    for (k, at) in [(1usize, 2usize), (4, 3), (6, 6), (9, 0)] {
        let text = TEXTS[k];
        let split = split_paragraph(&input, k as u32, text, at).unwrap();
        let (a, b): (String, String) = (
            text.chars().take(at).collect(),
            text.chars().skip(at).collect(),
        );
        let back = merge_paragraphs(&split.edited.bytes, k as u32, &a, &b).unwrap();
        assert_eq!(
            pprs(&back.edited.bytes),
            pprs(&input),
            "split {k} at {at} and join"
        );
        assert_eq!(shown(&back.edited.bytes), shown(&input));
        let typed = edit_paragraph_text(&input, k as u32, text, "x").unwrap();
        let back = edit_paragraph_text(&typed.edited.bytes, k as u32, "x", text).unwrap();
        assert_eq!(pprs(&back.edited.bytes), pprs(&input));
        assert_eq!(shown(&back.edited.bytes), shown(&input));
    }
}

#[test]
fn indenting_a_styled_item_keeps_its_list() {
    let input = doc(&body(&TEXTS));
    let out = list_edit(&input, &span(6, "Styled", 0, 0), ListAction::Indent).unwrap();
    let s = shown(&out.edited.bytes);
    assert!(
        s.contains("2.1.Styled") && s.contains("3.Styled two"),
        "{s}"
    );
}
