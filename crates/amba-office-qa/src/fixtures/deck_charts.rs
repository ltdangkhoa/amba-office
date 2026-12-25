//! Synthetic deck with a stock chart and a SmartArt (`p-deck-charts`): slide 1 is an
//! open-high-low-close chart of five trading days (three up, two down) with green up bars, red
//! down bars and dark high-low lines; slide 2 a three-step SmartArt process with its data,
//! layout, style and colour parts and the drawing PowerPoint stores with it (three blue rounded
//! boxes). Slide 3 is a surface chart (a 4 × 5 grid of values 0..40 in four bands:
//! gold, orange, purple, turquoise); slide 4, a pie (magenta, purple and amber slices) combined
//! with a teal column series on axes; slide 5, a SmartArt inside `mc:AlternateContent` whose
//! drawing has three green boxes with their captions below them (`dsp:txXfrm`) and whose
//! fallback is a red rectangle. Built at run time from the neutral template (nothing
//! committed). The scenario relies on the names,
//! colours and texts below.

use std::io::Write;
use std::path::Path;

use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use super::deck_edit::{package, title, Deck, Slide};

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const DGM: &str = "http://schemas.openxmlformats.org/drawingml/2006/diagram";
const DSP: &str = "http://schemas.microsoft.com/office/drawing/2008/diagram";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const CT: &str = "application/vnd.openxmlformats-officedocument.drawingml";

/// Trading days and their open, high, low and close (thousand VND).
const DAYS: [&str; 5] = ["T2", "T3", "T4", "T5", "T6"];
const OHLC: [[f64; 5]; 4] = [
    [20.0, 23.5, 22.0, 24.5, 26.0],
    [24.0, 25.0, 25.5, 27.0, 27.5],
    [19.5, 21.0, 21.5, 23.5, 24.0],
    [23.0, 22.5, 24.0, 26.5, 24.5],
];
/// The SmartArt's three steps.
pub const STEPS: [&str; 3] = ["Lập kế hoạch", "Triển khai", "Đánh giá"];
/// The captions of the SmartArt inside `mc:AlternateContent` (slide 5).
pub const CAPTIONS: [&str; 3] = ["Ý tưởng", "Thiết kế", "Ra mắt"];
/// Surface chart rows (series) over five categories.
const SURFACE: [[f64; 5]; 4] = [
    [2.0, 6.0, 12.0, 18.0, 22.0],
    [6.0, 12.0, 18.0, 24.0, 28.0],
    [12.0, 18.0, 24.0, 30.0, 34.0],
    [16.0, 22.0, 28.0, 34.0, 38.0],
];
/// Surface band fills, lowest first.
const BANDS: [&str; 4] = ["FFD700", "FF8C00", "8B008B", "00CED1"];

fn chart_frame(id: u32) -> String {
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="Biểu đồ giá"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="1524000" y="1600000"/><a:ext cx="9144000" cy="4572000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId3"/></a:graphicData></a:graphic></p:graphicFrame>"#
    )
}

fn named_chart_frame(id: u32, name: &str) -> String {
    chart_frame(id).replace("Biểu đồ giá", name)
}

