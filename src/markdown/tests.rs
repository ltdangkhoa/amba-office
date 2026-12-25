// Several helpers serve only the PDF tests.
#![cfg_attr(not(feature = "pdf"), allow(unused_imports, dead_code))]

#[cfg(feature = "pdf")]
use std::sync::Arc;
use std::time::Instant;

#[cfg(feature = "pdf")]
use lopdf::Document;

use super::*;
use crate::display::{DisplayList, Item};

/// All glyph run texts of a page, in drawing order.
fn page_text(list: &DisplayList) -> String {
    list.items
        .iter()
        .filter_map(|i| match i {
            Item::Glyphs(g) => Some(g.text.as_str()),
            _ => None,
        })
        .collect()
}

/// Every element the converter handles, Vietnamese text included.
pub(crate) const SAMPLE: &str = r#"---
title: front matter is skipped
---
# Báo cáo tài chính quý 3

Doanh thu thuần **tăng mười hai phần trăm** so với *cùng kỳ*, ~~không giảm~~, xem `bao_cao.xlsx`.
Dòng mềm nối tiếp.  
Dòng sau ngắt cứng.

## Mục tiêu

### Cấp ba

#### Cấp bốn

##### Cấp năm

###### Cấp sáu

> Trích dẫn của kiểm toán viên.
>
> > Trích dẫn lồng nhau.

- Mục một
- Mục hai
  - Mục con
    1. Bước lồng

3. Bước ba
4. Bước bốn

- [x] Việc đã xong
- [ ] Việc còn lại

---

```rust
fn main() {
    println!("giữ nguyên dòng mã");
}
```

| Quý | Doanh thu | Ghi chú |
|:---|---:|:---:|
| Q1 | 120 | ổn định |
| Q2 | 135 | tăng |

