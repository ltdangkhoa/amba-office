//! The display list model: geometry, paint parameters, items and resource tables.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::{DisplayError, MAX_DEPTH};
use crate::color::Rgba;
use crate::location::Location;
use crate::text::ResolvedFont;

/// An axis-aligned rectangle in points (y grows downward).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub w: f32,
    /// Height.
    pub h: f32,
}

impl Rect {
    /// A rectangle from its left, top, width and height.
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    /// Right edge.
    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    /// Bottom edge.
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    fn finite(&self) -> bool {
        [self.x, self.y, self.w, self.h]
            .iter()
            .all(|v| v.is_finite())
    }
}

/// A 2D affine transform in the order of the canvas `setTransform(a, b, c, d, e, f)`:
/// a point `(x, y)` maps to `(a·x + c·y + e, b·x + d·y + f)`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Affine {
    /// Horizontal scale.
    pub a: f32,
    /// Vertical skew.
    pub b: f32,
    /// Horizontal skew.
    pub c: f32,
    /// Vertical scale.
    pub d: f32,
    /// Horizontal translation.
    pub e: f32,
    /// Vertical translation.
    pub f: f32,
}

impl Default for Affine {
    fn default() -> Affine {
        Affine::IDENTITY
    }
}

impl Affine {
    /// The identity transform.
    pub const IDENTITY: Affine = Affine {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    /// A translation.
    pub const fn translate(x: f32, y: f32) -> Affine {
        Affine {
            e: x,
            f: y,
            ..Affine::IDENTITY
        }
    }

    /// A scale about the origin.
    pub const fn scale(sx: f32, sy: f32) -> Affine {
        Affine {
            a: sx,
            d: sy,
            ..Affine::IDENTITY
        }
    }

    /// A clockwise rotation (y-down coordinates) by `degrees` about the origin.
    pub fn rotate(degrees: f32) -> Affine {
        let (s, c) = degrees.to_radians().sin_cos();
        Affine {
            a: c,
            b: s,
            c: -s,
            d: c,
            e: 0.0,
            f: 0.0,
        }
    }

    /// `self` applied after `inner`: maps a point through `inner`, then through `self`.
    pub fn then_after(self, inner: Affine) -> Affine {
        Affine {
            a: self.a * inner.a + self.c * inner.b,
            b: self.b * inner.a + self.d * inner.b,
            c: self.a * inner.c + self.c * inner.d,
            d: self.b * inner.c + self.d * inner.d,
            e: self.a * inner.e + self.c * inner.f + self.e,
            f: self.b * inner.e + self.d * inner.f + self.f,
        }
    }

    /// Maps a point.
    pub fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        (
            self.a * x + self.c * y + self.e,
            self.b * x + self.d * y + self.f,
        )
    }

    fn finite(&self) -> bool {
        [self.a, self.b, self.c, self.d, self.e, self.f]
            .iter()
            .all(|v| v.is_finite())
    }
}

/// One drawing command of a [`Path`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum PathCmd {
    /// Starts a new subpath at a point.
    MoveTo(f32, f32),
    /// A straight line to a point.
    LineTo(f32, f32),
    /// A quadratic Bézier curve: control point, end point.
    QuadTo(f32, f32, f32, f32),
    /// A cubic Bézier curve: two control points, end point.
    CubicTo(f32, f32, f32, f32, f32, f32),
    /// Closes the current subpath.
    Close,
}

impl PathCmd {
    fn finite(&self) -> bool {
        match *self {
            PathCmd::MoveTo(x, y) | PathCmd::LineTo(x, y) => x.is_finite() && y.is_finite(),
            PathCmd::QuadTo(a, b, c, d) => [a, b, c, d].iter().all(|v| v.is_finite()),
            PathCmd::CubicTo(a, b, c, d, e, f) => [a, b, c, d, e, f].iter().all(|v| v.is_finite()),
            PathCmd::Close => true,
        }
    }
}

/// A vector path in points, built with chained calls:
///
/// ```
/// use amba_office::display::Path;
/// let triangle = Path::new().move_to(0.0, 10.0).line_to(5.0, 0.0).line_to(10.0, 10.0).close();
/// assert_eq!(triangle.cmds.len(), 4);
/// ```
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Path {
    /// The commands, in order.
    pub cmds: Vec<PathCmd>,
}

/// How far the control points of a cubic quarter circle sit from the end points, as a
/// fraction of the radius.
const KAPPA: f32 = 0.552_284_8;

impl Path {
    /// An empty path.
    pub fn new() -> Path {
        Path::default()
    }

