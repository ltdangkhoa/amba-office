//! Links on drawings and on cells (`x-shape-links`). Made-up content only.
//! - `Menu`: A1 "Menu QA"; A3 a cell link to the hidden sheet `Ẩn`, A5 a cell link to a sheet
//!   that does not exist (`Đã xoá`);
//!   - anchor 0: a green rounded rectangle "Grand totals" over E2:G4, `a:hlinkClick` →
//!     `#'GRAND TOTALS'!C5` (the navigation-button pattern);
//!   - anchor 1: a picture over E8:F11 linked to `https://example.com/amba-qa` with a tooltip;
//!   - anchor 2: a blue rectangle "Sheet ẩn" over E13:G15 linked to `#'Ẩn'!A1`.
//! - `GRAND TOTALS`: A1 "Totals", C5 42.
//! - `Báo cáo`: A1 "Report", B3 7 (a second place the link edit points the button at).
//! - `Ẩn`: hidden, A1 "Secret".

use std::path::Path;

use rust_xlsxwriter::{Image, Url, Workbook};

use super::sheets::patch_zip;

/// The web address of the picture.
pub const URL: &str = "https://example.com/amba-qa";
/// The tooltip of that link.
pub const TOOLTIP: &str = "Mở trang báo cáo QA";

const NS: &str = "xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" \
     xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
     xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"";

fn anchor(c0: u32, r0: u32, c1: u32, r1: u32, body: &str) -> String {
    format!(
        "<xdr:twoCellAnchor><xdr:from><xdr:col>{c0}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{r0}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>\
         <xdr:to><xdr:col>{c1}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{r1}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>{body}<xdr:clientData/></xdr:twoCellAnchor>"
    )
}

fn button(id: u32, name: &str, rid: &str, geom: &str, fill: &str, text: &str) -> String {
    format!(
        "<xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"{id}\" name=\"{name}\"><a:hlinkClick r:id=\"{rid}\"/></xdr:cNvPr><xdr:cNvSpPr/></xdr:nvSpPr>\
         <xdr:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"1828800\" cy=\"381000\"/></a:xfrm><a:prstGeom prst=\"{geom}\"><a:avLst/></a:prstGeom>\
         <a:solidFill><a:srgbClr val=\"{fill}\"/></a:solidFill><a:ln><a:noFill/></a:ln>\
         <a:effectLst><a:outerShdw blurRad=\"107950\" dist=\"12700\" dir=\"5400000\" algn=\"ctr\"><a:srgbClr val=\"000000\"><a:alpha val=\"40000\"/></a:srgbClr></a:outerShdw></a:effectLst></xdr:spPr>\
         <xdr:txBody><a:bodyPr anchor=\"ctr\"/><a:lstStyle/><a:p><a:pPr algn=\"ctr\"/><a:r><a:rPr lang=\"en-US\" sz=\"1400\" b=\"1\"><a:solidFill><a:srgbClr val=\"000000\"/></a:solidFill></a:rPr><a:t>{text}</a:t></a:r></a:p></xdr:txBody></xdr:sp>"
    )
}

fn drawing_xml() -> String {
    let pic = format!(
        "<xdr:pic><xdr:nvPicPr><xdr:cNvPr id=\"3\" name=\"Picture 3\"><a:hlinkClick r:id=\"rId3\" tooltip=\"{TOOLTIP}\"/></xdr:cNvPr><xdr:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></xdr:cNvPicPr></xdr:nvPicPr>\
         <xdr:blipFill><a:blip r:embed=\"rId1\"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill>\
         <xdr:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"1219200\" cy=\"762000\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic>"
    );
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<xdr:wsDr {NS}>{}{}{}</xdr:wsDr>",
        anchor(4, 1, 7, 4, &button(2, "Rectangle: Rounded Corners 2", "rId2", "roundRect", "01FF74", "Grand totals")),
        anchor(4, 7, 6, 11, &pic),
        anchor(4, 12, 7, 15, &button(4, "Rectangle 4", "rId4", "rect", "9DC3E6", "Sheet ẩn")),
    )
}

fn drawing_rels() -> String {
    let rel = |id: &str, ty: &str, target: &str, external: bool| {
        format!(
            "<Relationship Id=\"{id}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/{ty}\" Target=\"{target}\"{}/>",
            if external { " TargetMode=\"External\"" } else { "" }
        )
    };
    [
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">".to_string(),
        rel("rId1", "image", "../media/image1.png", false),
        rel("rId2", "hyperlink", "#'GRAND TOTALS'!C5", false),
        rel("rId3", "hyperlink", URL, true),
        rel("rId4", "hyperlink", "#'Ẩn'!A1", false),
        "</Relationships>".to_string(),
    ]
    .concat()
}

/// Writes the workbook described above.
pub fn shape_links_xlsx(path: &Path) -> Result<(), String> {
    let x = |e: rust_xlsxwriter::XlsxError| e.to_string();
    let mut wb = Workbook::new();
    let m = wb.add_worksheet().set_name("Menu").map_err(x)?;
    m.write_string(0, 0, "Menu QA").map_err(x)?;
    m.write_url_with_text(2, 0, Url::new("internal:'Ẩn'!A1"), "Sheet ẩn").map_err(x)?;
    m.write_url_with_text(4, 0, Url::new("internal:'Đã xoá'!B2"), "Sheet đã xoá").map_err(x)?;
    let png = {
        let mut img = tiny_skia::Pixmap::new(8, 8).expect("pixmap");
        img.fill(tiny_skia::Color::from_rgba8(0xE0, 0x20, 0x20, 0xFF));
        img.encode_png().expect("png")
    };
    m.insert_image(7, 4, &Image::new_from_buffer(&png).map_err(x)?).map_err(x)?;
    let t = wb.add_worksheet().set_name("GRAND TOTALS").map_err(x)?;
    t.write_string(0, 0, "Totals").map_err(x)?;
    t.write_number(4, 2, 42).map_err(x)?;
    let r = wb.add_worksheet().set_name("Báo cáo").map_err(x)?;
    r.write_string(0, 0, "Report").map_err(x)?;
    r.write_number(2, 1, 7).map_err(x)?;
    let h = wb.add_worksheet().set_name("Ẩn").map_err(x)?;
    h.write_string(0, 0, "Secret").map_err(x)?;
    h.set_hidden(true);
    wb.save(path).map_err(x)?;
    patch_zip(path, |name, xml| match name {
        "xl/drawings/drawing1.xml" => drawing_xml(),
        "xl/drawings/_rels/drawing1.xml.rels" => drawing_rels(),
        _ => xml,
    })
}
