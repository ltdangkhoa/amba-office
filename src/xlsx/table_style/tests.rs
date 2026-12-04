use rust_xlsxwriter::{Color, Format, Table, TableStyle, Workbook as Writer};

use super::*;
use crate::color::Rgba;
use crate::numfmt::Locale;
use crate::xlsx::style_table::BorderStyle;
use crate::xlsx::tile_codec::{decode_tile, encode_tile};
use crate::xlsx::view::ViewWorkbook;

/// A TableStyleMedium2 table over A1:C5 (header row, four data rows), B3 filled red by hand
/// and C5 left empty.
fn medium2_book() -> Vec<u8> {
    let mut wb = Writer::new();
    let ws = wb.add_worksheet();
    for (c, h) in ["Name", "Qty", "Note"].iter().enumerate() {
        ws.write_string(0, c as u16, *h).unwrap();
    }
    for r in 1..5u32 {
        ws.write_string(r, 0, format!("n{r}")).unwrap();
        ws.write_number(r, 1, r as f64).unwrap();
        if r < 4 {
            ws.write_string(r, 2, "x").unwrap();
        }
    }
    let red = Format::new().set_background_color(Color::RGB(0xFF0000));
    ws.write_number_with_format(2, 1, 2.0, &red).unwrap();
    ws.add_table(0, 0, 4, 2, &Table::new().set_style(TableStyle::Medium2))
        .unwrap();
    wb.save_to_buffer().unwrap()
}

fn rgb(c: Option<Rgba>) -> Option<u32> {
    c.map(|c| c.0 >> 8)
}

#[test]
fn medium2_header_bands_and_explicit_fill() {
    let wb = ViewWorkbook::from_bytes(medium2_book()).unwrap();
    let table = wb.style_table(Locale::EnUs).unwrap();
    let sheet = wb.sheet_at(0).unwrap();
    assert_eq!(sheet.style_areas().len(), 1);
    let t = decode_tile(&encode_tile(&sheet, &table, 0, 0..6, 0..4)).unwrap();
    let style = |r: u32, c: u32| {
        let cell = t.cells.iter().find(|x| x.row == r && x.col == c).unwrap();
        &t.styles[cell.style as usize]
    };
    // Header: accent1 (rust_xlsxwriter writes the Office 2007 theme) with bold white text.
    assert_eq!(rgb(style(0, 0).fill), Some(0x4F81BD));
    assert_eq!(rgb(style(0, 0).font_color), Some(0xFFFFFF));
    assert!(style(0, 0).font_flags & 1 != 0);
    // First band: accent1 at 80 % tint; second band: no fill.
    assert_eq!(rgb(style(1, 0).fill), Some(0xDCE6F2));
    assert_eq!(style(2, 0).fill, None);
    // A thin accent1 line (40 % tint) between rows.
    assert_eq!(style(1, 0).borders[2].style, BorderStyle::Thin);
    // The hand-set red fill wins over the band.
    assert_eq!(rgb(style(2, 1).fill), Some(0xFF0000));
    // The empty C5 still gets its band (row 5 is the fourth data row: no fill) and line.
    assert_eq!(style(4, 2).fill, None);
    assert_eq!(style(4, 2).borders[2].style, BorderStyle::Thin);
    assert_eq!(rgb(style(3, 2).fill), Some(0xDCE6F2));
    // Outside the table nothing changes.
    assert!(t.cells.iter().all(|c| c.col < 3 && c.row < 5));
}

#[test]
fn layer_order_and_custom_styles() {
    let styles = br#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
<fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts>
<fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills>
<borders count="1"><border/></borders>
<cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellXfs>
<dxfs count="2">
<dxf><fill><patternFill><bgColor rgb="FF00FF00"/></patternFill></fill></dxf>
<dxf><font><b/><color rgb="FFFF0000"/></font><fill><patternFill><bgColor rgb="FF0000FF"/></patternFill></fill></dxf>
</dxfs>
<tableStyles count="1" defaultTableStyle="Mine"><tableStyle name="Mine" count="2">
<tableStyleElement type="wholeTable" dxfId="0"/><tableStyleElement type="headerRow" dxfId="1"/>
</tableStyle></tableStyles></styleSheet>"#;
    let table = StyleTable::parse(styles, None, Locale::EnUs).unwrap();
    assert_eq!(table.default_table_style.as_deref(), Some("Mine"));
    let xml = br#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="1" name="T" ref="B2:C4"><tableStyleInfo name="Mine"/></table>"#;
    let area = StyleArea::parse_table(xml).unwrap();
    let unnamed = br#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" ref="B2:C4"><tableStyleInfo showRowStripes="0"/></table>"#;
    assert!(StyleArea::parse_table(unnamed).is_none());
    assert_eq!((area.style.as_str(), area.range), ("Mine", [1, 1, 3, 2]));
    let head = area.layer(&table, 1, 1).unwrap();
    assert_eq!(rgb(head.fill.and_then(|f| f.color)), Some(0x0000FF));
    assert_eq!(
        (head.font.bold, rgb(head.font.color)),
        (Some(true), Some(0xFF0000))
    );
    let body = area.layer(&table, 2, 2).unwrap();
    assert_eq!(rgb(body.fill.and_then(|f| f.color)), Some(0x00FF00));
    assert!(area.layer(&table, 0, 0).is_none());
}