    /// Appends a move.
    pub fn move_to(mut self, x: f32, y: f32) -> Path {
        self.cmds.push(PathCmd::MoveTo(x, y));
        self
    }

    /// Appends a line.
    pub fn line_to(mut self, x: f32, y: f32) -> Path {
        self.cmds.push(PathCmd::LineTo(x, y));
        self
    }

    /// Appends a quadratic curve.
    pub fn quad_to(mut self, x1: f32, y1: f32, x: f32, y: f32) -> Path {
        self.cmds.push(PathCmd::QuadTo(x1, y1, x, y));
        self
    }

    /// Appends a cubic curve.
    pub fn cubic_to(mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) -> Path {
        self.cmds.push(PathCmd::CubicTo(x1, y1, x2, y2, x, y));
        self
    }

    /// Closes the current subpath.
    pub fn close(mut self) -> Path {
        self.cmds.push(PathCmd::Close);
        self
    }

    /// A closed rectangle.
    pub fn rect(r: Rect) -> Path {
        Path::new()
            .move_to(r.x, r.y)
            .line_to(r.right(), r.y)
            .line_to(r.right(), r.bottom())
            .line_to(r.x, r.bottom())
            .close()
    }

    /// A closed ellipse inscribed in `r`, as four cubic curves.
    pub fn ellipse(r: Rect) -> Path {
        let (rx, ry) = (r.w / 2.0, r.h / 2.0);
        let (cx, cy) = (r.x + rx, r.y + ry);
        let (kx, ky) = (rx * KAPPA, ry * KAPPA);
        Path::new()
            .move_to(cx + rx, cy)
            .cubic_to(cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry)
            .cubic_to(cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy)
            .cubic_to(cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry)
            .cubic_to(cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy)
            .close()
    }
}

/// Which areas of a self-intersecting path are inside.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FillRule {
    /// Canvas `"nonzero"`.
    #[default]
    NonZero,
    /// Canvas `"evenodd"`.
    EvenOdd,
}

/// The shape of open stroke ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineCap {
    /// Flat, at the end point.
    #[default]
    Butt,
    /// A half circle.
    Round,
    /// A half square past the end point.
    Square,
}

/// The shape of stroke corners.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineJoin {
    /// Sharp, up to the miter limit.
    #[default]
    Miter,
    /// Rounded.
    Round,
    /// Cut off.
    Bevel,
}

/// How to stroke a rectangle or path.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    /// Line width in points (in the coordinates the item is drawn in).
    pub width: f32,
    /// End caps.
    pub cap: LineCap,
    /// Corner joins.
    pub join: LineJoin,
    /// Miter limit (ratio of miter length to width), as canvas `miterLimit`.
    pub miter_limit: f32,
    /// Dash pattern: alternating on and off lengths in points; empty for a solid line.
    pub dash: Vec<f32>,
    /// Offset into the dash pattern where the stroke starts.
    pub dash_offset: f32,
}

impl Stroke {
    /// A solid stroke `width` points wide with butt caps, miter joins and miter limit 10
    /// (the canvas default).
    pub fn new(width: f32) -> Stroke {
        Stroke {
            width,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter_limit: 10.0,
            dash: Vec::new(),
            dash_offset: 0.0,
        }
    }

    /// The same stroke with a dash pattern.
    pub fn with_dash(mut self, dash: Vec<f32>, offset: f32) -> Stroke {
        self.dash = dash;
        self.dash_offset = offset;
        self
    }

    fn finite(&self) -> bool {
        self.width.is_finite()
            && self.miter_limit.is_finite()
            && self.dash_offset.is_finite()
            && self.dash.iter().all(|v| v.is_finite())
    }
}

/// Index of a font in [`DisplayList::fonts`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FontId(pub u32);

/// Index of an image in [`DisplayList::images`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ImageId(pub u32);

/// One glyph of a [`GlyphRun`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunGlyph {
    /// Glyph id in the run's face (0 is `.notdef`).
    pub id: u16,
    /// Pen position relative to the run's origin.
    pub x: f32,
    /// Vertical offset from the run's baseline, y-down.
    pub y: f32,
}

