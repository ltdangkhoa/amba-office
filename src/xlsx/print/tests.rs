//! Tests of worksheet printing (TASK-863).

use rust_xlsxwriter::{Chart, ChartType, Format, FormatAlign, FormatBorder, Workbook};

use super::*;
use crate::color::Rgba;
use crate::display::{Item, LinkTarget};

const ACCOUNTING: &str = r#"_(* #,##0_);_(* (#,##0);_(* "-"??_);_(@_)"#;
/// Rows of the BCTC-like sheet; the print area ends at row 150 (0-based 149).
const LAST_ROW: u32 = 149;

/// A balance-sheet-like workbook: merged title rows, a bordered header row repeated on every
/// page, accounting numbers with negatives, a chart, A4 landscape fitted to one page wide,
/// manual breaks before rows 41 and 81, and the footer "Trang &P/&N".
fn bctc() -> Vec<u8> {
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet().set_name("BCTC").unwrap();
    let title = Format::new()
        .set_bold()
        .set_font_size(14)
        .set_align(FormatAlign::Center);
    ws.merge_range(0, 0, 0, 9, "BẢNG CÂN ĐỐI KẾ TOÁN", &title)
        .unwrap();
    ws.merge_range(
        1,
        0,
        1,
        9,
        "Tại ngày 31 tháng 12 năm 2025",
        &Format::new().set_italic().set_align(FormatAlign::Center),
    )
    .unwrap();
    let head = Format::new()
        .set_bold()
        .set_border(FormatBorder::Thin)
        .set_background_color(0xD9E1F2)
        .set_align(FormatAlign::Center);
    for (c, h) in [
        "Mã số",
        "Chỉ tiêu",
        "Thuyết minh",
        "Số cuối năm",
        "Số đầu năm",
        "Quý 1",
        "Quý 2",
        "Quý 3",
        "Quý 4",
        "Chênh lệch",
    ]
    .iter()
    .enumerate()
    {
        ws.write_string_with_format(3, c as u16, *h, &head).unwrap();
    }
    let num = Format::new()
        .set_num_format(ACCOUNTING)
        .set_border(FormatBorder::Thin);
    let txt = Format::new().set_border(FormatBorder::Thin);
    for r in 4..=120u32 {
        ws.write_number_with_format(r, 0, (100 + r) as f64, &txt)
            .unwrap();
        ws.write_string_with_format(r, 1, format!("Chỉ tiêu số {r}").as_str(), &txt)
            .unwrap();
        ws.write_string_with_format(r, 2, "V.01", &txt).unwrap();
        for c in 3..=9u16 {
            let v = (r as f64 * 1_000.0 + c as f64) * if r % 7 == 0 { -1.0 } else { 1.0 };
            ws.write_number_with_format(r, c, v, &num).unwrap();
        }
    }
    ws.write_number_with_format(121, 3, -1_234_567.0, &num)
        .unwrap();
    ws.set_column_width(0, 8).unwrap();
    ws.set_column_width(1, 45).unwrap();
    ws.set_column_width(2, 10).unwrap();
    for c in 3..=9u16 {
        ws.set_column_width(c, 18).unwrap();
    }
    // Chart data off the print area, the chart inside it.
    for (i, q) in ["Q1", "Q2", "Q3", "Q4"].iter().enumerate() {
        ws.write_string(i as u32, 12, *q).unwrap();
        ws.write_number(i as u32, 13, (i + 1) as f64 * 10.0)
            .unwrap();
    }
    let mut ch = Chart::new(ChartType::Column);
    ch.title().set_name("Biểu đồ doanh thu");
    ch.add_series()
        .set_categories(("BCTC", 0, 12, 3, 12))
        .set_values(("BCTC", 0, 13, 3, 13));
    ws.insert_chart(126, 1, &ch).unwrap();

    ws.set_print_area(0, 0, LAST_ROW, 9).unwrap();
    ws.set_repeat_rows(0, 3).unwrap();
    ws.set_landscape();
    ws.set_paper_size(9);
    ws.set_print_fit_to_pages(1, 0);
    ws.set_page_breaks(&[40, 80]).unwrap();
    ws.set_footer("&CTrang &P/&N");
    wb.save_to_buffer().unwrap()
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.items
        .iter()
        .filter_map(|i| match i {
            Item::Glyphs(g) => Some(g.text.trim().to_string()),
            _ => None,
        })
        .collect()
}

