//! Layout tests on synthetic documents built in memory.

mod cell_objects;
mod columns;
mod fidelity;
mod fixture;
mod flow;
mod font_table;
mod frames;
#[cfg(feature = "legacy")]
mod hf_slots;
mod hot_parts;
mod incremental;
mod lines;
mod lines_codec;
pub(crate) mod lines_docs;
mod lines_exact;
mod lines_odd;
mod lines_recorded;
mod links;
mod notes_edit;
mod notes_text;
mod objects;
mod paragraph_mark;
mod perf_doc;
mod perf_profile;
mod repeats;
mod samples;
mod shapes;
mod stories;
mod tables_map;
mod tabs_caret;
mod thuyet_minh;
mod tracked;
mod typed;
mod verify_gate;

use super::{layout_docx, LayoutOptions, PagedDocument};
use crate::display::{DisplayList, GlyphRun, Item};
use crate::text::FontLibrary;

pub(crate) fn fonts() -> &'static FontLibrary {
    static F: std::sync::OnceLock<FontLibrary> = std::sync::OnceLock::new();
    F.get_or_init(FontLibrary::bundled)
}

pub(crate) fn layout(bytes: &[u8]) -> PagedDocument {
    layout_docx(bytes, fonts(), &LayoutOptions::default()).expect("layout")
}

pub(crate) fn runs(list: &DisplayList) -> Vec<&GlyphRun> {
    list.items
        .iter()
        .filter_map(|i| {
            if let Item::Glyphs(g) = i {
                Some(g)
            } else {
                None
            }
        })
        .collect()
}

/// All glyph run texts of a page, in drawing order.
pub(crate) fn page_text(list: &DisplayList) -> String {
    runs(list).iter().map(|r| r.text.as_str()).collect()
}

const TOP: f32 = 56.7; // 1134 twips
const RIGHT_EDGE: f32 = 595.3 - 42.5; // page width minus 850 twips

