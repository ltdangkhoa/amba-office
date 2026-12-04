use std::io::Write;

use super::*;
use crate::color::Rgba;

const THEME: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Office Theme"><a:themeElements>
<a:clrScheme name="Office">
<a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
<a:dk2><a:srgbClr val="1F497D"/></a:dk2><a:lt2><a:srgbClr val="EEECE1"/></a:lt2>
<a:accent1><a:srgbClr val="4F81BD"/></a:accent1><a:accent2><a:srgbClr val="C0504D"/></a:accent2>
<a:accent3><a:srgbClr val="9BBB59"/></a:accent3><a:accent4><a:srgbClr val="8064A2"/></a:accent4>
<a:accent5><a:srgbClr val="4BACC6"/></a:accent5><a:accent6><a:srgbClr val="F79646"/></a:accent6>
<a:hlink><a:srgbClr val="0000FF"/></a:hlink><a:folHlink><a:srgbClr val="800080"/></a:folHlink>
</a:clrScheme>
<a:fontScheme name="Office"><a:majorFont><a:latin typeface="Cambria"/></a:majorFont><a:minorFont><a:latin typeface="Times New Roman"/></a:minorFont></a:fontScheme>
</a:themeElements></a:theme>"#;

const STYLES: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
<numFmts count="2"><numFmt numFmtId="164" formatCode="#,##0;(#,##0)"/><numFmt numFmtId="165" formatCode="[$-42A]dd mmmm yyyy"/></numFmts>
<fonts count="5">
  <font><sz val="11"/><color theme="1"/><name val="Calibri"/><family val="2"/><scheme val="minor"/></font>
  <font><b/><sz val="12"/><color rgb="FFFF0000"/><name val="Arial"/></font>
  <font><i/><u val="double"/><strike/><sz val="9"/><color theme="4" tint="0.39997558519241921"/><name val="Tahoma"/></font>
  <font><b val="0"/><u/><vertAlign val="superscript"/><sz val="10"/><color indexed="13"/><scheme val="minor"/></font>
  <font><sz val="14"/><color auto="1"/><scheme val="major"/></font>
</fonts>
<fills count="7">
  <fill><patternFill patternType="none"/></fill>
  <fill><patternFill patternType="gray125"/></fill>
  <fill><patternFill patternType="solid"><fgColor theme="9" tint="-0.249977111117893"/><bgColor indexed="64"/></patternFill></fill>
  <fill><patternFill patternType="solid"><fgColor indexed="13"/><bgColor indexed="64"/></patternFill></fill>
  <fill><patternFill patternType="lightGray"><fgColor rgb="FF000000"/><bgColor rgb="FFFFFFFF"/></patternFill></fill>
  <fill><gradientFill degree="90"><stop position="0"><color rgb="FF00FF00"/></stop><stop position="1"><color theme="0"/></stop></gradientFill></fill>
  <fill><patternFill patternType="solid"/></fill>
</fills>
<borders count="3">
  <border><left/><right/><top/><bottom/><diagonal/></border>
  <border><left style="thin"><color indexed="64"/></left><right style="medium"><color rgb="FF0000FF"/></right><top style="dashed"><color theme="5"/></top><bottom style="double"><color auto="1"/></bottom><diagonal/></border>
  <border diagonalUp="1"><start style="hair"/><end style="thick"/><diagonal style="dotted"><color rgb="FF00FF00"/></diagonal></border>
</borders>
<cellStyleXfs count="2">
  <xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>
  <xf numFmtId="3" fontId="1" fillId="2" borderId="1"/>
</cellStyleXfs>
<cellXfs count="9">
  <xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>
  <xf numFmtId="14" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/>
  <xf numFmtId="164" fontId="2" fillId="3" borderId="1" xfId="0" applyFont="1" applyAlignment="1"><alignment horizontal="center" vertical="top" wrapText="1" indent="2" textRotation="45"/></xf>
  <xf numFmtId="4" fontId="3" fillId="0" borderId="0" xfId="1" applyFont="0" applyFill="0" applyNumberFormat="0"/>
  <xf numFmtId="0" fontId="4" fillId="4" borderId="2" xfId="0"><alignment horizontal="centerContinuous" vertical="center" shrinkToFit="1" textRotation="255"/></xf>
  <xf numFmtId="165" fontId="0" fillId="5" borderId="0" xfId="0"/>
  <xf numFmtId="49" fontId="3" fillId="6" borderId="0" xfId="0" quotePrefix="1"/>
  <xf numFmtId="200" fontId="9" fillId="9" borderId="9" xfId="0"/>
  <xf numFmtId="44" fontId="0" fillId="0" borderId="0" xfId="0"/>
