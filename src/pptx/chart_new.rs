//! `add_chart`: a native chart (column, bar, line, pie, area) with cached values and an
//! embedded workbook holding the same data, so "Edit Data" in PowerPoint shows it.

use crate::verifier::xml::{self, El};

use super::chart::SeriesIn;
use super::{Deck, EResult, CT_CHART, CT_XLSX};
use crate::opc::relative_target;
use crate::xlsx::{cell_name, fmt_num};

pub const KINDS: &[&str] = &["column", "bar", "line", "pie", "area", "doughnut"];

fn esc(s: &str) -> String {
    crate::xml_chars::clean(s)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn abs(r: u32, c: u32) -> String {
    let n = cell_name(r, c);
    let split = n.find(|ch: char| ch.is_ascii_digit()).unwrap_or(n.len());
    format!("${}${}", &n[..split], &n[split..])
}

fn str_cache(vals: &[String]) -> String {
    let mut s = format!(r#"<c:strCache><c:ptCount val="{}"/>"#, vals.len());
    for (i, v) in vals.iter().enumerate() {
        s.push_str(&format!(r#"<c:pt idx="{i}"><c:v>{}</c:v></c:pt>"#, esc(v)));
    }
    s + "</c:strCache>"
}

fn num_cache(vals: &[Option<f64>]) -> String {
    let mut s = format!(
        r#"<c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="{}"/>"#,
        vals.len()
    );
    for (i, v) in vals.iter().enumerate() {
        if let Some(v) = v {
            s.push_str(&format!(
                r#"<c:pt idx="{i}"><c:v>{}</c:v></c:pt>"#,
                fmt_num(*v)
            ));
        }
    }
    s + "</c:numCache>"
}

pub fn chart_xml(kind: &str, title: Option<&str>, cats: &[String], series: &[SeriesIn]) -> String {
    let n = cats.len() as u32;
    let mut sers = String::new();
    for (i, s) in series.iter().enumerate() {
        let col = i as u32 + 1;
        let name = s
            .name
            .clone()
            .unwrap_or_else(|| format!("Series {}", i + 1));
        let look = match kind {
            "line" => format!(
                r#"<c:spPr><a:ln w="28575" cap="rnd"><a:solidFill><a:schemeClr val="accent{}"/></a:solidFill><a:round/></a:ln></c:spPr><c:marker><c:symbol val="none"/></c:marker>"#,
                i % 6 + 1
            ),
            "pie" | "doughnut" => String::new(),
            _ => format!(
                r#"<c:spPr><a:solidFill><a:schemeClr val="accent{}"/></a:solidFill></c:spPr>"#,
                i % 6 + 1
            ),
        };
        let inv = if matches!(kind, "column" | "bar") {
            r#"<c:invertIfNegative val="0"/>"#
        } else {
            ""
        };
        sers.push_str(&format!(
            r#"<c:ser><c:idx val="{i}"/><c:order val="{i}"/><c:tx><c:strRef><c:f>Sheet1!{}</c:f>{}</c:strRef></c:tx>{look}{inv}<c:cat><c:strRef><c:f>Sheet1!{}:{}</c:f>{}</c:strRef></c:cat><c:val><c:numRef><c:f>Sheet1!{}:{}</c:f>{}</c:numRef></c:val>{}</c:ser>"#,
            abs(0, col),
            str_cache(std::slice::from_ref(&name)),
            abs(1, 0),
            abs(n, 0),
            str_cache(cats),
            abs(1, col),
            abs(n, col),
            num_cache(s.values.as_deref().unwrap_or(&[])),
            if kind == "line" { r#"<c:smooth val="0"/>"# } else { "" }
        ));
    }
    let axes = r#"<c:axId val="50020001"/><c:axId val="50020002"/>"#;
    let plot = match kind {
        "line" => format!(
            r#"<c:lineChart><c:grouping val="standard"/><c:varyColors val="0"/>{sers}<c:marker val="1"/>{axes}</c:lineChart>"#
        ),
        "area" => format!(
            r#"<c:areaChart><c:grouping val="standard"/><c:varyColors val="0"/>{sers}{axes}</c:areaChart>"#
        ),
        "pie" => format!(
            r#"<c:pieChart><c:varyColors val="1"/>{sers}<c:firstSliceAng val="0"/></c:pieChart>"#
        ),
        "doughnut" => format!(
            r#"<c:doughnutChart><c:varyColors val="1"/>{sers}<c:firstSliceAng val="0"/><c:holeSize val="50"/></c:doughnutChart>"#
        ),
        _ => format!(
            r#"<c:barChart><c:barDir val="{}"/><c:grouping val="clustered"/><c:varyColors val="0"/>{sers}<c:gapWidth val="150"/>{axes}</c:barChart>"#,
            if kind == "bar" { "bar" } else { "col" }
        ),
    };
    let axes_xml = if matches!(kind, "pie" | "doughnut") {
        String::new()
    } else {
        let (cat_pos, val_pos) = if kind == "bar" {
            ("l", "b")
        } else {
            ("b", "l")
        };
        format!(
            r#"<c:catAx><c:axId val="50020001"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="{cat_pos}"/><c:numFmt formatCode="General" sourceLinked="1"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="50020002"/><c:crosses val="autoZero"/><c:auto val="1"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/><c:noMultiLvlLbl val="0"/></c:catAx><c:valAx><c:axId val="50020002"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="{val_pos}"/><c:majorGridlines/><c:numFmt formatCode="General" sourceLinked="1"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="50020001"/><c:crosses val="autoZero"/><c:crossBetween val="between"/></c:valAx>"#
        )
    };
    let title_xml = match title {
        Some(t) if !t.is_empty() => format!(
            r#"<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title><c:autoTitleDeleted val="0"/>"#,
            esc(t)
        ),
        _ => r#"<c:autoTitleDeleted val="1"/>"#.into(),
    };
    let legend = if series.len() > 1 || matches!(kind, "pie" | "doughnut") {
        r#"<c:legend><c:legendPos val="b"/><c:overlay val="0"/></c:legend>"#
    } else {
        ""
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:date1904 val="0"/><c:roundedCorners val="0"/><c:chart>{title_xml}<c:plotArea><c:layout/>{plot}{axes_xml}</c:plotArea>{legend}<c:plotVisOnly val="1"/><c:dispBlanksAs val="gap"/></c:chart><c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1400"/></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr><c:externalData r:id="rId1"><c:autoUpdate val="0"/></c:externalData></c:chartSpace>"#
    )
}

/// The embedded workbook: categories in column A from row 2, one column per series
/// (all coordinates 0-based, as in `crate::verifier::refs`).
pub fn workbook(cats: &[String], series: &[SeriesIn]) -> EResult<Vec<u8>> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb
        .add_worksheet()
        .set_name("Sheet1")
        .map_err(|e| e.to_string())?;
    let e = |e: rust_xlsxwriter::XlsxError| e.to_string();
    ws.write_string(0, 0, " ").map_err(e)?;
    for (i, c) in cats.iter().enumerate() {
        ws.write_string(i as u32 + 1, 0, c).map_err(e)?;
    }
    for (k, s) in series.iter().enumerate() {
        let col = k as u16 + 1;
        ws.write_string(
            0,
            col,
            s.name
                .clone()
                .unwrap_or_else(|| format!("Series {}", k + 1)),
        )
        .map_err(e)?;
        for (i, v) in s.values.iter().flatten().enumerate() {
            if let Some(v) = v {
                ws.write_number(i as u32 + 1, col, *v).map_err(e)?;
            }
        }
    }
    wb.save_to_buffer().map_err(|e| e.to_string())
}

pub fn frame(id: u32, rid: &str, r_prefix: &str, geom: (i64, i64, i64, i64)) -> El {
    let (x, y, cx, cy) = geom;
    let chart = El::new("c:chart")
        .with_attr("xmlns:c", super::NS_C)
        .with_attr(&format!("xmlns:{r_prefix}"), crate::opc::NS_REL)
        .with_attr(&format!("{r_prefix}:id"), rid);
    El::new("p:graphicFrame")
        .with_child(
            El::new("p:nvGraphicFramePr")
                .with_child(
                    El::new("p:cNvPr")
                        .with_attr("id", &id.to_string())
                        .with_attr("name", &format!("Chart {}", id - 1)),
                )
                .with_child(
                    El::new("p:cNvGraphicFramePr")
                        .with_child(El::new("a:graphicFrameLocks").with_attr("noGrp", "1")),
                )
                .with_child(El::new("p:nvPr")),
        )
        .with_child(
            El::new("p:xfrm")
                .with_child(
                    El::new("a:off")
                        .with_attr("x", &x.to_string())
                        .with_attr("y", &y.to_string()),
                )
                .with_child(
                    El::new("a:ext")
                        .with_attr("cx", &cx.to_string())
                        .with_attr("cy", &cy.to_string()),
                ),
        )
        .with_child(
            El::new("a:graphic").with_child(
                El::new("a:graphicData")
                    .with_attr("uri", super::NS_C)
                    .with_child(chart),
            ),
        )
}

impl Deck {
    /// Creates the chart and workbook parts and their relationships; returns
    /// (chart part, relationship id from the slide).
    pub fn new_chart(
        &mut self,
        slide_part: &str,
        kind: &str,
        title: Option<&str>,
        cats: &[String],
        series: &[SeriesIn],
    ) -> EResult<(String, String)> {
        if !KINDS.contains(&kind) {
            return Err(format!(
                "chart type '{kind}' is not supported (types: {})",
                KINDS.join(", ")
            ));
        }
        if cats.is_empty() || series.is_empty() {
            return Err("a chart needs categories and at least one series".into());
        }
        for (i, s) in series.iter().enumerate() {
            let n = s
                .values
                .as_ref()
                .map(|v| v.len())
                .ok_or_else(|| format!("series {} needs values", i + 1))?;
            if n != cats.len() {
                return Err(format!(
                    "series {} has {n} values for {} categories",
                    i + 1,
                    cats.len()
                ));
            }
        }
        if matches!(kind, "pie") && series.len() > 1 {
            return Err("a pie chart shows one series".into());
        }
        // The chart's part and its workbook have to hold the same names.
        let clean = |s: &String| crate::xml_chars::clean(s).into_owned();
        let cats: Vec<String> = cats.iter().map(clean).collect();
        let mut series = series.to_vec();
        for s in &mut series {
            s.name = s.name.as_ref().map(clean);
        }
        let (cats, series) = (&cats[..], &series[..]);
        let (_, part) = self.next_part("ppt/charts/chart", ".xml");
        let (_, emb) = self.next_part("ppt/embeddings/Microsoft_Excel_Worksheet", ".xlsx");
        let doc = xml::parse(chart_xml(kind, title, cats, series).as_bytes())?;
        self.put_doc(&part, doc);
        self.add_content_type(&part, CT_CHART)?;
        self.put_raw(&emb, workbook(cats, series)?);
        self.ensure_default_content_type("xlsx", CT_XLSX)?;
        let rid = self.add_rel(&part, "package", &relative_target(&part, &emb))?;
        if rid != "rId1" {
            let d = self.doc(&part)?;
            d.root.walk_mut(&mut |e| {
                if e.local() == "externalData" {
                    e.set("r:id", &rid);
                }
            });
        }
        let srid = self.add_rel(slide_part, "chart", &relative_target(slide_part, &part))?;
        Ok((part, srid))
    }
}
