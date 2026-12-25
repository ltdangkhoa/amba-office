//! VML objects in a run (`w:pict`, `w:object`): rectangles, ovals, rounded rectangles,
//! lines, preset and free-form shapes, pictures (`v:imagedata`), text boxes (`v:textbox`)
//! and groups, read into the floating object model of [`super::drawing`]. Word 2003 files
//! and converters that write `.doc` shapes as VML use them.
//!
//! - **Position:** `style` with `position:absolute`, `margin-left`/`margin-top`, `width`,
//!   `height`, `mso-position-*` and `z-index` (below zero: behind the text). Without
//!   `position:absolute` a picture is inline.
//! - **Wrap:** `w10:wrap` (none means in front of the text), distances from
//!   `mso-wrap-distance-*`.
//! - **Fill and outline:** `filled`/`fillcolor`, `stroked`/`strokecolor`/`strokeweight`, the
//!   `v:fill` and `v:stroke` children, falling back to the `v:shapetype` the shape names.
//! - **Inline groups** (a drawing canvas in a `SHAPE` field) take a box at the top of their
//!   paragraph with no text beside it.
//! - **WordArt** (`v:textpath`, see [`wordart`]): the fill colours the letters, so the box
//!   is neither filled nor outlined; the text is drawn as one line, rotated.
//! - **Not drawn:** gradients and patterns (their first colour is used), rotation of other
//!   shapes, shadows, WordArt letter outlines and path effects (the text follows a straight
//!   line), and WordArt inside a group (neither its box nor its text).

use std::collections::HashMap;
use std::sync::Arc;

use crate::verifier::xml::{local, El};

use super::drawing::{
    rel_part, Float, FloatContent, Geom, HRel, Part, Pos, VRel, Wrap, WrapSide, MAX_SIDE,
};
use super::read::{Inline, Reader};
use crate::color::Rgba;
use crate::display::Path;

mod wordart;
pub(crate) use wordart::{draw as draw_word_art, WordArt};

/// Shape elements drawn (others, such as `v:shapetype`, only describe them).
const SHAPES: [&str; 7] = [
    "rect",
    "oval",
    "roundrect",
    "line",
    "shape",
    "image",
    "group",
];
/// Deepest group nesting read.
const MAX_GROUP_DEPTH: usize = 8;
/// Most shapes read from one group.
const MAX_PARTS: usize = 512;

/// A CSS length (`12pt`, `1.5in`, `2cm`, `10mm`, `16px`, `1pc`), points; a bare number is
/// in pixels.
fn length(v: &str) -> Option<f32> {
    let v = v.trim();
    let split = v
        .find(|c: char| c.is_ascii_alphabetic() || c == '%')
        .unwrap_or(v.len());
    let n: f32 = v[..split].trim().parse().ok()?;
    let k = match &v[split..] {
        "pt" => 1.0,
        "in" => 72.0,
        "cm" => 72.0 / 2.54,
        "mm" => 72.0 / 25.4,
        "pc" => 12.0,
        "" | "px" => 0.75,
        "emu" => 1.0 / 12700.0,
        _ => return None,
    };
    let pt = n * k;
    pt.is_finite()
        .then_some(pt.clamp(-MAX_SIDE * 4.0, MAX_SIDE * 4.0))
}

/// The `key:value;` pairs of a `style` attribute, keys lower case.
fn style(e: &El) -> HashMap<String, String> {
    attr(e, "style")
        .unwrap_or("")
        .split(';')
        .filter_map(|kv| kv.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect()
}

fn attr<'a>(e: &'a El, name: &str) -> Option<&'a str> {
    e.attrs
        .iter()
        .find(|(k, _)| local(k) == name)
        .map(|(_, v)| v.as_str())
}

/// A VML boolean (`t`, `true`, `on`, `1` / `f`, `false`, `off`, `0`).
fn flag(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "t" | "true" | "on" | "1" => Some(true),
        "f" | "false" | "off" | "0" => Some(false),
        _ => None,
    }
}