Liên kết tới [trang chủ](https://example.com) và <https://example.org>.

![Biểu đồ doanh thu](images/missing.png)

![Ảnh từ xa](https://example.com/x.png)

<div>Khối <b>HTML</b></div>
"#;

#[cfg(feature = "pdf")]
fn load(bytes: &[u8]) -> Document {
    Document::load_mem(bytes).expect("the PDF parses")
}

#[cfg(feature = "pdf")]
fn all_text(doc: &Document) -> String {
    let pages: Vec<u32> = doc.get_pages().keys().copied().collect();
    doc.extract_text(&pages).unwrap()
}

fn squash(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

fn vi() -> MarkdownOptions {
    MarkdownOptions::default()
        .with_title("Báo cáo quý 3")
        .with_locale(Locale::ViVn)
}

fn document_xml(docx: &[u8]) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(docx)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("word/document.xml").unwrap(), &mut xml)
        .unwrap();
    xml
}

#[test]
fn every_element_reaches_the_pages() {
    let fonts = FontLibrary::bundled();
    let doc = markdown_pages(SAMPLE, &fonts, &vi()).unwrap();
    let n = doc.pages.len();
    assert!((1..=3).contains(&n), "{n} pages");
    for p in &doc.pages {
        assert!((p.list.width - 595.3).abs() < 0.1 && (p.list.height - 841.9).abs() < 0.1);
    }
    let text: String = doc.pages.iter().map(|p| page_text(&p.list)).collect();
    for needle in [
        "Báo cáo tài chính quý 3",
        "tăng mười hai phần trăm",
        "Dòng mềm nối tiếp.",
        "Cấp sáu",
        "Trích dẫn lồng nhau.",
        "Mục con",
        "Bước lồng",
        "Việc đã xong",
        "println!(\"giữ nguyên dòng mã\");",
        "trang chủ",
        "[Hình: Biểu đồ doanh thu]",
        "[Hình: Ảnh từ xa]",
        "Khối HTML",
        "\u{25A0} Việc đã xong",
        "\u{25A1} Việc còn lại",
    ] {
        assert!(text.contains(needle), "{needle:?} not in {text:?}");
    }
    assert!(!text.contains("front matter"), "{text}");
    assert!(text.contains(&format!("Trang 1/{n}")), "{text}");

    let titles: Vec<(u32, &str)> = doc
        .headings
        .iter()
        .map(|h| (h.level, h.text.as_str()))
        .collect();
    assert_eq!(
        titles,
        [
            (1, "Báo cáo tài chính quý 3"),
            (2, "Mục tiêu"),
            (3, "Cấp ba"),
            (4, "Cấp bốn"),
            (5, "Cấp năm"),
            (6, "Cấp sáu")
        ]
    );
    // List labels: bullets by level, a nested ordered list in roman numerals, and an
    // ordered list that keeps its start number.
    for label in [
        "\u{2022}Mục một",
        "\u{25E6}Mục con",
        "i.Bước lồng",
        "3.Bước ba",
        "4.Bước bốn",
    ] {
        assert!(text.contains(label), "{label:?} not in {text:?}");
    }
}

#[cfg(feature = "pdf")]
#[test]
fn the_pdf_parses_with_extractable_vietnamese_and_the_footer() {
    let fonts = FontLibrary::bundled();
    let bytes = markdown_pdf(SAMPLE, &fonts, &vi()).unwrap();
    let doc = load(&bytes);
    let n = doc.get_pages().len();
    assert!(n >= 1);
    let text = squash(&all_text(&doc));
    for needle in [
        "Báocáotàichínhquý3",
        "Doanhthuthuần",
        "giữnguyêndòngmã",
        "[Hình:Biểuđồdoanhthu]",
        &format!("Trang1/{n}"),
    ] {
        assert!(text.contains(needle), "{needle:?} not in {text:?}");
    }
    // Table cells in reading order: header, then each row left to right.
    let order = [
        "Quý",
        "Doanhthu",
        "Ghichú",
        "Q1",
        "120",
        "ổnđịnh",
        "Q2",
        "135",
        "tăng",
    ];
    let mut at = 0;
    for cell in order {
        let found = text[at..]
            .find(cell)
            .unwrap_or_else(|| panic!("{cell:?} after {at} in {text:?}"));
        at += found + cell.len();
    }
    // Metadata.
    let info = doc
        .trailer
        .get(b"Info")
        .and_then(|o| o.as_reference())
        .unwrap();
    let info = doc.get_dictionary(info).unwrap();
    assert!(info.get(b"Title").is_ok());
}

#[test]
fn english_footer_and_docx_package() {
    let opts = MarkdownOptions::default().with_title("Report");
    let docx = markdown_docx("# Report\n\nText.\n\n[link](https://example.com)\n", &opts).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&docx[..])).unwrap();
    for part in [
        "[Content_Types].xml",
        "word/document.xml",
        "word/styles.xml",
        "word/numbering.xml",
        "word/footer1.xml",
        "word/_rels/document.xml.rels",
        "docProps/core.xml",
    ] {
        assert!(zip.by_name(part).is_ok(), "{part}");
    }
    let mut rels = String::new();
    std::io::Read::read_to_string(
        &mut zip.by_name("word/_rels/document.xml.rels").unwrap(),
        &mut rels,
    )
    .unwrap();
    assert!(rels.contains("https://example.com") && rels.contains("TargetMode=\"External\""));
    let doc = markdown_pages("# Report\n\nText.\n", &FontLibrary::bundled(), &opts).unwrap();
    let text = page_text(&doc.pages[0].list);
    assert!(text.contains("Page 1 of 1"), "{text}");
}

#[test]
fn plain_text_keeps_every_line() {
    let src = "# not a heading\n    indented line\n\tтab\n\nsecond paragraph\n";
    let opts = MarkdownOptions::default().with_plain_text(true);
    let xml = document_xml(&markdown_docx(src, &opts).unwrap());
    assert!(!xml.contains("Heading1"));
    assert!(xml.contains("# not a heading"));
    assert!(xml.contains(">    indented line<"));
    assert!(xml.contains(">    тab<"));
    let doc = markdown_pages(src, &FontLibrary::bundled(), &opts).unwrap();
    let text = page_text(&doc.pages[0].list);
    assert!(
        text.contains("# not a heading") && text.contains("second paragraph"),
        "{text}"
    );
}

/// A 40×20 PNG, for the picture path.
fn tiny_png() -> Vec<u8> {
    let mut pix = tiny_skia::Pixmap::new(40, 20).unwrap();
    pix.fill(tiny_skia::Color::from_rgba8(200, 30, 30, 255));
    pix.encode_png().unwrap()
}

