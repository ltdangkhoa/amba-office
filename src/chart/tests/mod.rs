//! Chart tests on synthetic chart parts built here.

mod defaults;
mod draw;
mod log_axis;
mod parse;
mod python_pptx;
mod radar;
mod samples;
mod scale;
mod stock;
mod surface;
mod trend;
mod xy;

use super::{parse_xml, Chart, ChartError, OfficeTheme};
use crate::numfmt::FormatOptions;

pub(super) const NS: &str = r#"xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#;

/// A series with a cached name, string categories and numeric values; `extra` goes after
/// `c:tx` (spPr, marker, dPt, dLbls…).
pub(super) fn ser(i: usize, name: &str, cats: &[&str], vals: &[f64], extra: &str) -> String {
    let mut s = format!(
        r#"<c:ser><c:idx val="{i}"/><c:order val="{i}"/><c:tx><c:strRef><c:f>Sheet1!$B$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>{name}</c:v></c:pt></c:strCache></c:strRef></c:tx>{extra}<c:cat><c:strRef><c:f>Sheet1!$A$2</c:f><c:strCache><c:ptCount val="{}"/>"#,
        cats.len()
    );
    for (k, c) in cats.iter().enumerate() {
        s += &format!(r#"<c:pt idx="{k}"><c:v>{c}</c:v></c:pt>"#);
    }
    s += &format!(
        r#"</c:strCache></c:strRef></c:cat><c:val><c:numRef><c:f>Sheet1!$B$2</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="{}"/>"#,
        vals.len()
    );
    for (k, v) in vals.iter().enumerate() {
        s += &format!(r#"<c:pt idx="{k}"><c:v>{v}</c:v></c:pt>"#);
    }
    s + "</c:numCache></c:numRef></c:val></c:ser>"
}

/// The usual category and value axis pair (ids 1 and 2).
pub(super) const AXES: &str = r#"<c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:crossAx val="2"/><c:crosses val="autoZero"/></c:catAx><c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:majorGridlines/><c:numFmt formatCode="General" sourceLinked="1"/><c:crossAx val="1"/><c:crosses val="autoZero"/><c:crossBetween val="between"/></c:valAx>"#;

/// A chart part with `plot` (plot groups and axes) inside the plot area and `chart_extra`
/// (title, legend…) before it.
pub(super) fn part(chart_extra: &str, plot: &str) -> String {
    format!(
        r#"<c:chartSpace {NS}><c:chart>{chart_extra}<c:autoTitleDeleted val="1"/><c:plotArea><c:layout/>{plot}</c:plotArea></c:chart></c:chartSpace>"#
    )
}

/// A clustered column group on axes 1/2.
pub(super) fn columns(series: &str, grouping: &str) -> String {
    format!(
        r#"<c:barChart><c:barDir val="col"/><c:grouping val="{grouping}"/><c:varyColors val="0"/>{series}<c:gapWidth val="150"/><c:axId val="1"/><c:axId val="2"/></c:barChart>{AXES}"#
    )
}

pub(super) fn parse(xml: &str) -> Result<Chart, ChartError> {
    parse_xml(
        xml.as_bytes(),
        &OfficeTheme,
        None,
        &FormatOptions::default(),
    )
}