fn opts() -> PrintOptions {
    PrintOptions {
        locale: Locale::ViVn,
        now: chrono::NaiveDate::from_ymd_opt(2026, 11, 12)
            .unwrap()
            .and_hms_opt(9, 30, 0),
        ..PrintOptions::default()
    }
}

#[test]
fn reads_the_page_setup_and_print_names() {
    let wb = ViewWorkbook::from_bytes(bctc()).unwrap();
    let s = wb.sheet_at(0).unwrap();
    let ps = s.page_setup();
    assert_eq!(ps.orientation, Orientation::Landscape);
    assert_eq!(ps.paper_size, Some(9));
    assert!(ps.fit_to_page);
    assert_eq!((ps.fit_to_width, ps.fit_to_height), (1, 0));
    assert_eq!(ps.row_breaks, vec![40, 80]);
    assert_eq!(ps.header_footer.odd_footer, "&CTrang &P/&N");
    assert!(!ps.grid_lines);
    let names: Vec<_> = wb
        .defined_names()
        .iter()
        .map(|d| (d.name.as_str(), d.local_sheet))
        .collect();
    assert!(names.contains(&("_xlnm.Print_Area", Some(0))), "{names:?}");
    assert!(
        names.contains(&("_xlnm.Print_Titles", Some(0))),
        "{names:?}"
    );
}

#[test]
fn paginates_by_breaks_with_repeated_titles_fitted_to_one_page_wide() {
    let wb = ViewWorkbook::from_bytes(bctc()).unwrap();
    let plan = sheet_plan(&wb, 0, &opts()).unwrap();
    // A4 landscape.
    assert!((plan.paper_width - 841.89).abs() < 0.1 && (plan.paper_height - 595.28).abs() < 0.1);
    assert!(
        plan.scale < 1.0 && plan.scale >= 0.5,
        "fitted to one page wide: {}",
        plan.scale
    );
    assert_eq!(plan.title_rows, Some(Band::new(0, 3)));
    assert_eq!(plan.areas, vec![CellRange::parse("A1:J150").unwrap()]);
    // One band of columns: every page shows A:J.
    assert!(plan
        .pages
        .iter()
        .all(|p| *p.cols.last().unwrap() == Band::new(0, 9)));
    let bodies: Vec<Band> = plan.pages.iter().map(|p| *p.rows.last().unwrap()).collect();
    assert_eq!(bodies[0], Band::new(0, 39), "manual break before row 41");
    assert_eq!(bodies[1], Band::new(40, 79), "manual break before row 81");
    assert_eq!(bodies[2].first, 80);
    assert_eq!(bodies.last().unwrap().last, LAST_ROW);
    for w in bodies.windows(2) {
        assert_eq!(
            w[0].last + 1,
            w[1].first,
            "no row lost or repeated: {bodies:?}"
        );
    }
    assert!(
        plan.pages.len() >= 4,
        "rows 81–150 need an automatic break: {bodies:?}"
    );
    // The title rows repeat on every page after the first.
    assert_eq!(plan.pages[0].rows.len(), 1);
    assert!(plan.pages[1..].iter().all(|p| p.rows[0] == Band::new(0, 3)));

    // A larger scale would need two pages wide.
    let mut wider = opts();
    wider.scale = Some(100);
    let p100 = sheet_plan(&wb, 0, &wider).unwrap();
    assert!(p100.pages.iter().any(|p| p.cols.last().unwrap().last < 9));
}

