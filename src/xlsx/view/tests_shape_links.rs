//! Links on worksheet drawing objects (`drawing_link.rs`): a synthetic workbook whose
//! drawing holds a rounded-rectangle "button" linked to another sheet, as spreadsheets use
//! for navigation, plus external, group, connector, defined-name, missing-sheet and broken
//! links.

use std::collections::BTreeMap;
use std::io::{Cursor, Write};

use rust_xlsxwriter::{Image, Workbook as Writer};

use super::drawing_link::{parse_location, LinkContext};
use super::{DefinedName, DrawingLink, LinkPlace, ViewWorkbook};

const NS: &str =
    "xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" \
     xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
     xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";

/// The navigation button: a green rounded rectangle with a soft black shadow, a white 3D
/// contour and an art-deco top bevel, linked (`rId3`) to `'TOTAL SUMMARY'!A1`.
pub(crate) const BUTTON: &str = r#"<xdr:twoCellAnchor>
  <xdr:from><xdr:col>7</xdr:col><xdr:colOff>484909</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>69272</xdr:rowOff></xdr:from>
  <xdr:to><xdr:col>8</xdr:col><xdr:colOff>1192480</xdr:colOff><xdr:row>3</xdr:row><xdr:rowOff>66798</xdr:rowOff></xdr:to>
  <xdr:sp macro="" textlink="">
    <xdr:nvSpPr>
      <xdr:cNvPr id="3" name="Rectangle: Rounded Corners 2">
        <a:hlinkClick xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rId3"/>
      </xdr:cNvPr><xdr:cNvSpPr/>
    </xdr:nvSpPr>
    <xdr:spPr>
      <a:xfrm><a:off x="12503727" y="294408"/><a:ext cx="2093026" cy="447799"/></a:xfrm>
      <a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom>
      <a:solidFill><a:srgbClr val="01FF74"/></a:solidFill>
      <a:ln><a:noFill/></a:ln>
      <a:effectLst><a:outerShdw blurRad="107950" dist="12700" dir="5400000" algn="ctr"><a:srgbClr val="000000"/></a:outerShdw></a:effectLst>
      <a:scene3d><a:camera prst="orthographicFront"><a:rot lat="0" lon="0" rev="0"/></a:camera><a:lightRig rig="soft" dir="t"><a:rot lat="0" lon="0" rev="0"/></a:lightRig></a:scene3d>
      <a:sp3d contourW="44450" prstMaterial="matte"><a:bevelT w="63500" h="63500" prst="artDeco"/><a:contourClr><a:srgbClr val="FFFFFF"/></a:contourClr></a:sp3d>
    </xdr:spPr>
    <xdr:style>
      <a:lnRef idx="2"><a:schemeClr val="accent1"><a:shade val="50000"/></a:schemeClr></a:lnRef>
      <a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef>
      <a:effectRef idx="0"><a:schemeClr val="accent1"/></a:effectRef>
      <a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef>
    </xdr:style>
    <xdr:txBody><a:bodyPr vertOverflow="clip" horzOverflow="clip" rtlCol="0" anchor="ctr"/><a:lstStyle/>
      <a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="en-US" sz="2000" b="1"><a:solidFill><a:sysClr val="windowText" lastClr="000000"/></a:solidFill></a:rPr><a:t>Total summary</a:t></a:r></a:p></xdr:txBody>
  </xdr:sp><xdr:clientData/>
</xdr:twoCellAnchor>"#;

/// A plain rectangle at rows `row`..`row + 2`, its `cNvPr` holding `link` (any XML).
fn rect(id: u32, row: u32, link: &str) -> String {
    format!(
        "<xdr:twoCellAnchor><xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>\
         <xdr:to><xdr:col>3</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>\
         <xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"{id}\" name=\"Shape {id}\">{link}</xdr:cNvPr><xdr:cNvSpPr/></xdr:nvSpPr>\
         <xdr:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"1219200\" cy=\"381000\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>\
         <a:solidFill><a:srgbClr val=\"4472C4\"/></a:solidFill></xdr:spPr></xdr:sp><xdr:clientData/></xdr:twoCellAnchor>",
        row + 2
    )
}

fn click(rid: &str) -> String {
    format!("<a:hlinkClick r:id=\"{rid}\"/>")
}

