//! DrawingML (`a:` elements) for OfficeArt shapes.
//!
//! The functions return XML fragments in the DrawingML main namespace (prefix `a:`), so a
//! host wraps them in its own shape element: `p:spPr` for slides, `pic:spPr` for Word
//! pictures, `xdr:spPr` for spreadsheet drawings. Colours that refer to the host's scheme or
//! palette are resolved by a callback the host passes; an unresolved colour falls back to
//! the property's default.

use super::shape::{flags, pid, Color, Props, Shape};

/// Resolves a [`Color`] to RGB; `None` uses the property's default.
pub type Resolve<'r> = &'r dyn Fn(Color) -> Option<[u8; 3]>;

/// A shape's box in EMU: x, y, width, height.
pub type Rect = [i64; 4];

/// The DrawingML preset for an `MSOSPT` shape type; unknown and custom (freeform) types are
/// drawn as rectangles.
pub fn preset(shape_type: u16) -> &'static str {
    match shape_type {
        2 => "roundRect",
        3 => "ellipse",
        4 => "diamond",
        5 => "triangle",
        6 => "rtTriangle",
        7 => "parallelogram",
        8 => "trapezoid",
        9 => "hexagon",
        10 => "octagon",
        11 => "plus",
        12 => "star5",
        13 => "rightArrow",
        15 => "homePlate",
        16 => "cube",
        19 => "arc",
        20 => "line",
        21 => "plaque",
        22 => "can",
        23 => "donut",
        32 => "straightConnector1",
        33 => "bentConnector2",
        34 => "bentConnector3",
        37 => "curvedConnector2",
        38 => "curvedConnector3",
        41 | 178 => "callout1",
        42 => "callout2",
        43 => "callout3",
        44 | 179 => "accentCallout1",
        45 => "accentCallout2",
        46 => "accentCallout3",
        47 | 180 => "borderCallout1",
        48 => "borderCallout2",
        49 => "borderCallout3",
        50 | 181 => "accentBorderCallout1",
        51 => "accentBorderCallout2",
        52 => "accentBorderCallout3",
        55 => "chevron",
        56 => "pentagon",
        57 => "noSmoking",
        58 => "star8",
        59 => "star16",
        60 => "star32",
        61 => "wedgeRectCallout",
        62 => "wedgeRoundRectCallout",
        63 => "wedgeEllipseCallout",
        64 => "wave",
        65 => "foldedCorner",
        66 => "leftArrow",
        67 => "downArrow",
        68 => "upArrow",
        69 => "leftRightArrow",
        70 => "upDownArrow",
        71 => "irregularSeal1",
        72 => "irregularSeal2",
        73 => "lightningBolt",
        74 => "heart",
        76 => "quadArrow",
        84 => "bevel",
        85 => "leftBracket",
        86 => "rightBracket",
        87 => "leftBrace",
        88 => "rightBrace",
        92 => "star24",
        93 => "stripedRightArrow",
        94 => "notchedRightArrow",
        95 => "blockArc",
        96 => "smileyFace",
        106 => "wedgeEllipseCallout",
        109 => "flowChartProcess",
        110 => "flowChartDecision",
        111 => "flowChartInputOutput",
        112 => "flowChartPredefinedProcess",
        114 => "flowChartDocument",
        116 => "flowChartTerminator",
        120 => "flowChartConnector",
        183 => "sun",
        184 => "moon",
        185 => "bracketPair",
        186 => "bracePair",
        187 => "star4",
        188 => "doubleWave",
        _ => "rect",
    }
}

/// Whether the shape type is a line or connector (no fill, drawn by its line only).
pub fn is_line(shape_type: u16) -> bool {
    matches!(shape_type, 20 | 32..=40)
}

/// `<a:prstGeom>` for the shape type.
pub fn geometry(shape_type: u16) -> String {
    format!(
        "<a:prstGeom prst=\"{}\"><a:avLst/></a:prstGeom>",
        preset(shape_type)
    )
}

/// The elements of an `IMsoArray` complex property: count, allocated count, element size,
/// then the elements. An element size of 0xFFF0 means 4-byte elements.
fn mso_array(data: &[u8]) -> Option<(usize, &[u8])> {
    let n = usize::from(u16::from_le_bytes([*data.first()?, *data.get(1)?]));
    let size = match u16::from_le_bytes([*data.get(4)?, *data.get(5)?]) {
        0xFFF0 => 4,
        s => usize::from(s),
    };
    let body = data.get(6..)?;
    // A short array keeps the elements it has.
    let n = n.min(body.len() / size.max(1));
    (size > 0).then(|| (size, &body[..n * size]))
}