#[test]
fn paints_titles_formatted_numbers_borders_chart_and_footer_on_each_page() {
    let wb = ViewWorkbook::from_bytes(bctc()).unwrap();
    let pages = sheet_pages(&wb, 0, &opts(), bundled_fonts()).unwrap();
    let n = pages.len();
    assert!(n >= 4);
    for (i, p) in pages.iter().enumerate() {
        assert!((p.width - 841.89).abs() < 0.1 && (p.height - 595.28).abs() < 0.1);
        let t = texts(p);
        assert!(
            t.iter().any(|s| s == "BẢNG CÂN ĐỐI KẾ TOÁN"),
            "page {}: {t:?}",
            i + 1
        );
        assert!(
            t.iter().any(|s| s == "Chỉ tiêu"),
            "header row on page {}",
            i + 1
        );
        assert!(
            t.iter().any(|s| *s == format!("Trang {}/{n}", i + 1)),
            "footer of page {}: {t:?}",
            i + 1
        );
        assert!(
            p.items.iter().any(|i| matches!(i, Item::StrokePath { stroke, .. } if (stroke.width - 0.6).abs() < 1e-3)),
            "thin borders"
        );
    }
    let t0 = texts(&pages[0]);
    assert!(t0.iter().any(|s| s == "Chỉ tiêu số 39"));
    assert!(
        !t0.iter().any(|s| s == "Chỉ tiêu số 40"),
        "row 41 starts page 2"
    );
    // Accounting format in Vietnamese: thousands with dots, negatives in parentheses.
    assert!(t0.iter().any(|s| s == "4.003"), "{t0:?}");
    assert!(t0.iter().any(|s| s == "(7.003)"), "{t0:?}");
    let all: Vec<String> = pages.iter().flat_map(texts).collect();
    assert!(all.iter().any(|s| s == "(1.234.567)"));
    // The chart on the page holding row 127.
    let last = texts(pages.last().unwrap());
    assert!(last.iter().any(|s| s == "Biểu đồ doanh thu"), "{last:?}");
    // No gridlines unless asked.
    assert!(!pages[0].items.iter().any(
        |i| matches!(i, Item::StrokePath { color, .. } if *color == Rgba::rgb(0xA6, 0xA6, 0xA6))
    ));
    let mut grid = opts();
    grid.grid_lines = Some(true);
    let g = sheet_pages(&wb, 0, &grid, bundled_fonts()).unwrap();
    assert!(g[0].items.iter().any(
        |i| matches!(i, Item::StrokePath { color, .. } if *color == Rgba::rgb(0xA6, 0xA6, 0xA6))
    ));
}

#[cfg(feature = "pdf")]
#[test]
fn writes_a_pdf_that_parses_with_every_page_landscape_a4() {
    let bytes = workbook_pdf(bctc(), &SheetSelection::All, &opts()).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    let doc = lopdf::Document::load_mem(&bytes).unwrap();
    let wb = ViewWorkbook::from_bytes(bctc()).unwrap();
    let plan = sheet_plan(&wb, 0, &opts()).unwrap();
    assert_eq!(doc.get_pages().len(), plan.pages.len());
    for id in doc.get_pages().values() {
        let mb = doc
            .get_dictionary(*id)
            .unwrap()
            .get(b"MediaBox")
            .unwrap()
            .as_array()
            .unwrap();
        let n = |o: &lopdf::Object| {
            o.as_float()
                .or_else(|_| o.as_i64().map(|i| i as f32))
                .unwrap()
        };
        let (w, h) = (n(&mb[2]) - n(&mb[0]), n(&mb[3]) - n(&mb[1]));
        assert!(w > h && (w - 841.89).abs() < 1.0, "{w}x{h}");
    }
    assert!(workbook_pdf(
        bctc(),
        &SheetSelection::Named(vec!["Không có".into()]),
        &opts()
    )
    .is_err());
}

#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn overrides_change_the_layout_without_the_file() {
    let wb = ViewWorkbook::from_bytes(bctc()).unwrap();
    let mut o = opts();
    o.orientation = Some(Orientation::Portrait);
    o.print_area = Some("A1:D60".into());
    o.title_rows = Some(String::new());
    o.scale = Some(100);
    let plan = sheet_plan(&wb, 0, &o).unwrap();
    assert!(plan.paper_height > plan.paper_width);
    assert_eq!(plan.scale, 1.0);
    assert_eq!(plan.title_rows, None);
    assert_eq!(plan.areas, vec![CellRange::parse("A1:D60").unwrap()]);
    // Manual breaks hold without fitting.
    assert_eq!(*plan.pages[0].rows.last().unwrap(), Band::new(0, 39));
    assert!(plan.pages.iter().all(|p| p.rows.len() == 1));

    // Headings: column letters and row numbers.
    o.headings = Some(true);
    let page = &sheet_pages(&wb, 0, &o, bundled_fonts()).unwrap()[0];
    let t = texts(page);
    for label in ["A", "D", "1", "40"] {
        assert!(t.iter().any(|s| s == label), "{label}: {t:?}");
    }
}