#[cfg(feature = "pdf")]
#[test]
fn local_pictures_come_from_the_loader_and_remote_ones_never_ask() {
    let png = tiny_png();
    let asked = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let seen = asked.clone();
    let loader: ImageLoader = Arc::new(move |url: &str| {
        seen.lock().unwrap().push(url.to_string());
        (url == "images/chart.png").then(|| png.clone())
    });
    let opts = MarkdownOptions::default().with_images(loader);
    let src =
        "![chart](images/chart.png)\n\n![far](https://example.com/a.png)\n\n![gone](nope.png)\n";
    let docx = markdown_docx(src, &opts).unwrap();
    let xml = document_xml(&docx);
    assert_eq!(xml.matches("<w:drawing>").count(), 1, "{xml}");
    assert!(xml.contains("[Image: far]") && xml.contains("[Image: gone]"));
    assert_eq!(*asked.lock().unwrap(), ["images/chart.png", "nope.png"]);
    let bytes = markdown_pdf(src, &FontLibrary::bundled(), &opts).unwrap();
    let doc = load(&bytes);
    let images = doc
        .objects
        .values()
        .filter(|o| {
            o.as_stream()
                .ok()
                .and_then(|st| st.dict.get(b"Subtype").ok())
                .and_then(|n| n.as_name().ok())
                == Some(b"Image".as_slice())
        })
        .count();
    assert!(images >= 1, "the picture is drawn");
}

#[test]
fn long_code_lines_wrap_without_losing_text() {
    let long = "x".repeat(400);
    let src = format!("```\n{long}\n  indented\n```\n");
    let doc = markdown_pages(&src, &FontLibrary::bundled(), &MarkdownOptions::default()).unwrap();
    let text = page_text(&doc.pages[0].list);
    assert_eq!(text.matches('x').count(), 400, "every character is drawn");
    assert!(text.contains("indented"));
}

#[cfg(feature = "pdf")]
#[test]
fn a_two_hundred_page_document_renders_quickly() {
    let mut src = String::new();
    let mut i = 0;
    while src.len() < 250_000 {
        i += 1;
        src.push_str(&format!(
            "## Mục {i}\n\nĐoạn văn số {i}: doanh thu thuần tăng trưởng ổn định qua các quý, chi phí được kiểm soát chặt chẽ và lợi nhuận đạt kế hoạch đề ra cho năm tài chính.\n\n- Ý một của mục {i}\n- Ý hai của mục {i}\n\n| A | B |\n|---|---|\n| {i} | giá trị |\n\n"
        ));
    }
    let fonts = FontLibrary::bundled();
    let started = Instant::now();
    let bytes = markdown_pdf(&src, &fonts, &vi()).unwrap();
    let took = started.elapsed();
    let pages = load(&bytes).get_pages().len();
    eprintln!("{pages} pages in {took:?}");
    assert!(pages >= 200, "{pages} pages");
    // About 1.5 s for 200 pages in the test profile on an idle machine. The bound is 8x that, so a
    // loaded machine (parallel test binaries, other builds) or a shared CI runner does not fail it,
    // while a quadratic regression (tens of seconds) still does. Exact timing is a by-hand check.
    let budget = 12.0;
    assert!(took.as_secs_f32() < budget, "{pages} pages took {took:?}");
}

/// The cell texts of every row of the only table, without their formatting.
fn table_rows(source: &str) -> Vec<Vec<String>> {
    let xml = document_xml(&markdown_docx(source, &MarkdownOptions::default()).unwrap());
    let text = |cell: &str| -> String {
        cell.split("<w:t xml:space=\"preserve\">")
            .skip(1)
            .filter_map(|t| t.split("</w:t>").next())
            .collect()
    };
    xml.split("<w:tr>")
        .skip(1)
        .map(|row| {
            let row = row.split("</w:tr>").next().unwrap_or("");
            row.split("<w:tc>").skip(1).map(text).collect()
        })
        .collect()
}