/// `<a:custGeom>` of a freeform from its vertices and segments (`pVertices`,
/// `pSegmentInfo`) in the `geoLeft`…`geoBottom` space; `None` without vertices. Without
/// segments the vertices make one open polyline. Escapes (arcs and the like) are skipped.
pub fn cust_geom(props: &Props<'_>) -> Option<String> {
    use std::fmt::Write as _;
    let (size, raw) = mso_array(props.complex(pid::VERTICES)?)?;
    let pts: Vec<(i64, i64)> = raw
        .chunks_exact(size)
        .map(|c| match size {
            8 => (
                i64::from(i32::from_le_bytes([c[0], c[1], c[2], c[3]])),
                i64::from(i32::from_le_bytes([c[4], c[5], c[6], c[7]])),
            ),
            _ => (
                i64::from(i16::from_le_bytes([c[0], c[1]])),
                i64::from(i16::from_le_bytes([c[2], c[3]])),
            ),
        })
        .collect();
    if pts.len() < 2 || pts.len() > 100_000 {
        return None;
    }
    let geo = |id: u16, d: i64| props.get(id).map_or(d, |v| i64::from(v as i32));
    let (l, t) = (geo(pid::GEO_LEFT, 0), geo(pid::GEO_TOP, 0));
    let (w, h) = (
        geo(pid::GEO_RIGHT, 21600) - l,
        geo(pid::GEO_BOTTOM, 21600) - t,
    );
    let segments: Vec<u16> = props
        .complex(pid::SEGMENT_INFO)
        .and_then(mso_array)
        .filter(|(s, _)| *s == 2)
        .map(|(_, b)| {
            b.as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect()
        })
        .unwrap_or_else(|| {
            let lines = (pts.len() - 1) as u16;
            vec![0x4000, lines.min(0x1FFF), 0x8000]
        });
    let mut path = String::new();
    let mut next = pts.iter();
    let mut pt = |path: &mut String, n: usize| -> bool {
        for _ in 0..n {
            let Some((x, y)) = next.next() else {
                return false;
            };
            let _ = write!(path, "<a:pt x=\"{}\" y=\"{}\"/>", x - l, y - t);
        }
        true
    };
    for s in segments {
        let count = usize::from(s & 0x1FFF);
        let ok = match s >> 13 {
            0 => (0..count.max(1)).all(|_| {
                path.push_str("<a:lnTo>");
                let ok = pt(&mut path, 1);
                path.push_str("</a:lnTo>");
                ok
            }),
            1 => (0..count.max(1)).all(|_| {
                path.push_str("<a:cubicBezTo>");
                let ok = pt(&mut path, 3);
                path.push_str("</a:cubicBezTo>");
                ok
            }),
            2 => {
                path.push_str("<a:moveTo>");
                let ok = pt(&mut path, 1);
                path.push_str("</a:moveTo>");
                ok
            }
            3 => {
                path.push_str("<a:close/>");
                true
            }
            4 => break,
            _ => {
                // An escape takes as many vertices as its low byte says.
                let mut skip = String::new();
                pt(&mut skip, usize::from(s & 0xFF))
            }
        };
        if !ok {
            break;
        }
    }
    if !path.starts_with("<a:moveTo>") {
        return None;
    }
    Some(format!(
        "<a:custGeom><a:avLst/><a:gdLst/><a:ahLst/><a:cxnLst/><a:rect l=\"0\" t=\"0\" r=\"r\" b=\"b\"/><a:pathLst><a:path w=\"{}\" h=\"{}\">{path}</a:path></a:pathLst></a:custGeom>",
        w.max(1),
        h.max(1)
    ))
}

/// Rotation in degrees (clockwise, 0..360) of the shape's `rotation` property.
pub fn rotation(props: &Props<'_>) -> f64 {
    let raw = props.get(pid::ROTATION).unwrap_or(0) as i32;
    (raw as f64 / 65536.0).rem_euclid(360.0)
}

/// The shape's own box. OfficeArt stores the anchor of a shape turned by 45°–135° or
/// 225°–315° as its rotated bounds, so width and height swap around the centre.
pub fn unrotated(rect: Rect, props: &Props<'_>) -> Rect {
    let r = rotation(props);
    if (45.0..135.0).contains(&r) || (225.0..315.0).contains(&r) {
        let [x, y, w, h] = rect;
        [x + (w - h) / 2, y + (h - w) / 2, h, w]
    } else {
        rect
    }
}

