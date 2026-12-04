use crate::numfmt::Locale;
use crate::xls::test_writer::*;
use crate::xlsx::tile_codec::{decode_tile, encode_tile};
use crate::xlsx::tile_extras::Graphic;
use crate::xlsx::view::ViewWorkbook;

fn twin(bytes: &[u8]) -> ViewWorkbook {
    ViewWorkbook::from_bytes(crate::xls::to_xlsx(bytes).unwrap()).unwrap()
}

fn part(xlsx: &[u8], name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(xlsx)).unwrap();
    let mut s = String::new();
    std::io::Read::read_to_string(&mut zip.by_name(name).unwrap(), &mut s).unwrap();
    s
}

/// A CF cell-value rule with a red fill and a CF12 data bar reach the twin and its tiles.
#[test]
fn cf_rules_reach_the_twin() {
    let xlsx = crate::xls::to_xlsx(&cf_book()).unwrap();
    let sheet = part(&xlsx, "xl/worksheets/sheet1.xml");
    assert!(
        sheet.contains(r#"<conditionalFormatting sqref="A1:A3"><cfRule type="cellIs" operator="greaterThan" dxfId="0" priority="1"><formula>5</formula></cfRule></conditionalFormatting>"#),
        "{sheet}"
    );
    assert!(sheet.contains(r#"<dataBar minLength="10" maxLength="90"><cfvo type="min"/><cfvo type="max"/><color rgb="FF638EC6"/></dataBar>"#), "{sheet}");
    let styles = part(&xlsx, "xl/styles.xml");
    assert!(
        styles.contains(r#"<dxfs count="1"><dxf><fill><patternFill patternType="solid"><bgColor rgb="FFFF0000"/></patternFill></fill></dxf></dxfs>"#),
        "{styles}"
    );

    let wb = twin(&cf_book());
    let table = wb.style_table(Locale::EnUs).unwrap();
    let t = decode_tile(&encode_tile(
        &wb.sheet_at(0).unwrap(),
        &table,
        0,
        0..3,
        0..2,
    ))
    .unwrap();
    let fill = |row: u32| {
        let c = t.cells.iter().find(|c| (c.row, c.col) == (row, 0)).unwrap();
        t.styles[c.style as usize].fill.map(|f| f.0 >> 8)
    };
    assert_eq!(
        [fill(0), fill(1), fill(2)],
        [None, Some(0xFF0000), Some(0xFF0000)]
    );
    let bars: Vec<f32> = t
        .extras
        .graphics
        .iter()
        .filter_map(|g| match g.graphic {
            Graphic::DataBar { end, .. } if g.col == 1 => Some(end),
            _ => None,
        })
        .collect();
    assert_eq!(bars.len(), 3);
    assert!(
        (bars[0] - 0.1).abs() < 1e-6 && (bars[2] - 0.9).abs() < 1e-6,
        "{bars:?}"
    );
}

/// BIN34's colour scale and data bar keep their formula thresholds; BIN31's formula rule
/// without a format is written without `dxfId`.
#[test]
fn thresholds_and_formula_rules() {
    let sheet = part(
        &crate::xls::to_xlsx(&scales_book()).unwrap(),
        "xl/worksheets/sheet1.xml",
    );
    assert!(
        sheet.contains(r#"<colorScale><cfvo type="min"/><cfvo type="formula" val="$A$5"/>"#),
        "{sheet}"
    );
    assert!(
        sheet.contains(r#"<cfvo type="formula" val="$B$5"/>"#),
        "{sheet}"
    );
    let sheet = part(
        &crate::xls::to_xlsx(&ranges_book()).unwrap(),
        "xl/worksheets/sheet1.xml",
    );
    assert!(
        sheet.contains(r#"<conditionalFormatting sqref="A2:A4"><cfRule type="expression" priority="1"><formula>A2&gt;1</formula></cfRule></conditionalFormatting>"#),
        "{sheet}"
    );
}