#[test]
fn the_used_range_prints_without_a_print_area_and_hidden_rows_are_skipped() {
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.write_string(0, 0, "Tiêu đề rất dài tràn sang các ô trống bên phải")
        .unwrap();
    ws.write_number(2, 1, 1.5).unwrap();
    ws.write_string(3, 0, "ẩn").unwrap();
    ws.set_row_hidden(3).unwrap();
    ws.write_number(5, 3, 12_345_678_901.0).unwrap();
    ws.set_column_width(3, 3).unwrap();
    let bytes = wb.save_to_buffer().unwrap();
    let view = ViewWorkbook::from_bytes(bytes.clone()).unwrap();
    let plan = sheet_plan(&view, 0, &PrintOptions::default()).unwrap();
    assert_eq!(plan.areas, vec![CellRange::parse("A1:D6").unwrap()]);
    assert_eq!(plan.pages.len(), 1);
    // Letter or A4 portrait: the default is A4.
    assert!((plan.paper_width - 595.28).abs() < 0.1);
    let page = &sheet_pages(&view, 0, &PrintOptions::default(), bundled_fonts()).unwrap()[0];
    let t = texts(page);
    assert!(
        t.iter().any(|s| s.starts_with("Tiêu đề rất dài")),
        "overflowing text kept whole"
    );
    assert!(!t.iter().any(|s| s == "ẩn"), "hidden row");
    assert!(
        t.iter()
            .any(|s| !s.is_empty() && s.chars().all(|c| c == '#')),
        "number too wide: {t:?}"
    );
    // Nothing to print.
    #[cfg(feature = "pdf")]
    {
        let mut empty = Workbook::new();
        empty.add_worksheet();
        assert!(workbook_pdf(
            empty.save_to_buffer().unwrap(),
            &SheetSelection::All,
            &PrintOptions::default()
        )
        .is_err());
    }
}

#[cfg(feature = "pdf")]
#[test]
fn a_5000_row_sheet_renders_quickly() {
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    let num = Format::new()
        .set_num_format("#,##0.00")
        .set_border(FormatBorder::Thin);
    for r in 0..5_000u32 {
        ws.write_string(r, 0, format!("Khách hàng {r}").as_str())
            .unwrap();
        for c in 1..8u16 {
            ws.write_number_with_format(r, c, r as f64 * 3.7 + c as f64, &num)
                .unwrap();
        }
    }
    ws.set_column_width(0, 20).unwrap();
    let bytes = wb.save_to_buffer().unwrap();
    let _ = bundled_fonts();
    let started = std::time::Instant::now();
    let pdf = workbook_pdf(bytes, &SheetSelection::All, &PrintOptions::default()).unwrap();
    let elapsed = started.elapsed();
    let pages = lopdf::Document::load_mem(&pdf).unwrap().get_pages().len();
    eprintln!(
        "5,000 rows x 8 cols: {pages} pages, {} KB, {elapsed:?}",
        pdf.len() / 1024
    );
    assert!(pages > 50);
    // 1.6 s in the test profile (this crate at opt-level 2); the release build is faster.
    assert!(elapsed.as_secs_f64() < 15.0, "{elapsed:?}");
}

#[test]
fn one_page_of_the_job_is_painted_on_its_own_with_job_numbering() {
    let mut book = Workbook::new();
    let a = book.add_worksheet().set_name("A").unwrap();
    for r in 0..120u32 {
        a.write_string(r, 0, format!("dòng {r}").as_str()).unwrap();
    }
    a.set_footer("&CTrang &P/&N");
    book.add_worksheet()
        .set_name("B")
        .unwrap()
        .write_string(0, 0, "trang B")
        .unwrap();
    let wb = ViewWorkbook::from_bytes(book.save_to_buffer().unwrap()).unwrap();
    let o = opts();
    let plans = workbook_plans(&wb, &SheetSelection::All, &o).unwrap();
    let total: usize = plans.iter().map(|p| p.pages.len()).sum();
    assert_eq!(plans.len(), 2);
    assert!(plans[0].pages.len() >= 2 && plans[1].pages.len() == 1);
    let last = workbook_page(&wb, &SheetSelection::All, &o, bundled_fonts(), total - 1).unwrap();
    assert!(texts(&last).iter().any(|t| t == "trang B"));
    let second = workbook_page(&wb, &SheetSelection::All, &o, bundled_fonts(), 1).unwrap();
    let own = &sheet_pages(&wb, 0, &o, bundled_fonts()).unwrap()[1];
    assert_eq!(texts(&second).first(), texts(own).first());
    assert!(
        texts(&second)
            .iter()
            .any(|t| t == &format!("Trang 2/{total}")),
        "{:?}",
        texts(&second)
    );
    assert!(workbook_page(&wb, &SheetSelection::All, &o, bundled_fonts(), total).is_err());
}