/// `<a:xfrm>` for a shape at `rect` (EMU, already unrotated), with its rotation and flips.
pub fn xfrm(shape: &Shape<'_>, rect: Rect) -> String {
    let rot = (rotation(&shape.props) * 60000.0).round() as i64;
    let mut attrs = String::new();
    if rot != 0 {
        attrs.push_str(&format!(" rot=\"{rot}\""));
    }
    if shape.flags & flags::FLIP_H != 0 {
        attrs.push_str(" flipH=\"1\"");
    }
    if shape.flags & flags::FLIP_V != 0 {
        attrs.push_str(" flipV=\"1\"");
    }
    let [x, y, w, h] = rect;
    format!(
        "<a:xfrm{attrs}><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm>",
        w.max(0),
        h.max(0)
    )
}

/// `<a:xfrm>` of a group: its box on the page and the coordinate space of its members.
pub fn group_xfrm(rect: Rect, child: Rect) -> String {
    let [x, y, w, h] = rect;
    let [cx, cy, cw, ch] = child;
    format!(
        "<a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{}\" cy=\"{}\"/><a:chOff x=\"{cx}\" y=\"{cy}\"/><a:chExt cx=\"{}\" cy=\"{}\"/></a:xfrm>",
        w.max(0),
        h.max(0),
        cw.max(0),
        ch.max(0)
    )
}

