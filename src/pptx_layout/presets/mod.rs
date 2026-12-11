//! More preset shapes (`a:prstGeom prst`), after the ones in [`super::geom`]: stars,
//! callouts, arcs and pies, brackets and braces, block and curved arrows, symbols (heart,
//! cloud, sun, moon, …), solids (can, cube) and the remaining flowchart shapes.
//!
//! Each follows the geometry of the OOXML preset shape definitions (ECMA-376 Part 1, 20.1.9
//! and Annex D) with its adjust values (`a:avLst/a:gd fmla="val n"`) honoured and clamped as
//! there, and gives its text rectangle when it is not the whole box. Some shapes are
//! simplified: the ribbon has no rolled ends, and shaded faces (cube, can, folded corner) use
//! the shape's own fill.

use crate::display::{Path, PathCmd, Rect};
use crate::verifier::xml::El;

use super::geom::{adj, arc, GeomPath, Geometry};

mod arcs;
mod arrows;
mod callouts;
mod flowchart;
mod misc;
mod stars;

/// The box and the adjust values a preset is drawn from.
pub(super) struct Ctx<'a> {
    g: &'a El,
    pub r: Rect,
    pub w: f32,
    pub h: f32,
    /// The shorter side.
    pub ss: f32,
}

impl<'a> Ctx<'a> {
    fn new(g: &'a El, r: Rect) -> Ctx<'a> {
        Ctx {
            g,
            r,
            w: r.w,
            h: r.h,
            ss: r.w.min(r.h),
        }
    }

    /// An adjust value as a fraction (`val 50000` is 0.5).
    pub fn a(&self, name: &str, default: f64) -> f32 {
        (adj(self.g, name, default) / 100_000.0) as f32
    }

    /// An angle adjust value in degrees (`val 5400000` is 90).
    pub fn deg(&self, name: &str, default: f64) -> f32 {
        (adj(self.g, name, default) / 60_000.0) as f32
    }

    pub fn pen(&self) -> Pen {
        Pen::new(self.r)
    }

    /// A text rectangle from box-relative left, top, right and bottom.
    pub fn text(&self, l: f32, t: f32, r: f32, b: f32) -> Option<Rect> {
        Some(Rect::new(
            self.r.x + l,
            self.r.y + t,
            (r - l).max(0.0),
            (b - t).max(0.0),
        ))
    }
}

/// A path builder in the box's own coordinates (its top-left corner is (0, 0)).
pub(super) struct Pen {
    o: (f32, f32),
    path: Path,
    cur: (f32, f32),
    start: (f32, f32),
}

impl Pen {
    fn new(r: Rect) -> Pen {
        Pen {
            o: (r.x, r.y),
            path: Path::new(),
            cur: (r.x, r.y),
            start: (r.x, r.y),
        }
    }

    pub fn mv(mut self, x: f32, y: f32) -> Pen {
        self.cur = (self.o.0 + x, self.o.1 + y);
        self.start = self.cur;
        self.path = self.path.move_to(self.cur.0, self.cur.1);
        self
    }

    pub fn ln(mut self, x: f32, y: f32) -> Pen {
        self.cur = (self.o.0 + x, self.o.1 + y);
        self.path = self.path.line_to(self.cur.0, self.cur.1);
        self
    }

    pub fn cubic(mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) -> Pen {
        let (ox, oy) = self.o;
        self.cur = (ox + x, oy + y);
        self.path = self
            .path
            .cubic_to(ox + x1, oy + y1, ox + x2, oy + y2, ox + x, oy + y);
        self
    }

    /// DrawingML `a:arcTo`: the current point lies on an ellipse with radii `wr`, `hr` at
    /// angle `st`; sweep `sw` degrees clockwise (negative: counter-clockwise).
    pub fn arc(mut self, wr: f32, hr: f32, st: f32, sw: f32) -> Pen {
        if wr <= 0.0 || hr <= 0.0 || sw == 0.0 {
            return self;
        }
        let (cmds, end) = arc(self.cur, wr, hr, st, sw);
        self.path.cmds.extend(cmds);
        self.cur = end;
        self
    }

    pub fn close(mut self) -> Pen {
        self.path = self.path.close();
        self.cur = self.start;
        self
    }

    /// A closed polygon.
    pub fn poly(mut self, pts: &[(f32, f32)]) -> Pen {
        for (i, (x, y)) in pts.iter().enumerate() {
            self = if i == 0 {
                self.mv(*x, *y)
            } else {
                self.ln(*x, *y)
            };
        }
        self.close()
    }

    /// A closed ellipse centred at (`cx`, `cy`); `ccw` draws it counter-clockwise (a hole
    /// under the non-zero rule).
    pub fn ellipse(self, cx: f32, cy: f32, rx: f32, ry: f32, ccw: bool) -> Pen {
        let sw = if ccw { -360.0 } else { 360.0 };
        self.mv(cx + rx, cy).arc(rx, ry, 0.0, sw).close()
    }

    /// A point on the ellipse centred at (`cx`, `cy`) at visual angle `deg` (DrawingML
    /// angles: clockwise from the x axis), box-relative.
    pub fn on_ellipse(cx: f32, cy: f32, rx: f32, ry: f32, deg: f32) -> (f32, f32) {
        let t = deg.to_radians();
        let p = (t.sin() * rx).atan2(t.cos() * ry);
        (cx + rx * p.cos(), cy + ry * p.sin())
    }