/// Anchors: 0 picture (PNG with an SVG twin), 1 the button, 2 external link with a tooltip,
/// 3 group with a linked member, 4 connector to a defined name, 5 missing sheet, 6 unknown
/// name, 7 a link whose relationship is missing, 8 no link.
fn drawing_xml() -> String {
    let pic = "<xdr:twoCellAnchor editAs=\"oneCell\"><xdr:from><xdr:col>0</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>20</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>\
        <xdr:to><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>22</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>\
        <xdr:pic><xdr:nvPicPr><xdr:cNvPr id=\"2\" name=\"Picture 1\"/><xdr:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></xdr:cNvPicPr></xdr:nvPicPr>\
        <xdr:blipFill><a:blip r:embed=\"rId1\"><a:extLst><a:ext uri=\"{96DAC541-7B7A-43D3-8B79-37D633B846F1}\">\
        <asvg:svgBlip xmlns:asvg=\"http://schemas.microsoft.com/office/drawing/2016/SVG/main\" r:embed=\"rId2\"/></a:ext></a:extLst></a:blip>\
        <a:stretch><a:fillRect/></a:stretch></xdr:blipFill>\
        <xdr:spPr><a:xfrm><a:off x=\"0\" y=\"3810000\"/><a:ext cx=\"609600\" cy=\"381000\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr>\
        </xdr:pic><xdr:clientData/></xdr:twoCellAnchor>";
    let group = "<xdr:twoCellAnchor><xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>8</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>\
        <xdr:to><xdr:col>3</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>10</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>\
        <xdr:grpSp><xdr:nvGrpSpPr><xdr:cNvPr id=\"20\" name=\"Group 20\"/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr>\
        <xdr:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"1219200\" cy=\"381000\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"1219200\" cy=\"381000\"/></a:xfrm></xdr:grpSpPr>\
        <xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"21\" name=\"Plain member\"/><xdr:cNvSpPr/></xdr:nvSpPr>\
        <xdr:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"600000\" cy=\"381000\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr></xdr:sp>\
        <xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"22\" name=\"Linked member\"><a:hlinkClick r:id=\"rId5\"/></xdr:cNvPr><xdr:cNvSpPr/></xdr:nvSpPr>\
        <xdr:spPr><a:xfrm><a:off x=\"600000\" y=\"0\"/><a:ext cx=\"600000\" cy=\"381000\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr></xdr:sp>\
        </xdr:grpSp><xdr:clientData/></xdr:twoCellAnchor>";
    let connector = "<xdr:twoCellAnchor><xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>11</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>\
        <xdr:to><xdr:col>3</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>12</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>\
        <xdr:cxnSp macro=\"\"><xdr:nvCxnSpPr><xdr:cNvPr id=\"30\" name=\"Connector 30\"><a:hlinkClick r:id=\"rId6\"/></xdr:cNvPr><xdr:cNvCxnSpPr/></xdr:nvCxnSpPr>\
        <xdr:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"1219200\" cy=\"190500\"/></a:xfrm><a:prstGeom prst=\"line\"><a:avLst/></a:prstGeom>\
        <a:ln w=\"19050\"><a:solidFill><a:srgbClr val=\"000000\"/></a:solidFill></a:ln></xdr:spPr></xdr:cxnSp><xdr:clientData/></xdr:twoCellAnchor>";
    let parts = [
        pic.to_string(),
        BUTTON.to_string(),
        rect(
            10,
            5,
            "<a:hlinkClick r:id=\"rId4\" tooltip=\"Open the report site\"/>",
        ),
        group.to_string(),
        connector.to_string(),
        rect(40, 14, &click("rId7")),
        rect(41, 17, &click("rId8")),
        rect(42, 24, &click("rId99")),
        rect(43, 27, ""),
    ];
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<xdr:wsDr {NS}>{}</xdr:wsDr>",
        parts.concat()
    )
}

fn drawing_rels() -> String {
    let rel = |id: &str, ty: &str, target: &str, external: bool| {
        format!(
            "<Relationship Id=\"{id}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/{ty}\" Target=\"{target}\"{}/>",
            if external { " TargetMode=\"External\"" } else { "" }
        )
    };
    let link = |id: &str, target: &str| rel(id, "hyperlink", target, false);
    [
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">".to_string(),
        rel("rId1", "image", "../media/image1.png", false),
        rel("rId2", "image", "../media/image2.svg", false),
        link("rId3", "#'TOTAL SUMMARY'!A1"),
        rel("rId4", "hyperlink", "https://example.com/report", true),
        link("rId5", "#'It''s'!$B$2:$C$4"),
        link("rId6", "#Jump"),
        link("rId7", "#Missing!C3"),
        link("rId8", "#NoSuchName"),
        "</Relationships>".to_string(),
    ]
    .concat()
}