#[test]
fn a_written_page_setup_passes_the_gate_and_prints_as_written() {
    use crate::xlsx::test_support::{part_text, run};
    let mut book = Workbook::new();
    let s = book.add_worksheet().set_name("Bảng lương").unwrap();
    for r in 0..80u32 {
        for c in 0..6u16 {
            s.write_string(r, c, format!("ô {r}-{c}").as_str()).unwrap();
        }
    }
    let input = book.save_to_buffer().unwrap();
    let (out, _) = run(
        &input,
        serde_json::json!([{ "op": "set_page_setup", "sheet": "Bảng lương", "setup": {
            "orientation": "landscape", "paperSize": 8, "fitToWidth": 1, "fitToHeight": 0,
            "gridLines": true, "headings": true, "margins": [0.25, 0.25, 0.75, 0.75, 0.3, 0.3],
            "printArea": "A1:D60", "titleRows": "1:2", "titleCols": "A:A"
        }}]),
    );
    let xml = part_text(&out.bytes, "xl/worksheets/sheet1.xml");
    assert!(xml.contains("fitToPage=\"1\""), "{xml}");
    let wbx = part_text(&out.bytes, "xl/workbook.xml");
    assert!(wbx.contains("'Bảng lương'!$A$1:$D$60"), "{wbx}");
    let wb = ViewWorkbook::from_bytes(out.bytes.clone()).unwrap();
    let plan = sheet_plan(&wb, 0, &opts()).unwrap();
    let st = &plan.setup;
    assert_eq!(st.orientation, Orientation::Landscape);
    assert_eq!(st.paper_size, Some(8));
    assert!(st.fit_to_page && st.fit_to_width == 1 && st.fit_to_height == 0);
    assert!(st.grid_lines && st.headings);
    assert_eq!(st.margins.left, 0.25);
    assert_eq!(plan.areas, vec![CellRange::parse("A1:D60").unwrap()]);
    assert_eq!(plan.title_rows, Some(Band::new(0, 1)));
    assert_eq!(plan.title_cols, Some(Band::new(0, 0)));
    assert!(plan.paper_width > plan.paper_height);

    // A scale turns fitting off; clearing the area and the title rows keeps the title columns.
    let (out2, _) = run(
        &out.bytes,
        serde_json::json!([{ "op": "set_page_setup", "sheet": "Bảng lương", "setup": {
            "scale": 80, "printArea": "", "titleRows": "", "gridLines": false
        }}]),
    );
    let wb = ViewWorkbook::from_bytes(out2.bytes).unwrap();
    let plan = sheet_plan(&wb, 0, &opts()).unwrap();
    assert!(!plan.setup.fit_to_page && plan.setup.scale == 80 && !plan.setup.grid_lines);
    assert_eq!(plan.areas[0].last_row, 79);
    assert_eq!(
        (plan.title_rows, plan.title_cols),
        (None, Some(Band::new(0, 0)))
    );

    // Bad references are refused before anything is written.
    let bad = crate::xlsx::test_support::try_run(
        &input,
        serde_json::json!([{ "op": "set_page_setup", "sheet": "Bảng lương", "setup": { "printArea": "zz" } }]),
    );
    assert!(bad.is_err());
}

#[cfg(feature = "pdf")]
/// The PDF outline's top-level titles and their page numbers (1-based), in order (TASK-868).
fn outline_titles(doc: &lopdf::Document) -> Vec<(String, usize)> {
    let pages: Vec<lopdf::ObjectId> = doc.get_pages().values().copied().collect();
    let root = doc
        .catalog()
        .unwrap()
        .get(b"Outlines")
        .unwrap()
        .as_reference()
        .unwrap();
    let mut cur = doc
        .get_dictionary(root)
        .unwrap()
        .get(b"First")
        .ok()
        .map(|o| o.as_reference().unwrap());
    let mut out = Vec::new();
    while let Some(id) = cur {
        let d = doc.get_dictionary(id).unwrap();
        let title = lopdf::decode_text_string(d.get(b"Title").unwrap()).unwrap();
        let page = d.get(b"Dest").unwrap().as_array().unwrap()[0]
            .as_reference()
            .unwrap();
        out.push((title, pages.iter().position(|p| *p == page).unwrap() + 1));
        cur = d.get(b"Next").ok().map(|o| o.as_reference().unwrap());
    }
    out
}