/// A VML colour: `#rrggbb`, `#rgb` or a CSS name, optionally followed by a ` [index]`.
fn color(v: &str) -> Option<Rgba> {
    let v = v.split_whitespace().next()?;
    if let Some(hex) = v.strip_prefix('#') {
        return match hex.len() {
            6 => Rgba::from_hex(hex),
            3 => Rgba::from_hex(&hex.chars().flat_map(|c| [c, c]).collect::<String>()),
            _ => None,
        };
    }
    let rgb = match v.to_ascii_lowercase().as_str() {
        "black" | "windowtext" => 0x000000,
        "white" | "window" => 0xFFFFFF,
        "red" => 0xFF0000,
        "lime" => 0x00FF00,
        "green" => 0x008000,
        "blue" => 0x0000FF,
        "yellow" => 0xFFFF00,
        "aqua" | "cyan" => 0x00FFFF,
        "fuchsia" | "magenta" => 0xFF00FF,
        "gray" | "grey" => 0x808080,
        "silver" => 0xC0C0C0,
        "maroon" => 0x800000,
        "navy" => 0x000080,
        "olive" => 0x808000,
        "purple" => 0x800080,
        "teal" => 0x008080,
        _ => return None,
    };
    Some(Rgba::rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8))
}

/// A pair of numbers (`"x,y"`); missing parts are `0`.
fn pair(v: Option<&str>, f: impl Fn(&str) -> Option<f32>) -> Option<(f32, f32)> {
    let mut it = v?.split(',');
    let a = it.next().map(str::trim).filter(|s| !s.is_empty());
    let b = it.next().map(str::trim).filter(|s| !s.is_empty());
    Some((a.map_or(Some(0.0), &f)?, b.map_or(Some(0.0), &f)?))
}

/// The shape and its `v:shapetype`: attributes are looked up on the shape first.
struct Src<'a> {
    e: &'a El,
    ty: Option<&'a El>,
}

impl<'a> Src<'a> {
    fn get(&self, name: &str) -> Option<&'a str> {
        attr(self.e, name).or_else(|| self.ty.and_then(|t| attr(t, name)))
    }

    fn child(&self, name: &str) -> Option<&'a El> {
        self.e
            .child(name)
            .or_else(|| self.ty.and_then(|t| t.child(name)))
    }

    /// The preset shape number (`o:spt` of the type, or the `_x0000_tNN` type name).
    fn spt(&self) -> Option<u32> {
        self.get("spt")
            .and_then(|v| v.trim().parse().ok())
            .or_else(|| {
                attr(self.e, "type")?
                    .rsplit("_t")
                    .next()?
                    .trim()
                    .parse()
                    .ok()
            })
    }
}

/// The geometry of a shape element.
fn geom(src: &Src<'_>) -> Geom {
    match src.e.local() {
        "oval" => return Geom::Ellipse,
        "roundrect" => {
            let arc = attr(src.e, "arcsize").and_then(fraction).unwrap_or(0.2);
            return Geom::RoundRect((arc / 2.0).clamp(0.0, 0.5));
        }
        "line" => return Geom::Line { rising: false },
        "shape" => {}
        _ => return Geom::Rect,
    }
    match src.spt() {
        Some(3) => return Geom::Ellipse,
        Some(2) => {
            let adj = src
                .get("adj")
                .and_then(|a| a.split(',').next()?.trim().parse::<f32>().ok())
                .unwrap_or(3600.0);
            return Geom::RoundRect((adj / 21600.0).clamp(0.0, 0.5));
        }
        Some(20 | 32) => return Geom::Line { rising: false },
        Some(1 | 75 | 202) => return Geom::Rect,
        _ => {}
    }
    let size = pair(src.get("coordsize"), |s| s.parse().ok()).unwrap_or((21600.0, 21600.0));
    let origin = pair(src.get("coordorigin"), |s| s.parse().ok()).unwrap_or((0.0, 0.0));
    src.get("path")
        .and_then(|p| vml_path(p, origin, size))
        .map_or(Geom::Rect, Geom::Path)
}

/// `0.2`, `20%` or a 16.16 fixed fraction (`13107f`).
fn fraction(v: &str) -> Option<f32> {
    let v = v.trim();
    let f = if let Some(n) = v.strip_suffix('f') {
        n.parse::<f32>().ok()? / 65536.0
    } else if let Some(n) = v.strip_suffix('%') {
        n.parse::<f32>().ok()? / 100.0
    } else {
        v.parse().ok()?
    };
    f.is_finite().then_some(f)
}