/// Glyphs drawn with one font, size and colour from one baseline origin.
///
/// Raster and PDF output draw `glyphs` from the face of [`DisplayList::fonts`]`[font]`. A
/// canvas draws `text` instead: `ctx.font = fonts[font].css_font(size)`, then
/// `fillText(text, x, y)` (with `ctx.letterSpacing` when `letter_spacing` is not zero);
/// `text` also serves accessibility and copy. The text engine guarantees the two agree (see
/// [`crate::text::GlyphSpan`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GlyphRun {
    /// The font.
    pub font: FontId,
    /// Font size in points.
    pub size: f32,
    /// Fill colour.
    pub color: Rgba,
    /// Origin: x of the pen start.
    pub x: f32,
    /// Origin: y of the baseline.
    pub y: f32,
    /// Extra space after every grapheme, points (for canvas `letterSpacing`; the glyph
    /// positions already include it).
    pub letter_spacing: f32,
    /// The source text of the glyphs.
    pub text: String,
    /// Positioned glyphs, relative to the origin.
    pub glyphs: Vec<RunGlyph>,
}

/// A clip region, intersected with the clip already in force.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Clip {
    /// A rectangle.
    Rect(Rect),
    /// A path with its fill rule.
    Path(Path, FillRule),
}

/// One entry of a display list, drawn in order (painter's algorithm).
///
/// `Push*` items open a state that lasts until the matching [`Item::Pop`]; states nest like a
/// stack, so a canvas maps every push to `save()` and every pop to `restore()` (an opacity
/// group also needs an offscreen layer, or `globalAlpha` when the group holds one item).
///
/// New kinds of items may be added in minor releases, so a `match` needs a wildcard arm.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum Item {
    /// A filled rectangle.
    FillRect {
        /// Where.
        rect: Rect,
        /// Fill colour.
        color: Rgba,
    },
    /// A stroked rectangle outline.
    StrokeRect {
        /// Where (the stroke is centred on the edges).
        rect: Rect,
        /// Line parameters.
        stroke: Stroke,
        /// Stroke colour.
        color: Rgba,
    },
    /// A filled path.
    FillPath {
        /// The path.
        path: Path,
        /// Inside rule.
        rule: FillRule,
        /// Fill colour.
        color: Rgba,
    },
    /// A stroked path.
    StrokePath {
        /// The path.
        path: Path,
        /// Line parameters.
        stroke: Stroke,
        /// Stroke colour.
        color: Rgba,
    },
    /// Text.
    Glyphs(GlyphRun),
    /// An image scaled into `dest`.
    Image {
        /// The image.
        image: ImageId,
        /// Destination rectangle.
        dest: Rect,
        /// Part of the source to draw, as fractions of the image's width and height (so
        /// `Rect::new(0.0, 0.0, 1.0, 1.0)` is the whole image); `None` for the whole image.
        crop: Option<Rect>,
    },
    /// Intersects the clip with a region until the matching pop.
    PushClip(Clip),
    /// Applies a transform (after the ones in force) until the matching pop.
    PushTransform(Affine),
    /// Draws everything until the matching pop as one group, then composites the group
    /// with this opacity (0 transparent to 1 opaque).
    PushOpacity(f32),
    /// Ends the most recent push.
    Pop,
    /// A soft shadow of a filled path: the path's shape, moved by (`dx`, `dy`), blurred and
    /// painted in `color`. Offset and blur are in the current coordinates (the transforms in
    /// force apply to them as to the path). `blur` is the distance over which the edge fades;
    /// a painter blurs with a Gaussian of standard deviation `blur / 2` (canvas
    /// `shadowBlur = blur` in device pixels). Draw it before the shape it belongs to.
    Shadow {
        /// The shape casting the shadow.
        path: Path,
        /// Inside rule.
        rule: FillRule,
        /// Horizontal offset.
        dx: f32,
        /// Vertical offset (positive is down).
        dy: f32,
        /// Blur distance, 0 or more (0 is a hard-edged copy).
        blur: f32,
        /// Shadow colour (its alpha is the shadow's opacity).
        color: Rgba,
    },
}

/// An image resource: encoded bytes and their media type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Image {
    /// Media type, such as `image/png` or `image/jpeg`.
    pub mime: String,
    /// The encoded file bytes.
    pub data: ImageBytes,
}

/// The bytes of an [`Image`]. A clone shares them, so the pages of a document that draw one
/// picture hold it once. They read as a `[u8]` and serialize as a `Vec<u8>` does.
#[derive(Clone, Default)]
pub struct ImageBytes(Arc<Vec<u8>>);

impl ImageBytes {
    /// Whether both are the same bytes in memory, not only equal ones.
    pub fn shares(&self, other: &ImageBytes) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl std::ops::Deref for ImageBytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.0
    }
}

impl AsRef<[u8]> for ImageBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl From<Vec<u8>> for ImageBytes {
    fn from(bytes: Vec<u8>) -> Self {
        ImageBytes(Arc::new(bytes))
    }
}