/// A zip package of `parts`, deflated.
pub(crate) fn package(parts: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in parts {
        zip.start_file(name.as_str(), opts).expect("zip entry");
        zip.write_all(data).expect("zip write");
    }
    zip.finish().expect("zip finish").into_inner()
}

/// The synthetic workbook: `Sheet1` with the drawing above, `TOTAL SUMMARY`, `It's`, and the
/// workbook-wide name `Jump` = `'TOTAL SUMMARY'!$B$4`.
pub(crate) fn shape_link_book() -> Vec<u8> {
    let mut wb = Writer::new();
    let ws = wb.add_worksheet();
    ws.write_string(0, 0, "Start").unwrap();
    let png = {
        let mut img = tiny_skia::Pixmap::new(4, 4).expect("pixmap");
        img.fill(tiny_skia::Color::from_rgba8(0x20, 0x80, 0xE0, 0xFF));
        img.encode_png().expect("png")
    };
    ws.insert_image(20, 0, &Image::new_from_buffer(&png).unwrap())
        .unwrap();
    wb.add_worksheet()
        .set_name("TOTAL SUMMARY")
        .unwrap()
        .write_string(0, 0, "Totals")
        .unwrap();
    wb.add_worksheet().set_name("It's").unwrap();
    wb.define_name("Jump", "='TOTAL SUMMARY'!$B$4").unwrap();
    let bytes = wb.save_to_buffer().unwrap();
    let mut parts = crate::xlsx::test_support::parts(&bytes);
    assert!(parts.contains_key("xl/drawings/drawing1.xml"));
    parts.insert(
        "xl/drawings/drawing1.xml".into(),
        drawing_xml().into_bytes(),
    );
    parts.insert(
        "xl/drawings/_rels/drawing1.xml.rels".into(),
        drawing_rels().into_bytes(),
    );
    parts.insert(
        "xl/media/image2.svg".into(),
        b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"4\"><rect width=\"4\" height=\"4\" fill=\"#2080E0\"/></svg>".to_vec(),
    );
    let types = String::from_utf8(parts["[Content_Types].xml"].clone()).unwrap();
    let types = types.replacen(
        "<Default ",
        "<Default Extension=\"svg\" ContentType=\"image/svg+xml\"/><Default ",
        1,
    );
    parts.insert("[Content_Types].xml".into(), types.into_bytes());
    package(&parts)
}

fn links(bytes: Vec<u8>) -> Vec<(u32, DrawingLink)> {
    ViewWorkbook::from_bytes(bytes)
        .unwrap()
        .sheet_drawing_links(0)
        .unwrap()
}

fn place(sheet: &str, cell: &str) -> Option<LinkPlace> {
    Some(LinkPlace {
        sheet: sheet.into(),
        cell: cell.into(),
    })
}

fn internal(location: &str, at: Option<LinkPlace>) -> DrawingLink {
    DrawingLink {
        url: None,
        location: Some(location.into()),
        place: at,
        tooltip: None,
    }
}

#[test]
fn every_kind_of_drawing_link_resolves_through_the_drawing_rels() {
    let got = links(shape_link_book());
    let want = vec![
        (
            1,
            internal("'TOTAL SUMMARY'!A1", place("TOTAL SUMMARY", "A1")),
        ),
        (
            2,
            DrawingLink {
                url: Some("https://example.com/report".into()),
                location: None,
                place: None,
                tooltip: Some("Open the report site".into()),
            },
        ),
        // The group has no link of its own: its linked member's.
        (3, internal("'It''s'!$B$2:$C$4", place("It's", "B2:C4"))),
        // A defined name resolves to its single range.
        (4, internal("Jump", place("TOTAL SUMMARY", "B4"))),
        // A missing sheet is still parsed: the host decides.
        (5, internal("Missing!C3", place("Missing", "C3"))),
        (6, internal("NoSuchName", None)),
    ];
    assert_eq!(got, want);
}