/// A VML path (`m`, `l`, `c`, `r`, `v`, `t`, `x`, `e`, `nf`, `ns`) scaled to the unit square;
/// `None` for formulas (`@n`), arcs and empty paths.
fn vml_path(p: &str, (ox, oy): (f32, f32), (w, h): (f32, f32)) -> Option<Path> {
    if w <= 0.0 || h <= 0.0 || p.contains('@') {
        return None;
    }
    let b = p.as_bytes();
    let mut i = 0;
    let mut out = Path::new();
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let mut cmd = 0u8;
    let unit = |x: f32, y: f32| ((x - ox) / w, (y - oy) / h);
    // The numbers after a command, split by commas or spaces; an empty field is 0.
    let numbers = |i: &mut usize| -> Vec<f32> {
        let start = *i;
        while *i < b.len() && !b[*i].is_ascii_alphabetic() && b[*i] != b'@' {
            *i += 1;
        }
        let text = &p[start..*i];
        if text.trim().is_empty() {
            return Vec::new();
        }
        let mut v = Vec::new();
        for field in text.split(',') {
            if field.trim().is_empty() {
                v.push(0.0);
            }
            v.extend(field.split_whitespace().map(|t| t.parse().unwrap_or(0.0)));
        }
        v
    };
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_alphabetic() {
            let two = p.get(i..i + 2).unwrap_or("");
            if matches!(two, "nf" | "ns") {
                i += 2;
                continue;
            }
            if matches!(c, b'm' | b'l' | b'c' | b'r' | b'v' | b't' | b'x' | b'e') {
                cmd = c;
                i += 1;
            } else {
                return None;
            }
        } else if c == b' ' {
            i += 1;
            continue;
        } else if cmd == 0 {
            return None;
        }
        let nums = numbers(&mut i);
        match cmd {
            b'x' => out = out.close(),
            b'e' => {}
            b'm' | b't' => {
                for p in nums.as_chunks::<2>().0 {
                    (x, y) = if cmd == b't' {
                        (x + p[0], y + p[1])
                    } else {
                        (p[0], p[1])
                    };
                    let (ux, uy) = unit(x, y);
                    out = out.move_to(ux, uy);
                }
            }
            b'l' | b'r' => {
                for p in nums.as_chunks::<2>().0 {
                    (x, y) = if cmd == b'r' {
                        (x + p[0], y + p[1])
                    } else {
                        (p[0], p[1])
                    };
                    let (ux, uy) = unit(x, y);
                    out = out.line_to(ux, uy);
                }
            }
            _ => {
                for p in nums.as_chunks::<6>().0 {
                    let (dx, dy) = if cmd == b'v' { (x, y) } else { (0.0, 0.0) };
                    let (a, b2) = unit(p[0] + dx, p[1] + dy);
                    let (c2, d) = unit(p[2] + dx, p[3] + dy);
                    (x, y) = (p[4] + dx, p[5] + dy);
                    let (ux, uy) = unit(x, y);
                    out = out.cubic_to(a, b2, c2, d, ux, uy);
                }
            }
        }
    }
    (out.cmds.len() > 1).then_some(out)
}

/// Fill and outline of a shape; pictures have neither unless they ask. WordArt has
/// neither: its fill colours the letters (see [`letter_fill`]).
fn paint(src: &Src<'_>, picture: bool) -> (Option<Rgba>, Option<(f32, Rgba)>) {
    if wordart::is_word_art(src) {
        return (None, None);
    }
    box_paint(src, picture)
}

/// The colour that fills WordArt letters (the shape's fill, which is not drawn as a box).
fn letter_fill(src: &Src<'_>) -> Option<Rgba> {
    box_paint(src, false).0
}

fn box_paint(src: &Src<'_>, picture: bool) -> (Option<Rgba>, Option<(f32, Rgba)>) {
    let fill_el = src.child("fill");
    let filled = src
        .get("filled")
        .and_then(flag)
        .unwrap_or(!picture && src.e.local() != "line")
        && fill_el.and_then(|f| attr(f, "on")).and_then(flag) != Some(false);
    let fill = filled
        .then(|| {
            src.get("fillcolor")
                .or_else(|| fill_el.and_then(|f| attr(f, "color")))
                .map_or(Some(Rgba::WHITE), color)
        })
        .flatten();
    let stroke_el = src.child("stroke");
    let stroked = src.get("stroked").and_then(flag).unwrap_or(!picture)
        && stroke_el.and_then(|s| attr(s, "on")).and_then(flag) != Some(false);
    let line = stroked
        .then(|| {
            let c = stroke_el
                .and_then(|s| attr(s, "color"))
                .or_else(|| src.get("strokecolor"))
                .map_or(Some(Rgba::BLACK), color)?;
            let w = stroke_el
                .and_then(|s| attr(s, "weight"))
                .or_else(|| src.get("strokeweight"))
                .and_then(length)
                .unwrap_or(0.75)
                .clamp(0.0, 20.0);
            Some((w, c))
        })
        .flatten();
    (fill, line)
}

