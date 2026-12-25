//! Tests of the read-only grid (`sheet_layout`, `sheet_tile`, `sheet_fonts`, `sheet_find`)
//! and of `page_text` on synthetic files.

use std::time::Instant;

use super::synth;
use super::*;
use crate::numfmt::Locale;
use crate::xlsx::tile_codec::{decode_tile, encode_tile, DecodedValue};
use crate::xlsx::view::{sheet_layout, ViewWorkbook};

fn open(bytes: &[u8], name: &str) -> Document {
    Document::open(bytes, Some(name), &Limits::default()).expect("opens")
}

/// "Data" (styles, a merge, a frozen pane), "Secret" (hidden), "Third" (fruit names).
fn book() -> Vec<u8> {
    use rust_xlsxwriter::{Format, Workbook};
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet().set_name("Data").unwrap();
    let bold = Format::new().set_bold();
    let italic = Format::new().set_italic().set_font_name("Arial");
    let money = Format::new().set_num_format("#,##0.00");
    ws.write_string_with_format(0, 0, "Name", &bold).unwrap();
    ws.write_string_with_format(0, 1, "Amount", &bold).unwrap();
    for r in 1..8u32 {
        ws.write_string_with_format(r, 0, format!("Row {r}"), &italic)
            .unwrap();
        ws.write_number_with_format(r, 1, 1234.5 * f64::from(r), &money)
            .unwrap();
    }
    ws.merge_range(9, 0, 9, 2, "Merged total", &bold).unwrap();
    ws.set_freeze_panes(1, 1).unwrap();
    let ws = wb.add_worksheet().set_name("Secret").unwrap();
    ws.write_string(0, 0, "HiddenSheet").unwrap();
    ws.set_hidden(true);
    let ws = wb.add_worksheet().set_name("Third").unwrap();
    ws.write_string(0, 0, "ThirdSheet").unwrap();
    for (r, t) in ["Apple pie", "apple", "APPLE", "pineapple", "pear"]
        .iter()
        .enumerate()
    {
        ws.write_string(r as u32 + 1, 1, *t).unwrap();
    }
    wb.save_to_buffer().unwrap()
}

/// A Word document of three short paragraphs.
#[cfg(feature = "fallback-fonts")]
fn three_paragraphs() -> Vec<u8> {
    use std::io::Read;
    let bytes = synth::docx(1, None);
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut entries = Vec::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).unwrap();
        let mut data = Vec::new();
        f.read_to_end(&mut data).unwrap();
        let name = f.name().unwrap().to_string();
        if name == "word/document.xml" {
            let xml = String::from_utf8(data).unwrap();
            let (head, rest) = xml.split_once("<w:body>").unwrap();
            let tail = &rest[rest.find("<w:sectPr>").unwrap()..];
            let p = |t: &str| format!("<w:p><w:r><w:t>{t}</w:t></w:r></w:p>");
            let body = ["Alpha first paragraph", "Bravo second one", "Charlie third"]
                .map(p)
                .concat();
            data = format!("{head}<w:body>{body}{tail}").into_bytes();
        }
        entries.push((name, data));
    }
    synth::package(&entries)
}