fn srgb(rgb: [u8; 3], alpha: Option<u32>) -> String {
    let hex = format!("{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
    match alpha {
        Some(a) if a < 100_000 => {
            format!("<a:srgbClr val=\"{hex}\"><a:alpha val=\"{a}\"/></a:srgbClr>")
        }
        _ => format!("<a:srgbClr val=\"{hex}\"/>"),
    }
}

fn color_of(props: &Props<'_>, id: u16, default: [u8; 3], resolve: Resolve<'_>) -> [u8; 3] {
    match props.color(id) {
        Some(Color::Rgb(r, g, b)) => [r, g, b],
        Some(c) => resolve(c).unwrap_or(default),
        None => default,
    }
}

/// An opacity property (16.16 fixed, 1.0 = opaque) in DrawingML's 1/1000 percent.
fn alpha(props: &Props<'_>, id: u16) -> Option<u32> {
    props
        .get(id)
        .map(|v| ((v as u64 * 100_000) / 65536).min(100_000) as u32)
}

/// The fill: `<a:noFill/>`, `<a:solidFill>` or a two-stop `<a:gradFill>`. Shapes are
/// filled white unless `fFilled` is off ([MS-ODRAW] defaults); lines are never filled.
pub fn fill(shape: &Shape<'_>, resolve: Resolve<'_>) -> String {
    let p = &shape.props;
    if is_line(shape.shape_type) || p.flag(pid::FILL_BOOLS, 4) == Some(false) {
        return "<a:noFill/>".into();
    }
    let front = color_of(p, pid::FILL_COLOR, [0xFF, 0xFF, 0xFF], resolve);
    let a = alpha(p, pid::FILL_OPACITY);
    match p.get(pid::FILL_TYPE).unwrap_or(0) {
        4..=8 => {
            let back = color_of(p, pid::FILL_BACK_COLOR, [0xFF, 0xFF, 0xFF], resolve);
            let angle =
                (p.get(pid::FILL_ANGLE).unwrap_or(0) as i32 as f64 / 65536.0).rem_euclid(360.0);
            let ang = ((angle + 90.0).rem_euclid(360.0) * 60000.0).round() as i64;
            format!(
                "<a:gradFill rotWithShape=\"1\"><a:gsLst><a:gs pos=\"0\">{}</a:gs><a:gs pos=\"100000\">{}</a:gs></a:gsLst><a:lin ang=\"{ang}\" scaled=\"1\"/></a:gradFill>",
                srgb(front, a),
                srgb(back, a)
            )
        }
        9 => "<a:noFill/>".into(),
        _ => format!("<a:solidFill>{}</a:solidFill>", srgb(front, a)),
    }
}

/// The outline: `<a:ln>` with width, colour, dash and arrowheads, or no line when `fLine` is
/// off. Pictures have no line unless one is set.
pub fn line(shape: &Shape<'_>, resolve: Resolve<'_>, picture: bool) -> String {
    let p = &shape.props;
    let on = p.flag(pid::LINE_BOOLS, 3).unwrap_or(!picture);
    if !on {
        return "<a:ln><a:noFill/></a:ln>".into();
    }
    let w = p.get(pid::LINE_WIDTH).unwrap_or(9525);
    let rgb = color_of(p, pid::LINE_COLOR, [0, 0, 0], resolve);
    let dash = match p.get(pid::LINE_DASHING).unwrap_or(0) {
        1 => "sysDash",
        2 => "sysDot",
        3 => "sysDashDot",
        4 => "sysDashDotDot",
        5 => "dot",
        6 => "dash",
        7 => "lgDash",
        8 => "dashDot",
        9 => "lgDashDot",
        10 => "lgDashDotDot",
        _ => "solid",
    };
    let arrow = |id: u16, tag: &str| match p.get(id).unwrap_or(0) {
        1 => format!("<a:{tag} type=\"triangle\"/>"),
        2 => format!("<a:{tag} type=\"stealth\"/>"),
        3 => format!("<a:{tag} type=\"diamond\"/>"),
        4 => format!("<a:{tag} type=\"oval\"/>"),
        5 => format!("<a:{tag} type=\"arrow\"/>"),
        _ => String::new(),
    };
    format!(
        "<a:ln w=\"{w}\"><a:solidFill>{}</a:solidFill><a:prstDash val=\"{dash}\"/>{}{}</a:ln>",
        srgb(rgb, alpha(p, pid::LINE_OPACITY)),
        arrow(pid::LINE_START_ARROW, "headEnd"),
        arrow(pid::LINE_END_ARROW, "tailEnd")
    )
}

/// A simple outer shadow when `fShadow` is on, else nothing.
pub fn effects(shape: &Shape<'_>, resolve: Resolve<'_>) -> String {
    let p = &shape.props;
    if p.flag(pid::SHADOW_BOOLS, 1) != Some(true) {
        return String::new();
    }
    let dx = p
        .get(pid::SHADOW_OFFSET_X)
        .map(|v| v as i32)
        .unwrap_or(25400) as f64;
    let dy = p
        .get(pid::SHADOW_OFFSET_Y)
        .map(|v| v as i32)
        .unwrap_or(25400) as f64;
    let dist = (dx * dx + dy * dy).sqrt().round() as i64;
    let dir = (dy.atan2(dx).to_degrees().rem_euclid(360.0) * 60000.0).round() as i64;
    let rgb = color_of(p, pid::SHADOW_COLOR, [0x80, 0x80, 0x80], resolve);
    format!(
        "<a:effectLst><a:outerShdw dist=\"{dist}\" dir=\"{dir}\" algn=\"tl\" rotWithShape=\"0\">{}</a:outerShdw></a:effectLst>",
        srgb(rgb, None)
    )
}

/// The body of a shape properties element: transform, geometry, fill, line and effects.
pub fn sp_pr(shape: &Shape<'_>, rect: Rect, resolve: Resolve<'_>, picture: bool) -> String {
    let fill = if picture && shape.props.flag(pid::FILL_BOOLS, 4) != Some(true) {
        String::new()
    } else {
        fill(shape, resolve)
    };
    format!(
        "{}{}{fill}{}{}",
        xfrm(shape, rect),
        geometry(if picture { 1 } else { shape.shape_type }),
        line(shape, resolve, picture),
        effects(shape, resolve)
    )
}

/// `<a:bodyPr>` with the text box insets, vertical anchor and wrapping.
pub fn body_pr(props: &Props<'_>) -> String {
    let l = props.get(pid::DX_TEXT_LEFT).unwrap_or(91440);
    let t = props.get(pid::DY_TEXT_TOP).unwrap_or(45720);
    let r = props.get(pid::DX_TEXT_RIGHT).unwrap_or(91440);
    let b = props.get(pid::DY_TEXT_BOTTOM).unwrap_or(45720);
    let wrap = if props.get(pid::WRAP_TEXT) == Some(2) {
        "none"
    } else {
        "square"
    };
    let (anchor, ctr) = match props.get(pid::ANCHOR_TEXT).unwrap_or(0) {
        1 => ("ctr", false),
        2 => ("b", false),
        3 => ("t", true),
        4 => ("ctr", true),
        5 => ("b", true),
        _ => ("t", false),
    };
    let ctr = if ctr { " anchorCtr=\"1\"" } else { "" };
    format!("<a:bodyPr wrap=\"{wrap}\" lIns=\"{l}\" tIns=\"{t}\" rIns=\"{r}\" bIns=\"{b}\" anchor=\"{anchor}\"{ctr} rtlCol=\"0\"><a:noAutofit/></a:bodyPr>")
}

/// Escapes text for XML content and attribute values.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // Characters XML 1.0 cannot hold.
            '\u{0}'..='\u{8}'
            | '\u{b}'
            | '\u{c}'
            | '\u{e}'..='\u{1f}'
            | '\u{fffe}'
            | '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}