#[test]
fn cells_beyond_the_header_are_kept() {
    let rows = table_rows(
        "| Quý | Thu |\n|---|---|\n| 1 | 120 | **30** | - 5 |\n| 2 |\n| 3 | 90 | | a\\|b\n",
    );
    assert_eq!(
        rows,
        [
            ["Quý", "Thu", "", ""],
            ["1", "120", "30", "- 5"],
            ["2", "", "", ""],
            ["3", "90", "", "a|b"],
        ]
    );
    // The formatting of a kept cell is read as in the others.
    let source = "| a |\n|---|\n| 1 | **x** `y|z` [w](https://example.com) |\n";
    let xml = document_xml(&markdown_docx(source, &MarkdownOptions::default()).unwrap());
    assert!(xml.contains("<w:b/><w:bCs/></w:rPr><w:t xml:space=\"preserve\">x</w:t>"));
    assert!(xml.contains("<w:hyperlink r:id="), "{xml}");
    // A row that fits is as before, with and without its outer bars, in a quote too.
    for source in [
        "| a | b |\n|---|---|\n| 1 | 2 |\n",
        "a | b\n---|---\n1 | 2\n",
        "> | a | b |\n> |---|---|\n> | 1 | 2 |\n",
    ] {
        assert_eq!(table_rows(source), [["a", "b"], ["1", "2"]], "{source}");
    }
    let quoted = table_rows("> | a |\n> |---|\n> | 1 | 2 |  \n> | 3 |\n");
    assert_eq!(quoted, [["a", ""], ["1", "2"], ["3", ""]]);
}

#[test]
fn a_row_wider_than_a_word_table_keeps_its_rest_in_the_last_cell() {
    let cells: Vec<String> = (1..=70).map(|n| n.to_string()).collect();
    let rows = table_rows(&format!("| a |\n|---|\n| {} |\n", cells.join(" | ")));
    assert_eq!(rows[1].len(), 63);
    assert_eq!(rows[1][61], "62");
    assert_eq!(rows[1][62], "63 | 64 | 65 | 66 | 67 | 68 | 69 | 70");
}

#[test]
fn one_long_row_does_not_square_up_a_table_of_many_short_ones() {
    let long = vec!["x"; 63].join(" | ");
    let source = format!("| a |\n|---|\n| {long} |\n{}", "| 1 |\n".repeat(5_000));
    let rows = table_rows(&source);
    assert_eq!((rows.len(), rows[1].len()), (5_002, 63));
    assert!(rows[2..].iter().all(|r| r == &["1"]), "nothing is lost");
}

#[test]
fn a_table_of_five_thousand_rows_is_whole() {
    let mut source = String::from("| Số | Tiền |\n|---|---:|\n");
    for n in 1..=5_000 {
        source.push_str(&format!("| R{n:05} | {n}.000 |\n"));
    }
    let doc = markdown_pages(
        &source,
        &FontLibrary::bundled(),
        &MarkdownOptions::default(),
    )
    .unwrap();
    let text: String = doc.pages.iter().map(|p| page_text(&p.list)).collect();
    for n in 1..=5_000 {
        assert!(text.contains(&format!("R{n:05}")), "row {n}");
    }
}

/// The text of the pages without spaces, labels included, up to the footer.
fn printed(source: &str) -> String {
    let opts = MarkdownOptions::default();
    let doc = markdown_pages(source, &FontLibrary::bundled(), &opts).unwrap();
    let text: String = doc.pages.iter().map(|p| page_text(&p.list)).collect();
    squash(&text).replace("Page1of1", "")
}