</cellXfs>
<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles>
<dxfs count="3">
  <dxf><font><b/><color rgb="FF9C0006"/></font><fill><patternFill><bgColor rgb="FFFFC7CE"/></patternFill></fill></dxf>
  <dxf><border><bottom style="thin"><color rgb="FFFF0000"/></bottom></border></dxf>
  <dxf><font><i val="0"/><strike/></font><numFmt numFmtId="166" formatCode="0.0%"/></dxf>
</dxfs>
<colors><indexedColors>
  <rgbColor rgb="FF000000"/><rgbColor rgb="FFFFFFFF"/><rgbColor rgb="FFFF0000"/><rgbColor rgb="FF00FF00"/><rgbColor rgb="FF0000FF"/><rgbColor rgb="FFFFFF00"/><rgbColor rgb="FFFF00FF"/><rgbColor rgb="FF00FFFF"/>
  <rgbColor rgb="FF000000"/><rgbColor rgb="FFFFFFFF"/><rgbColor rgb="FFFF0000"/><rgbColor rgb="FF00FF00"/><rgbColor rgb="FF0000FF"/><rgbColor rgb="FF123456"/>
</indexedColors></colors>
</styleSheet>"##;

fn table(locale: Locale) -> StyleTable {
    StyleTable::parse(STYLES.as_bytes(), Some(THEME.as_bytes()), locale).unwrap()
}

fn hex(s: &str) -> Option<Rgba> {
    Rgba::from_hex(s)
}

#[test]
fn fonts() {
    let t = table(Locale::EnUs);
    assert_eq!(t.styles.len(), 9);
    let f0 = &t.style(0).font;
    assert_eq!(
        (f0.name.as_str(), f0.size, f0.bold, f0.color),
        ("Calibri", 11.0, false, hex("000000"))
    );
    let f2 = &t.style(2).font;
    assert_eq!(
        (f2.name.as_str(), f2.italic, f2.underline, f2.strike),
        ("Tahoma", true, Underline::Double, true)
    );
    assert_eq!(
        f2.color,
        Some(hex("4F81BD").unwrap().tinted(0.399_975_585_192_419_2))
    );
    // applyFont="0" (as x2t writes it) still renders the entry's own fontId 3, not the
    // font of cell style 1 (bold red Arial).
    let f3 = &t.style(3).font;
    assert_eq!(
        (f3.name.as_str(), f3.bold, f3.size, f3.vert_align),
        ("Times New Roman", false, 10.0, VertAlign::Superscript)
    );
    // Custom indexed palette and theme minor font for a font without a name.
    let f6 = &t.style(6).font;
    assert_eq!(
        (f6.name.as_str(), f6.color, f6.underline),
        ("Times New Roman", hex("123456"), Underline::Single)
    );
    assert_eq!(f6.vert_align, VertAlign::Superscript);
    let f4 = &t.style(4).font;
    assert_eq!((f4.name.as_str(), f4.color), ("Cambria", None));
}

#[test]
fn fills() {
    let t = table(Locale::EnUs);
    assert_eq!(t.style(0).fill.color, None);
    let s2 = &t.style(2).fill;
    assert_eq!((s2.pattern, s2.color), (Pattern::Solid, hex("123456")));
    // applyFill="0": the entry's own fillId 0 (no fill), not cell style 1's fill.
    let s3 = &t.style(3).fill;
    assert_eq!((s3.pattern, s3.color), (Pattern::None, None));
    let s4 = &t.style(4).fill;
    assert_eq!((s4.pattern, s4.color), (Pattern::LightGray, hex("BFBFBF")));
    let s5 = &t.style(5).fill;
    assert_eq!(
        (s5.pattern, s5.fg, s5.bg, s5.color),
        (
            Pattern::Gradient,
            hex("00FF00"),
            hex("FFFFFF"),
            hex("00FF00")
        )
    );
    // A solid fill without colours paints black, as Excel does.
    assert_eq!(t.style(6).fill.color, hex("000000"));
}