/// The `v:shapetype`s of a `w:pict` by id.
fn shapetypes(pict: &El) -> HashMap<String, &El> {
    pict.find_all("shapetype")
        .into_iter()
        .filter_map(|t| Some((attr(t, "id")?.to_string(), t)))
        .collect()
}

impl Reader<'_> {
    /// The first drawn shape of a `w:pict` or `w:object`.
    pub(super) fn pict(&mut self, pict: &El, depth: usize) -> Option<Inline> {
        let types = shapetypes(pict);
        let e = pict.els().find(|e| SHAPES.contains(&e.local()))?;
        let src = Src {
            e,
            ty: type_of(e, &types),
        };
        let css = style(e);
        let (w, h, rising) = size(&src, &css)?;
        let picture = self.vml_picture(e);
        let inline = css.get("position").map(String::as_str) != Some("absolute");
        if inline && e.local() != "group" {
            let part = picture?;
            self.use_image(&part, w, h);
            return Some(Inline::Image { part, w, h });
        }
        let (mut fill, mut line) = paint(&src, picture.is_some());
        let mut g = geom(&src);
        if let Geom::Line { .. } = g {
            g = Geom::Line { rising };
        }
        let content = if e.local() == "group" {
            (fill, line) = (None, None);
            let mut parts = Vec::new();
            self.group(e, [0.0, 0.0, 1.0, 1.0], &types, (0, depth), &mut parts);
            for p in &parts {
                if let Some(part) = &p.picture {
                    self.use_image(part, p.at[2] * w, p.at[3] * h);
                }
            }
            FloatContent::Group(parts)
        } else if let Some(part) = picture {
            self.use_image(&part, w, h);
            FloatContent::Picture(part)
        } else if let Some(content) = e.child("textbox").and_then(|t| t.child("txbxContent")) {
            FloatContent::TextBox(self.story_blocks(content, depth + 1), insets(e))
        } else if wordart::is_word_art(&src) {
            wordart::content(&src, letter_fill(&src)).unwrap_or(FloatContent::Shape)
        } else {
            FloatContent::Shape
        };
        let (h_rel, h_pos, v_rel, v_pos) = placement(&css, e);
        // An inline group (a drawing canvas in a SHAPE field) takes its paragraph's place:
        // a box at the paragraph's top with no text beside it.
        let wrap = if inline {
            Wrap::TopBottom
        } else {
            wrap(e, &css)
        };
        let v_pos = if inline { Pos::Offset(0.0) } else { v_pos };
        let dist = |k: &str, d: f32| {
            css.get(&format!("mso-wrap-distance-{k}"))
                .and_then(|v| length(v))
                .unwrap_or(d)
                .clamp(0.0, 200.0)
        };
        let side = if matches!(wrap, Wrap::Square(_)) {
            9.0
        } else {
            0.0
        };
        Some(Inline::Float(Arc::new(Float {
            content,
            geom: g,
            w,
            h,
            h_rel,
            h_pos,
            v_rel,
            v_pos,
            wrap,
            in_cell: self.styles.word2013 || !matches!(attr(e, "allowincell"), Some("f" | "false")),
            dist: [
                dist("top", 0.0),
                dist("bottom", 0.0),
                dist("left", side),
                dist("right", side),
            ],
            fit: false,
            fill,
            line,
        })))
    }

    /// The picture part of a shape's `v:imagedata` (or a picture fill).
    fn vml_picture(&self, e: &El) -> Option<String> {
        let img = e.child("imagedata").or_else(|| {
            e.child("fill")
                .filter(|f| matches!(attr(f, "type"), Some("frame" | "tile")))
        })?;
        rel_part(self, attr(img, "id").or_else(|| attr(img, "relid"))?)
    }

    /// The shapes of a `v:group` whose box is `at` (fractions of the outer group's box);
    /// `depth` is the group nesting and the story nesting of its text boxes.
    fn group(
        &mut self,
        g: &El,
        at: [f32; 4],
        types: &HashMap<String, &El>,
        (depth, story): (usize, usize),
        out: &mut Vec<Part>,
    ) {
        if depth > MAX_GROUP_DEPTH {
            return;
        }
        let num = |s: &str| s.trim().parse::<f32>().ok();
        let (cw, ch) = pair(attr(g, "coordsize"), num).unwrap_or((1000.0, 1000.0));
        let (ox, oy) = pair(attr(g, "coordorigin"), num).unwrap_or((0.0, 0.0));
        if cw <= 0.0 || ch <= 0.0 {
            return;
        }
        for e in g.els().filter(|e| SHAPES.contains(&e.local())) {
            if out.len() >= MAX_PARTS {
                return;
            }
            let css = style(e);
            let n = |k: &str| css.get(k).and_then(|v| num(v)).unwrap_or(0.0);
            let (mut x, mut y, mut w, mut h) = (n("left"), n("top"), n("width"), n("height"));
            let mut rising = false;
            if e.local() == "line" {
                let from = pair(attr(e, "from"), num).unwrap_or((0.0, 0.0));
                let to = pair(attr(e, "to"), num).unwrap_or((0.0, 0.0));
                (x, y) = (from.0.min(to.0), from.1.min(to.1));
                (w, h) = ((to.0 - from.0).abs(), (to.1 - from.1).abs());
                rising = (to.0 < from.0) != (to.1 < from.1);
            }
            let inner = [
                at[0] + (x - ox) / cw * at[2],
                at[1] + (y - oy) / ch * at[3],
                w / cw * at[2],
                h / ch * at[3],
            ];
            if !inner.iter().all(|v| v.is_finite()) {
                continue;
            }
            if e.local() == "group" {
                self.group(e, inner, types, (depth + 1, story), out);
                continue;
            }
            let text = e
                .child("textbox")
                .and_then(|t| t.child("txbxContent"))
                .map(|c| Arc::new((self.story_blocks(c, story + 1), insets(e))));
            let src = Src {
                e,
                ty: type_of(e, types),
            };
            let picture = self.vml_picture(e);
            let (fill, line) = paint(&src, picture.is_some());
            let mut geom = geom(&src);
            if let Geom::Line { .. } = geom {
                geom = Geom::Line { rising };
            }
            out.push(Part {
                at: inner,
                geom,
                fill,
                line,
                picture,
                text,
            });
        }
    }
}

