//! DrawingML objects in a run (`w:drawing`, also inside `mc:AlternateContent`): inline
//! pictures (`wp:inline`) and floating objects (`wp:anchor`) — pictures, shapes and text
//! boxes with their geometry, position, size, wrapping and distance from the text. VML
//! objects (`w:pict`) are read into the same model by [`super::vml`].

use std::sync::Arc;

use crate::verifier::xml::El;

use super::props::{attr, num};
use super::read::{Block, Inline, Reader};
use crate::color::Rgba;
use crate::display::Path;

/// EMUs per point.
const EMU: f32 = 12700.0;
/// Largest object side read, points.
pub(super) const MAX_SIDE: f32 = 2000.0;

/// What a horizontal position is measured from (`wp:positionH/@relativeFrom`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HRel {
    Page,
    Margin,
    Column,
    LeftMargin,
    RightMargin,
}

/// What a vertical position is measured from (`wp:positionV/@relativeFrom`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VRel {
    Page,
    Margin,
    Paragraph,
    TopMargin,
    BottomMargin,
}

/// An offset from the reference's start edge, or an alignment inside it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Pos {
    Offset(f32),
    Start,
    Center,
    End,
}

/// Which side of a square-wrapped object text may use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WrapSide {
    /// Text on both sides; laid out on the wider side only.
    Both,
    Left,
    Right,
    Largest,
}

/// How text flows around a floating object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Wrap {
    /// `wrapSquare`, `wrapTight`, `wrapThrough`: lines beside the object are shortened.
    Square(WrapSide),
    /// `wrapTopAndBottom`: no text beside the object.
    TopBottom,
    /// `wrapNone`: drawn in front of the text, or behind it.
    None { behind: bool },
}

/// The outline of a shape, filled and stroked inside its box.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Geom {
    Rect,
    Ellipse,
    /// Rounded corners with this radius, as a fraction of the shorter side.
    RoundRect(f32),
    /// A line between two corners of the box: top left to bottom right, or bottom left to
    /// top right when `rising`.
    Line {
        rising: bool,
    },
    /// A path in the unit square (0..1 on both axes), closed or open.
    Path(Path),
}

/// One shape of a group: its box as fractions of the group's box (x, y, w, h).
#[derive(Clone, Debug)]
pub(crate) struct Part {
    pub at: [f32; 4],
    pub geom: Geom,
    pub fill: Option<Rgba>,
    pub line: Option<(f32, Rgba)>,
    /// Package part of a picture drawn in the box.
    pub picture: Option<String>,
    /// A text box's content and insets (left, top, right, bottom), points.
    pub text: Option<Arc<(Vec<Block>, [f32; 4])>>,
}

/// What a floating object shows.
#[derive(Clone, Debug)]
pub(crate) enum FloatContent {
    /// A picture: package part of the image.
    Picture(String),
    /// A text box: its content and insets (left, top, right, bottom), points.
    TextBox(Vec<Block>, [f32; 4]),
    /// A shape without text or picture (only its fill and outline are drawn).
    Shape,
    /// A group of shapes and pictures (their text is not drawn).
    Group(Vec<Part>),
    /// VML WordArt text (its box is not drawn).
    WordArt(Box<super::vml::WordArt>),
}

/// A floating object (`wp:anchor`), in points.
#[derive(Clone, Debug)]
pub(crate) struct Float {
    pub content: FloatContent,
    pub geom: Geom,
    pub w: f32,
    pub h: f32,
    pub h_rel: HRel,
    pub h_pos: Pos,
    pub v_rel: VRel,
    pub v_pos: Pos,
    pub wrap: Wrap,
    /// Anchored in a table cell: laid out in the cell (`layoutInCell`), not on the page.
    pub in_cell: bool,
    /// Distance from the text: top, bottom, left, right.
    pub dist: [f32; 4],
    pub fill: Option<Rgba>,
    /// Outline width and colour.
    pub line: Option<(f32, Rgba)>,
    /// A frame or positioned table: `h` is its least height, and the box grows to hold its
    /// content ([`super::frames::fit`]).
    pub fit: bool,
}

fn emu(e: &El, name: &str) -> Option<f32> {
    attr(e, name).and_then(num).map(|v| v / EMU)
}

/// The size of a `wp:extent`, points.
fn extent(e: &El) -> Option<(f32, f32)> {
    let ext = e.child("extent")?;
    let w = emu(ext, "cx")?;
    let h = emu(ext, "cy")?;
    (w > 0.0 && h > 0.0).then_some((w.min(MAX_SIDE), h.min(MAX_SIDE)))
}

