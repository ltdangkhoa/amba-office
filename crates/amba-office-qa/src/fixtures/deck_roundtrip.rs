//! Synthetic company deck for the Slides round trip (`p-deck-roundtrip`): a title slide, a
//! section header, multi-level bullets, a table, a native column chart (cached values, no embedded
//! workbook), a picture with a shape over it, a group, and speaker notes on three slides. It is the
//! neutral template's master, layouts and theme plus the slides written here, built at run time
//! (nothing committed). The scenario relies on the
//! texts, shape names and slide order below, so keep both in step.

use std::io::Write;
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use super::deck_edit::{
    body, group, package, pl, pt, shape, tc, title, Deck, Slide,
};

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const C_NS: &str = r#"xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

/// 1-based slides of the deck, as the scenario addresses them.
const CHART_SLIDE: usize = 5;
const PICTURE_SLIDE: usize = 6;

/// The chart's categories and its one series (revenue by quarter, in billion VND).
const QUARTERS: [&str; 4] = ["Q1", "Q2", "Q3", "Q4"];
const REVENUE: [f64; 4] = [12.5, 14.0, 15.25, 18.75];

fn subtitle(id: u32, text: &str) -> String {
    super::deck_edit::ph(id, "Subtitle", r#"type="subTitle" idx="1""#, "<a:bodyPr/>", &pt(text))
}

fn ctr_title(id: u32, text: &str) -> String {
    super::deck_edit::ph(id, "Title", r#"type="ctrTitle""#, "<a:bodyPr/>", &pt(text))
}

fn section_text(id: u32, text: &str) -> String {
    super::deck_edit::ph(id, "Text Placeholder", r#"type="body" idx="1""#, "<a:bodyPr/>", &pt(text))
}

fn chart_frame(id: u32) -> String {
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="Biểu đồ doanh thu"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="1524000" y="1600000"/><a:ext cx="9144000" cy="4572000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId3"/></a:graphicData></a:graphic></p:graphicFrame>"#
    )
}

fn picture(id: u32) -> String {
    format!(
        r#"<p:pic><p:nvPicPr><p:cNvPr id="{id}" name="Ảnh đội ngũ" descr="Ảnh đội ngũ"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId4"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="838200" y="1700000"/><a:ext cx="4572000" cy="2286000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#
    )
}

fn chart_xml() -> String {
    let cats: String = QUARTERS
        .iter()
        .enumerate()
        .map(|(i, q)| format!(r#"<c:pt idx="{i}"><c:v>{q}</c:v></c:pt>"#))
        .collect();
    let vals: String = REVENUE
        .iter()
        .enumerate()
        .map(|(i, v)| format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#))
        .collect();
    let n = QUARTERS.len();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><c:chartSpace {C_NS}><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:layout/><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:varyColors val="0"/><c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:strRef><c:f>Sheet1!$B$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Doanh thu</c:v></c:pt></c:strCache></c:strRef></c:tx><c:cat><c:strRef><c:f>Sheet1!$A$2:$A${e}</c:f><c:strCache><c:ptCount val="{n}"/>{cats}</c:strCache></c:strRef></c:cat><c:val><c:numRef><c:f>Sheet1!$B$2:$B${e}</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="{n}"/>{vals}</c:numCache></c:numRef></c:val></c:ser><c:gapWidth val="150"/><c:axId val="111"/><c:axId val="222"/></c:barChart><c:catAx><c:axId val="111"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:crossAx val="222"/></c:catAx><c:valAx><c:axId val="222"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:crossAx val="111"/></c:valAx></c:plotArea><c:plotVisOnly val="1"/></c:chart></c:chartSpace>"#,
        e = n + 1
    )
}

fn deck() -> Deck {
    let cell = |t: &str| tc("", &pt(t));
    let rows = vec![
        vec![cell("Vùng"), cell("Q3"), cell("Q4"), cell("Tăng")],
        vec![cell("Miền Bắc"), cell("5,2"), cell("6,8"), cell("31%")],
        vec![cell("Miền Trung"), cell("3,1"), cell("4,0"), cell("29%")],
        vec![cell("Miền Nam"), cell("6,9"), cell("7,9"), cell("14%")],
    ];
    let steps = group(
        10,
        "Nhóm quy trình",
        (6_400_000, 1_700_000, 4_800_000, 1_000_000),
        &(shape(11, "Bước 1", (6_400_000, 1_700_000, 2_200_000, 1_000_000), "4472C4", &pt("Tuyển dụng"))
            + &shape(12, "Bước 2", (9_000_000, 1_700_000, 2_200_000, 1_000_000), "ED7D31", &pt("Đào tạo"))),
    );
    Deck {
        name: "deck-roundtrip",
        styled: false,
        slides: vec![
            Slide::new(1)
                .add(ctr_title(2, "Công ty An Phát"))
                .add(subtitle(3, "Báo cáo kết quả quý 4/2026"))
                .notes("Chào mừng; giới thiệu ban giám đốc."),
            Slide::new(4)
                .add(title(2, "Phần 1: Kết quả kinh doanh"))
                .add(section_text(3, "Doanh thu, chi phí và lợi nhuận")),
            Slide::new(2)
                .add(title(2, "Điểm nổi bật"))
                .add(body(
                    3,
                    &(pl(0, "Doanh thu tăng 22%")
                        + &pl(1, "Miền Bắc dẫn đầu")
                        + &pl(1, "Miền Nam ổn định")
                        + &pl(0, "Chi phí giảm 5%")
                        + &pl(2, "Nhờ tối ưu kho")),
                ))
                .notes("Nhấn mạnh doanh thu."),
            Slide::new(5)
                .add(title(2, "Doanh thu theo vùng"))
                .add(super::deck_edit::table(4, "Bảng vùng", (1_524_000, 1_700_000, 9_144_000), 4, &rows)),
            Slide::new(5).add(title(2, "Biểu đồ doanh thu")).add(chart_frame(4)),
            Slide::new(5)
                .add(title(2, "Đội ngũ"))
                .add(picture(4))
                .add(shape(5, "Hộp ghi chú", (3_800_000, 3_400_000, 2_400_000, 900_000), "70AD47", &pt("Ghi chú")))
                .add(steps)
                .notes("Giới thiệu đội ngũ mới."),
            Slide::new(2)
                .add(title(2, "Kế hoạch 2027"))
                .add(body(3, &(pl(0, "Mở chi nhánh Đà Nẵng") + &pl(0, "Ra mắt sản phẩm mới")))),
        ],
    }
}

/// The deck's parts: the corpus package plus the chart, the picture and their relationships.
fn parts() -> Result<Vec<(String, Vec<u8>)>, String> {
    let png = super::pictures::solid_png([40, 120, 200])?;
    let mut parts = package(&deck());
    for (name, body) in parts.iter_mut() {
        let extra = if *name == format!("ppt/slides/_rels/slide{CHART_SLIDE}.xml.rels") {
            format!(r#"<Relationship Id="rId3" Type="{REL}/chart" Target="../charts/chart1.xml"/>"#)
        } else if *name == format!("ppt/slides/_rels/slide{PICTURE_SLIDE}.xml.rels") {
            format!(r#"<Relationship Id="rId4" Type="{REL}/image" Target="../media/image1.png"/>"#)
        } else if name == "[Content_Types].xml" {
            let xml = String::from_utf8_lossy(body).replacen(
                "<Default Extension=\"xml\"",
                "<Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"xml\"",
                1,
            );
            *body = xml
                .replace(
                    "</Types>",
                    r#"<Override PartName="/ppt/charts/chart1.xml" ContentType="application/vnd.openxmlformats-officedocument.drawingml.chart+xml"/></Types>"#,
                )
                .into_bytes();
            continue;
        } else {
            continue;
        };
        *body = String::from_utf8_lossy(body)
            .replace("</Relationships>", &format!("{extra}</Relationships>"))
            .into_bytes();
    }
    parts.push(("ppt/charts/chart1.xml".into(), chart_xml().into_bytes()));
    parts.push(("ppt/media/image1.png".into(), png));
    Ok(parts)
}

/// Fixture `deck-roundtrip-pptx`.
pub fn deck_roundtrip_pptx(path: &Path) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in parts()? {
        zip.start_file(name, opts).map_err(|e| e.to_string())?;
        zip.write_all(&body).map_err(|e| e.to_string())?;
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}
