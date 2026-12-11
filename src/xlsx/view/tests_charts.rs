//! Charts anchored on worksheets (TASK-807).

use serde_json::json;

use super::{sheet_layout, ViewWorkbook};
use crate::color::Rgba;
use crate::display::{self, DisplayList, Item, Rect};
use crate::numfmt::Locale;
use crate::text::FontLibrary;
use crate::xlsx::test_support::{run, small_book};

fn bars(l: &DisplayList, c: Rgba) -> Vec<Rect> {
    l.items
        .iter()
        .filter_map(|i| match i {
            Item::FillRect { rect, color } if *color == c => Some(*rect),
            _ => None,
        })
        .collect()
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.items
        .iter()
        .filter_map(|i| match i {
            Item::Glyphs(g) => Some(g.text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn a_chart_the_agent_adds_is_drawn_at_its_anchor_from_the_stored_cells() {
    let (out, _) = run(
        &small_book(),
        json!([{ "op": "add_chart", "sheet": "Summary", "type": "column", "title": "Số lượng", "anchor": "D2", "size": [8, 14],
                 "series": [{ "name": "Qty", "categories": "Data!$A$2:$A$5", "values": "Data!$B$2:$B$5" }] }]),
    );
    let wb = ViewWorkbook::from_bytes(out.bytes).unwrap();
    let i = wb.sheet_index("Summary").unwrap();
    let sheet = wb.sheet_at(i).unwrap();
    let fonts = FontLibrary::bundled();
    let charts = wb
        .sheet_charts(i, &sheet_layout(&sheet), &fonts, Locale::EnUs)
        .unwrap();
    assert_eq!(charts.len(), 1);
    let c = &charts[0];
    assert!(c.native);
    assert_eq!(
        (c.from.row, c.from.col, c.from.dx, c.from.dy),
        (1, 3, 0.0, 0.0)
    );
    let to = c.to.unwrap();
    assert_eq!((to.row, to.col), (15, 11));
    // Eight default columns (64 px) by fourteen default rows (20 px).
    assert_eq!((c.width, c.height), (512.0, 280.0));
    assert_eq!((c.list.width, c.list.height), (384.0, 210.0));
    // The agent's first series colour; values 10, 20, 30, 40 read from the cells (the part
    // has no cache).
    let b = bars(&c.list, Rgba::rgb(0x44, 0x72, 0xC4));
    let b: Vec<Rect> = b.into_iter().filter(|r| r.h > 8.0).collect();
    assert_eq!(b.len(), 4, "{b:?}");
    for k in 1..4 {
        assert!((b[k].h / b[0].h - (k + 1) as f32).abs() < 0.01);
    }
    let t = texts(&c.list);
    for s in ["Số lượng", "Item 1", "Item 4"] {
        assert!(t.contains(&s.to_string()), "{s} in {t:?}");
    }
    // Paints on white and survives the canvas codec.
    let p = display::render_pixmap(&c.list, &fonts, 1.0).unwrap();
    assert_eq!(p.pixel(2, 2).unwrap().demultiply().red(), 0xFF);
    assert_eq!(display::decode(&display::encode(&c.list)).unwrap(), c.list);
}

#[test]
fn sheets_without_charts_and_unsupported_charts() {
    let wb = ViewWorkbook::from_bytes(small_book()).unwrap();
    let i = wb.sheet_index("Summary").unwrap();
    let sheet = wb.sheet_at(i).unwrap();
    let fonts = FontLibrary::bundled();
    assert!(wb
        .sheet_charts(i, &sheet_layout(&sheet), &fonts, Locale::EnUs)
        .unwrap()
        .is_empty());

    let book_with = |kind: rust_xlsxwriter::ChartType, series: u16| {
        let mut book = rust_xlsxwriter::Workbook::new();
        let ws = book.add_worksheet();
        for r in 0..4u32 {
            ws.write_number(r, 0, r as f64 + 1.0).unwrap();
            for c in 1..=series {
                ws.write_number(r, c, ((r + 1) * (r + 1)) as f64 + c as f64)
                    .unwrap();
            }
        }
        let mut ch = rust_xlsxwriter::Chart::new(kind);
        for c in 1..=series {
            ch.add_series()
                .set_categories(("Sheet1", 0, 0, 3, 0))
                .set_values(("Sheet1", 0, c, 3, c));
        }
        ch.title().set_name("Phân tán");
        ws.insert_chart(1, 3, &ch).unwrap();
        ViewWorkbook::from_bytes(book.save_to_buffer().unwrap()).unwrap()
    };
    let charts_of = |wb: &ViewWorkbook| {
        let sheet = wb.sheet_at(0).unwrap();
        wb.sheet_charts(0, &sheet_layout(&sheet), &fonts, Locale::ViVn)
            .unwrap()
    };

    // A scatter chart (markers only, as Excel writes it) is drawn natively (TASK-825).
    let charts = charts_of(&book_with(rust_xlsxwriter::ChartType::Scatter, 1));
    assert_eq!(charts.len(), 1);
    assert!(charts[0].native);
    let markers = charts[0]
        .list
        .items
        .iter()
        .filter(
            |i| matches!(i, Item::FillPath { color, .. } if *color == Rgba::rgb(0x4F, 0x81, 0xBD)),
        )
        .count();
    // Four points plus the legend key, in the workbook theme's accent 1 (Office 2007).
    assert_eq!(markers, 5);
    assert!(texts(&charts[0].list).contains(&"Phân tán".to_string()));

    // A stock chart is drawn natively (P-C5).
    let stock = book_with(rust_xlsxwriter::ChartType::Stock, 3);
    let charts = charts_of(&stock);
    assert_eq!(charts.len(), 1);
    assert!(charts[0].native);

    // A type that is not drawn (here the same part turned into a surface chart) is a
    // stand-in naming Excel.
    let mut book = rust_xlsxwriter::Workbook::new();
    let ws = book.add_worksheet();
    for r in 0..4u32 {
        for c in 0..4u16 {
            ws.write_number(r, c, f64::from(r) + f64::from(c)).unwrap();
        }
    }
    let mut ch = rust_xlsxwriter::Chart::new(rust_xlsxwriter::ChartType::Stock);
    for c in 1..=3u16 {
        ch.add_series()
            .set_categories(("Sheet1", 0, 0, 3, 0))
            .set_values(("Sheet1", 0, c, 3, c));
    }
    ch.title().set_name("Phân tán");
    ws.insert_chart(1, 3, &ch).unwrap();
    let mut parts = crate::opc::Parts::open(book.save_to_buffer().unwrap()).unwrap();
    let xml = String::from_utf8(parts.read_raw("xl/charts/chart1.xml").unwrap()).unwrap();
    parts.put_raw(
        "xl/charts/chart1.xml",
        xml.replace("stockChart", "ofPieChart").into_bytes(),
    );
    let surface = ViewWorkbook::from_bytes(parts.finish().unwrap()).unwrap();
    let charts = charts_of(&surface);
    assert_eq!(charts.len(), 1);
    assert!(!charts[0].native);
    let t = texts(&charts[0].list);
    assert!(t.contains(&"Biểu đồ: Phân tán".to_string()), "{t:?}");
    assert!(t.contains(&"Mở bằng Excel để xem".to_string()), "{t:?}");
}

#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn excel_written_column_charts_draw_from_their_caches() {
    let mut book = rust_xlsxwriter::Workbook::new();
    let ws = book.add_worksheet().set_name("Bán hàng").unwrap();
    for r in 0..3u32 {
        ws.write_string(r, 0, format!("Tháng {}", r + 1).as_str())
            .unwrap();
        ws.write_number(r, 1, (r + 1) as f64 * 100.0).unwrap();
    }
    let mut ch = rust_xlsxwriter::Chart::new(rust_xlsxwriter::ChartType::Column);
    ch.add_series()
        .set_categories(("Bán hàng", 0, 0, 2, 0))
        .set_values(("Bán hàng", 0, 1, 2, 1));
    ws.insert_chart_with_offset(4, 1, &ch, 10, 5).unwrap();
    let wb = ViewWorkbook::from_bytes(book.save_to_buffer().unwrap()).unwrap();
    let sheet = wb.sheet_at(0).unwrap();
    let charts = wb
        .sheet_charts(
            0,
            &sheet_layout(&sheet),
            &FontLibrary::bundled(),
            Locale::EnUs,
        )
        .unwrap();
    assert_eq!(charts.len(), 1);
    let c = &charts[0];
    assert!(c.native);
    assert_eq!((c.from.row, c.from.col), (4, 1));
    assert!((c.from.dx - 10.0).abs() < 0.01 && (c.from.dy - 5.0).abs() < 0.01);
    // rust_xlsxwriter's default chart size.
    assert!(
        (c.width - 480.0).abs() < 1.0 && (c.height - 288.0).abs() < 1.0,
        "{} {}",
        c.width,
        c.height
    );
    assert!(texts(&c.list).contains(&"Tháng 2".to_string()));
}

#[test]
fn a_chart_without_series_is_its_blank_frame() {
    // x2t keeps a `.xls` chart it cannot read as a chart part with no `c:ser`.
    let mut book = rust_xlsxwriter::Workbook::new();
    let ws = book.add_worksheet();
    for r in 0..4u32 {
        ws.write_number(r, 0, r as f64 + 1.0).unwrap();
    }
    let mut ch = rust_xlsxwriter::Chart::new(rust_xlsxwriter::ChartType::Column);
    ch.add_series().set_values(("Sheet1", 0, 0, 3, 0));
    ws.insert_chart(1, 3, &ch).unwrap();
    let bytes = book.save_to_buffer().unwrap();
    let part = "xl/charts/chart1.xml";
    // No series; no plot area at all (`<c:chart></c:chart>`).
    for (open, close) in [("<c:ser>", "</c:ser>"), ("<c:chart>", "</c:chart>")] {
        let mut wb = crate::xlsx::Workbook::open(bytes.clone()).unwrap();
        let text = String::from_utf8(wb.read_raw(part).unwrap()).unwrap();
        let (a, b) = (text.find(open).unwrap(), text.rfind(close).unwrap());
        let keep = if open == "<c:chart>" { open } else { "" };
        let stripped = format!("{}{keep}{}", &text[..a], &text[b..]);
        let stripped = if keep.is_empty() {
            stripped.replacen(close, "", 1)
        } else {
            stripped
        };
        wb.put_raw(part, stripped.into_bytes());
        let wb = ViewWorkbook::from_bytes(wb.save().unwrap()).unwrap();
        let sheet = wb.sheet_at(0).unwrap();
        let fonts = FontLibrary::bundled();
        let charts = wb
            .sheet_charts(0, &sheet_layout(&sheet), &fonts, Locale::EnUs)
            .unwrap();
        assert_eq!(charts.len(), 1, "{open}");
        let c = &charts[0];
        assert!(c.native, "{open}");
        // White with a thin border, no stand-in text.
        assert!(texts(&c.list).is_empty(), "{open}: {:?}", texts(&c.list));
        assert!(c
            .list
            .items
            .iter()
            .any(|i| matches!(i, Item::StrokeRect { .. })));
    }
}