fn position(e: Option<&El>) -> (Option<String>, Pos) {
    let Some(e) = e else {
        return (None, Pos::Offset(0.0));
    };
    let rel = attr(e, "relativeFrom").map(String::from);
    let pos = if let Some(o) = e.child("posOffset") {
        Pos::Offset(
            num(&o.text())
                .map(|v| (v / EMU).clamp(-MAX_SIDE, MAX_SIDE))
                .unwrap_or(0.0),
        )
    } else {
        match e.child("align").map(|a| a.text()).as_deref().map(str::trim) {
            Some("center") => Pos::Center,
            Some("right" | "bottom" | "outside") => Pos::End,
            _ => Pos::Start,
        }
    };
    (rel, pos)
}

/// `a:srgbClr` (or a preset black or white) under `e`; `None` for `a:noFill` or another kind.
fn solid(e: &El) -> Option<Rgba> {
    let fill = e.child("solidFill")?;
    if let Some(c) = fill.child("srgbClr") {
        return attr(c, "val").and_then(Rgba::from_hex);
    }
    match fill.child("prstClr").and_then(|c| attr(c, "val")) {
        Some("black") => Some(Rgba::BLACK),
        Some("white") => Some(Rgba::WHITE),
        _ => None,
    }
}

/// `a:prstGeom` of a shape's `spPr`; shapes without a drawn preset are rectangles.
fn preset(sp: &El) -> Geom {
    let Some(prst) = sp.child("prstGeom") else {
        return Geom::Rect;
    };
    let adj = || {
        prst.find_all("gd")
            .into_iter()
            .find(|g| attr(g, "name") == Some("adj"))
            .and_then(|g| attr(g, "fmla"))
            .and_then(|f| f.strip_prefix("val "))
            .and_then(num)
    };
    let flip = |n| {
        sp.child("xfrm")
            .and_then(|x| attr(x, n))
            .is_some_and(|v| v == "1")
    };
    match attr(prst, "prst").unwrap_or("rect") {
        "ellipse" => Geom::Ellipse,
        "roundRect" => Geom::RoundRect((adj().unwrap_or(16667.0) / 100_000.0).clamp(0.0, 0.5)),
        "line" | "straightConnector1" => Geom::Line {
            rising: flip("flipH") != flip("flipV"),
        },
        _ => Geom::Rect,
    }
}

/// The internal package part a relationship id names.
pub(super) fn rel_part(reader: &Reader<'_>, rid: &str) -> Option<String> {
    Some(
        reader
            .rels
            .iter()
            .find(|r| r.id == rid && !r.external)?
            .target
            .clone(),
    )
}

fn blip_part(reader: &Reader<'_>, e: &El) -> Option<String> {
    let blip = e.find_all("blip").into_iter().next()?;
    let rid = blip
        .attrs
        .iter()
        .find(|(k, _)| crate::verifier::xml::local(k) == "embed")
        .map(|(_, v)| v.clone())?;
    rel_part(reader, &rid)
}