#[test]
fn sheet_layout_is_the_view_layout_of_the_visible_sheet() {
    let bytes = book();
    let wb =
        ViewWorkbook::from_shared_with_limits(Arc::from(bytes.as_slice()), &Default::default())
            .unwrap();
    let mut doc = open(&bytes, "b.xlsx");
    // A short sheet's head is the whole sheet: the layout is complete at once.
    let first = doc.sheet_layout(0).unwrap();
    assert!(first.complete && first.rows_read.is_none());
    assert_eq!(first.layout, sheet_layout(&wb.sheet_at(0).unwrap()));
    // The hidden tab is skipped: visible sheet 1 is tab 2.
    assert_eq!(
        doc.sheet_layout(1).unwrap().layout,
        sheet_layout(&wb.sheet_at(2).unwrap())
    );
    let layout = doc.sheet_layout(0).unwrap().layout;
    assert_eq!(layout.frozen.map(|f| (f.rows, f.cols)), Some((1, 1)));
    assert!(layout
        .merges
        .iter()
        .any(|m| (m.first_row, m.first_col, m.last_row, m.last_col) == (9, 0, 9, 2)));

    let json: serde_json::Value = serde_json::from_str(&doc.sheet_layout_json(1).unwrap()).unwrap();
    assert_eq!(json["sheetNames"], serde_json::json!(["Data", "Third"]));
    assert_eq!(json["sheetIndex"], 1);
    assert_eq!(
        json["formatVersion"],
        crate::xlsx::tile_codec::TILE_FORMAT_VERSION
    );
    assert_eq!(super::TILE_FORMAT_VERSION, 1);
    assert_eq!(json["date1904"], false);
    assert_eq!(json["complete"], true);
    assert!(json["rowsRead"].is_null());
    assert!(json["defaultRowHeight"].as_f64().unwrap() > 0.0);
    assert!(json["showGridLines"].as_bool().unwrap());
    let data: serde_json::Value = serde_json::from_str(&doc.sheet_layout_json(0).unwrap()).unwrap();
    assert_eq!(data["frozen"]["rows"], 1);
    assert_eq!(data["merges"][0]["firstRow"], 9);
    assert_eq!(data["lastRow"], 9);

    assert_eq!(doc.sheet_layout(2), Err(Error::OutOfRange));
    assert_eq!(doc.sheet_layout_json(2), Err(Error::OutOfRange));
}

#[test]
fn sheet_tile_decodes_to_the_cells_styles_merge_and_frozen_pane() {
    let bytes = book();
    let mut doc = open(&bytes, "b.xlsx");
    let tile = doc.sheet_tile(0, 0..20, 0..5).unwrap();

    // The same bytes as the codec writes from the view.
    let wb =
        ViewWorkbook::from_shared_with_limits(Arc::from(bytes.as_slice()), &Default::default())
            .unwrap();
    let table = wb.style_table(Locale::EnUs).unwrap();
    assert_eq!(
        tile,
        encode_tile(&wb.sheet_at(0).unwrap(), &table, 0, 0..20, 0..5)
    );

    let t = decode_tile(&tile).unwrap();
    assert_eq!(
        (t.sheet, t.row0, t.col0, t.row_count, t.col_count),
        (0, 0, 0, 20, 5)
    );
    assert_eq!((t.frozen_rows, t.frozen_cols), (1, 1));
    assert!(t
        .merges
        .iter()
        .any(|m| (m.first_row, m.first_col, m.last_row, m.last_col) == (9, 0, 9, 2)));
    let cell = |r: u32, c: u32| t.cells.iter().find(|x| (x.row, x.col) == (r, c)).unwrap();
    let name = cell(0, 0);
    assert_eq!(name.value, DecodedValue::Text("Name".into()));
    assert_eq!(t.styles[name.style as usize].font_flags & 1, 1, "bold");
    let row = cell(1, 0);
    assert_eq!(t.styles[row.style as usize].font_flags & 2, 2, "italic");
    assert_eq!(t.styles[row.style as usize].font_name, "Arial");
    let amount = cell(2, 1);
    assert_eq!(amount.value, DecodedValue::Number(2469.0));
    assert_eq!(amount.text.as_deref(), Some("2,469.00"));
    assert_eq!(cell(9, 0).text.as_deref(), Some("Merged total"));

    // A window of the next rows, then the locale's separators.
    let next = decode_tile(&doc.sheet_tile(0, 5..8, 0..2).unwrap()).unwrap();
    assert_eq!(next.cells.first().map(|c| (c.row, c.col)), Some((5, 0)));
    doc.set_locale(Locale::ViVn);
    assert_eq!(doc.locale(), Locale::ViVn);
    let vi = decode_tile(&doc.sheet_tile(0, 2..3, 1..2).unwrap()).unwrap();
    assert_eq!(vi.cells[0].text.as_deref(), Some("2.469,00"));
}

