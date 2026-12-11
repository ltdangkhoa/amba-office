//! Tick marks, default series line widths, pies combined with axes and surface charts (P-C6).

use super::*;
use crate::chart::{render, DrawOptions, Kind, TickMark};
use crate::color::Rgba;
use crate::display::{DisplayList, Item, PathCmd};
use crate::text::FontLibrary;

const CATS: [&str; 3] = ["Q1", "Q2", "Q3"];
const GREY: Rgba = Rgba::rgb(0x86, 0x86, 0x86);

fn draw(xml: &str) -> DisplayList {
    let opts = DrawOptions {
        background: Some(Rgba::WHITE),
        ..DrawOptions::default()
    };
    render(
        &parse(xml).unwrap(),
        &FontLibrary::bundled(),
        400.0,
        300.0,
        &opts,
    )
}

/// Lengths of the grey one-segment sub-paths of stroked paths (axis lines, gridlines, ticks).
fn grey_segments(l: &DisplayList) -> Vec<f32> {
    let mut out = Vec::new();
    for i in &l.items {
        let Item::StrokePath { path, color, .. } = i else {
            continue;
        };
        if *color != GREY {
            continue;
        }
        let mut at = (0.0, 0.0);
        for c in &path.cmds {
            match *c {
                PathCmd::MoveTo(x, y) => at = (x, y),
                PathCmd::LineTo(x, y) => {
                    out.push(((x - at.0).hypot(y - at.1) * 100.0).round() / 100.0)
                }
                _ => {}
            }
        }
    }
    out
}