/// A category cache of `cats`.
fn str_cache(f: &str, cats: &[&str]) -> String {
    let pts: String = cats
        .iter()
        .enumerate()
        .map(|(i, c)| format!(r#"<c:pt idx="{i}"><c:v>{c}</c:v></c:pt>"#))
        .collect();
    format!(
        r#"<c:strRef><c:f>{f}</c:f><c:strCache><c:ptCount val="{}"/>{pts}</c:strCache></c:strRef>"#,
        cats.len()
    )
}

/// A series with a cached name, categories and values; `extra` goes after `c:tx`.
fn series(k: usize, name: &str, cats: &[&str], vals: &[f64], extra: &str) -> String {
    let pts: String = vals
        .iter()
        .enumerate()
        .map(|(i, v)| format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#))
        .collect();
    format!(
        r#"<c:ser><c:idx val="{k}"/><c:order val="{k}"/><c:tx>{}</c:tx>{extra}<c:cat>{}</c:cat><c:val><c:numRef><c:f>Sheet1!$B$2:$B$6</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="{}"/>{pts}</c:numCache></c:numRef></c:val></c:ser>"#,
        str_cache("Sheet1!$B$1", &[name]),
        str_cache("Sheet1!$A$2:$A$6", cats),
        vals.len()
    )
}

fn chart_space(plot: &str, legend: bool) -> String {
    let legend = if legend {
        r#"<c:legend><c:legendPos val="r"/><c:overlay val="0"/></c:legend>"#
    } else {
        ""
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="{A}" xmlns:r="{REL}"><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:layout/>{plot}</c:plotArea>{legend}<c:plotVisOnly val="1"/></c:chart></c:chartSpace>"#
    )
}

const CAT_AX: &str = r#"<c:catAx><c:axId val="111"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="222"/><c:crosses val="autoZero"/></c:catAx>"#;

/// Slide 3: a filled surface chart, four bands of 10.
fn surface_xml() -> String {
    let rows: String = SURFACE
        .iter()
        .enumerate()
        .map(|(k, r)| series(k, &format!("Hàng {}", k + 1), &DAYS, r, ""))
        .collect();
    let bands: String = BANDS
        .iter()
        .enumerate()
        .map(|(i, c)| format!(r#"<c:bandFmt><c:idx val="{i}"/><c:spPr><a:solidFill><a:srgbClr val="{c}"/></a:solidFill></c:spPr></c:bandFmt>"#))
        .collect();
    chart_space(
        &format!(
            r#"<c:surfaceChart><c:wireframe val="0"/>{rows}<c:bandFmts>{bands}</c:bandFmts><c:axId val="111"/><c:axId val="222"/><c:axId val="333"/></c:surfaceChart>{CAT_AX}<c:valAx><c:axId val="222"/><c:scaling><c:orientation val="minMax"/><c:max val="40"/><c:min val="0"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:majorGridlines/><c:numFmt formatCode="General" sourceLinked="1"/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="111"/><c:crosses val="autoZero"/><c:crossBetween val="midCat"/><c:majorUnit val="10"/></c:valAx><c:serAx><c:axId val="333"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="222"/><c:crosses val="autoZero"/></c:serAx>"#
        ),
        true,
    )
}

/// Slide 4: a pie (three slices) combined with a column series on axes.
fn pie_axes_xml() -> String {
    let slices: String = ["E4007C", "7B1FA2", "FFB300"]
        .iter()
        .enumerate()
        .map(|(i, c)| format!(r#"<c:dPt><c:idx val="{i}"/><c:bubble3D val="0"/><c:spPr><a:solidFill><a:srgbClr val="{c}"/></a:solidFill></c:spPr></c:dPt>"#))
        .collect();
    let cats = ["Bắc", "Trung", "Nam"];
    let pie = series(0, "Thị phần", &cats, &[50.0, 30.0, 20.0], &slices);
    let teal = r#"<c:spPr><a:solidFill><a:srgbClr val="0097A7"/></a:solidFill></c:spPr>"#;
    let cols = series(1, "Doanh thu", &cats, &[40.0, 25.0, 35.0], teal);
    chart_space(
        &format!(
            r#"<c:pieChart><c:varyColors val="1"/>{pie}<c:firstSliceAng val="0"/></c:pieChart><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:varyColors val="0"/>{cols}<c:gapWidth val="150"/><c:axId val="111"/><c:axId val="222"/></c:barChart>{CAT_AX}<c:valAx><c:axId val="222"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:majorGridlines/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="111"/><c:crosses val="autoZero"/><c:crossBetween val="between"/></c:valAx>"#
        ),
        false,
    )
}

/// Slide 5: the SmartArt frame inside `mc:AlternateContent`, a red rectangle as its fallback.
fn alternate_smartart(id: u32) -> String {
    let frame = smartart_frame(id).replace("Quy trình", "Lộ trình");
    format!(
        r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice xmlns:dgm1611="http://schemas.microsoft.com/office/drawing/2016/11/diagram" Requires="dgm1611">{frame}</mc:Choice><mc:Fallback><p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Lộ trình"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="1524000" y="2000000"/><a:ext cx="9144000" cy="2743200"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="E00000"/></a:solidFill></p:spPr></p:sp></mc:Fallback></mc:AlternateContent>"#
    )
}

/// The drawing of slide 5: three green boxes in the frame's upper half, each caption in its
/// own text rectangle below its box (`dsp:txXfrm`).
fn caption_drawing_xml() -> String {
    let boxes: String = CAPTIONS
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let x = 228_600 + i as u64 * 3_048_000;
            format!(
                r#"<dsp:sp modelId="{{2000000{i}-0000-0000-0000-000000000000}}"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x="{x}" y="228600"/><a:ext cx="2590800" cy="1143000"/></a:xfrm><a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="2E8B57"/></a:solidFill><a:ln><a:noFill/></a:ln></dsp:spPr><dsp:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="vi-VN" sz="2000"><a:solidFill><a:srgbClr val="202020"/></a:solidFill></a:rPr><a:t>{s}</a:t></a:r></a:p></dsp:txBody><dsp:txXfrm><a:off x="{x}" y="1600200"/><a:ext cx="2590800" cy="914400"/></dsp:txXfrm></dsp:sp>"#
            )
        })
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><dsp:drawing xmlns:dgm="{DGM}" xmlns:dsp="{DSP}" xmlns:a="{A}"><dsp:spTree><dsp:nvGrpSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvGrpSpPr/></dsp:nvGrpSpPr><dsp:grpSpPr/>{boxes}</dsp:spTree></dsp:drawing>"#
    )
}

fn smartart_frame(id: u32) -> String {
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="Quy trình"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="1524000" y="2000000"/><a:ext cx="9144000" cy="2743200"/></p:xfrm><a:graphic><a:graphicData uri="{DGM}"><dgm:relIds xmlns:dgm="{DGM}" r:dm="rId3" r:lo="rId4" r:qs="rId5" r:cs="rId6"/></a:graphicData></a:graphic></p:graphicFrame>"#
    )
}

fn chart_xml() -> String {
    let names = ["Mở cửa", "Cao nhất", "Thấp nhất", "Đóng cửa"];
    let no_line = r#"<c:spPr><a:ln w="19050"><a:noFill/></a:ln></c:spPr>"#;
    let cats: String = DAYS
        .iter()
        .enumerate()
        .map(|(i, d)| format!(r#"<c:pt idx="{i}"><c:v>{d}</c:v></c:pt>"#))
        .collect();
    let col = |k: usize| (b'B' + k as u8) as char;
    let series: String = (0..4)
        .map(|k| {
            let vals: String = OHLC[k]
                .iter()
                .enumerate()
                .map(|(i, v)| format!(r#"<c:pt idx="{i}"><c:v>{v}</c:v></c:pt>"#))
                .collect();
            let marker = if k == 3 {
                r#"<c:marker><c:symbol val="dash"/><c:size val="6"/></c:marker>"#
            } else {
                r#"<c:marker><c:symbol val="none"/></c:marker>"#
            };
            format!(
                r#"<c:ser><c:idx val="{k}"/><c:order val="{k}"/><c:tx><c:strRef><c:f>Sheet1!${c}$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>{n}</c:v></c:pt></c:strCache></c:strRef></c:tx>{no_line}{marker}<c:cat><c:strRef><c:f>Sheet1!$A$2:$A$6</c:f><c:strCache><c:ptCount val="5"/>{cats}</c:strCache></c:strRef></c:cat><c:val><c:numRef><c:f>Sheet1!${c}$2:${c}$6</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="5"/>{vals}</c:numCache></c:numRef></c:val><c:smooth val="0"/></c:ser>"#,
                c = col(k),
                n = names[k]
            )
        })
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="{A}" xmlns:r="{REL}"><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:layout/><c:stockChart>{series}<c:hiLowLines><c:spPr><a:ln w="12700"><a:solidFill><a:srgbClr val="404040"/></a:solidFill></a:ln></c:spPr></c:hiLowLines><c:upDownBars><c:gapWidth val="150"/><c:upBars><c:spPr><a:solidFill><a:srgbClr val="00B050"/></a:solidFill></c:spPr></c:upBars><c:downBars><c:spPr><a:solidFill><a:srgbClr val="C00000"/></a:solidFill></c:spPr></c:downBars></c:upDownBars><c:axId val="111"/><c:axId val="222"/></c:stockChart><c:catAx><c:axId val="111"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:crossAx val="222"/><c:crosses val="autoZero"/></c:catAx><c:valAx><c:axId val="222"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:majorGridlines/><c:crossAx val="111"/><c:crosses val="autoZero"/><c:crossBetween val="between"/></c:valAx></c:plotArea><c:plotVisOnly val="1"/></c:chart></c:chartSpace>"#
    )
}

/// The SmartArt's data model: three points and the drawing's relationship (`rId7` of the slide).
fn data_xml(steps: &[&str; 3]) -> String {
    let pts: String = steps
        .iter()
        .enumerate()
        .map(|(i, s)| {
            format!(r#"<dgm:pt modelId="{}"><dgm:prSet/><dgm:spPr/><dgm:t><a:bodyPr/><a:p><a:r><a:t>{s}</a:t></a:r></a:p></dgm:t></dgm:pt>"#, i + 1)
        })
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><dgm:dataModel xmlns:dgm="{DGM}" xmlns:a="{A}"><dgm:ptLst><dgm:pt modelId="0" type="doc"><dgm:prSet/><dgm:spPr/></dgm:pt>{pts}</dgm:ptLst><dgm:extLst><a:ext uri="http://schemas.microsoft.com/office/drawing/2008/diagram"><dsp:dataModelExt xmlns:dsp="{DSP}" relId="rId7" minVer="http://schemas.openxmlformats.org/drawingml/2006/diagram"/></a:ext></dgm:extLst></dgm:dataModel>"#
    )
}

/// The drawing PowerPoint stores: three blue rounded boxes, in EMU from the frame's corner.
fn drawing_xml() -> String {
    let boxes: String = STEPS
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let x = 228_600 + i as u64 * 3_048_000;
            format!(
                r#"<dsp:sp modelId="{{1000000{i}-0000-0000-0000-000000000000}}"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x="{x}" y="685800"/><a:ext cx="2590800" cy="1371600"/></a:xfrm><a:prstGeom prst="roundRect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="1F6FB4"/></a:solidFill><a:ln><a:noFill/></a:ln></dsp:spPr><dsp:txBody><a:bodyPr anchor="ctr"/><a:lstStyle/><a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="vi-VN" sz="2000"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:rPr><a:t>{s}</a:t></a:r></a:p></dsp:txBody><dsp:txXfrm><a:off x="{x}" y="685800"/><a:ext cx="2590800" cy="1371600"/></dsp:txXfrm></dsp:sp>"#
            )
        })
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><dsp:drawing xmlns:dgm="{DGM}" xmlns:dsp="{DSP}" xmlns:a="{A}"><dsp:spTree><dsp:nvGrpSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvGrpSpPr/></dsp:nvGrpSpPr><dsp:grpSpPr/>{boxes}</dsp:spTree></dsp:drawing>"#
    )
}

fn deck() -> Deck {
    Deck {
        name: "deck-charts",
        styled: false,
        slides: vec![
            Slide::new(5)
                .add(title(2, "Giá cổ phiếu tuần này"))
                .add(chart_frame(4)),
            Slide::new(5)
                .add(title(2, "Quy trình dự án"))
                .add(smartart_frame(4)),
            Slide::new(5)
                .add(title(2, "Nhiệt độ theo vùng"))
                .add(named_chart_frame(4, "Bề mặt")),
            Slide::new(5)
                .add(title(2, "Thị phần và doanh thu"))
                .add(named_chart_frame(4, "Tròn và cột")),
            Slide::new(5)
                .add(title(2, "Lộ trình sản phẩm"))
                .add(alternate_smartart(4)),
        ],
    }
}

/// The deck's parts: the template package plus the chart, the SmartArt parts and their
/// relationships and content types.
fn parts() -> Vec<(String, Vec<u8>)> {
    let mut parts = package(&deck());
    for (name, body) in parts.iter_mut() {
        let extra = match name.as_str() {
            "ppt/slides/_rels/slide1.xml.rels" => {
                format!(
                    r#"<Relationship Id="rId3" Type="{REL}/chart" Target="../charts/chart1.xml"/>"#
                )
            }
            "ppt/slides/_rels/slide2.xml.rels" => diagram_rels(1),
            "ppt/slides/_rels/slide3.xml.rels" => {
                format!(
                    r#"<Relationship Id="rId3" Type="{REL}/chart" Target="../charts/chart2.xml"/>"#
                )
            }
            "ppt/slides/_rels/slide4.xml.rels" => {
                format!(
                    r#"<Relationship Id="rId3" Type="{REL}/chart" Target="../charts/chart3.xml"/>"#
                )
            }
            "ppt/slides/_rels/slide5.xml.rels" => diagram_rels(2),
            "[Content_Types].xml" => {
                let o = |part: &str, ty: &str| {
                    format!(r#"<Override PartName="/ppt/{part}" ContentType="{ty}"/>"#)
                };
                let mut types: Vec<String> = (1..=3)
                    .map(|n| o(&format!("charts/chart{n}.xml"), &format!("{CT}.chart+xml")))
                    .collect();
                for n in 1..=2 {
                    for (part, ty) in [
                        ("data", "diagramData"),
                        ("layout", "diagramLayout"),
                        ("quickStyle", "diagramStyle"),
                        ("colors", "diagramColors"),
                    ] {
                        types.push(o(
                            &format!("diagrams/{part}{n}.xml"),
                            &format!("{CT}.{ty}+xml"),
                        ));
                    }
                    types.push(o(
                        &format!("diagrams/drawing{n}.xml"),
                        "application/vnd.ms-office.drawingml.diagramDrawing+xml",
                    ));
                }
                let types = types.concat();
                *body = String::from_utf8_lossy(body)
                    .replace("</Types>", &format!("{types}</Types>"))
                    .into_bytes();
                continue;
            }
            _ => continue,
        };
        *body = String::from_utf8_lossy(body)
            .replace("</Relationships>", &format!("{extra}</Relationships>"))
            .into_bytes();
    }
    let decl = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
    parts.push(("ppt/charts/chart1.xml".into(), chart_xml().into_bytes()));
    parts.push(("ppt/charts/chart2.xml".into(), surface_xml().into_bytes()));
    parts.push(("ppt/charts/chart3.xml".into(), pie_axes_xml().into_bytes()));
    for (n, steps, drawing) in [
        (1, &STEPS, drawing_xml()),
        (2, &CAPTIONS, caption_drawing_xml()),
    ] {
        let mut put = |name: &str, body: String| {
            parts.push((format!("ppt/diagrams/{name}{n}.xml"), body.into_bytes()))
        };
        put("data", data_xml(steps));
        put(
            "layout",
            format!(
                r#"{decl}<dgm:layoutDef xmlns:dgm="{DGM}" uniqueId="urn:microsoft.com/office/officeart/2005/8/layout/process1"><dgm:layoutNode name="Name0"/></dgm:layoutDef>"#
            ),
        );
        put(
            "quickStyle",
            format!(
                r#"{decl}<dgm:styleDef xmlns:dgm="{DGM}" uniqueId="urn:microsoft.com/office/officeart/2005/8/quickstyle/simple1"/>"#
            ),
        );
        put(
            "colors",
            format!(
                r#"{decl}<dgm:colorsDef xmlns:dgm="{DGM}" uniqueId="urn:microsoft.com/office/officeart/2005/8/colors/accent1_2"/>"#
            ),
        );
        put("drawing", drawing);
    }
    parts
}

/// The relationships of a slide with SmartArt number `n` (`rId3`…`rId7`).
fn diagram_rels(n: u32) -> String {
    let rel = |id: u32, ty: &str, part: &str| {
        format!(r#"<Relationship Id="rId{id}" Type="{ty}" Target="../diagrams/{part}{n}.xml"/>"#)
    };
    [
        rel(3, &format!("{REL}/diagramData"), "data"),
        rel(4, &format!("{REL}/diagramLayout"), "layout"),
        rel(5, &format!("{REL}/diagramQuickStyle"), "quickStyle"),
        rel(6, &format!("{REL}/diagramColors"), "colors"),
        rel(
            7,
            "http://schemas.microsoft.com/office/2007/relationships/diagramDrawing",
            "drawing",
        ),
    ]
    .concat()
}

/// Fixture `deck-charts-pptx`.
pub fn deck_charts_pptx(path: &Path) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, body) in parts() {
        zip.start_file(name, opts).map_err(|e| e.to_string())?;
        zip.write_all(&body).map_err(|e| e.to_string())?;
    }
    zip.finish().map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use amba_office::pptx_layout::{layout_pptx, SlideOptions};
    use amba_office::text::FontLibrary;

    #[test]
    fn the_charts_deck_draws_its_stock_chart_and_smartart_natively() {
        let dir = std::env::temp_dir().join(format!("amba-qa-deckcharts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("deck.pptx");
        deck_charts_pptx(&path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.len() < 100_000, "{} bytes", bytes.len());
        let mut deck = amba_office::pptx::Deck::open(bytes.clone()).unwrap();
        assert_eq!(deck.slides().unwrap().len(), 5);
        let laid = layout_pptx(&bytes, &FontLibrary::bundled(), &SlideOptions::default()).unwrap();
        // Neither the chart nor the SmartArt falls back to a stand-in.
        assert!(laid.fallbacks.is_empty(), "{:?}", laid.fallbacks);
        let words: Vec<&str> = laid.slides[1].texts.iter().map(|t| t.text.trim()).collect();
        for s in STEPS {
            assert!(words.contains(&s), "{s} in {words:?}");
        }
        // Slide 5 draws the SmartArt's drawing (captions below the boxes), not its fallback.
        let words: Vec<&str> = laid.slides[4].texts.iter().map(|t| t.text.trim()).collect();
        for s in CAPTIONS {
            assert!(words.contains(&s), "{s} in {words:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