#[test]
fn the_hidden_sheet_is_skipped_and_other_formats_are_refused() {
    let mut doc = open(&book(), "b.xlsx");
    let t = decode_tile(&doc.sheet_tile(1, 0..10, 0..3).unwrap()).unwrap();
    assert_eq!(t.sheet, 1);
    let texts: Vec<_> = t.cells.iter().filter_map(|c| c.text.clone()).collect();
    assert!(texts.contains(&"ThirdSheet".to_string()), "{texts:?}");
    assert!(!texts.contains(&"HiddenSheet".to_string()));
    assert_eq!(doc.sheet_tile(2, 0..1, 0..1), Err(Error::OutOfRange));
    assert_eq!(doc.sheet_fonts(2), Err(Error::OutOfRange));
    assert_eq!(
        doc.sheet_find(2, "x", FindOptions::default()),
        Err(Error::OutOfRange)
    );

    let mut word = open(&synth::docx(1, None), "a.docx");
    let no = Error::Unsupported(Format::Docx);
    assert_eq!(word.sheet_layout(0).unwrap_err(), no);
    assert_eq!(word.sheet_layout_json(0).unwrap_err(), no);
    assert_eq!(word.sheet_tile(0, 0..1, 0..1).unwrap_err(), no);
    assert_eq!(word.sheet_fonts(0).unwrap_err(), no);
    let find = word.sheet_find(0, "a", FindOptions::default());
    assert_eq!(find.unwrap_err(), no);
    assert_eq!(word.sheet_page_text(0, 0).unwrap_err(), no);
}

#[cfg(feature = "fallback-fonts")]
#[test]
fn sheet_fonts_cover_every_font_a_tile_names_and_have_data() {
    let mut doc = open(&book(), "b.xlsx");
    let fonts = doc.sheet_fonts(0).unwrap();
    let t = decode_tile(&doc.sheet_tile(0, 0..20, 0..5).unwrap()).unwrap();
    assert!(!t.styles.is_empty());
    for s in &t.styles {
        let (bold, italic) = (s.font_flags & 1 != 0, s.font_flags & 2 != 0);
        let weight = if bold { 700 } else { 400 };
        let f = fonts
            .iter()
            .find(|f| f.family == s.font_name && f.weight == weight && f.italic == italic)
            .unwrap_or_else(|| panic!("{} {weight} {italic} in {fonts:?}", s.font_name));
        let data = doc.font_data(f).expect("font bytes");
        assert!(data.len() > 1000);
    }
    assert!(fonts.iter().any(|f| f.family == "Arial" && f.italic));
    // Distinct.
    for (i, a) in fonts.iter().enumerate() {
        assert!(!fonts[i + 1..]
            .iter()
            .any(|b| (&a.family, a.weight, a.italic) == (&b.family, b.weight, b.italic)));
    }
}

/// A host without Calibri (viewer 0.7c, "Total deb it"): bold Calibri cells resolve to a
/// static face of another family with no bold, emboldened (Fira Mono Medium stands in for a
/// system face). The grid's `FontUse` must name it as the grid's
/// CSS font asks (`bold … "Calibri"`) and serve the same bytes as the regular variant, since
/// both register at weight 400 under "Calibri": one face for measuring and drawing.
#[cfg(feature = "fallback-fonts")]
#[test]
fn bold_cells_without_their_font_name_one_face_as_the_grid_asks() {
    use rust_xlsxwriter::{Format, Workbook};
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    let bold = Format::new().set_bold().set_font_name("Calibri");
    ws.write_string(0, 0, "Note").unwrap();
    ws.write_string_with_format(1, 0, "Total debit", &bold)
        .unwrap();
    ws.write_string_with_format(2, 0, "Total credit", &bold)
        .unwrap();
    let bytes = wb.save_to_buffer().unwrap();
    let mut lib = FontLibrary::new();
    lib.add_static_font(crate::fonts::FIRA_MONO_TTF);
    let mut doc =
        Document::open_with_fonts(&bytes, Some("t.xlsx"), &Limits::default(), Arc::new(lib))
            .unwrap();

    let fonts = doc.sheet_fonts(0).unwrap();
    let t = decode_tile(&doc.sheet_tile(0, 0..3, 0..1).unwrap()).unwrap();
    let mut used = Vec::new();
    for s in &t.styles {
        let (b, i) = (s.font_flags & 1 != 0, s.font_flags & 2 != 0);
        let w = if b { 700 } else { 400 };
        let f = fonts
            .iter()
            .find(|f| f.family == s.font_name && f.weight == w && f.italic == i)
            .unwrap_or_else(|| panic!("{} {w} {i} in {fonts:?}", s.font_name));
        used.push(f.clone());
    }
    let bold_use = used.iter().find(|f| f.weight == 700).expect("a bold style");
    let plain_use = used
        .iter()
        .find(|f| f.weight == 400)
        .expect("a regular style");
    assert_eq!(bold_use.family, "Calibri");
    assert!(bold_use.synthetic_bold, "no bold face: {bold_use:?}");
    assert!(!plain_use.synthetic_bold);
    let face = Some(crate::fonts::FIRA_MONO_TTF.to_vec());
    assert_eq!(doc.font_data(bold_use), face);
    assert_eq!(doc.font_data(plain_use), face);

    // The printed page draws the bold cells with the same face, emboldened the same way.
    let page = doc.sheet_page_display(0, 0).unwrap();
    let printed = page
        .fonts
        .iter()
        .find(|f| f.weight == 700)
        .expect("bold runs");
    assert!(printed.synthetic_bold);
    assert_eq!(doc.font_data(printed), face);
}

