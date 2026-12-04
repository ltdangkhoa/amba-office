use crate::color::Rgba;
use crate::xls::test_writer::*;

fn part(xlsx: &[u8], name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(xlsx)).unwrap();
    let mut s = String::new();
    std::io::Read::read_to_string(&mut zip.by_name(name).unwrap(), &mut s).unwrap();
    s
}

/// One ExtProp holding a FullColorExt (8 bytes) and its 8 reserved bytes.
fn ext_prop(kind: u16, xclr: u16, tint: i16, value: u32) -> Vec<u8> {
    B::new()
        .u16(kind)
        .u16(20)
        .u16(xclr)
        .u16(tint as u16)
        .u32(value)
        .raw(&[0; 8])
        .0
}

fn frt_header(rt: u16) -> B {
    B::new().u16(rt).u16(0).raw(&[0; 8])
}

/// XF 19 is a white solid fill with a thin black bottom border in palette colours; its XFExt
/// says the fill is RGB 92D050, the border accent 1 darkened by 25 % and the text dark 2.
fn ext_book() -> Vec<u8> {
    let mut g = standard_globals();
    let pattern_solid = 1u32 << 26;
    g.push(xf_full(
        0,
        0,
        0x0001,
        0x20,
        1 << 12,
        pattern_solid | 8 << 7,
        9 | 64 << 7,
    ));
    let props = [
        ext_prop(0x04, 2, 0, u32::from_le_bytes([0x92, 0xD0, 0x50, 0xFF])),
        ext_prop(0x08, 3, -8190, 4),
        ext_prop(0x0D, 3, 0, 3),
    ];
    let mut body = frt_header(0x087D)
        .u16(0)
        .u16(19)
        .u16(0)
        .u16(props.len() as u16);
    for p in &props {
        body = body.raw(p);
    }
    g.push(rec(0x087D, &body.0));
    // A workbook on the default theme stores only the version.
    g.push(rec(0x0896, &frt_header(0x0896).u32(124_226).0));
    xls(&g, &[sheet("S", vec![number(0, 0, 19, 1.0)])])
}

#[test]
fn xf_ext_colours_replace_the_palette_ones_in_the_twin() {
    let xlsx = crate::xls::to_xlsx(&ext_book()).unwrap();
    let styles = part(&xlsx, "xl/styles.xml");
    assert!(styles.contains(r#"<fgColor rgb="FF92D050"/>"#), "{styles}");
    let accent = Rgba::from_hex("4F81BD").unwrap().tinted(-8190.0 / 32767.0);
    let border = format!(
        r#"<bottom style="thin"><color rgb="FF{:06X}"/>"#,
        accent.0 >> 8
    );
    assert!(styles.contains(&border), "{styles}");
    // Dark 2 of the Excel 2007 theme, not of the later default theme (44546A).
    assert!(styles.contains(r#"<color rgb="FF1F497D"/>"#), "{styles}");
}