impl Reader<'_> {
    /// The object of a `w:drawing`: an inline picture or a floating object.
    pub(super) fn drawing(&mut self, d: &El, depth: usize) -> Option<Inline> {
        if let Some(inline) = d.child("inline") {
            let (w, h) = extent(inline)?;
            let part = blip_part(self, inline)?;
            self.use_image(&part, w, h);
            return Some(Inline::Image { part, w, h });
        }
        let anchor = d.child("anchor")?;
        self.anchor(anchor, depth)
            .map(|f| Inline::Float(Arc::new(f)))
    }

    /// `mc:AlternateContent` in a run: the first choice with a drawing, else the fallback's
    /// drawing or VML object.
    pub(super) fn alternate(&mut self, ac: &El, depth: usize) -> Option<Inline> {
        ac.els()
            .filter(|c| c.local() == "Choice")
            .chain(ac.els().filter(|c| c.local() == "Fallback"))
            .find_map(|c| {
                c.els().find_map(|e| match e.local() {
                    "drawing" => self.drawing(e, depth),
                    "pict" | "object" => self.pict(e, depth),
                    _ => None,
                })
            })
    }

    pub(super) fn use_image(&mut self, part: &str, w: f32, h: f32) {
        let e = self.images.entry(part.to_string()).or_insert((0.0, 0.0));
        e.0 = e.0.max(w);
        e.1 = e.1.max(h);
    }

    fn anchor(&mut self, a: &El, depth: usize) -> Option<Float> {
        let (w, h) = extent(a)?;
        let dist = [
            emu(a, "distT").unwrap_or(0.0),
            emu(a, "distB").unwrap_or(0.0),
            emu(a, "distL").unwrap_or(0.0),
            emu(a, "distR").unwrap_or(0.0),
        ]
        .map(|v| v.clamp(0.0, 200.0));
        let simple = matches!(attr(a, "simplePos"), Some("1" | "true"));
        let (h_rel, h_pos, v_rel, v_pos) = match a.child("simplePos").filter(|_| simple) {
            Some(sp) => (
                HRel::Page,
                Pos::Offset(emu(sp, "x").unwrap_or(0.0)),
                VRel::Page,
                Pos::Offset(emu(sp, "y").unwrap_or(0.0)),
            ),
            None => {
                let (hr, hp) = position(a.child("positionH"));
                let (vr, vp) = position(a.child("positionV"));
                let h_rel = match hr.as_deref() {
                    Some("page") => HRel::Page,
                    Some("margin") => HRel::Margin,
                    Some("leftMargin" | "insideMargin") => HRel::LeftMargin,
                    Some("rightMargin" | "outsideMargin") => HRel::RightMargin,
                    _ => HRel::Column,
                };
                let v_rel = match vr.as_deref() {
                    Some("page") => VRel::Page,
                    Some("margin") => VRel::Margin,
                    Some("topMargin" | "insideMargin") => VRel::TopMargin,
                    Some("bottomMargin" | "outsideMargin") => VRel::BottomMargin,
                    _ => VRel::Paragraph,
                };
                (h_rel, hp, v_rel, vp)
            }
        };
        let behind = matches!(attr(a, "behindDoc"), Some("1" | "true"));
        let wrap = a
            .els()
            .find_map(|e| match e.local() {
                "wrapSquare" | "wrapTight" | "wrapThrough" => {
                    Some(Wrap::Square(match attr(e, "wrapText") {
                        Some("left") => WrapSide::Left,
                        Some("right") => WrapSide::Right,
                        Some("largest") => WrapSide::Largest,
                        _ => WrapSide::Both,
                    }))
                }
                "wrapTopAndBottom" => Some(Wrap::TopBottom),
                "wrapNone" => Some(Wrap::None { behind }),
                _ => None,
            })
            .unwrap_or(Wrap::None { behind });
        let data = a.find_all("graphicData").into_iter().next()?;
        let mut fill = None;
        let mut line = None;
        let mut geom = Geom::Rect;
        let content = if let Some(part) = data
            .els()
            .find(|e| e.local() == "pic")
            .and_then(|p| blip_part(self, p))
        {
            self.use_image(&part, w, h);
            FloatContent::Picture(part)
        } else {
            let wsp = data.els().find(|e| e.local() == "wsp")?;
            if let Some(sp) = wsp.child("spPr") {
                geom = preset(sp);
                fill = solid(sp);
                if let Some(ln) = sp.child("ln") {
                    let lw = emu(ln, "w").unwrap_or(0.75).clamp(0.0, 20.0);
                    line = solid(ln).map(|c| (lw, c));
                }
            }
            match wsp.child("txbx").and_then(|t| t.child("txbxContent")) {
                Some(content) => {
                    let body = wsp.child("bodyPr");
                    let ins = |n: &str, d: f32| {
                        body.and_then(|b| emu(b, n))
                            .unwrap_or(d)
                            .clamp(0.0, MAX_SIDE)
                    };
                    let insets = [
                        ins("lIns", 7.2),
                        ins("tIns", 3.6),
                        ins("rIns", 7.2),
                        ins("bIns", 3.6),
                    ];
                    let at = content as *const El as usize;
                    self.pending_box = self
                        .next_id
                        .zip(self.boxes.iter().position(|&b| b == at))
                        .map(|(host, ordinal)| (host, ordinal as u32));
                    FloatContent::TextBox(self.story_blocks(content, depth + 1), insets)
                }
                None => FloatContent::Shape,
            }
        };
        Some(Float {
            content,
            geom,
            w,
            h,
            h_rel,
            h_pos,
            v_rel,
            v_pos,
            wrap,
            in_cell: self.styles.word2013
                || !matches!(attr(a, "layoutInCell"), Some("0" | "false")),
            dist,
            fill,
            line,
            fit: false,
        })
    }
}