#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn thuyet_minh_pages_headings_and_numbering() {
    let doc = layout(&thuyet_minh::document());
    let n = doc.pages.len();
    assert!(n >= 4, "{n} pages");
    for p in &doc.pages {
        assert!((p.list.width - 595.3).abs() < 0.05 && (p.list.height - 841.9).abs() < 0.05);
        p.list.validate().unwrap();
    }
    assert!(!doc.truncated);

    // First page: the first-page header and no footer; later pages: default header and
    // "Trang n / N".
    let p0 = page_text(&doc.pages[0].list);
    assert!(p0.contains("TRANG BÌA"), "{p0}");
    assert!(!p0.contains("Trang 1"));
    for (i, p) in doc.pages.iter().enumerate().skip(1) {
        let t = page_text(&p.list);
        assert!(
            t.contains("Thuyết minh báo cáo tài chính năm 2025"),
            "page {i}"
        );
        assert!(
            t.contains(&format!("Trang {} / {n}", i + 1)),
            "page {i}: {t}"
        );
        assert_eq!(p.number, (i + 1).to_string());
    }

    // Multi-level heading numbers, in the document map.
    let got: Vec<(Option<&str>, u32, &str)> = doc
        .headings
        .iter()
        .map(|h| (h.label.as_deref(), h.level, h.text.as_str()))
        .collect();
    assert_eq!(
        got,
        vec![
            (Some("1."), 1, "Đặc điểm hoạt động của doanh nghiệp"),
            (Some("1.1."), 2, "Hình thức sở hữu vốn"),
            (Some("1.2."), 2, "Lĩnh vực kinh doanh"),
            (Some("a)"), 3, "Sản xuất"),
            (Some("b)"), 3, "Thương mại"),
            (Some("2."), 1, "Chính sách kế toán áp dụng"),
            (Some("2.1."), 2, "Tiền và các khoản tương đương tiền"),
        ]
    );
    // The page break after the table of contents moves the first heading to page 2; the
    // break's paragraph mark stays on page 1, so the heading starts at the top margin
    // without its space before.
    assert_eq!(doc.headings[0].page, 1);
    assert!(
        (doc.headings[0].y - TOP).abs() < 0.01,
        "{}",
        doc.headings[0].y
    );

    // Labels drawn: legal style (roman parent shown as decimal), a restarted list, bullets.
    let all: Vec<String> = doc
        .pages
        .iter()
        .flat_map(|p| runs(&p.list).into_iter().map(|r| r.text.clone()))
        .collect();
    for label in ["I.", "1.1.", "5.", "•"] {
        assert!(all.iter().any(|t| t == label), "label {label} not drawn");
    }

    // Keep with next: a heading is never the last thing on its page.
    for h in &doc.headings {
        let next = doc.place_of(h.paragraph + 1).unwrap();
        assert_eq!(
            next.page, h.page,
            "heading {:?} separated from its text",
            h.text
        );
    }

    // Widow and orphan control: every piece of a split paragraph has two lines or more.
    let mut by_para: std::collections::BTreeMap<u32, Vec<&super::ParagraphFragment>> =
        Default::default();
    for f in &doc.fragments {
        by_para.entry(f.paragraph).or_default().push(f);
    }
    // (Paragraphs with a page break inside are split on purpose.)
    let split: Vec<_> = by_para
        .iter()
        .filter(|(id, v)| {
            v.len() > 1 && v[0].page != v[1].page && doc.texts[**id as usize].len() > 40
        })
        .map(|(_, v)| v)
        .collect();
    assert!(!split.is_empty(), "the body text splits somewhere");
    for v in &split {
        for f in v.iter() {
            assert!(
                f.rect.h > 26.0,
                "a split piece of paragraph {} has one line ({} pt)",
                f.paragraph,
                f.rect.h
            );
        }
    }

    // Every fragment stays inside the body area.
    for f in &doc.fragments {
        assert!(f.rect.y >= TOP - 0.01, "{f:?}");
        assert!(f.rect.y + f.rect.h <= 841.9 - TOP + 0.01, "{f:?}");
    }

    // "Phụ lục" starts a new page (page break before) at the top of the body.
    let appendix = doc.texts.iter().position(|t| t == "Phụ lục").unwrap() as u32;
    let a = doc.place_of(appendix).unwrap();
    let before = doc.place_of(appendix - 1).unwrap();
    assert!(a.page > before.page);
    assert!((a.rect.y - TOP).abs() < 0.01);

    // Hit regions map a point back to the paragraph.
    let f = doc.place_of(appendix).unwrap();
    let hit = doc.pages[f.page as usize]
        .list
        .hit(f.rect.x + 5.0, f.rect.y + 2.0)
        .cloned();
    assert_eq!(
        hit,
        Some(crate::location::Location::TextSpan {
            paragraph: appendix,
            start: 0,
            end: 7
        })
    );
}

#[test]
fn table_breaks_across_pages_with_repeated_header() {
    let doc = layout(&thuyet_minh::document());
    let pages: Vec<usize> = doc
        .pages
        .iter()
        .enumerate()
        .filter(|(_, p)| page_text(&p.list).contains("Khoản mục số"))
        .map(|(i, _)| i)
        .collect();
    assert!(pages.len() >= 2, "table on pages {pages:?}");
    for &i in &pages {
        assert!(
            page_text(&doc.pages[i].list).contains("Chỉ tiêu"),
            "header row missing on page {i}"
        );
    }
    let last = page_text(&doc.pages[*pages.last().unwrap()].list);
    assert!(last.contains("Cộng") && last.contains("999.999.000"));
    // Each data row appears exactly once (rows that break are not repeated).
    let all: String = doc.pages.iter().map(|p| page_text(&p.list)).collect();
    for i in 1..=thuyet_minh::TABLE_ROWS {
        let value = format!("{}.{:03}.000", i * 13, i * 7 % 1000);
        assert_eq!(all.matches(&value).count(), 1, "row {i}");
    }
    // The caption kept with the table ("keep with next") sits on the table's first page.
    let caption = doc
        .texts
        .iter()
        .position(|t| t.starts_with("Bảng 1."))
        .unwrap() as u32;
    assert_eq!(doc.place_of(caption).unwrap().page as usize, pages[0]);
    // The shaded header row: a fill in the header colour on every table page.
    let header_fill = crate::color::Rgba::rgb(0xD9, 0xE2, 0xF3);
    for &i in &pages {
        assert!(doc.pages[i]
            .list
            .items
            .iter()
            .any(|it| matches!(it, Item::FillRect { color, .. } if *color == header_fill)));
    }
}

