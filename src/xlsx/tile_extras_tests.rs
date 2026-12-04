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