/// Lines that begin with a number, and what the page shows of them.
const NUMBERED: &[(&str, &str)] = &[
    // Dates are text.
    (
        "1. 10. 2026\n1. 11. 2026\n1. 12. 2026\n",
        "1.10.20261.11.20261.12.2026",
    ),
    ("15. 3. 2026 họp\n", "15.3.2026họp"),
    (
        "15. 3. 2026 họp\n\n16. 3. 2026 ký\n",
        "15.3.2026họp16.3.2026ký",
    ),
    ("15.\t3. 2026 họp\n", "15.3.2026họp"),
    ("> 1. 10. 2026\n> 1. 11. 2026\n", "1.10.20261.11.2026"),
    (
        "- 1. 10. 2026 nộp\n- khác\n",
        "\u{2022}1.10.2026nộp\u{2022}khác",
    ),
    ("15. 3. 2026 họp\n    - bàn\n", "15.3.2026họp\u{25E6}bàn"),
    ("15. 3.\n", "15.3."),
    ("1. 12.5 triệu\n", "1.12.5triệu"),
    ("2026. Kế hoạch\n", "2026.Kếhoạch"),
    // A date between items, and the items behind it.
    ("1. một\n2. 15. 3. 2026\n3. ba\n", "1.một2.15.3.20263.ba"),
    // Lists keep the numbers they have.
    ("1. a\n2. b\n3. c\n", "1.a2.b3.c"),
    ("3. a\n4. b\n", "3.a4.b"),
    ("3. a\n5. b\n6. c\n", "3.a5.b6.c"),
    ("3) a\n4) b\n", "3.a4.b"),
    ("1. a\n1. b\n1. c\n", "1.a2.b3.c"),
    ("1. a\n\n   more\n\n2. b\n", "1.amore2.b"),
    ("- a\n\t1. b\n\t2. c\n- d\n", "\u{2022}aa.bb.c\u{2022}d"),
];

#[test]
fn numbered_lines_keep_their_numbers() {
    for (source, want) in NUMBERED {
        assert_eq!(printed(source), *want, "{source}");
    }
}

#[test]
fn a_date_is_one_line_of_text() {
    let source = "1. 10. 2026 nộp **thuế**\n1. 11. 2026\n";
    let xml = document_xml(&markdown_docx(source, &MarkdownOptions::default()).unwrap());
    assert!(!xml.contains("<w:numPr>"), "{xml}");
    assert_eq!(xml.matches("<w:p>").count(), 2, "{xml}");
}

/// Lines whose signs are no format, as the page must show them.
#[test]
fn signs_that_are_no_format_stay_in_the_text() {
    for text in [
        "10*20*30",
        "Thùng 10*20*30 cm",
        "10cm*20cm*5cm",
        "Đơn giá*10*Đơn vị",
        "Dài*Rộng*Cao",
        "x**2 + y**2",
        "=B2*(1+10%)*(1-5%)*(1+2%)",
        "____________",
        "____ ____",
        "Họ tên:\n____________\nKý",
        "**** 1234",
        "> 10*20*30",
    ] {
        let want = squash(text.trim_start_matches("> "));
        assert_eq!(printed(text), want, "{text}");
        let xml = document_xml(&markdown_docx(text, &MarkdownOptions::default()).unwrap());
        assert!(!xml.contains("<w:i/>") && !xml.contains("<w:b/>"), "{xml}");
    }
    // In a table, also beyond its header.
    let rows = table_rows("| a |\n|---|\n| 10*20*30 | 5*6*7 |\n");
    assert_eq!(rows[1], ["10*20*30", "5*6*7"]);
}

#[test]
fn real_formats_code_links_and_rules_are_as_before() {
    let source = "*nghiêng*, (*tạm*), **đậm** và ***cả hai***, **Dài 5*3*2 cm**\n\n\
                  `a*b*c` [xem](https://example.com/x*y*z)\n\n---\n\n***\n\n___\n";
    let docx = markdown_docx(source, &MarkdownOptions::default()).unwrap();
    let xml = document_xml(&docx);
    let run = |rpr: &str, text: &str| {
        format!("<w:rPr>{rpr}</w:rPr><w:t xml:space=\"preserve\">{text}</w:t>")
    };
    let (bold, italic) = ("<w:b/><w:bCs/>", "<w:i/><w:iCs/>");
    for want in [
        run(italic, "nghiêng"),
        run(italic, "tạm"),
        run(bold, "đậm"),
        run(&format!("{bold}{italic}"), "cả hai"),
        run("<w:rStyle w:val=\"InlineCode\"/>", "a*b*c"),
    ] {
        assert!(xml.contains(&want), "{want}: {xml}");
    }
    assert_eq!(xml.matches("<w:pStyle w:val=\"Rule\"/>").count(), 3);
    assert!(printed(source).contains("Dài5*3*2cm"));
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&docx[..])).unwrap();
    let mut rels = String::new();
    let mut part = zip.by_name("word/_rels/document.xml.rels").unwrap();
    std::io::Read::read_to_string(&mut part, &mut rels).unwrap();
    assert!(rels.contains("https://example.com/x*y*z"), "{rels}");
}
