//! Radar charts (TASK-825): styles, spokes from 12 o'clock clockwise, value gridlines and
//! vertex positions.

use super::xy::{bbox, draw, fills, strokes};
use super::*;
use crate::chart::{Kind, Symbol};
use crate::color::Rgba;
use crate::display::{DisplayList, Item, Path, PathCmd};

const BLUE: Rgba = Rgba::rgb(0x44, 0x72, 0xC4);
const CATS: [&str; 4] = ["Giá", "Chất lượng", "Dịch vụ", "Giao hàng"];

pub(super) fn radar(style: &str, series: &str) -> String {
    part(
        "",
        &format!(
            r#"<c:radarChart><c:radarStyle val="{style}"/><c:varyColors val="0"/>{series}<c:axId val="1"/><c:axId val="2"/></c:radarChart>{AXES}"#
        ),
    )
}

fn vertices(p: &Path) -> Vec<(f32, f32)> {
    p.cmds
        .iter()
        .filter_map(|c| match *c {
            PathCmd::MoveTo(x, y) | PathCmd::LineTo(x, y) => Some((x, y)),
            _ => None,
        })
        .collect()
}

/// The value gridlines: closed grey polygons with one vertex per spoke, smallest first.
fn rings(l: &DisplayList, n: usize) -> Vec<Path> {
    let mut r: Vec<Path> = l
        .items
        .iter()
        .filter_map(|i| match i {
            Item::StrokePath { path, color, .. }
                if *color != BLUE
                    && path.cmds.last() == Some(&PathCmd::Close)
                    && vertices(path).len() == n =>
            {
                Some(path.clone())
            }
            _ => None,
        })
        .collect();
    r.sort_by(|a, b| bbox(a).h.total_cmp(&bbox(b).h));
    r
}

#[test]
fn radar_styles_read_markers_and_fills() {
    let none = r#"<c:marker><c:symbol val="none"/></c:marker>"#;
    let two = ser(0, "A", &CATS, &[1.0, 2.0, 3.0, 4.0], none)
        + &ser(1, "B", &CATS, &[4.0, 3.0, 2.0, 1.0], "");
    // `marker`: series show automatic markers unless they say none (python-pptx's plain radar).
    let c = parse(&radar("marker", &two)).unwrap();
    assert_eq!(c.groups[0].kind, Kind::Radar { filled: false });
    assert!(c.groups[0].series[0].marker.is_none());
    assert_eq!(c.groups[0].series[1].marker.unwrap().symbol, Symbol::Square);
    assert!(c.groups[0].series[1].line.is_some());
    // `standard`: lines without markers.
    let c = parse(&radar("standard", &two)).unwrap();
    assert!(c.groups[0].series.iter().all(|s| s.marker.is_none()));
    // `filled`: filled polygons in the series colours, no markers.
    let c = parse(&radar("filled", &two)).unwrap();
    assert_eq!(c.groups[0].kind, Kind::Radar { filled: true });
    let s = &c.groups[0].series[0];
    assert_eq!((s.fill, s.marker), (BLUE, None));
}

#[test]
fn radar_vertices_run_clockwise_from_the_top_on_the_value_scale() {
    // The value axis fixed at 0…50 by 10: five rings (0 is the centre).
    let xml = radar("marker", &ser(0, "A", &CATS, &[10.0, 20.0, 30.0, 40.0], "")).replace(
        r#"<c:axId val="2"/><c:scaling><c:orientation val="minMax"/>"#,
        r#"<c:axId val="2"/><c:scaling><c:orientation val="minMax"/><c:max val="50"/><c:min val="0"/>"#,
    ).replace(r#"<c:crossBetween val="between"/>"#, r#"<c:crossBetween val="between"/><c:majorUnit val="10"/>"#);
    let l = draw(&xml);
    let r = rings(&l, 4);
    assert_eq!(r.len(), 5, "{}", r.len());
    let outer = bbox(r.last().unwrap());
    let (cx, cy) = (outer.x + outer.w / 2.0, outer.y + outer.h / 2.0);
    let radius = outer.h / 2.0;
    let line: Vec<Path> = strokes(&l, BLUE)
        .into_iter()
        .filter(|p| vertices(p).len() == 4 && p.cmds.last() == Some(&PathCmd::Close))
        .collect();
    // The series outline and the outlines of its diamond markers: the outline is the largest.
    let poly = line
        .iter()
        .max_by(|a, b| bbox(a).h.total_cmp(&bbox(b).h))
        .expect("the series outline");
    let v = vertices(poly);
    let k = radius / 50.0;
    // Four spokes from the centre.
    let spokes = l.items.iter().any(|i| match i {
        Item::StrokePath { path, .. } => {
            let moves: Vec<_> = path
                .cmds
                .iter()
                .filter_map(|c| match *c {
                    PathCmd::MoveTo(x, y) => Some((x, y)),
                    _ => None,
                })
                .collect();
            moves.len() == 4
                && moves
                    .iter()
                    .all(|m| (m.0 - cx).abs() < 0.05 && (m.1 - cy).abs() < 0.05)
        }
        _ => false,
    });
    assert!(spokes);
    let expect = [
        (cx, cy - 10.0 * k),
        (cx + 20.0 * k, cy),
        (cx, cy + 30.0 * k),
        (cx - 40.0 * k, cy),
    ];
    for (a, e) in v.iter().zip(expect) {
        assert!(
            (a.0 - e.0).abs() < 0.05 && (a.1 - e.1).abs() < 0.05,
            "{v:?} vs {expect:?}"
        );
    }
    // Markers (the first series' automatic diamond) at each vertex.
    assert_eq!(fills(&l, BLUE).len(), 4);
    let t = super::xy::texts(&l);
    for s in ["0", "50", "Giá", "Giao hàng"] {
        assert!(t.contains(&s.to_string()), "{s} in {t:?}");
    }
}

#[test]
fn filled_radar_fills_the_series_polygon() {
    let l = draw(&radar(
        "filled",
        &ser(0, "A", &CATS, &[4.0, 4.0, 4.0, 4.0], ""),
    ));
    let f = fills(&l, BLUE);
    assert_eq!(f.len(), 1);
    let b = bbox(&f[0]);
    // A square standing on its corner: as wide as it is high.
    assert!((b.w - b.h).abs() < 0.05 && b.w > 10.0, "{b:?}");
}
