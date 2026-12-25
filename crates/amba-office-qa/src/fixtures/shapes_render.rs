//! Synthetic deck for the shape drawing scenario (`p-shapes-render`): one blank slide with
//! a grid of 24 preset shapes the slide view used to draw as plain boxes (stars, callouts,
//! symbols, arcs, block and curved arrows, solids, flowchart shapes), filled red without an
//! outline, and a row of three blue rectangles: one with its own outer shadow, one with the
//! theme's shadow through `p:style/a:effectRef idx="3"` (the theme is patched to have one), and
//! one with the same reference but an empty `a:effectLst` (no shadow). Built at run time from
//! the neutral template; the scenario relies on the
//! names, order and geometry below, so keep both in step.

use std::path::Path;

use super::deck_edit::{package, pt, Deck, Slide};

/// The grid's presets, in order (6 per row).
pub const PRESETS: [&str; 24] = [
    "star5",
    "star8",
    "star12",
    "star24",
    "wedgeEllipseCallout",
    "cloudCallout",
    "heart",
    "sun",
    "moon",
    "smileyFace",
    "noSmoking",
    "donut",
    "pie",
    "blockArc",
    "chord",
    "quadArrow",
    "leftRightArrow",
    "upDownArrow",
    "curvedRightArrow",
    "uturnArrow",
    "can",
    "cube",
    "flowChartPunchedTape",
    "flowChartDocument",
];

const EMU: i64 = 12_700;
const SHADOW: &str = r#"<a:outerShdw blurRad="50800" dist="101600" dir="2700000" algn="tl" rotWithShape="0"><a:srgbClr val="000000"><a:alpha val="60000"/></a:srgbClr></a:outerShdw>"#;
const THEME_SHADOW: &str = r#"<a:outerShdw blurRad="50800" dist="101600" dir="5400000" algn="ctr" rotWithShape="0"><a:srgbClr val="000000"><a:alpha val="60000"/></a:srgbClr></a:outerShdw>"#;

fn xfrm((x, y, w, h): (i64, i64, i64, i64)) -> String {
    format!(
        r#"<a:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></a:xfrm>"#,
        x * EMU,
        y * EMU,
        w * EMU,
        h * EMU
    )
}

/// A shape `name` with `prst`, a solid `fill`, no outline, `extra` after the outline in its
/// `p:spPr`, an optional `p:style` and text.
fn sp(
    id: u32,
    name: &str,
    prst: &str,
    rect: (i64, i64, i64, i64),
    (fill, extra): (&str, &str),
    style: &str,
    text: &str,
) -> String {
    let body = if text.is_empty() {
        String::new()
    } else {
        format!(
            r#"<p:txBody><a:bodyPr lIns="0" rIns="0" anchor="ctr"/><a:lstStyle/>{}</p:txBody>"#,
            pt(text)
        )
    };
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>{}<a:prstGeom prst="{prst}"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="{fill}"/></a:solidFill><a:ln><a:noFill/></a:ln>{extra}</p:spPr>{style}{body}</p:sp>"#,
        xfrm(rect)
    )
}

fn deck() -> Deck {
    let mut slide = Slide::new(6);
    for (i, prst) in PRESETS.iter().enumerate() {
        let (col, row) = ((i % 6) as i64, (i / 6) as i64);
        let rect = (40 + col * 150, 20 + row * 100, 110, 75);
        let text = if *prst == "star5" { "Sao" } else { "" };
        slide = slide.add(sp(
            10 + i as u32,
            &format!("Hình {prst}"),
            prst,
            rect,
            ("C00000", ""),
            "",
            text,
        ));
    }
    let style = r#"<p:style><a:lnRef idx="0"><a:schemeClr val="accent1"/></a:lnRef><a:fillRef idx="1"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="3"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></p:style>"#;
    let row = |i: i64| (80 + i * 280, 430, 160, 70);
    slide = slide
        .add(sp(
            40,
            "Bóng riêng",
            "rect",
            row(0),
            ("4472C4", &format!("<a:effectLst>{SHADOW}</a:effectLst>")),
            "",
            "",
        ))
        .add(sp(
            41,
            "Bóng chủ đề",
            "rect",
            row(1),
            ("4472C4", ""),
            style,
            "",
        ))
        .add(sp(
            42,
            "Không bóng",
            "rect",
            row(2),
            ("4472C4", "<a:effectLst/>"),
            style,
            "",
        ));
    Deck {
        name: "shapes-render",
        styled: false,
        slides: vec![slide],
    }
}

/// Fixture `shapes-render-pptx`.
pub fn shapes_render_pptx(path: &Path) -> Result<(), String> {
    let mut parts = package(&deck());
    let (_, theme) = parts
        .iter_mut()
        .find(|(n, _)| n == "ppt/theme/theme1.xml")
        .ok_or("the template has no theme1.xml")?;
    let xml = String::from_utf8(std::mem::take(theme)).map_err(|e| e.to_string())?;
    let empty = "<a:effectStyle><a:effectLst/></a:effectStyle>";
    let at = xml
        .rfind(empty)
        .ok_or("the theme has no third effect style")?;
    let patched = format!(
        "{}<a:effectStyle><a:effectLst>{THEME_SHADOW}</a:effectLst></a:effectStyle>{}",
        &xml[..at],
        &xml[at + empty.len()..]
    );
    *theme = patched.into_bytes();
    super::deck_edit::write_parts(&parts, path)
}
