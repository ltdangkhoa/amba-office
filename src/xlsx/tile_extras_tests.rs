use rust_xlsxwriter::{Color, Format, FormatPattern, Workbook as Writer};

use super::*;
use crate::numfmt::Locale;
use crate::xlsx::tile_codec::{decode_tile, encode_tile};
use crate::xlsx::view::ViewWorkbook;

/// A gray125 and a lightTrellis cell carry their pattern and both colours in section 8;
/// a solid cell carries none.
#[test]
fn pattern_fills_travel_with_their_styles() {
    let mut wb = Writer::new();
    let ws = wb.add_worksheet();
    let gray = Format::new().set_pattern(FormatPattern::Gray125);
    let trellis = Format::new()
        .set_pattern(FormatPattern::LightTrellis)
        .set_foreground_color(Color::RGB(0xFF0000))
        .set_background_color(Color::RGB(0xFFFF00));
    let solid = Format::new().set_background_color(Color::RGB(0x00FF00));
    ws.write_string_with_format(0, 0, "a", &gray).unwrap();
    ws.write_string_with_format(0, 1, "b", &trellis).unwrap();
    ws.write_string_with_format(0, 2, "c", &solid).unwrap();
    let wb = ViewWorkbook::from_bytes(wb.save_to_buffer().unwrap()).unwrap();
    let table = wb.style_table(Locale::EnUs).unwrap();
    let t = decode_tile(&encode_tile(
        &wb.sheet_at(0).unwrap(),
        &table,
        0,
        0..1,
        0..3,
    ))
    .unwrap();
    let of = |col: u32| {
        let style = t.cells.iter().find(|c| c.col == col).unwrap().style;
        t.extras.patterns.iter().find(|p| p.style == style).copied()
    };
    let g = of(0).unwrap();
    assert_eq!(
        (g.pattern, g.fg, g.bg),
        (Pattern::Gray125, Rgba::BLACK, Rgba::WHITE)
    );
    let tr = of(1).unwrap();
    assert_eq!(tr.pattern, Pattern::LightTrellis);
    assert_eq!((tr.fg.0 >> 8, tr.bg.0 >> 8), (0xFF0000, 0xFFFF00));
    assert_eq!(of(2), None);
    assert!(t.computed.is_empty() && t.extras.graphics.is_empty());
}

#[test]
fn graphics_round_trip() {
    let x = TileExtras {
        pads: vec![],
        patterns: vec![],
        graphics: vec![
            CellGraphic {
                row: 3,
                col: 1,
                graphic: Graphic::DataBar {
                    start: 0.0,
                    end: 0.5,
                    color: Rgba(0x638E_C6FF),
                },
            },
            CellGraphic {
                row: 4,
                col: 2,
                graphic: Graphic::Icon { set: 1, index: 2 },
            },
        ],
    };
    let mut out = Vec::new();
    x.write(&mut out);
    let mut r = Rd::new(&out);
    assert_eq!(TileExtras::read(&mut r).unwrap(), x);
}

fn tile_of(write: impl FnOnce(&mut rust_xlsxwriter::Worksheet)) -> Vec<u8> {
    let mut wb = Writer::new();
    write(wb.add_worksheet());
    let wb = ViewWorkbook::from_bytes(wb.save_to_buffer().unwrap()).unwrap();
    let table = wb.style_table(Locale::EnUs).unwrap();
    encode_tile(&wb.sheet_at(0).unwrap(), &table, 0, 0..2, 0..3)
}

/// Accounting cells carry their `_x` and `?` blanks in section 10 (UTF-16 positions).
#[test]
fn pads_travel_in_section_10() {
    let acc = Format::new().set_num_format(r#"_(* #,##0_);_(* \(#,##0\);_(* "-"??_);_(@_)"#);
    let wide = Format::new().set_num_format("\"đ😀\"0_)");
    let bytes = tile_of(|ws| {
        ws.write_number_with_format(0, 0, 100197.6, &acc).unwrap();
        ws.write_number_with_format(0, 1, 0.0, &acc).unwrap();
        ws.write_number_with_format(1, 0, 7.0, &wide).unwrap();
        ws.write_number(1, 1, 5.0).unwrap();
    });
    let t = decode_tile(&bytes).unwrap();
    let of = |row: u32, col: u32| {
        t.extras
            .pads
            .iter()
            .find(|c| (c.row, c.col) == (row, col))
            .map(|c| c.pads.clone())
    };
    assert_eq!(of(0, 0), Some(vec![(0, '('), (8, ')')]));
    assert_eq!(of(0, 1), Some(vec![(0, '('), (2, '0'), (3, '0'), (4, ')')]));
    // "đ😀7 ": the emoji is two UTF-16 units, so the pad sits at 4, not 3.
    assert_eq!(of(1, 0), Some(vec![(4, ')')]));
    assert_eq!(of(1, 1), None);
    assert!(t.extras.patterns.is_empty() && t.extras.graphics.is_empty());
    // Re-encoding the decoded extras gives the tile's tail: sections 8, 9 and 10.
    let mut tail = Vec::new();
    t.extras.write(&mut tail);
    assert!(bytes.ends_with(&tail));
}

/// Without pads the tile ends where it ended before section 10 existed: after section 6 with
/// no extras, after section 9 with patterns.
#[test]
fn no_pads_no_section_10() {
    let plain = tile_of(|ws| {
        ws.write_number_with_format(0, 0, 1234.5, &Format::new().set_num_format("#,##0.00"))
            .unwrap();
        ws.write_string(0, 1, "x").unwrap();
    });
    let t = decode_tile(&plain).unwrap();
    assert_eq!(t.extras, TileExtras::default());
    assert!(t.computed.is_empty());
    // Section 6 ends with the column widths (3 × f32) and one byte of hidden bits.
    let mut cols = Vec::new();
    for w in &t.col_widths {
        cols.extend_from_slice(&w.to_le_bytes());
    }
    cols.push(0);
    assert!(plain.ends_with(&cols));

    let gray = Format::new().set_pattern(FormatPattern::Gray125);
    let patterned = tile_of(|ws| {
        ws.write_string_with_format(0, 0, "a", &gray).unwrap();
    });
    let t = decode_tile(&patterned).unwrap();
    assert!(t.extras.pads.is_empty() && !t.extras.patterns.is_empty());
    let mut tail = Vec::new();
    t.extras.write(&mut tail);
    assert!(patterned.ends_with(&tail));
    // Sections 8 and 9 alone: 4 + 11 per pattern + 4 bytes; nothing after them.
    assert_eq!(tail.len(), 4 + 11 * t.extras.patterns.len() + 4);
}