#[test]
fn pivot_area_maps_headers_totals_and_subtotals() {
    let xml = br#"<pivotTableDefinition xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" name="P" cacheId="1"><location ref="A3:C9" firstHeaderRow="1" firstDataRow="2" firstDataCol="1"/><rowFields count="2"><field x="0"/><field x="1"/></rowFields><rowItems count="5"><i><x/></i><i r="1"><x/></i><i t="default"><x/></i><i><x v="1"/></i><i t="grand"><x/></i></rowItems><colItems count="2"><i><x/></i><i t="grand"><x/></i></colItems><pivotTableStyleInfo name="PivotStyleLight16" showRowHeaders="1" showColHeaders="1" showRowStripes="0" showColStripes="0" showLastColumn="1"/></pivotTableDefinition>"#;
    let a = parse_pivot_area(xml).unwrap();
    assert_eq!((a.range, a.header_rows, a.total_rows), ([2, 0, 8, 2], 2, 1));
    assert_eq!(
        (a.subtotal_rows.as_slice(), a.subheading_rows.as_slice()),
        (&[6u32][..], &[4u32, 7][..])
    );
    assert!(a.first_column && a.last_column);
    let table = StyleTable::default_for(Locale::EnUs);
    // Header rows: a line under the last one; grand total: bold with a line above.
    let head = a.layer(&table, 3, 1).unwrap();
    assert_eq!(head.border[3].map(|e| e.style), Some(BorderStyle::Thin));
    let total = a.layer(&table, 8, 1).unwrap();
    assert_eq!(total.font.bold, Some(true));
    assert_eq!(total.border[2].map(|e| e.style), Some(BorderStyle::Thin));
    assert_eq!(a.layer(&table, 6, 2).unwrap().font.bold, Some(true));
}

#[test]
fn explicit_format_wins_and_layer_fills_the_gaps() {
    let table = StyleTable::default_for(Locale::EnUs);
    let mut own = table.style(0).clone();
    own.font.color = Some(Rgba::rgb(1, 2, 3));
    own.border.top.style = BorderStyle::Medium;
    let layer = Layer {
        font: DiffFont {
            bold: Some(true),
            color: Some(Rgba::WHITE),
            ..Default::default()
        },
        fill: None,
        border: [
            None,
            None,
            Some(Edge {
                style: BorderStyle::Thin,
                color: None,
            }),
            Some(Edge {
                style: BorderStyle::Thin,
                color: None,
            }),
        ],
    };
    let s = under(&own, &layer, None);
    assert_eq!(s.font.color, Some(Rgba::rgb(1, 2, 3)));
    assert!(s.font.bold);
    assert_eq!(
        (s.border.top.style, s.border.bottom.style),
        (BorderStyle::Medium, BorderStyle::Thin)
    );
}

/// Row 2 has a grey row format and column D a column format with a thin bottom border: Excel
/// paints both on cells the file does not store, the row format first where they cross.
#[test]
fn row_and_column_formats_paint_empty_cells() {
    let mut wb = Writer::new();
    let ws = wb.add_worksheet();
    ws.write_string(0, 0, "a").unwrap();
    let grey = Format::new().set_background_color(Color::RGB(0xC0C0C0));
    ws.set_row_format(1, &grey).unwrap();
    let line = Format::new().set_border_bottom(rust_xlsxwriter::FormatBorder::Thin);
    ws.set_column_format(3, &line).unwrap();
    let wb = ViewWorkbook::from_bytes(wb.save_to_buffer().unwrap()).unwrap();
    let table = wb.style_table(Locale::EnUs).unwrap();
    let sheet = wb.sheet_at(0).unwrap();
    let t = decode_tile(&encode_tile(&sheet, &table, 0, 0..4, 0..5)).unwrap();
    let style = |r: u32, c: u32| {
        let cell = t.cells.iter().find(|x| x.row == r && x.col == c)?;
        Some(&t.styles[cell.style as usize])
    };
    assert_eq!(rgb(style(1, 0).unwrap().fill), Some(0xC0C0C0));
    assert_eq!(rgb(style(1, 4).unwrap().fill), Some(0xC0C0C0));
    assert_eq!(style(2, 3).unwrap().borders[2].style, BorderStyle::Thin);
    assert_eq!(rgb(style(1, 3).unwrap().fill), Some(0xC0C0C0));
    // Plain positions stay out of the tile.
    assert!(style(2, 1).is_none());
}