#[test]
fn sheet_find_matches_case_and_whole_cells_and_truncates() {
    let bytes = book();
    let mut doc = open(&bytes, "b.xlsx");
    let all = doc.sheet_find(1, "apple", FindOptions::default()).unwrap();
    assert_eq!(all.cells, vec![(1, 1), (2, 1), (3, 1), (4, 1)]);
    assert!(!all.truncated);
    let exact = FindOptions::default().with_case_sensitive(true);
    assert_eq!(
        doc.sheet_find(1, "apple", exact).unwrap().cells,
        vec![(2, 1), (4, 1)]
    );
    let whole = FindOptions::default().with_whole_cell(true);
    assert_eq!(
        doc.sheet_find(1, "APPLE", whole).unwrap().cells,
        vec![(2, 1), (3, 1)]
    );
    let both = whole.with_case_sensitive(true);
    assert_eq!(
        doc.sheet_find(1, "APPLE", both).unwrap().cells,
        vec![(3, 1)]
    );
    assert!(doc
        .sheet_find(1, "", FindOptions::default())
        .unwrap()
        .cells
        .is_empty());
    // Shown text: the number format applied.
    assert_eq!(
        doc.sheet_find(0, "2,469.00", whole).unwrap().cells,
        vec![(2, 1)]
    );

    let two = Limits::default().with_max_find_results(2);
    let mut capped = Document::open(&bytes, Some("b.xlsx"), &two).unwrap();
    let cut = capped
        .sheet_find(1, "apple", FindOptions::default())
        .unwrap();
    assert_eq!(cut.cells, vec![(1, 1), (2, 1)]);
    assert!(cut.truncated);
}

#[test]
fn sheet_tile_and_find_honour_cancel_and_deadline() {
    let mut doc = open(&book(), "b.xlsx");
    let token = Cancel::new();
    token.cancel();
    doc.set_cancel(Some(&token));
    assert_eq!(doc.sheet_tile(0, 0..10, 0..3), Err(Error::Cancelled));
    assert_eq!(
        doc.sheet_find(0, "Row", FindOptions::default()),
        Err(Error::Cancelled)
    );
    assert_eq!(doc.sheet_fonts(0), Err(Error::Cancelled));
    doc.set_cancel(None);
    doc.set_deadline(Some(Instant::now()));
    assert_eq!(doc.sheet_tile(0, 0..10, 0..3), Err(Error::Timeout));
    assert_eq!(
        doc.sheet_find(0, "Row", FindOptions::default()),
        Err(Error::Timeout)
    );
    assert_eq!(doc.sheet_layout(0), Err(Error::Timeout));
    // The document stays usable.
    doc.set_deadline(None);
    assert!(decode_tile(&doc.sheet_tile(0, 0..10, 0..3).unwrap()).is_ok());
    assert_eq!(
        doc.sheet_find(0, "Row", FindOptions::default())
            .unwrap()
            .cells
            .len(),
        7
    );
    // Cancelled after the workbook was read: the kept sheet is not reused half-done.
    let late = Cancel::new();
    doc.set_cancel(Some(&late));
    late.cancel();
    assert_eq!(doc.sheet_tile(0, 0..10, 0..3), Err(Error::Cancelled));
}

