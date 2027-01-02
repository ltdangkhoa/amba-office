//! `add_chart`: chart part insertion (DrawingML for the chart and its drawing anchor).

use crate::verifier::refs;
use crate::verifier::xml::{self, El, Node};

use super::chart_edit::{retype, CHART_TYPES};
use super::objects::AFTER_CF;
use super::{insert_ordered, EResult, Workbook, NS_REL};

pub struct Series {
    pub name: String,
    pub categories: String,
    pub values: String,
}

/// The kinds [`chart`] writes; the others of [`CHART_TYPES`] are made from a chart of columns.
const KINDS: &[&str] = &["column", "bar", "line", "area", "pie"];

/// Most series of a chart, as in Excel.
const MOST_SERIES: usize = 255;

fn esc(s: &str) -> String {
    crate::xml_chars::clean(s)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// `tx` of a series: a cell reference (`Sheet!$A$4`) or a literal name.
fn series_name(name: &str) -> String {
    if name.is_empty() {
        return String::new();
    }
    if name.contains('!') {
        format!("<c:tx><c:strRef><c:f>{}</c:f></c:strRef></c:tx>", esc(name))
    } else {
        format!("<c:tx><c:v>{}</c:v></c:tx>", esc(name))
    }
}

pub fn chart(kind: &str, title: &str, series: &[Series]) -> String {
    const PALETTE: [&str; 6] = ["4472C4", "ED7D31", "A5A5A5", "FFC000", "5B9BD5", "70AD47"];
    let mut sers = String::new();
    for (i, s) in series.iter().enumerate() {
        let color = PALETTE[i % PALETTE.len()];
        let look = match kind.split('_').next().unwrap_or(kind) {
            "line" => format!(
                r#"<c:spPr><a:ln w="28575" cap="rnd"><a:solidFill><a:srgbClr val="{color}"/></a:solidFill><a:round/></a:ln></c:spPr><c:marker><c:symbol val="none"/></c:marker>"#
            ),
            "pie" | "doughnut" => String::new(),
            // Points without a line between them.
            "scatter" => format!(
                r#"<c:spPr><a:ln w="19050"><a:noFill/></a:ln></c:spPr><c:marker><c:symbol val="circle"/><c:size val="5"/><c:spPr><a:solidFill><a:srgbClr val="{color}"/></a:solidFill></c:spPr></c:marker>"#
            ),
            "area" => {
                format!(r#"<c:spPr><a:solidFill><a:srgbClr val="{color}"/></a:solidFill></c:spPr>"#)
            }
            _ => format!(
                r#"<c:spPr><a:solidFill><a:srgbClr val="{color}"/></a:solidFill></c:spPr><c:invertIfNegative val="0"/>"#
            ),
        };
        let cat = if s.categories.is_empty() {
            String::new()
        } else {
            format!(
                "<c:cat><c:numRef><c:f>{}</c:f></c:numRef></c:cat>",
                esc(&s.categories)
            )
        };
        sers.push_str(&format!(
            r#"<c:ser><c:idx val="{i}"/><c:order val="{i}"/>{}{look}{cat}<c:val><c:numRef><c:f>{}</c:f></c:numRef></c:val>{}</c:ser>"#,
            series_name(&s.name),
            esc(&s.values),
            if kind == "line" { r#"<c:smooth val="0"/>"# } else { "" }
        ));
    }
    let axes_ids = r#"<c:axId val="50010001"/><c:axId val="50010002"/>"#;
    let plot = match kind {
        "line" => format!(
            r#"<c:lineChart><c:grouping val="standard"/><c:varyColors val="0"/>{sers}<c:marker val="1"/>{axes_ids}</c:lineChart>"#
        ),
        "area" => format!(
            r#"<c:areaChart><c:grouping val="standard"/><c:varyColors val="0"/>{sers}{axes_ids}</c:areaChart>"#
        ),
        "pie" => format!(
            r#"<c:pieChart><c:varyColors val="1"/>{sers}<c:firstSliceAng val="0"/></c:pieChart>"#
        ),
        _ => format!(
            r#"<c:barChart><c:barDir val="{}"/><c:grouping val="clustered"/><c:varyColors val="0"/>{sers}<c:gapWidth val="150"/>{axes_ids}</c:barChart>"#,
            if kind == "bar" { "bar" } else { "col" }
        ),
    };
    let (cat_pos, val_pos) = if kind == "bar" {
        ("l", "b")
    } else {
        ("b", "l")
    };
    let axes = if kind == "pie" {
        String::new()
    } else {
        format!(
            r##"<c:catAx><c:axId val="50010001"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="{cat_pos}"/><c:numFmt formatCode="General" sourceLinked="1"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="low"/><c:crossAx val="50010002"/><c:crosses val="autoZero"/><c:auto val="1"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/><c:noMultiLvlLbl val="0"/></c:catAx><c:valAx><c:axId val="50010002"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="{val_pos}"/><c:majorGridlines/><c:numFmt formatCode="General" sourceLinked="1"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/><c:crossAx val="50010001"/><c:crosses val="autoZero"/><c:crossBetween val="between"/></c:valAx>"##
        )
    };
    let title_xml = if title.is_empty() {
        r#"<c:autoTitleDeleted val="1"/>"#.to_string()
    } else {
        format!(
            r#"<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="1400" b="1"/></a:pPr><a:r><a:rPr lang="en-US" sz="1400" b="1"/><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title><c:autoTitleDeleted val="0"/>"#,
            esc(title)
        )
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="{NS_REL}"><c:roundedCorners val="0"/><c:chart>{title_xml}<c:plotArea><c:layout/>{plot}{axes}</c:plotArea><c:legend><c:legendPos val="b"/><c:overlay val="0"/></c:legend><c:plotVisOnly val="1"/><c:dispBlanksAs val="gap"/></c:chart></c:chartSpace>"#
    )
}

/// One two-cell anchor holding a chart frame (`rid` = drawing → chart relationship).
pub fn anchor_xml(id: u32, c0: u32, r0: u32, c1: u32, r1: u32, rid: &str) -> String {
    format!(
        r#"<xdr:twoCellAnchor editAs="oneCell" xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><xdr:from><xdr:col>{c0}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{r0}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:to><xdr:col>{c1}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{r1}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to><xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="{id}" name="Chart {id}"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:r="{NS_REL}" r:id="{rid}"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor>"#
    )
}

pub fn empty_drawing() -> String {
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"></xdr:wsDr>"#
        .to_string()
}

impl Workbook {
    /// Adds a chart anchored at `anchor` (top-left cell), `cols` × `rows` cells large, to
    /// the sheet's drawing (created when the sheet has none).
    #[allow(clippy::too_many_arguments)]
    pub fn add_chart(
        &mut self,
        part: &str,
        kind: &str,
        title: &str,
        anchor: &str,
        cols: u32,
        rows: u32,
        series: &[Series],
    ) -> EResult<()> {
        if !CHART_TYPES.contains(&kind) {
            return Err(format!(
                "unknown chart type '{kind}' (use {})",
                CHART_TYPES.join(", ")
            ));
        }
        if series.is_empty() || series.len() > MOST_SERIES {
            return Err(format!("a chart needs 1–{MOST_SERIES} series"));
        }
        for s in series {
            if !s.values.contains('!') {
                return Err(format!(
                    "series values '{}' must be sheet-qualified (e.g. 'Data'!$B$2:$B$13)",
                    s.values
                ));
            }
        }
        let a = refs::parse_cell(&anchor.replace('$', ""))
            .ok_or_else(|| format!("bad anchor cell '{anchor}'"))?;
        let (ci, chart_part) = self.next_part("xl/charts/chart", ".xml");
        let mut root = xml::parse(chart(kind, title, series).as_bytes())?.root;
        self.fill_chart_caches(&mut root)?;
        if !KINDS.contains(&kind) {
            retype(&mut root, kind)?;
        }
        self.put_new(&chart_part, root);
        self.add_content_type(
            &chart_part,
            "application/vnd.openxmlformats-officedocument.drawingml.chart+xml",
        )?;
        let existing = self
            .rels_of(part)?
            .into_iter()
            .find(|r| r.kind == "drawing")
            .map(|r| r.target);
        let drawing_part = match existing {
            Some(d) => d,
            None => {
                let (di, dp) = self.next_part("xl/drawings/drawing", ".xml");
                self.put_new(&dp, xml::parse(empty_drawing().as_bytes())?.root);
                self.add_content_type(
                    &dp,
                    "application/vnd.openxmlformats-officedocument.drawing+xml",
                )?;
                let rid = self.add_rel(part, "drawing", &format!("../drawings/drawing{di}.xml"))?;
                let rp = self.r_prefix(part)?;
                let d = self.doc(part)?;
                insert_ordered(
                    &mut d.root,
                    El::new("drawing").with_attr(&format!("{rp}:id"), &rid),
                    &AFTER_CF[13..],
                );
                self.touch(part);
                dp
            }
        };
        let rid = self.add_rel(&drawing_part, "chart", &format!("../charts/chart{ci}.xml"))?;
        let d = self.doc(&drawing_part)?;
        let mut max_id = 1;
        d.root.walk(&mut |e| {
            if e.local() == "cNvPr" {
                max_id = max_id.max(e.get("id").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0));
            }
        });
        let an = xml::parse(
            anchor_xml(
                max_id + 1,
                a.col,
                a.row,
                a.col + cols.max(1),
                a.row + rows.max(1),
                &rid,
            )
            .as_bytes(),
        )?
        .root;
        d.root.children.push(Node::El(an));
        self.touch(&drawing_part);
        Ok(())
    }
}