fn with_ticks(major: &str, minor: &str) -> String {
    let marks = format!(r#"<c:majorTickMark val="{major}"/><c:minorTickMark val="{minor}"/>"#);
    let axes = AXES.replace("<c:crossAx", &format!("{marks}<c:crossAx"));
    part(
        "",
        &columns(&ser(0, "A", &CATS, &[1.0, 2.0, 3.0], ""), "clustered").replace(AXES, &axes),
    )
}

#[test]
fn tick_marks_are_parsed_with_the_ooxml_default() {
    let c = parse(&with_ticks("out", "none")).unwrap();
    assert!(c.axes.iter().all(|a| a.major_ticks == TickMark::Out));
    assert!(c.axes.iter().all(|a| a.minor_ticks == TickMark::None));
    let c = parse(&with_ticks("in", "cross")).unwrap();
    assert!(c.axes.iter().all(|a| a.major_ticks == TickMark::In));
    assert!(c.axes.iter().all(|a| a.minor_ticks == TickMark::Cross));
    // Missing elements: `cross`, the schema default.
    let c = parse(&part(
        "",
        &columns(&ser(0, "A", &CATS, &[1.0], ""), "clustered"),
    ))
    .unwrap();
    assert!(c.axes.iter().all(|a| a.major_ticks == TickMark::Cross));
}

#[test]
fn tick_marks_are_in_the_display_list() {
    // `out`: 3.75 pt marks; 4 on the category axis (between 3 categories), one per value tick.
    let l = draw(&with_ticks("out", "none"));
    let marks = grey_segments(&l).iter().filter(|s| **s == 3.75).count();
    assert!(marks >= 4 + 4, "{marks} marks: {:?}", grey_segments(&l));
    // `cross` spans both sides (7.5 pt); `none` draws no mark at all.
    let l = draw(&with_ticks("cross", "none"));
    assert!(grey_segments(&l).iter().filter(|s| **s == 7.5).count() >= 8);
    let l = draw(&with_ticks("none", "none"));
    assert!(!grey_segments(&l).iter().any(|s| *s == 3.75 || *s == 7.5));
    // Minor marks: half as long, four in each major interval of the value axis.
    let l = draw(&with_ticks("none", "out"));
    assert!(
        grey_segments(&l)
            .iter()
            .filter(|s| **s > 1.8 && **s < 1.9)
            .count()
            >= 4 * 3
    );
}

#[test]
fn scatter_and_radar_axes_draw_tick_marks_too() {
    let xy = format!(
        r#"<c:scatterChart><c:scatterStyle val="lineMarker"/>{}<c:axId val="1"/><c:axId val="2"/></c:scatterChart>"#,
        ser(0, "A", &["1", "2", "3"], &[1.0, 3.0, 2.0], "")
    );
    let val = |id: u8, cross: u8, pos: &str| {
        format!(
            r#"<c:valAx><c:axId val="{id}"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="{pos}"/><c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:crossAx val="{cross}"/></c:valAx>"#
        )
    };
    let l = draw(&part("", &(xy + &val(1, 2, "b") + &val(2, 1, "l"))));
    assert!(grey_segments(&l).iter().filter(|s| **s == 3.75).count() >= 6);
    let radar = format!(
        r#"<c:radarChart><c:radarStyle val="marker"/>{}<c:axId val="1"/><c:axId val="2"/></c:radarChart>"#,
        ser(0, "A", &CATS, &[1.0, 3.0, 2.0], "")
    );
    let axes = AXES.replace(
        r#"<c:crossAx val="1"/>"#,
        r#"<c:majorTickMark val="cross"/><c:crossAx val="1"/>"#,
    );
    let l = draw(&part("", &(radar + &axes)));
    assert!(grey_segments(&l).iter().filter(|s| **s == 7.5).count() >= 3);
}

#[test]
fn unstyled_line_scatter_and_radar_series_take_the_default_width() {
    let line = format!(
        r#"<c:lineChart><c:grouping val="standard"/>{}<c:axId val="1"/><c:axId val="2"/></c:lineChart>{AXES}"#,
        ser(0, "A", &CATS, &[1.0, 2.0, 3.0], "")
    );
    let c = parse(&part("", &line)).unwrap();
    assert_eq!(c.groups[0].series[0].line.as_ref().unwrap().width, 3.75);
    let radar = format!(
        r#"<c:radarChart><c:radarStyle val="marker"/>{}<c:axId val="1"/><c:axId val="2"/></c:radarChart>{AXES}"#,
        ser(0, "A", &CATS, &[1.0, 2.0, 3.0], "")
    );
    let c = parse(&part("", &radar)).unwrap();
    assert_eq!(c.groups[0].series[0].line.as_ref().unwrap().width, 3.75);
    // A width the part sets is kept.
    let styled = line.replace(
        "</c:tx>",
        r#"</c:tx><c:spPr><a:ln w="12700"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:ln></c:spPr>"#,
    );
    let c = parse(&part("", &styled)).unwrap();
    assert_eq!(c.groups[0].series[0].line.as_ref().unwrap().width, 1.0);
}

fn pie(extra_groups: &str) -> String {
    let slices = r#"<c:dPt><c:idx val="0"/><c:spPr><a:solidFill><a:srgbClr val="00B050"/></a:solidFill></c:spPr></c:dPt>"#;
    part(
        "",
        &format!(
            r#"<c:pieChart><c:varyColors val="1"/>{}<c:firstSliceAng val="0"/></c:pieChart>{extra_groups}"#,
            ser(0, "A", &CATS, &[3.0, 2.0, 1.0], slices)
        ),
    )
}

#[test]
fn pies_with_axes_are_drawn_natively() {
    let green = Rgba::rgb(0, 0xB0, 0x50);
    let has_green = |l: &DisplayList| {
        l.items
            .iter()
            .any(|i| matches!(i, Item::FillPath { color, .. } if *color == green))
    };
    // A plain pie whose plot area also lists axes: the axes are ignored.
    let c = parse(&pie(AXES)).unwrap();
    assert!(c.axes.is_empty());
    assert!(has_green(&draw(&pie(AXES))));
    // A pie combined with columns: the columns on their axes, the pie over the plot.
    let combo = pie(&columns(
        &ser(1, "B", &CATS, &[5.0, 6.0, 7.0], ""),
        "clustered",
    ));
    let c = parse(&combo).unwrap();
    assert_eq!(c.groups.len(), 2);
    assert!(c.groups[0].axes.is_none());
    let l = draw(&combo);
    assert!(has_green(&l));
    assert!(l.items.iter().any(
        |i| matches!(i, Item::FillRect { color, .. } if *color == Rgba::rgb(0xED, 0x7D, 0x31))
    ));
}

fn surface(wireframe: bool, three_d: bool) -> String {
    let tag = if three_d {
        "surface3DChart"
    } else {
        "surfaceChart"
    };
    let rows = [[0.0, 10.0, 20.0], [10.0, 20.0, 30.0], [20.0, 30.0, 40.0]];
    let series: String = rows
        .iter()
        .enumerate()
        .map(|(i, r)| ser(i, &format!("R{i}"), &CATS, r, ""))
        .collect();
    let band = |i: usize, c: &str| {
        format!(
            r#"<c:bandFmt><c:idx val="{i}"/><c:spPr><a:solidFill><a:srgbClr val="{c}"/></a:solidFill><a:ln><a:solidFill><a:srgbClr val="{c}"/></a:solidFill></a:ln></c:spPr></c:bandFmt>"#
        )
    };
    let ser_ax = r#"<c:serAx><c:axId val="3"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="b"/><c:crossAx val="2"/></c:serAx>"#;
    let axes = AXES.replace(
        r#"<c:crossBetween val="between"/>"#,
        r#"<c:crossBetween val="midCat"/><c:majorUnit val="10"/>"#,
    );
    part(
        r#"<c:legend><c:legendPos val="r"/></c:legend>"#,
        &format!(
            r#"<c:{tag}><c:wireframe val="{}"/>{series}<c:bandFmts>{}{}</c:bandFmts><c:axId val="1"/><c:axId val="2"/><c:axId val="3"/></c:{tag}>{axes}{ser_ax}"#,
            u8::from(wireframe),
            band(0, "FF0000"),
            band(3, "0000FF"),
        ),
    )
}

#[test]
fn surface_charts_fill_contour_bands() {
    let c = parse(&surface(false, false)).unwrap();
    assert_eq!(c.groups[0].kind, Kind::Surface { wireframe: false });
    assert_eq!(c.groups[0].bands[0], Rgba::rgb(0xFF, 0, 0));
    assert_eq!(c.groups[0].bands[3], Rgba::rgb(0, 0, 0xFF));
    // Bands without a format take the automatic colours (accent2 for band 1).
    assert_eq!(c.groups[0].bands[1], Rgba::rgb(0xED, 0x7D, 0x31));
    let l = draw(&surface(false, false));
    let filled = |c: Rgba| {
        l.items.iter().any(|i| {
            matches!(i, Item::FillPath { color, path, .. } if *color == c && path.cmds.len() >= 3)
        })
    };
    // Values 0..40 in steps of 10: four bands, the lowest red and the highest blue.
    for c in [
        Rgba::rgb(0xFF, 0, 0),
        Rgba::rgb(0xED, 0x7D, 0x31),
        Rgba::rgb(0, 0, 0xFF),
    ] {
        assert!(filled(c), "{c:?}");
    }
    // The legend lists the bands' ranges.
    let t: Vec<String> = l
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Glyphs(g) => Some(g.text.clone()),
            _ => None,
        })
        .collect();
    assert!(
        t.contains(&"0-10".to_string()) && t.contains(&"30-40".to_string()),
        "{t:?}"
    );
    // The 3D surface is drawn the same way, from the top.
    let three = draw(&surface(false, true));
    assert_eq!(three.items.len(), l.items.len());
}

#[test]
fn wireframe_surfaces_draw_contour_lines() {
    let c = parse(&surface(true, false)).unwrap();
    assert_eq!(c.groups[0].kind, Kind::Surface { wireframe: true });
    let l = draw(&surface(true, false));
    assert!(!l
        .items
        .iter()
        .any(|i| matches!(i, Item::FillPath { color, .. } if *color == Rgba::rgb(0xFF, 0, 0))));
    // The level 30 line (band 3, blue) crosses the grid.
    assert!(l.items.iter().any(|i| {
        matches!(i, Item::StrokePath { color, path, .. } if *color == Rgba::rgb(0, 0, 0xFF) && path.cmds.len() >= 2)
    }));
}