#[test]
fn borders() {
    let t = table(Locale::EnUs);
    assert_eq!(t.style(0).border, Border::default());
    let b = t.style(2).border;
    assert_eq!(
        b.left,
        Edge {
            style: BorderStyle::Thin,
            color: None
        }
    );
    assert_eq!(
        b.right,
        Edge {
            style: BorderStyle::Medium,
            color: hex("0000FF")
        }
    );
    assert_eq!(
        b.top,
        Edge {
            style: BorderStyle::Dashed,
            color: hex("C0504D")
        }
    );
    assert_eq!(b.bottom.style, BorderStyle::Double);
    assert_eq!(b.bottom.style.width(), 3.0);
    let b = t.style(4).border;
    assert_eq!(
        (b.left.style, b.right.style),
        (BorderStyle::Hair, BorderStyle::Thick)
    );
    assert_eq!(
        (
            b.diagonal.style,
            b.diagonal.color,
            b.diagonal_up,
            b.diagonal_down
        ),
        (BorderStyle::Dotted, hex("00FF00"), true, false)
    );
}

#[test]
fn alignment_and_flags() {
    let t = table(Locale::EnUs);
    let a = t.style(2).alignment;
    assert_eq!(
        a,
        Alignment {
            horizontal: HAlign::Center,
            vertical: VAlign::Top,
            wrap: true,
            indent: 2,
            rotation: 45,
            shrink_to_fit: false
        }
    );
    let a = t.style(4).alignment;
    assert_eq!(
        (a.horizontal, a.vertical, a.shrink_to_fit, a.rotation),
        (HAlign::CenterContinuous, VAlign::Center, true, 255)
    );
    assert_eq!(t.style(0).alignment, Alignment::default());
    assert!(t.style(6).quote_prefix);
    // Out-of-range ids fall back to defaults; an unknown style index to style 0.
    assert_eq!(t.style(7).font, Font::default());
    assert_eq!(
        t.style(7).num_fmt,
        NumFmt {
            id: 200,
            code: "General".into()
        }
    );
    assert_eq!(t.style(99), t.style(0));
}

#[test]
fn number_formats() {
    let en = table(Locale::EnUs);
    let vi = table(Locale::ViVn);
    assert_eq!(en.style(1).num_fmt.code, "m/d/yyyy");
    assert_eq!(
        vi.style(1).num_fmt,
        NumFmt {
            id: 14,
            code: "dd/mm/yyyy".into()
        }
    );
    assert_eq!(en.style(2).num_fmt.code, "#,##0;(#,##0)");
    // applyNumberFormat="0": the entry's own numFmtId 4, not cell style 1's #,##0.
    assert_eq!(en.style(3).num_fmt.code, "#,##0.00");
    assert_eq!(vi.format_cell(1, Value::Number(46000.0)).text, "09/12/2025");
    assert_eq!(en.format_cell(1, Value::Number(46000.0)).text, "12/9/2025");
    assert_eq!(
        vi.format_cell(2, Value::Number(-1234567.0)).text,
        "(1.234.567)"
    );
    assert_eq!(
        en.format_cell(5, Value::Number(46000.0)).text,
        "09 Tháng Mười Hai 2025"
    );
    assert_eq!(
        vi.format_cell(8, Value::Number(1234.5)).text,
        " 1.234,50 ₫ "
    );
    assert_eq!(en.format_cell(6, Value::Text("0012")).text, "0012");
    assert_eq!(en.format_cell(0, Value::Number(0.1 + 0.2)).text, "0.3");
    // After a serde round trip the parsed formats are rebuilt on demand.
    let back: StyleTable = serde_json::from_str(&serde_json::to_string(&vi).unwrap()).unwrap();
    assert_eq!(back.format_cell(2, Value::Number(1234.0)).text, "1.234");
    assert_eq!(back.styles, vi.styles);
}