/// The last glyph of text drawn from right to left is its leftmost one.
#[cfg(feature = "fallback-fonts")]
#[test]
fn page_text_has_no_more_spaces_after_right_to_left_text() {
    let run = |t: &str, bold: &str| format!("<w:r><w:rPr>{bold}</w:rPr><w:t>{t}</w:t></w:r>");
    let body = format!("<w:p>{}{}</w:p>", run("שלוםעולם", ""), run("abc", "<w:b/>"));
    let bytes = crate::docx::test_support::mini(&body);
    let text = open(&bytes, "p.docx").page_text(0).unwrap();
    assert_eq!(text.trim_end(), "שלוםעולםabc");
}

#[cfg(feature = "fallback-fonts")]
#[test]
fn page_text_holds_the_paragraphs_in_order() {
    let mut doc = open(&three_paragraphs(), "p.docx");
    let text = doc.page_text(0).unwrap();
    let at = |s: &str| text.find(s).unwrap_or_else(|| panic!("{s} in {text:?}"));
    assert!(at("Alpha first paragraph") < at("Bravo second one"));
    assert!(at("Bravo second one") < at("Charlie third"));
    assert_eq!(text.lines().count(), 3, "{text:?}");
    assert_eq!(doc.page_text(1), Err(Error::OutOfRange));

    // Printed sheet pages: the visible sheet's cells, a space between cells of a row.
    let mut wb = open(&book(), "b.xlsx");
    let third = wb.sheet_page_text(1, 0).unwrap();
    assert!(third.contains("ThirdSheet"), "{third:?}");
    assert!(!third.contains("HiddenSheet"));
    let data = wb.sheet_page_text(0, 0).unwrap();
    assert!(
        data.lines()
            .any(|l| l.contains("Name") && l.contains("Amount")),
        "{data:?}"
    );
    assert_eq!(wb.page_text(0).unwrap(), data);

    let token = Cancel::new();
    token.cancel();
    doc.set_cancel(Some(&token));
    assert_eq!(doc.page_text(0), Err(Error::Cancelled));
}

/// Two tables on one sheet: `Sales` B2:D5 with a header and no totals, `Costs` F2:G6 with a
/// header and a totals row; a third sheet without tables.
fn tables_book() -> Vec<u8> {
    use rust_xlsxwriter::{Table, TableColumn, Workbook};
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet().set_name("Tables").unwrap();
    for r in 2..5u32 {
        ws.write_string(r, 1, format!("Item {r}")).unwrap();
        ws.write_number(r, 2, f64::from(r)).unwrap();
        ws.write_number(r, 3, 10.0).unwrap();
        ws.write_string(r, 5, "x").unwrap();
        ws.write_number(r, 6, 1.0).unwrap();
    }
    ws.write_string(5, 5, "y").unwrap();
    ws.write_number(5, 6, 2.0).unwrap();
    let cols = [
        TableColumn::new().set_header("Item"),
        TableColumn::new().set_header("Qty"),
        TableColumn::new().set_header("Unit price"),
    ];
    ws.add_table(
        1,
        1,
        4,
        3,
        &Table::new().set_name("Sales").set_columns(&cols),
    )
    .unwrap();
    ws.add_table(
        1,
        5,
        6,
        6,
        &Table::new().set_name("Costs").set_total_row(true),
    )
    .unwrap();
    wb.add_worksheet()
        .set_name("Plain")
        .unwrap()
        .write_number(0, 0, 1.0)
        .unwrap();
    wb.save_to_buffer().unwrap()
}