#[test]
fn toc_lines_have_dot_leaders_to_the_right_margin() {
    let doc = layout(&thuyet_minh::document());
    let list = &doc.pages[0].list;
    let rs = runs(list);
    let leaders: Vec<_> = rs
        .iter()
        .filter(|r| r.text.len() > 10 && r.text.chars().all(|c| c == '.'))
        .collect();
    assert_eq!(leaders.len(), 3, "one leader per TOC line");
    // The page numbers after the leaders end at the right tab stop (9345 twips).
    let stop = 85.05 + 9345.0 / 20.0;
    for t in ["2", "3"] {
        let r = rs
            .iter()
            .find(|r| r.text == t)
            .unwrap_or_else(|| panic!("page number {t}"));
        assert!(
            r.x > stop - 10.0 && r.x < stop,
            "page number {t} at {}",
            r.x
        );
        assert!(r.x < RIGHT_EDGE);
    }
}

#[cfg(feature = "pdf")]
#[test]
fn deterministic_and_renders() {
    let bytes = thuyet_minh::document();
    let a = layout(&bytes);
    let b = layout(&bytes);
    assert_eq!(a, b);
    for (pa, pb) in a.pages.iter().zip(&b.pages) {
        assert_eq!(
            crate::display::encode(&pa.list),
            crate::display::encode(&pb.list)
        );
    }
    let png = crate::display::render_png(&a.pages[1].list, fonts(), 0.5).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    let pdf = a.to_pdf(fonts(), &Default::default()).unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    assert!(pdf.windows(6).any(|w| w == b"/Count"));
}

#[test]
fn neutral_template_lays_out() {
    let bytes = crate::docx::neutral::template_bytes().unwrap();
    let doc = layout(&bytes);
    assert!(!doc.pages.is_empty());
}

#[test]
fn hostile_input_is_an_error_and_pages_are_bounded() {
    assert!(matches!(
        layout_docx(b"not a zip", fonts(), &LayoutOptions::default()),
        Err(super::LayoutError::Package(_))
    ));
    let opts = LayoutOptions {
        max_pages: 2,
        ..LayoutOptions::default()
    };
    let doc = layout_docx(&thuyet_minh::document(), fonts(), &opts).unwrap();
    assert_eq!(doc.pages.len(), 2);
    assert!(doc.truncated);
    let empty = crate::text::FontLibrary::new();
    assert!(matches!(
        layout_docx(&thuyet_minh::document(), &empty, &LayoutOptions::default()),
        Err(super::LayoutError::Text(_))
    ));
}

/// Writes the synthetic documents to `$AMBA_DOCX_FIXTURE_OUT` (a directory) for viewing them
/// in Word or LibreOffice: `AMBA_DOCX_FIXTURE_OUT=/tmp/x cargo test -p amba-office
/// write_fixtures -- --ignored`.
#[test]
#[ignore]
fn write_fixtures() {
    let Some(dir) = std::env::var_os("AMBA_DOCX_FIXTURE_OUT") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("thuyet-minh.docx"), thuyet_minh::document()).unwrap();
    std::fs::write(dir.join("w1b-columns.docx"), samples::columns()).unwrap();
    std::fs::write(dir.join("w1b-notes.docx"), samples::notes()).unwrap();
    std::fs::write(dir.join("w1b-objects.docx"), samples::objects()).unwrap();
}