impl From<&[u8]> for ImageBytes {
    fn from(bytes: &[u8]) -> Self {
        bytes.to_vec().into()
    }
}

impl PartialEq for ImageBytes {
    fn eq(&self, other: &Self) -> bool {
        self.shares(other) || self.0 == other.0
    }
}

impl Eq for ImageBytes {}

impl std::fmt::Debug for ImageBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl Serialize for ImageBytes {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.as_slice().serialize(s)
    }
}

impl<'de> Deserialize<'de> for ImageBytes {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Vec::<u8>::deserialize(d).map(Into::into)
    }
}

/// Everything needed to paint one page, slide or tile.
///
/// Coordinates are points with y growing downward; (0, 0) is the top-left corner of a box
/// `width` × `height` points. Build one with [`super::DisplayListBuilder`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DisplayList {
    /// Width in points.
    pub width: f32,
    /// Height in points.
    pub height: f32,
    /// Fonts referenced by [`GlyphRun::font`]. Each records the family, weight and style a
    /// canvas needs, and the [`crate::text::FaceId`] in the [`crate::text::FontLibrary`] the
    /// list was laid out with, which raster output needs.
    pub fonts: Vec<ResolvedFont>,
    /// Images referenced by [`Item::Image`], each stored once.
    pub images: Vec<Image>,
    /// The items, in drawing order.
    pub items: Vec<Item>,
    /// Hit regions: parts of the page tagged with the [`Location`] they show, for viewers
    /// that map a pointer to a place (see [`DisplayList::hit`]). They draw nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub regions: Vec<HitRegion>,
    /// Link areas: parts of the page that open an address or jump to a named place. They
    /// draw nothing; the PDF writer turns them into link annotations. Not carried by the
    /// binary [`super::codec`] (canvas viewers have their own hit regions).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Link>,
    /// Named places on this page that internal links ([`LinkTarget::Anchor`]) jump to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub anchors: Vec<Anchor>,
    /// Document outline entries starting on this page (headings, sheets, slides), in reading
    /// order; the PDF writer nests them by level into the document outline (bookmarks).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outline: Vec<OutlineEntry>,
}

/// Where a link goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LinkTarget {
    /// An address opened outside the document (`https:`, `mailto:` …).
    Uri(String),
    /// A named place of the same document ([`Anchor::name`], a Word bookmark or a heading's
    /// slug).
    Anchor(String),
}

/// A rectangle of the page that is a link.
///
/// The rectangle is in page coordinates (points, the list's own space), like [`HitRegion`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Link {
    /// The area, page points.
    pub rect: Rect,
    /// Where it goes.
    pub target: LinkTarget,
}

/// A named place on a page: internal links jump to its page, scrolled to `y`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Anchor {
    /// The name links use.
    pub name: String,
    /// Top of the place, page points.
    pub y: f32,
}

/// One entry of the document outline, on the page whose list holds it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OutlineEntry {
    /// Nesting level, 1 for top-level entries; deeper levels nest under the last shallower
    /// entry before them.
    pub level: u32,
    /// The text shown in the outline.
    pub title: String,
    /// Top of the entry's place, page points.
    pub y: f32,
}

/// A rectangle of the page tagged with the place of the document it shows.
///
/// The rectangle is in page coordinates (points, the list's own space): transforms and clips
/// of the item stream do not apply to it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HitRegion {
    /// The area, page points.
    pub rect: Rect,
    /// What the area shows.
    pub location: Location,
}

/// The CSS `font` shorthand for drawing `font` at `size` on a canvas (one CSS px per point).
pub fn css_font(font: &ResolvedFont, size: f32) -> String {
    let style = if font.italic { "italic " } else { "" };
    let family = font.family.replace('\\', "\\\\").replace('"', "\\\"");
    let s = format!("{size:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{style}{} {s}px \"{family}\"", font.weight)
}

impl DisplayList {
    /// The location of the topmost hit region holding the page point `(x, y)`: regions added
    /// later lie on top of earlier ones. A region holds its left and top edges, not its right
    /// and bottom ones.
    pub fn hit(&self, x: f32, y: f32) -> Option<&Location> {
        self.regions
            .iter()
            .rev()
            .find(|r| x >= r.rect.x && x < r.rect.right() && y >= r.rect.y && y < r.rect.bottom())
            .map(|r| &r.location)
    }