#[test]
fn layout_lists_the_sheet_tables() {
    let mut doc = open(&tables_book(), "t.xlsx");
    let layout = doc.sheet_layout(0).unwrap();
    assert_eq!(layout.tables.len(), 2, "{:?}", layout.tables);
    let sales = &layout.tables[0];
    assert_eq!(sales.name, "Sales");
    assert_eq!(sales.range, CellRange::parse("B2:D5").unwrap());
    assert_eq!((sales.header_rows, sales.totals_rows), (1, 0));
    assert_eq!(sales.columns, ["Item", "Qty", "Unit price"]);
    assert_eq!(sales.data_range(), CellRange::parse("B3:D5"));
    let costs = &layout.tables[1];
    assert_eq!(costs.name, "Costs");
    assert_eq!(costs.range, CellRange::parse("F2:G7").unwrap());
    assert_eq!((costs.header_rows, costs.totals_rows), (1, 1));
    assert_eq!(costs.columns.len(), 2);
    assert_eq!(costs.data_range(), CellRange::parse("F3:G6"));

    let json: serde_json::Value = serde_json::from_str(&doc.sheet_layout_json(0).unwrap()).unwrap();
    assert_eq!(
        json["tables"][0],
        serde_json::json!({
            "name": "Sales",
            "range": { "firstRow": 1, "firstCol": 1, "lastRow": 4, "lastCol": 3 },
            "headerRows": 1,
            "totalsRows": 0,
            "columns": ["Item", "Qty", "Unit price"],
            "autoFilter": true,
            "styleOptions": {
                "bandedRows": true,
                "bandedColumns": false,
                "firstColumn": false,
                "lastColumn": false,
            },
        })
    );
    assert!(sales.auto_filter && sales.filtered_cols.is_empty());
    assert_eq!(json["tables"][1]["name"], "Costs");
    assert_eq!(json["tables"][1]["totalsRows"], 1);
    assert_eq!(json["tables"][1]["range"]["lastRow"], 6);
    // The layout's own fields are unchanged beside it (the empty totals row holds no value).
    assert_eq!(json["lastRow"], 5);

    let plain: serde_json::Value =
        serde_json::from_str(&doc.sheet_layout_json(1).unwrap()).unwrap();
    assert_eq!(plain["tables"], serde_json::json!([]));
    assert!(doc.sheet_layout(1).unwrap().tables.is_empty());

    // The same tables straight from the view reader.
    let wb = ViewWorkbook::from_bytes(tables_book()).unwrap();
    let sheet = wb.sheet_at(0).unwrap();
    assert_eq!(sheet.tables(), &layout.tables[..]);
}

#[test]
fn layout_table_reads_header_less_tables_and_names() {
    use crate::xlsx::view::LayoutTable;
    let xml = br#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="3" name="T3" displayName="Shown" ref="A1:B4" headerRowCount="0" totalsRowCount="1"><tableColumns count="2"><tableColumn id="1" name="A"/><tableColumn id="2" name="B"/></tableColumns></table>"#;
    let t = LayoutTable::parse(xml).unwrap();
    assert_eq!(t.name, "Shown");
    assert_eq!((t.header_rows, t.totals_rows), (0, 1));
    assert_eq!(t.data_range(), CellRange::parse("A1:B3"));
    assert_eq!(t.columns, ["A", "B"]);
    assert!(LayoutTable::parse(br#"<table name="x"/>"#).is_none());
    // A table of a header and a totals row only has no data rows.
    let t = LayoutTable::parse(br#"<table name="x" ref="A1:B2" totalsRowCount="1"/>"#).unwrap();
    assert_eq!(t.data_range(), None);
    assert!(!t.auto_filter);
}

#[test]
fn layout_table_reads_its_filter_buttons_and_filtered_columns() {
    use crate::xlsx::view::LayoutTable;
    // Filter on C2:E9 (the table without its totals row); column D (colId 1) filters by
    // values, E (colId 2) has an empty filterColumn (buttons only), so only D is filtered.
    let xml = br#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="T" ref="C2:E10" totalsRowCount="1"><autoFilter ref="C2:E9"><filterColumn colId="1"><filters><filter val="x"/></filters></filterColumn><filterColumn colId="2" hiddenButton="1"/></autoFilter><tableColumns count="3"><tableColumn id="1" name="A"/><tableColumn id="2" name="B"/><tableColumn id="3" name="C"/></tableColumns></table>"#;
    let t = LayoutTable::parse(xml).unwrap();
    assert!(t.auto_filter);
    assert_eq!(t.filtered_cols, [3]);
    let json = serde_json::to_value(&t).unwrap();
    assert_eq!(json["autoFilter"], true);
    assert_eq!(json["filteredCols"], serde_json::json!([3]));
    // Without an autoFilter (buttons turned off) or without a header row: no buttons.
    let off = LayoutTable::parse(br#"<table name="T" ref="A1:B4"/>"#).unwrap();
    assert!(!off.auto_filter);
    assert!(serde_json::to_value(&off)
        .unwrap()
        .get("filteredCols")
        .is_none());
    let bare = LayoutTable::parse(
        br#"<table name="T" ref="A1:B4" headerRowCount="0"><autoFilter ref="A1:B4"/></table>"#,
    )
    .unwrap();
    assert!(!bare.auto_filter);
}
