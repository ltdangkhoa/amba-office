//! The presets of [`crate::pptx_layout::presets`]: every preset draws a real outline inside
//! (or, for callout tails, near) its box with default and changed adjust values, and text sits
//! in the preset's text rectangle.

use super::effects::SHADOW;
use super::fixture::{para, runs, shape, DeckSpec, SlideSpec};
use crate::display::{Path, PathCmd, Rect};
use crate::pptx_layout::geom::geometry;
use crate::pptx_layout::presets::NAMES;
use crate::verifier::xml::{self, El};

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;

fn el(s: &str) -> El {
    xml::parse(s.as_bytes()).unwrap().root
}

fn sp_pr(name: &str, gds: &str) -> El {
    el(&format!(
        r#"<p:spPr {NS}><a:prstGeom prst="{name}"><a:avLst>{gds}</a:avLst></a:prstGeom></p:spPr>"#
    ))
}

/// On-curve points of every path.
fn points(paths: &[&Path]) -> Vec<(f32, f32)> {
    paths
        .iter()
        .flat_map(|p| p.cmds.iter())
        .filter_map(|c| match *c {
            PathCmd::MoveTo(x, y) | PathCmd::LineTo(x, y) | PathCmd::QuadTo(_, _, x, y) => {
                Some((x, y))
            }
            PathCmd::CubicTo(_, _, _, _, x, y) => Some((x, y)),
            PathCmd::Close => None,
        })
        .collect()
}

/// Every point of every path, control points included.
fn all_points(paths: &[&Path]) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    for c in paths.iter().flat_map(|p| p.cmds.iter()) {
        match *c {
            PathCmd::MoveTo(x, y) | PathCmd::LineTo(x, y) => out.push((x, y)),
            PathCmd::QuadTo(a, b, x, y) => out.extend([(a, b), (x, y)]),
            PathCmd::CubicTo(a, b, c, d, x, y) => out.extend([(a, b), (c, d), (x, y)]),
            PathCmd::Close => {}
        }
    }
    out
}

/// Presets without adjust values (or drawn without them).
const NO_ADJ: &[&str] = &[
    "heart",
    "lightningBolt",
    "cloud",
    "pentagon",
    "heptagon",
    "decagon",
    "dodecagon",
];

