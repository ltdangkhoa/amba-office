//! Sample charts written as PNG and XML to `$AMBA_CHART_PNG_DIR`, for a look by eye or a
//! comparison with another renderer. Without the variable they are only parsed and drawn.

use super::*;
use crate::chart::{render, DrawOptions};
use crate::color::Rgba;
use crate::display;
use crate::text::FontLibrary;

const CATS: [&str; 3] = ["Q1", "Q2", "Q3"];

/// The samples: (name, chart part XML).
pub(crate) fn samples() -> Vec<(&'static str, String)> {
    let lbl = r#"<c:dLbls><c:showVal val="1"/></c:dLbls>"#;
    let three = ser(0, "Doanh thu", &CATS, &[20.0, 60.0, 100.0], lbl)
        + &ser(1, "Chi phí", &CATS, &[10.0, 30.0, 50.0], "")
        + &ser(2, "Lãi", &CATS, &[10.0, -30.0, 50.0], "");
    let head = r#"<c:title><c:tx><c:rich><a:p><a:r><a:t>Kết quả kinh doanh</a:t></a:r></a:p></c:rich></c:tx></c:title><c:legend><c:legendPos val="b"/></c:legend>"#;
    let bar = columns(&three, "clustered")
        .replace(r#"<c:barDir val="col"/>"#, r#"<c:barDir val="bar"/>"#)
        .replace(r#"<c:axPos val="b"/>"#, r#"<c:axPos val="x"/>"#)
        .replace(r#"<c:axPos val="l"/>"#, r#"<c:axPos val="b"/>"#)
        .replace(r#"<c:axPos val="x"/>"#, r#"<c:axPos val="l"/>"#);
    let line = columns(&three, "standard")
        .replace("barChart", "lineChart")
        .replace(r#"<c:barDir val="col"/>"#, "")
        .replace(r#"<c:gapWidth val="150"/>"#, r#"<c:marker val="1"/>"#);
    let pie = format!(
        r#"<c:pieChart><c:varyColors val="1"/>{}</c:pieChart>"#,
        ser(
            0,
            "Tỷ trọng",
            &["Bắc", "Trung", "Nam", "Khác"],
            &[45.0, 20.0, 30.0, 5.0],
            r#"<c:dLbls><c:showPercent val="1"/></c:dLbls>"#
        )
    );
    let doughnut = format!(
        r#"<c:doughnutChart><c:varyColors val="1"/>{}{}<c:holeSize val="50"/></c:doughnutChart>"#,
        ser(0, "2025", &CATS, &[45.0, 20.0, 30.0], ""),
        ser(1, "2026", &CATS, &[40.0, 25.0, 35.0], "")
    );
    // Scatter, bubble and radar charts as python-pptx writes them (TASK-825).
    use super::xy::{bubble, scatter, xy_ser, NO_LINE};
    let xs = [1.0, 2.5, 4.0, 6.0];
    let xy_two = |extra: &str, tail: &str| {
        xy_ser(0, &xs, &[12.0, 30.0, 22.0, 41.0], extra, tail)
            + &xy_ser(1, &xs, &[8.0, 14.0, 35.0, 28.0], extra, tail)
    };
    let bubble_size = |v: [f64; 4]| {
        let pts: String = v
            .iter()
            .enumerate()
            .map(|(k, x)| format!(r#"<c:pt idx="{k}"><c:v>{x}</c:v></c:pt>"#))
            .collect();
        format!(
            r#"<c:bubbleSize><c:numLit><c:ptCount val="4"/>{pts}</c:numLit></c:bubbleSize><c:bubble3D val="0"/>"#
        )
    };
    let cats5 = ["Giá", "Chất lượng", "Dịch vụ", "Giao hàng", "Bảo hành"];
    let radar_two = ser(0, "2025", &cats5, &[3.0, 4.0, 2.5, 4.5, 3.5], "")
        + &ser(1, "2026", &cats5, &[4.0, 3.5, 4.0, 3.0, 4.5], "");
    let radar = |style: &str| super::radar::radar(style, &radar_two);
    let legend = r#"<c:legend><c:legendPos val="b"/></c:legend>"#;
    let with_legend = |xml: String| {
        xml.replace(
            "<c:autoTitleDeleted",
            &format!("{legend}<c:autoTitleDeleted"),
        )
    };
    vec![
        (
            "scatter_markers",
            with_legend(scatter("lineMarker", &xy_two(NO_LINE, ""))),
        ),
        (
            "scatter_lines",
            with_legend(scatter("lineMarker", &xy_two("", ""))),
        ),
        (
            "scatter_smooth",
            with_legend(scatter(
                "smoothMarker",
                &xy_two("", r#"<c:smooth val="1"/>"#),
            )),
        ),
        (
            "bubble",
            with_legend(bubble(
                r#"<c:bubbleScale val="100"/><c:showNegBubbles val="0"/>"#,
                &(xy_ser(
                    0,
                    &xs,
                    &[12.0, 30.0, 22.0, 41.0],
                    "",
                    &bubble_size([3.0, 9.0, 1.0, 5.0]),
                ) + &xy_ser(
                    1,
                    &xs,
                    &[8.0, 14.0, 35.0, 28.0],
                    "",
                    &bubble_size([2.0, 4.0, 6.0, -1.0]),
                )),
            )),
        ),
        ("radar_standard", with_legend(radar("standard"))),
        ("radar_marker", with_legend(radar("marker"))),
        ("radar_filled", with_legend(radar("filled"))),
        ("column", part(head, &columns(&three, "clustered"))),
        ("stacked", part(head, &columns(&three, "stacked"))),
        ("bar", part(head, &bar)),
        ("line", part(head, &line)),
        (
            "pie",
            part(r#"<c:legend><c:legendPos val="r"/></c:legend>"#, &pie),
        ),
        (
            "doughnut",
            part(r#"<c:legend><c:legendPos val="t"/></c:legend>"#, &doughnut),
        ),
    ]
}

#[test]
fn samples_parse_and_dump_when_asked() {
    let fonts = FontLibrary::bundled();
    let dir = std::env::var("AMBA_CHART_PNG_DIR").ok();
    let opts = DrawOptions {
        background: Some(Rgba::WHITE),
        ..DrawOptions::default()
    };
    for (name, xml) in samples() {
        // Every sample is drawn natively (never `Unsupported`), with paths, the same each time.
        let chart = parse(&xml).unwrap_or_else(|e| panic!("{name}: {e}"));
        let l = render(&chart, &fonts, 480.0, 300.0, &opts);
        l.validate().unwrap();
        assert!(
            l.items.iter().any(|i| matches!(
                i,
                display::Item::FillPath { .. } | display::Item::FillRect { .. }
            )),
            "{name}"
        );
        let again = render(&parse(&xml).unwrap(), &fonts, 480.0, 300.0, &opts);
        assert_eq!(display::encode(&l), display::encode(&again), "{name}");
        if let Some(dir) = &dir {
            let png = display::render_png(&l, &fonts, 2.0).unwrap();
            std::fs::write(format!("{dir}/{name}.png"), png).unwrap();
            std::fs::write(format!("{dir}/{name}.xml"), &xml).unwrap();
        }
    }
}