/// A shape's text box insets (left, top, right, bottom), Word's defaults unless
/// `v:textbox/@inset` sets them.
fn insets(e: &El) -> [f32; 4] {
    let mut ins = [7.2, 3.6, 7.2, 3.6];
    if let Some(v) = e.child("textbox").and_then(|t| attr(t, "inset")) {
        for (slot, s) in ins.iter_mut().zip(v.split(',')) {
            if let Some(l) = length(s).filter(|_| !s.trim().is_empty()) {
                *slot = l.clamp(0.0, MAX_SIDE);
            }
        }
    }
    ins
}

/// The shapetype a shape's `type="#id"` names.
fn type_of<'a>(e: &El, types: &HashMap<String, &'a El>) -> Option<&'a El> {
    let id = attr(e, "type")?.trim_start_matches('#');
    types.get(id).copied()
}

/// Width, height (points) and, for a line, whether it rises left to right.
fn size(src: &Src<'_>, css: &HashMap<String, String>) -> Option<(f32, f32, bool)> {
    let e = src.e;
    if e.local() == "line" {
        let from = pair(attr(e, "from"), length).unwrap_or((0.0, 0.0));
        let to = pair(attr(e, "to"), length).unwrap_or((0.0, 0.0));
        let (w, h) = ((to.0 - from.0).abs(), (to.1 - from.1).abs());
        let rising = (to.0 < from.0) != (to.1 < from.1);
        return Some((w.clamp(0.5, MAX_SIDE), h.clamp(0.5, MAX_SIDE), rising));
    }
    let w = css.get("width").and_then(|v| length(v))?;
    let h = css.get("height").and_then(|v| length(v))?;
    (w > 0.0 && h > 0.0).then_some((w.min(MAX_SIDE), h.min(MAX_SIDE), false))
}