#[test]
fn every_new_preset_is_a_real_outline_within_its_box() {
    let r = Rect::new(100.0, 50.0, 200.0, 120.0);
    let changed = r#"<a:gd name="adj" fmla="val 30000"/><a:gd name="adj1" fmla="val 31000"/><a:gd name="adj2" fmla="val 32000"/><a:gd name="adj3" fmla="val 21000"/><a:gd name="adj4" fmla="val 40000"/><a:gd name="adj5" fmla="val 60000"/>"#;
    assert!(NAMES.len() >= 80, "{} presets", NAMES.len());
    for name in NAMES {
        let callout = name.to_ascii_lowercase().contains("callout");
        let mut outlines = Vec::new();
        let angles = r#"<a:gd name="adj1" fmla="val 5400000"/><a:gd name="adj2" fmla="val 18000000"/><a:gd name="adj3" fmla="val 15000000"/><a:gd name="adj4" fmla="val 3000000"/><a:gd name="adj5" fmla="val 20000"/>"#;
        let changed = if ["arc", "pie", "chord", "blockArc", "circularArrow"].contains(name) {
            angles
        } else if *name == "smileyFace" {
            r#"<a:gd name="adj" fmla="val -4653"/>"#
        } else {
            changed
        };
        for gds in ["", changed] {
            let g = geometry(Some(&sp_pr(name, gds)), r);
            assert!(g.fallback.is_none(), "{name} fell back");
            assert!(!g.paths.is_empty(), "{name} has no path");
            let paths: Vec<&Path> = g.paths.iter().map(|p| &p.path).collect();
            let pts = points(&paths);
            assert!(pts.len() >= 3, "{name}: {} points", pts.len());
            assert!(
                g.paths.len() > 1 || g.paths[0].path != Path::rect(r),
                "{name} is a box"
            );
            assert!(pts.iter().all(|(x, y)| x.is_finite() && y.is_finite()));
            // Callout tails may reach out of the box (the default tip is below it).
            let slack = if callout { 0.6 } else { 0.02 };
            let (sx, sy) = (r.w * slack + 0.5, r.h * slack + 0.5);
            for (x, y) in &pts {
                assert!(
                    *x >= r.x - sx
                        && *x <= r.right() + sx
                        && *y >= r.y - sy
                        && *y <= r.bottom() + sy,
                    "{name} ({gds:.12}) point ({x}, {y}) outside {r:?}"
                );
            }
            // With its default adjust values it spans most of its box.
            let every = all_points(&paths);
            let (x0, x1) = every
                .iter()
                .fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.0), a.1.max(p.0)));
            let (y0, y1) = every
                .iter()
                .fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.1), a.1.max(p.1)));
            assert!(
                !gds.is_empty() || (x1 - x0 > r.w * 0.45 && y1 - y0 > r.h * 0.3),
                "{name} is too small: {x0} {y0} {x1} {y1}"
            );
            if let Some(t) = g.text {
                assert!(
                    t.x >= r.x - 0.5
                        && t.right() <= r.right() + 0.5
                        && t.y >= r.y - 0.5
                        && t.bottom() <= r.bottom() + 0.5,
                    "{name} text rect {t:?}"
                );
            }
            outlines.push(pts);
        }
        if !NO_ADJ.contains(name) && !name.starts_with("flowChart") {
            assert_ne!(outlines[0], outlines[1], "{name} ignores its adjust values");
        }
    }
}

#[test]
fn star_text_sits_inside_the_star() {
    let tree = shape(
        2,
        (100.0, 100.0, 200.0, 200.0),
        r#"<a:prstGeom prst="star5"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="FFC000"/></a:solidFill>"#,
        Some(("lIns=\"0\" rIns=\"0\" anchor=\"ctr\"", &para("Hi"))),
    );
    let deck = DeckSpec::default()
        .with_slide(SlideSpec::new(tree))
        .layout();
    assert!(deck.fallbacks.is_empty(), "{:?}", deck.fallbacks);
    let l = &deck.slides[0].list;
    let run = runs(l)
        .into_iter()
        .find(|r| r.text == "Hi")
        .expect("text drawn");
    // The inner pentagon is narrower than the box: the text starts well inside it.
    assert!(run.x > 150.0 && run.x < 200.0, "text at {}", run.x);
}

/// Writes a sheet of every preset (red, outlined, the first with a shadow) as a PNG to look
/// at: `AMBA_PRESET_PNG=/some/file.png cargo test … presets::preset_sheet -- --ignored`.
#[test]
#[ignore]
fn preset_sheet() {
    let Some(out) = std::env::var_os("AMBA_PRESET_PNG") else {
        return;
    };
    let tree: String = NAMES
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let (col, row) = ((i % 10) as f32, (i / 10) as f32);
            let fx = if i == 0 { SHADOW } else { "" };
            let pr = format!(
                r#"<a:prstGeom prst="{name}"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="E06060"/></a:solidFill><a:ln w="12700"><a:solidFill><a:srgbClr val="202020"/></a:solidFill></a:ln>{fx}"#
            );
            shape(10 + i as u32, (12.0 + col * 95.0, 10.0 + row * 58.0, 70.0, 40.0), &pr, None)
        })
        .collect();
    let deck = DeckSpec::default()
        .with_slide(SlideSpec::new(tree))
        .layout();
    let fonts = crate::text::FontLibrary::bundled();
    let png = crate::display::render_png(&deck.slides[0].list, &fonts, 2.0).unwrap();
    std::fs::write(out, png).unwrap();
}