#[test]
fn dxfs_and_layering() {
    let t = table(Locale::EnUs);
    assert_eq!(t.dxfs.len(), 3);
    let d0 = &t.dxfs[0];
    assert_eq!((d0.font.bold, d0.font.color), (Some(true), hex("9C0006")));
    let fill = d0.fill.as_ref().unwrap();
    assert_eq!((fill.pattern, fill.color), (Pattern::Solid, hex("FFC7CE")));
    let s = t.style(2).with_diff(d0);
    assert!(s.font.bold && s.font.italic);
    assert_eq!((s.font.color, s.fill.color), (hex("9C0006"), hex("FFC7CE")));
    let s = t.style(2).with_diff(&t.dxfs[1]);
    assert_eq!(
        s.border.bottom,
        Edge {
            style: BorderStyle::Thin,
            color: hex("FF0000")
        }
    );
    assert_eq!(s.border.left.style, BorderStyle::Thin);
    let (text, s) = t.format_cell_with(2, Value::Number(0.25), &[2, 0]);
    assert_eq!(text.text, "25.0%");
    assert!(!s.font.italic && s.font.strike && s.font.bold);
    let (text, _) = t.format_cell_with(2, Value::Number(1234.0), &[]);
    assert_eq!(text.text, "1,234");
}

#[test]
fn default_theme_without_theme_part() {
    let t = StyleTable::parse(STYLES.as_bytes(), None, Locale::EnUs).unwrap();
    // Office 2013+ accent1.
    assert_eq!(
        t.style(2).font.color,
        Some(hex("4472C4").unwrap().tinted(0.399_975_585_192_419_2))
    );
    let minimal =
        r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"/>"#;
    let t = StyleTable::parse(minimal.as_bytes(), None, Locale::EnUs).unwrap();
    assert_eq!(t.styles, vec![CellStyle::default()]);
    assert!(StyleTable::parse(b"<broken", None, Locale::EnUs).is_err());
}

/// Hancom Office wraps extended fonts in `mc:AlternateContent`; each still counts as one font.
#[test]
fn alternate_content_fonts_keep_their_index() {
    let xml = r#"<x:styleSheet xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><x:fonts count="3"><x:font><x:sz val="11"/><x:name val="Arial"/></x:font><mc:AlternateContent><mc:Choice Requires="hs"><x:font><x:sz val="9"/><x:name val="Gulim"/></x:font></mc:Choice><mc:Fallback><x:font><x:sz val="9"/><x:name val="Dotum"/></x:font></mc:Fallback></mc:AlternateContent><x:font><x:b/><x:sz val="20"/><x:name val="Arial"/></x:font></x:fonts><x:cellXfs count="2"><x:xf fontId="0"/><x:xf fontId="2" applyFont="1"/></x:cellXfs></x:styleSheet>"#;
    let t = StyleTable::parse(xml.as_bytes(), None, Locale::EnUs).unwrap();
    assert_eq!(t.style(1).font.size, 20.0);
    assert!(t.style(1).font.bold);
}

#[test]
fn from_xlsx_package() {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        let opt = zip::write::SimpleFileOptions::default();
        let mut put = |name: &str, body: &str| {
            z.start_file(name, opt).unwrap();
            z.write_all(body.as_bytes()).unwrap();
        };
        put(
            "xl/workbook.xml",
            r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><workbookPr date1904="1"/><sheets/></workbook>"#,
        );
        put(
            "xl/_rels/workbook.xml.rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/custom.xml"/></Relationships>"#,
        );
        put("xl/theme/custom.xml", THEME);
        put("xl/styles.xml", STYLES);
        z.finish().unwrap();
    }
    let t = StyleTable::from_xlsx(buf.get_ref(), Locale::ViVn).unwrap();
    assert!(t.date1904);
    assert_eq!(t.style(2).border.top.color, hex("C0504D"));
    assert_eq!(t.format_cell(1, Value::Number(0.0)).text, "01/01/1904");
    assert!(StyleTable::from_xlsx(b"not a zip", Locale::EnUs).is_err());
}