    /// Checks that the list is well formed: every number finite, every font and image id in
    /// range, pushes and pops balanced and nested at most [`MAX_DEPTH`] deep, opacities in
    /// `0..=1`, non-negative sizes and stroke widths, and hit regions with finite,
    /// non-negative rectangles.
    /// [`super::decode`] only returns lists that pass.
    pub fn validate(&self) -> Result<(), DisplayError> {
        let bad = |i: usize, what: &str| Err(DisplayError::Invalid(format!("item {i}: {what}")));
        if !(self.width.is_finite()
            && self.height.is_finite()
            && self.width >= 0.0
            && self.height >= 0.0)
        {
            return Err(DisplayError::Invalid("bad page size".into()));
        }
        for (i, f) in self.fonts.iter().enumerate() {
            if f.wght.is_some_and(|w| !w.is_finite()) {
                return Err(DisplayError::Invalid(format!("font {i}: bad wght")));
            }
        }
        let stroke_ok =
            |s: &Stroke| s.finite() && s.width >= 0.0 && s.dash.iter().all(|d| *d >= 0.0);
        let path_ok = |p: &Path| p.cmds.iter().all(PathCmd::finite);
        let mut depth = 0usize;
        for (i, item) in self.items.iter().enumerate() {
            match item {
                Item::FillRect { rect, .. } if !rect.finite() => return bad(i, "bad rect"),
                Item::StrokeRect { rect, stroke, .. } if !rect.finite() || !stroke_ok(stroke) => {
                    return bad(i, "bad stroke rect")
                }
                Item::FillPath { path, .. } if !path_ok(path) => return bad(i, "bad path"),
                Item::Shadow {
                    path, dx, dy, blur, ..
                } if !path_ok(path)
                    || !(dx.is_finite() && dy.is_finite() && blur.is_finite())
                    || *blur < 0.0 =>
                {
                    return bad(i, "bad shadow")
                }
                Item::StrokePath { path, stroke, .. } if !path_ok(path) || !stroke_ok(stroke) => {
                    return bad(i, "bad stroked path")
                }
                Item::Glyphs(run) => {
                    if run.font.0 as usize >= self.fonts.len() {
                        return bad(i, "font id out of range");
                    }
                    let nums = [run.size, run.x, run.y, run.letter_spacing];
                    if !nums.iter().all(|v| v.is_finite())
                        || run.size < 0.0
                        || !run
                            .glyphs
                            .iter()
                            .all(|g| g.x.is_finite() && g.y.is_finite())
                    {
                        return bad(i, "bad glyph run");
                    }
                }
                Item::Image { image, dest, crop } => {
                    if image.0 as usize >= self.images.len() {
                        return bad(i, "image id out of range");
                    }
                    if !dest.finite() || crop.is_some_and(|c| !c.finite()) {
                        return bad(i, "bad image rect");
                    }
                }
                Item::PushClip(clip) => {
                    let ok = match clip {
                        Clip::Rect(r) => r.finite(),
                        Clip::Path(p, _) => path_ok(p),
                    };
                    if !ok {
                        return bad(i, "bad clip");
                    }
                }
                Item::PushTransform(t) if !t.finite() => return bad(i, "bad transform"),
                Item::PushOpacity(a) if !(0.0..=1.0).contains(a) => {
                    return bad(i, "opacity outside 0..=1")
                }
                _ => {}
            }
            match item {
                Item::PushClip(_) | Item::PushTransform(_) | Item::PushOpacity(_) => {
                    depth += 1;
                    if depth > MAX_DEPTH {
                        return bad(i, "states nested too deep");
                    }
                }
                Item::Pop if depth == 0 => return bad(i, "pop without a push"),
                Item::Pop => depth -= 1,
                _ => {}
            }
        }
        if depth != 0 {
            return Err(DisplayError::Invalid(format!(
                "{depth} push(es) never popped"
            )));
        }
        for (i, r) in self.regions.iter().enumerate() {
            if !r.rect.finite() || r.rect.w < 0.0 || r.rect.h < 0.0 {
                return Err(DisplayError::Invalid(format!("region {i}: bad rect")));
            }
        }
        for (i, l) in self.links.iter().enumerate() {
            if !l.rect.finite() || l.rect.w < 0.0 || l.rect.h < 0.0 {
                return Err(DisplayError::Invalid(format!("link {i}: bad rect")));
            }
        }
        if self.anchors.iter().any(|a| !a.y.is_finite())
            || self.outline.iter().any(|o| !o.y.is_finite())
        {
            return Err(DisplayError::Invalid(
                "bad anchor or outline position".into(),
            ));
        }
        Ok(())
    }
}