#[cfg(feature = "pdf")]
#[test]
fn the_outline_has_one_entry_per_printed_sheet() {
    let mut wb = Workbook::new();
    for (name, rows) in [("CĐKT", 70u32), ("KQKD", 5), ("Trống", 0), ("LCTT", 3)] {
        let ws = wb.add_worksheet().set_name(name).unwrap();
        for r in 0..rows {
            ws.write_string(r, 0, format!("{name} dòng {r}")).unwrap();
        }
    }
    let bytes = workbook_pdf(wb.save_to_buffer().unwrap(), &SheetSelection::All, &opts()).unwrap();
    let doc = lopdf::Document::load_mem(&bytes).unwrap();
    let titles = outline_titles(&doc);
    let names: Vec<&str> = titles.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(
        names,
        vec!["CĐKT", "KQKD", "LCTT"],
        "an empty sheet prints nothing"
    );
    assert_eq!(titles[0].1, 1);
    assert!(
        titles[1].1 > titles[0].1 && titles[2].1 == titles[1].1 + 1,
        "{titles:?}"
    );
}

/// A workbook with an external link (A1), an internal link to the second sheet (B2) and a
/// merged link cell (A4:C4 on the first sheet).
fn linked() -> Vec<u8> {
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet().set_name("Tổng").unwrap();
    ws.write_url(0, 0, "https://example.com/a?x=1").unwrap();
    ws.write_url(1, 1, "internal:'Chi tiết'!A1").unwrap();
    ws.merge_range(3, 0, 3, 2, "", &Format::new()).unwrap();
    ws.write_url(3, 0, "mailto:ke.toan@example.com").unwrap();
    let ws = wb.add_worksheet().set_name("Chi tiết").unwrap();
    ws.write_string(0, 0, "Chi tiết").unwrap();
    wb.save_to_buffer().unwrap()
}

#[test]
fn cell_hyperlinks_become_display_list_links() {
    let wb = ViewWorkbook::from_bytes(linked()).unwrap();
    let sheet = wb.sheet_at(0).unwrap();
    assert_eq!(sheet.hyperlinks().len(), 3);
    assert_eq!(
        sheet.hyperlinks()[0].url.as_deref(),
        Some("https://example.com/a?x=1")
    );
    assert_eq!(
        sheet.hyperlinks()[1].location.as_deref(),
        Some("'Chi tiết'!A1")
    );

    let page = &sheet_pages(&wb, 0, &opts(), bundled_fonts()).unwrap()[0];
    assert_eq!(page.links.len(), 3, "{:?}", page.links);
    let a1 = &page.links[0];
    assert_eq!(
        a1.target,
        LinkTarget::Uri("https://example.com/a?x=1".into())
    );
    assert!(
        a1.rect.x > 0.0 && a1.rect.w > 20.0 && a1.rect.h > 5.0,
        "{a1:?}"
    );
    let b2 = &page.links[1];
    assert_eq!(b2.target, LinkTarget::Anchor("sheet:Chi tiết".into()));
    assert!(
        b2.rect.x > a1.rect.x && b2.rect.y > a1.rect.y,
        "{b2:?} below and right of {a1:?}"
    );
    let merged = page
        .links
        .iter()
        .find(|l| l.target == LinkTarget::Uri("mailto:ke.toan@example.com".into()))
        .unwrap();
    assert!(
        merged.rect.w > 2.5 * a1.rect.w * 0.9,
        "the merge's width, not one cell: {merged:?}"
    );
}

#[cfg(feature = "pdf")]
#[test]
fn the_pdf_has_uri_and_sheet_destination_annotations() {
    let bytes = workbook_pdf(linked(), &SheetSelection::All, &opts()).unwrap();
    let doc = lopdf::Document::load_mem(&bytes).unwrap();
    let pages: Vec<_> = doc.get_pages().values().copied().collect();
    assert_eq!(pages.len(), 2);
    let annots = doc
        .get_dictionary(pages[0])
        .unwrap()
        .get(b"Annots")
        .unwrap()
        .as_array()
        .unwrap()
        .clone();
    let mut uris = Vec::new();
    let mut dests = 0;
    for a in annots {
        let d = doc.get_dictionary(a.as_reference().unwrap()).unwrap();
        if let Ok(act) = d.get(b"A").and_then(|a| a.as_dict()) {
            uris.push(
                String::from_utf8_lossy(act.get(b"URI").unwrap().as_str().unwrap()).into_owned(),
            );
        }
        if let Ok(dest) = d.get(b"Dest").and_then(|a| a.as_array()) {
            assert_eq!(
                dest[0].as_reference().unwrap(),
                pages[1],
                "jumps to the second sheet"
            );
            dests += 1;
        }
    }
    assert_eq!(
        uris,
        vec!["https://example.com/a?x=1", "mailto:ke.toan@example.com"]
    );
    assert_eq!(dests, 1);
}
