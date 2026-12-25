//! Tests of `Document::page_display`, `sheets`, `sheet_page_display`, `page_sizes` and
//! `font_data` on synthetic files.

use std::time::{Duration, Instant};

use super::synth;
use super::*;
use crate::display::{codec, DisplayList, Item};

fn open(bytes: &[u8], name: &str) -> Document {
    Document::open(bytes, Some(name), &Limits::default()).expect("opens")
}

/// The texts of a list's glyph runs, joined.
fn text_of(list: &DisplayList) -> String {
    list.items
        .iter()
        .filter_map(|i| match i {
            Item::Glyphs(r) => Some(r.text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Decodes a page and checks it draws exactly what `render_page` draws.
fn same_as_render_page(doc: &mut Document, other: &mut Document, index: usize) -> DisplayList {
    let shown = doc.page_display(index).expect("page display");
    let list = codec::decode(&shown.ambd).expect("decodes");
    assert_eq!((list.width, list.height), (shown.width, shown.height));
    let drawn = other.render_page(index, 512).expect("render page");
    let side = 512.min(limit_side(&doc.limits, &list));
    let again = picture::rasterize(&list, &doc.fonts, side, &doc.limits).unwrap();
    assert_eq!((again.width, again.height), (drawn.width, drawn.height));
    assert!(again.rgba == drawn.rgba, "page {index} draws the same");
    list
}

/// Three sheets, the second hidden: "One" (40 rows), "Secret", "Three" (300 rows).
fn three_sheets() -> Vec<u8> {
    use rust_xlsxwriter::Workbook;
    let mut wb = Workbook::new();
    for (name, rows, tag) in [("One", 40u32, "FirstSheet"), ("Secret", 10, "HiddenSheet")] {
        let ws = wb.add_worksheet();
        ws.set_name(name).unwrap();
        for r in 0..rows {
            ws.write_string(r, 0, format!("{tag} {r}")).unwrap();
            ws.write_number(r, 1, f64::from(r)).unwrap();
        }
        if name == "Secret" {
            ws.set_hidden(true);
        }
    }
    let ws = wb.add_worksheet();
    ws.set_name("Three").unwrap();
    for r in 0..300u32 {
        ws.write_string(r, 0, format!("ThirdSheet {r}")).unwrap();
        ws.write_number(r, 1, f64::from(r) * 2.0).unwrap();
    }
    wb.save_to_buffer().unwrap()
}

#[cfg(feature = "fallback-fonts")]
#[test]
fn page_display_decodes_to_what_render_page_draws() {
    let docx = synth::docx(5, None);
    let (mut a, mut b) = (open(&docx, "a.docx"), open(&docx, "a.docx"));
    let p0 = same_as_render_page(&mut a, &mut b, 0);
    let p3 = same_as_render_page(&mut a, &mut b, 3);
    assert_ne!(text_of(&p0), text_of(&p3));
    assert!(!text_of(&p3).is_empty());

    let pptx = synth::pptx(5);
    let (mut a, mut b) = (open(&pptx, "d.pptx"), open(&pptx, "d.pptx"));
    let slide = same_as_render_page(&mut a, &mut b, 1);
    assert_eq!((slide.width, slide.height), (960.0, 540.0));

    let xlsx = synth::xlsx_rows(400);
    let (mut a, mut b) = (open(&xlsx, "b.xlsx"), open(&xlsx, "b.xlsx"));
    let sheet = same_as_render_page(&mut a, &mut b, 0);
    assert!(text_of(&sheet).contains("Region"));
}

#[cfg(feature = "fallback-fonts")]
#[test]
fn page_display_ends_cancels_and_lays_out_only_up_to_the_page() {
    let mut doc = open(&synth::docx(40, None), "long.docx");
    let shown = doc.page_display(1).unwrap();
    assert_eq!(&shown.ambd[..4], b"AMBD");
    // The lowest version that holds the page; never newer than the crate's.
    let version = u16::from_le_bytes([shown.ambd[4], shown.ambd[5]]);
    assert!((codec::VERSION_1..=codec::VERSION).contains(&version));
    match &doc.laid {
        render::Laid::Word(d, complete, _) => {
            assert_eq!(d.pages.len(), 2);
            assert!(!complete);
        }
        _ => panic!("laid out as Word"),
    }

    let mut doc = open(&synth::docx(5, None), "r.docx");
    let n = doc.page_count().unwrap();
    assert_eq!(doc.page_display(n), Err(Error::OutOfRange));
    assert_eq!(doc.page_display(usize::MAX), Err(Error::OutOfRange));
    let mut deck = open(&synth::pptx(3), "d.pptx");
    assert_eq!(deck.page_display(3), Err(Error::OutOfRange));

    let token = Cancel::new();
    token.cancel();
    let mut doc = open(&synth::docx(3, None), "r.docx");
    doc.set_cancel(Some(&token));
    assert_eq!(doc.page_display(1), Err(Error::Cancelled));
    assert!(matches!(doc.laid, render::Laid::None));
    doc.set_cancel(None);
    assert!(doc.page_display(1).is_ok(), "usable after a cancel");
}

#[cfg(feature = "fallback-fonts")]
#[test]
fn sheets_lists_the_visible_sheets_and_sheet_page_display_draws_them() {
    let bytes = three_sheets();
    let mut doc = open(&bytes, "s.xlsx");
    let sheets = doc.sheets().unwrap();
    let names: Vec<_> = sheets.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["One", "Three"]);
    // The counts the printing module finds on its own.
    let wb = crate::xlsx::view::ViewWorkbook::from_bytes(bytes.clone()).unwrap();
    let opts = crate::xlsx::print::PrintOptions::default();
    for (s, tab) in sheets.iter().zip([0usize, 2]) {
        let pages = crate::xlsx::print::sheet_plan(&wb, tab, &opts)
            .unwrap()
            .pages
            .len();
        assert_eq!(s.pages, pages, "{}", s.name);
    }
    assert_eq!(sheets[0].pages, 1);
    assert!(sheets[1].pages > 1, "{} pages", sheets[1].pages);

    let shown = doc.sheet_page_display(1, 0).unwrap();
    let text = text_of(&codec::decode(&shown.ambd).unwrap());
    assert!(text.contains("ThirdSheet 0"), "{text}");
    assert!(!text.contains("HiddenSheet"));
    let last = doc.sheet_page_display(1, sheets[1].pages - 1).unwrap();
    assert!(text_of(&codec::decode(&last.ambd).unwrap()).contains("ThirdSheet 299"));
    assert_eq!(
        doc.sheet_page_display(1, sheets[1].pages),
        Err(Error::OutOfRange)
    );
    assert_eq!(doc.sheet_page_display(2, 0), Err(Error::OutOfRange));
    // Sheet 0 is the first visible sheet, as page_display prints it.
    assert_eq!(doc.sheet_page_display(0, 0), doc.page_display(0));

    // The plans are kept: paging through a sheet re-plans nothing.
    match &doc.laid {
        render::Laid::Book(book, false) => {
            assert!(book.cached(0).is_some() && book.cached(2).is_some());
            assert!(book.cached(1).is_none(), "the hidden sheet is not planned");
        }
        _ => panic!("a fully read workbook"),
    }
    let mut word = open(&synth::docx(1, None), "a.docx");
    assert_eq!(word.sheets(), Err(Error::Unsupported(Format::Docx)));
    assert_eq!(
        word.sheet_page_display(0, 0),
        Err(Error::Unsupported(Format::Docx))
    );
    let token = Cancel::new();
    token.cancel();
    let mut doc = open(&bytes, "s.xlsx");
    doc.set_cancel(Some(&token));
    assert_eq!(doc.sheets(), Err(Error::Cancelled));
}

/// The fastest of 3 runs of `f` on a fresh document, with the document after it.
fn fastest(bytes: &[u8], name: &str) -> (Duration, PageSizes, Document) {
    let mut best = Duration::MAX;
    let mut last = None;
    for _ in 0..3 {
        let mut doc = open(bytes, name);
        let t = Instant::now();
        let sizes = doc.page_sizes().unwrap();
        best = best.min(t.elapsed());
        last = Some((sizes, doc));
    }
    let (sizes, doc) = last.unwrap();
    (best, sizes, doc)
}

#[cfg(feature = "fallback-fonts")]
#[test]
fn page_sizes_is_cheap_and_lays_out_nothing() {
    let cap = Duration::from_millis(5);
    let (t, sizes, doc) = fastest(&synth::docx(5, None), "a.docx");
    assert!(t < cap, "docx {t:?}");
    assert!(matches!(doc.laid, render::Laid::None));
    assert_eq!(sizes.default, (612.0, 792.0));
    assert_eq!((sizes.count, sizes.count_exact), (None, false));
    assert!(sizes.sizes.is_empty());

    let (t, sizes, doc) = fastest(&synth::pptx(4), "d.pptx");
    assert!(t < cap, "pptx {t:?}");
    assert!(matches!(doc.laid, render::Laid::None));
    assert_eq!(
        (sizes.count, sizes.count_exact, sizes.default),
        (Some(4), true, (960.0, 540.0))
    );

    let book = synth::xlsx_rows(200);
    let (t, sizes, mut doc) = fastest(&book, "b.xlsx");
    assert!(t < cap, "xlsx {t:?}");
    assert!(matches!(doc.laid, render::Laid::None));
    assert_eq!((sizes.count, sizes.count_exact), (None, false));
    let (w, h) = sizes.default;
    assert!((w - 595.3).abs() < 0.1 && (h - 841.9).abs() < 0.1, "A4");
    // Once the sheet is planned the count is exact.
    let n = doc.sheets().unwrap()[0].pages;
    let sizes = doc.page_sizes().unwrap();
    assert_eq!((sizes.count, sizes.count_exact), (Some(n), true));

    // A complete Word layout gives every page's size.
    let mut doc = open(&synth::docx(3, None), "a.docx");
    let n = doc.page_count().unwrap();
    let sizes = doc.page_sizes().unwrap();
    assert_eq!((sizes.count, sizes.count_exact), (Some(n), true));
    assert_eq!(sizes.sizes, vec![(612.0, 792.0); n]);
}

#[cfg(all(feature = "fallback-fonts", feature = "bundled-fonts"))]
#[test]
fn font_data_serves_every_font_a_page_uses_as_the_painter_names_it() {
    for (bytes, name) in [
        (synth::docx(2, None), "a.docx"),
        (synth::pptx(2), "d.pptx"),
        (synth::xlsx_rows(50), "b.xlsx"),
    ] {
        let mut doc = open(&bytes, name);
        let shown = doc.page_display(0).unwrap();
        assert!(!shown.fonts.is_empty(), "{name} draws text");
        for f in &shown.fonts {
            let data = doc.font_data(f).expect("font bytes");
            assert!(!data.starts_with(b"ttcf"), "a single-face file");
            let face = ttf_parser::Face::parse(&data, 0).expect("a font");
            assert!(face.number_of_glyphs() > 0);
            assert_eq!(doc.fonts.face_info(f.face).unwrap().family, f.family);
        }
        // Every run's CSS font names one FontUse, and every FontUse is used.
        let list = codec::decode(&shown.ambd).unwrap();
        let mut used = vec![false; shown.fonts.len()];
        for item in &list.items {
            let Item::Glyphs(run) = item else { continue };
            let css = crate::display::css_font(&list.fonts[run.font.0 as usize], run.size);
            let i = shown
                .fonts
                .iter()
                .position(|f| {
                    let style = if f.italic { "italic " } else { "" };
                    let family = f.family.replace('\\', "\\\\").replace('"', "\\\"");
                    css.starts_with(&format!("{style}{} ", f.weight))
                        && css.ends_with(&format!("px \"{family}\""))
                })
                .unwrap_or_else(|| panic!("{css} has a FontUse"));
            used[i] = true;
        }
        assert!(used.iter().all(|u| *u), "{name}: no unused FontUse");
    }
}

#[cfg(feature = "fallback-fonts")]
#[test]
fn a_font_use_resolves_by_name_in_another_library() {
    let mut lib = FontLibrary::new();
    let ids = lib.add_static_font(crate::fonts::NOTO_SANS_TTF);
    let family = lib.face_info(ids[0]).unwrap().family.clone();
    let font = FontUse {
        family: family.clone(),
        weight: 400,
        italic: false,
        synthetic_bold: false,
        synthetic_italic: false,
        face: crate::text::FaceId(999),
    };
    let doc = Document::open_with_fonts(
        &synth::docx(1, None),
        Some("a.docx"),
        &Limits::default(),
        std::sync::Arc::new(lib),
    )
    .unwrap();
    assert_eq!(
        doc.font_data(&font).as_deref(),
        Some(crate::fonts::NOTO_SANS_TTF)
    );
    let missing = FontUse {
        family: "No Such Family".into(),
        ..font
    };
    assert_eq!(doc.font_data(&missing), None);
}