    pub fn path(self) -> Path {
        self.path
    }
}

/// Fill and outline.
pub(super) fn filled(p: Path) -> GeomPath {
    GeomPath {
        path: p,
        fill: true,
        stroke: true,
    }
}

/// Outline only (`fill="none"`).
pub(super) fn outline(p: Path) -> GeomPath {
    GeomPath {
        path: p,
        fill: false,
        stroke: true,
    }
}

/// Fill only (`stroke="false"`).
pub(super) fn fill_only(p: Path) -> GeomPath {
    GeomPath {
        path: p,
        fill: true,
        stroke: false,
    }
}

pub(super) fn shape(paths: Vec<GeomPath>, text: Option<Rect>) -> Geometry {
    Geometry {
        paths,
        fallback: None,
        ends: None,
        text,
    }
}

/// Every point of `p` mapped by `f`.
pub(super) fn map_path(p: Path, f: impl Fn(f32, f32) -> (f32, f32)) -> Path {
    let cmds = p
        .cmds
        .into_iter()
        .map(|c| match c {
            PathCmd::MoveTo(x, y) => {
                let (x, y) = f(x, y);
                PathCmd::MoveTo(x, y)
            }
            PathCmd::LineTo(x, y) => {
                let (x, y) = f(x, y);
                PathCmd::LineTo(x, y)
            }
            PathCmd::QuadTo(x1, y1, x, y) => {
                let ((x1, y1), (x, y)) = (f(x1, y1), f(x, y));
                PathCmd::QuadTo(x1, y1, x, y)
            }
            PathCmd::CubicTo(x1, y1, x2, y2, x, y) => {
                let ((x1, y1), (x2, y2), (x, y)) = (f(x1, y1), f(x2, y2), f(x, y));
                PathCmd::CubicTo(x1, y1, x2, y2, x, y)
            }
            PathCmd::Close => PathCmd::Close,
        })
        .collect();
    Path { cmds }
}

/// The geometry with every path mapped by `f` (the text rectangle is dropped).
pub(super) fn map_geom(g: Geometry, f: impl Fn(f32, f32) -> (f32, f32) + Copy) -> Geometry {
    Geometry {
        paths: g
            .paths
            .into_iter()
            .map(|gp| GeomPath {
                path: map_path(gp.path, f),
                ..gp
            })
            .collect(),
        text: None,
        ..g
    }
}

/// A preset's geometry in the box `r`, or `None` for a name not known here.
pub(crate) fn preset(name: &str, g: &El, r: Rect) -> Option<Geometry> {
    let c = Ctx::new(g, r);
    stars::preset(name, &c)
        .or_else(|| callouts::preset(name, &c))
        .or_else(|| arcs::preset(name, &c))
        .or_else(|| arrows::preset(name, &c))
        .or_else(|| misc::preset(name, &c))
        .or_else(|| flowchart::preset(name, &c))
}

/// Every preset name drawn here.
#[cfg(test)]
pub(crate) const NAMES: &[&str] = &[
    "star4",
    "star5",
    "star6",
    "star7",
    "star8",
    "star10",
    "star12",
    "star16",
    "star24",
    "star32",
    "pentagon",
    "heptagon",
    "decagon",
    "dodecagon",
    "wedgeRectCallout",
    "wedgeRoundRectCallout",
    "wedgeEllipseCallout",
    "cloud",
    "cloudCallout",
    "callout1",
    "callout2",
    "callout3",
    "borderCallout1",
    "borderCallout2",
    "borderCallout3",
    "accentCallout1",
    "accentCallout2",
    "accentCallout3",
    "accentBorderCallout1",
    "accentBorderCallout2",
    "accentBorderCallout3",
    "arc",
    "pie",
    "chord",
    "blockArc",
    "donut",
    "noSmoking",
    "leftBracket",
    "rightBracket",
    "leftBrace",
    "rightBrace",
    "bracketPair",
    "bracePair",
    "leftRightArrow",
    "upDownArrow",
    "quadArrow",
    "notchedRightArrow",
    "stripedRightArrow",
    "uturnArrow",
    "curvedRightArrow",
    "curvedLeftArrow",
    "curvedUpArrow",
    "curvedDownArrow",
    "circularArrow",
    "heart",
    "lightningBolt",
    "sun",
    "moon",
    "smileyFace",
    "teardrop",
    "frame",
    "plaque",
    "can",
    "cube",
    "foldedCorner",
    "ribbon",
    "ribbon2",
    "wave",
    "doubleWave",
    "snip1Rect",
    "round1Rect",
    "snip2SameRect",
    "round2SameRect",
    "flowChartDocument",
    "flowChartMultidocument",
    "flowChartManualInput",
    "flowChartManualOperation",
    "flowChartPunchedCard",
    "flowChartPunchedTape",
    "flowChartSummingJunction",
    "flowChartOr",
    "flowChartCollate",
    "flowChartSort",
    "flowChartMerge",
    "flowChartOfflineStorage",
    "flowChartOnlineStorage",
    "flowChartDelay",
    "flowChartDisplay",
    "flowChartMagneticTape",
    "flowChartMagneticDisk",
    "flowChartMagneticDrum",
];