#[test]
fn locations_parse_quotes_names_and_bare_cells() {
    let names = vec![
        DefinedName {
            name: "Local".into(),
            local_sheet: Some(0),
            value: "Sheet1!$D$9".into(),
            ..Default::default()
        },
        DefinedName {
            name: "Local".into(),
            local_sheet: None,
            value: "Other!A1".into(),
            ..Default::default()
        },
        DefinedName {
            name: "Constant".into(),
            local_sheet: None,
            value: "42".into(),
            ..Default::default()
        },
        DefinedName {
            name: "Bare".into(),
            local_sheet: None,
            value: "$A$1".into(),
            ..Default::default()
        },
    ];
    let cx = LinkContext {
        tab: 0,
        sheet: "Sheet1",
        names: &names,
    };
    let p = |s: &str| parse_location(s, &cx);
    assert_eq!(p("'TOTAL SUMMARY'!A1"), place("TOTAL SUMMARY", "A1"));
    assert_eq!(p("'It''s ''here'''!$b$2"), place("It's 'here'", "B2"));
    assert_eq!(p("Data!A1:$C$3"), place("Data", "A1:C3"));
    assert_eq!(
        p("C7"),
        place("Sheet1", "C7"),
        "a bare cell is on this sheet"
    );
    assert_eq!(
        p("local"),
        place("Sheet1", "D9"),
        "the sheet's own name wins"
    );
    assert_eq!(p("Constant"), None);
    assert_eq!(p("Bare"), None, "a name without a sheet");
    assert_eq!(p("'Unclosed!A1"), None);
    assert_eq!(p("Sheet!ZZZZ1"), None);
    assert_eq!(p("Sheet!A0"), None);
    assert_eq!(p(""), None);
}

#[test]
fn a_drawing_without_links_has_none_and_reads_no_extra_parts() {
    let wb = ViewWorkbook::from_bytes(super::tests_drawings::drawings_book()).unwrap();
    assert_eq!(wb.sheet_drawing_links(0).unwrap(), Vec::new());
    assert_eq!(wb.sheet_drawing_links(9).unwrap(), Vec::new());
}

#[test]
fn the_link_serialises_as_url_or_location_with_its_place() {
    let got = links(shape_link_book());
    let json: Vec<String> = got
        .iter()
        .map(|(_, l)| serde_json::to_string(l).unwrap())
        .collect();
    assert_eq!(
        json[0],
        r#"{"location":"'TOTAL SUMMARY'!A1","place":{"sheet":"TOTAL SUMMARY","cell":"A1"}}"#
    );
    assert_eq!(
        json[1],
        r#"{"url":"https://example.com/report","tooltip":"Open the report site"}"#
    );
    assert_eq!(json[5], r#"{"location":"NoSuchName"}"#);
}

#[test]
fn editing_and_moving_keep_the_link_and_its_relationship() {
    use crate::xlsx::drawing_edit::{move_drawing, Corner, Placement};
    use crate::xlsx::test_support::{part_text, run};
    use serde_json::json;

    let book = shape_link_book();
    let want = links(book.clone());
    // A cell edit on the drawing's sheet, saved through the engine and the gate.
    let (edited, _) = run(
        &book,
        json!([{ "op": "set_cells", "sheet": "Sheet1", "cells": [{ "ref": "B2", "value": 5 }] }]),
    );
    assert_eq!(links(edited.bytes.clone()), want);
    let xml = part_text(&edited.bytes, "xl/drawings/drawing1.xml");
    assert!(xml.contains("hlinkClick") && xml.contains("rId3"), "{xml}");
    let rels = part_text(&edited.bytes, "xl/drawings/_rels/drawing1.xml.rels");
    assert!(rels.contains("#'TOTAL SUMMARY'!A1"), "{rels}");
    assert!(rels.contains("TargetMode=\"External\""), "{rels}");

    // Moving the button rewrites its anchor, not its link.
    let corner = |row, col| Corner {
        row,
        col,
        dx: 0.0,
        dy: 0.0,
    };
    let p = Placement {
        from: corner(4, 4),
        to: corner(6, 7),
        x: 256.0,
        y: 80.0,
        width: 192.0,
        height: 40.0,
    };
    let moved = move_drawing(&edited.bytes, "Sheet1", 1, &p).unwrap();
    assert_eq!(links(moved.bytes.clone()), want);
    let rels = part_text(&moved.bytes, "xl/drawings/_rels/drawing1.xml.rels");
    assert!(rels.contains("#'TOTAL SUMMARY'!A1"), "{rels}");
}