/// Where an absolute shape goes: reference and offset (or alignment) on both axes.
fn placement(css: &HashMap<String, String>, e: &El) -> (HRel, Pos, VRel, Pos) {
    let len = |k: &str| css.get(k).and_then(|v| length(v)).unwrap_or(0.0);
    let line_from = (e.local() == "line")
        .then(|| pair(attr(e, "from"), length).zip(pair(attr(e, "to"), length)))
        .flatten()
        .map(|(f, t)| (f.0.min(t.0), f.1.min(t.1)))
        .unwrap_or((0.0, 0.0));
    let x = len("margin-left") + len("left") + line_from.0;
    let y = len("margin-top") + len("top") + line_from.1;
    let get = |k: &str| css.get(k).map(String::as_str);
    let h_rel = match get("mso-position-horizontal-relative") {
        Some("page") => HRel::Page,
        Some("margin") => HRel::Margin,
        Some("left-margin-area" | "inner-margin-area") => HRel::LeftMargin,
        Some("right-margin-area" | "outer-margin-area") => HRel::RightMargin,
        _ => HRel::Column,
    };
    let v_rel = match get("mso-position-vertical-relative") {
        Some("page") => VRel::Page,
        Some("margin") => VRel::Margin,
        Some("top-margin-area" | "inner-margin-area") => VRel::TopMargin,
        Some("bottom-margin-area" | "outer-margin-area") => VRel::BottomMargin,
        _ => VRel::Paragraph,
    };
    let align = |v: Option<&str>, off: f32| match v {
        Some("left" | "top" | "inside") => Pos::Start,
        Some("center") => Pos::Center,
        Some("right" | "bottom" | "outside") => Pos::End,
        _ => Pos::Offset(off),
    };
    (
        h_rel,
        align(get("mso-position-horizontal"), x),
        v_rel,
        align(get("mso-position-vertical"), y),
    )
}

/// `w10:wrap`; a shape without one floats in front of the text (behind it at a negative
/// `z-index`).
fn wrap(e: &El, css: &HashMap<String, String>) -> Wrap {
    let behind = css
        .get("z-index")
        .and_then(|z| z.trim().parse::<i64>().ok())
        .is_some_and(|z| z < 0);
    let Some(w) = e.child("wrap") else {
        return Wrap::None { behind };
    };
    match attr(w, "type") {
        Some("square" | "tight" | "through") => Wrap::Square(match attr(w, "side") {
            Some("left") => WrapSide::Left,
            Some("right") => WrapSide::Right,
            Some("largest") => WrapSide::Largest,
            _ => WrapSide::Both,
        }),
        Some("topAndBottom") => Wrap::TopBottom,
        _ => Wrap::None { behind },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::PathCmd;

    #[test]
    fn lengths_convert_to_points() {
        assert_eq!(length("12pt"), Some(12.0));
        assert_eq!(length("1in"), Some(72.0));
        assert_eq!(length("16px"), Some(12.0));
        assert!((length("2.54cm").unwrap() - 72.0).abs() < 1e-3);
        assert_eq!(length("ab"), None);
    }

    #[test]
    fn colours_read_hex_short_hex_names_and_indices() {
        assert_eq!(color("#00B050 [3204]"), Some(Rgba::rgb(0, 0xB0, 0x50)));
        assert_eq!(color("#f00"), Some(Rgba::rgb(255, 0, 0)));
        assert_eq!(color("navy"), Some(Rgba::rgb(0, 0, 0x80)));
        assert_eq!(color("nonsense"), None);
    }

    #[test]
    fn a_path_is_scaled_to_the_unit_square() {
        let p = vml_path("m,l21600,r,21600xe", (0.0, 0.0), (21600.0, 21600.0)).unwrap();
        assert_eq!(
            p.cmds,
            vec![
                PathCmd::MoveTo(0.0, 0.0),
                PathCmd::LineTo(1.0, 0.0),
                PathCmd::LineTo(1.0, 1.0),
                PathCmd::Close
            ]
        );
        assert!(vml_path("m@0,l@1,0e", (0.0, 0.0), (10.0, 10.0)).is_none());
        assert!(vml_path("ar0,0,10,10", (0.0, 0.0), (10.0, 10.0)).is_none());
    }

    #[test]
    fn fractions_accept_fixed_point_and_percent() {
        assert_eq!(fraction("20%"), Some(0.2));
        assert_eq!(fraction("32768f"), Some(0.5));
        assert_eq!(fraction("0.1"), Some(0.1));
    }
}
