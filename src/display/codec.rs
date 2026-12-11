//! Binary display lists: format `AMBD`, versions 1 to 3, for sending a list to a canvas painter
//! over IPC. [`encode`] writes one; [`decode`] reads it back.
//!
//! # Format, version 1 (and what versions 2 and 3 add)
//!
//! All integers and floats are **little-endian**; floats are IEEE 754 `f32`. There is no
//! padding or alignment, so a reader walks the bytes with a cursor (a JavaScript `DataView`
//! reads every field with `getUint8/16/32` and `getFloat32(offset, true)`; nothing needs a
//! typed-array view). `str` is a `u32` index into the string table. `color` is a `u32`
//! holding `0xRRGGBBAA` (so the bytes on the wire are `AA BB GG RR`). Lengths are points,
//! y grows downward.
//!
//! ## Header (16 bytes)
//!
//! | Offset | Type | Field |
//! |---|---|---|
//! | 0 | `[u8; 4]` | magic `AMBD` |
//! | 4 | `u16` | version (`1`; `2` with hit regions; `3` with shadows) |
//! | 6 | `u16` | flags (reserved, `0`) |
//! | 8 | `f32` | page width, points |
//! | 12 | `f32` | page height, points |
//!
//! ## Sections, in this order
//!
//! 1. **Strings**: `u32` count, then per string a `u32` byte length and that many UTF-8
//!    bytes. Strings are deduplicated (font families, media types, run texts).
//! 2. **Fonts**: `u32` count, then 16-byte records:
//!    | Offset | Type | Field |
//!    |---|---|---|
//!    | 0 | `str` | family (the CSS family name) |
//!    | 4 | `u16` | weight drawn (CSS `font-weight`) |
//!    | 6 | `u8` | flags: bit 0 italic, bit 1 synthetic bold, bit 2 synthetic italic, bit 3 `wght` set |
//!    | 7 | `u8` | reserved (`0`) |
//!    | 8 | `u32` | face index in the producer's font library (raster output only) |
//!    | 12 | `f32` | `wght` axis value (0 when flag bit 3 is clear) |
//!
//!    A canvas sets `ctx.font` to `[italic ]<weight> <size>px "<family>"`; the face index
//!    and the synthetic flags matter only to a rasteriser with the same font library.
//! 3. **Images**: `u32` count, then per image `str` media type, `u32` byte length and the
//!    encoded bytes (identical images are stored once).
//! 4. **Items**: `u32` count, then per item a `u8` opcode and its payload:
//!
//!    | Op | Item | Payload |
//!    |---|---|---|
//!    | 1 | fill rect | `rect`, `color` |
//!    | 2 | stroke rect | `rect`, `color`, `stroke` |
//!    | 3 | fill path | `color`, `u8` fill rule (0 nonzero, 1 evenodd), `path` |
//!    | 4 | stroke path | `color`, `stroke`, `path` |
//!    | 5 | glyph run | `u32` font index, `f32` size, `color`, `f32` x, `f32` y (baseline), `f32` letter spacing, `str` text, `u32` glyph count, then per glyph `u16` id, `f32` x, `f32` y (10 bytes) |
//!    | 6 | image | `u32` image index, `rect` destination, `u8` has crop, then `rect` crop if 1 (fractions of the image size) |
//!    | 7 | push clip rect | `rect` |
//!    | 8 | push clip path | `u8` fill rule, `path` |
//!    | 9 | push transform | 6 × `f32`: a, b, c, d, e, f as canvas `transform(a, b, c, d, e, f)` |
//!    | 10 | push opacity group | `f32` opacity in 0..=1 |
//!    | 11 | pop | nothing |
//!    | 12 | shadow (version 3) | `color`, `u8` fill rule, `f32` dx, `f32` dy, `f32` blur, `path` |
//!
//!    - `rect` is 4 × `f32`: x, y, width, height.
//!    - `stroke` is `f32` width, `u8` cap (0 butt, 1 round, 2 square), `u8` join (0 miter,
//!      1 round, 2 bevel), `f32` miter limit, `f32` dash offset, `u32` dash count, then that
//!      many `f32` (empty = solid).
//!    - `path` is `u32` command count, then per command a `u8` verb and its points:
//!      0 move (`f32` x, y), 1 line (x, y), 2 quad (x1, y1, x, y), 3 cubic (x1, y1, x2, y2,
//!      x, y), 4 close (nothing).
//!
//! Every push is matched by a later pop (pushes nest; a canvas maps push to `save()` and pop
//! to `restore()`, and an opacity group to an offscreen layer composited with
//! `globalAlpha`). The stream ends right after the last item.
//!
//! ## Version 2: hit regions
//!
//! Version 2 is version 1 plus one section after the items, written only when the list has
//! [`super::HitRegion`]s; [`encode`] writes version 1, byte for byte as before, for a list
//! without them, so a v1 reader keeps reading everything it could.
//!
//! 5. **Regions**: `u32` count, then per region `rect` (page points) and a `location`:
//!    `u8` kind and its fields:
//!
//!    | Kind | Location | Fields |
//!    |---|---|---|
//!    | 0 | cells | `str` sheet, `str` A1 range |
//!    | 1 | page | `u32` index |
//!    | 2 | text span | `u32` paragraph, `u32` start, `u32` end |
//!    | 3 | slide | `u32` index, `u8` has shape, then `str` shape id if 1 |
//!
//!    Region strings go in the same string table. A painter may skip the section.
//!
//! ## Version 3: shadows
//!
//! Version 3 is version 2 plus opcode 12 ([`Item::Shadow`]); the regions section is always
//! present (count 0 when there are none). [`encode`] writes version 3 only for a list holding
//! a shadow, so lists without one keep their version 1 or 2 bytes. A version 1 or 2 stream
//! with opcode 12 is rejected.
//!
//! A reader must reject a different magic or a higher version. [`decode`] also rejects
//! truncated data, trailing bytes, unknown opcodes or enum values, indexes out of range,
//! non-finite numbers, unbalanced pushes and counts above the caps below, without
//! panicking and without allocating more than the input could hold.
//!
//! A future version may add opcodes; readers of an older version reject them, so a producer
//! bumps the version (or a flag an older reader checks) before using one.

use std::collections::HashMap;

use super::model::{
    Affine, Clip, DisplayList, FillRule, FontId, GlyphRun, HitRegion, Image, ImageId, Item,
    LineCap, LineJoin, Path, PathCmd, Rect, RunGlyph, Stroke,
};
use super::DisplayError;
use crate::color::Rgba;
use crate::location::Location;
use crate::text::{FaceId, ResolvedFont};

/// The magic bytes at offset 0.
pub const MAGIC: [u8; 4] = *b"AMBD";
/// The newest format version: [`decode`] reads versions 1 to `VERSION`, and [`encode`]
/// writes the oldest one that holds the list (1 without hit regions, 2 with them, 3 with
/// shadows).
pub const VERSION: u16 = 3;
/// The version written for lists with hit regions and no shadows.
pub const VERSION_2: u16 = 2;
/// The version written for lists without hit regions.
pub const VERSION_1: u16 = 1;
/// Length of the fixed header.
pub const HEADER_LEN: usize = 16;
/// Most strings, fonts, images or items one list may hold.
pub const MAX_COUNT: u32 = 1 << 22;
/// Most glyphs in one run, commands in one path, or entries in one dash pattern.
pub const MAX_RUN: u32 = 1 << 20;

/// Opcodes of the item stream.
pub mod op {
    /// Fill rect.
    pub const FILL_RECT: u8 = 1;
    /// Stroke rect.
    pub const STROKE_RECT: u8 = 2;
    /// Fill path.
    pub const FILL_PATH: u8 = 3;
    /// Stroke path.
    pub const STROKE_PATH: u8 = 4;
    /// Glyph run.
    pub const GLYPHS: u8 = 5;
    /// Image.
    pub const IMAGE: u8 = 6;
    /// Push clip rect.
    pub const PUSH_CLIP_RECT: u8 = 7;
    /// Push clip path.
    pub const PUSH_CLIP_PATH: u8 = 8;
    /// Push transform.
    pub const PUSH_TRANSFORM: u8 = 9;
    /// Push opacity group.
    pub const PUSH_OPACITY: u8 = 10;
    /// Pop.
    pub const POP: u8 = 11;
    /// Shadow (version 3).
    pub const SHADOW: u8 = 12;
}

const FONT_ITALIC: u8 = 1;
const FONT_SYNTH_BOLD: u8 = 2;
const FONT_SYNTH_ITALIC: u8 = 4;
const FONT_WGHT: u8 = 8;

// ─── Encoder ───

#[derive(Default)]
struct Strings {
    ids: HashMap<String, u32>,
    bytes: Vec<u8>,
    count: u32,
}

impl Strings {
    fn id(&mut self, s: &str) -> u32 {
        if let Some(&i) = self.ids.get(s) {
            return i;
        }
        let i = self.count;
        self.bytes
            .extend_from_slice(&(s.len() as u32).to_le_bytes());
        self.bytes.extend_from_slice(s.as_bytes());
        self.ids.insert(s.to_string(), i);
        self.count += 1;
        i
    }
}

struct Out(Vec<u8>);

impl Out {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn f32(&mut self, v: f32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn len(&mut self, n: usize) {
        self.u32(n as u32);
    }
    fn rect(&mut self, r: &Rect) {
        for v in [r.x, r.y, r.w, r.h] {
            self.f32(v);
        }
    }
    fn stroke(&mut self, s: &Stroke) {
        self.f32(s.width);
        self.u8(s.cap as u8);
        self.u8(s.join as u8);
        self.f32(s.miter_limit);
        self.f32(s.dash_offset);
        self.len(s.dash.len());
        for d in &s.dash {
            self.f32(*d);
        }
    }
    fn path(&mut self, p: &Path) {
        self.len(p.cmds.len());
        for c in &p.cmds {
            let (verb, pts): (u8, &[f32]) = match c {
                PathCmd::MoveTo(x, y) => (0, &[*x, *y]),
                PathCmd::LineTo(x, y) => (1, &[*x, *y]),
                PathCmd::QuadTo(a, b, x, y) => (2, &[*a, *b, *x, *y]),
                PathCmd::CubicTo(a, b, c, d, x, y) => (3, &[*a, *b, *c, *d, *x, *y]),
                PathCmd::Close => (4, &[]),
            };
            self.u8(verb);
            for v in pts {
                self.f32(*v);
            }
        }
    }
}

/// Encodes a display list as `AMBD` (see the module docs): version 1, or version 2 when it
/// has hit regions.
///
/// The bytes are fully determined by the list. A list that does not pass
/// [`DisplayList::validate`] still encodes, but [`decode`] will reject the result.
pub fn encode(list: &DisplayList) -> Vec<u8> {
    let mut strings = Strings::default();
    let mut fonts = Out(Vec::with_capacity(list.fonts.len() * 16));
    for f in &list.fonts {
        fonts.u32(strings.id(&f.family));
        fonts.u16(f.weight);
        let mut flags = 0;
        for (on, bit) in [
            (f.italic, FONT_ITALIC),
            (f.synthetic_bold, FONT_SYNTH_BOLD),
            (f.synthetic_italic, FONT_SYNTH_ITALIC),
            (f.wght.is_some(), FONT_WGHT),
        ] {
            if on {
                flags |= bit;
            }
        }
        fonts.u8(flags);
        fonts.u8(0);
        fonts.u32(f.face.0);
        fonts.f32(f.wght.unwrap_or(0.0));
    }
    let mut images = Out(Vec::new());
    for img in &list.images {
        images.u32(strings.id(&img.mime));
        images.len(img.data.len());
        images.0.extend_from_slice(&img.data);
    }
    let mut items = Out(Vec::with_capacity(list.items.len() * 32));
    for item in &list.items {
        encode_item(&mut items, &mut strings, item);
    }

    let mut regions = Out(Vec::new());
    for r in &list.regions {
        regions.rect(&r.rect);
        match &r.location {
            Location::Cells { sheet, range } => {
                regions.u8(0);
                regions.u32(strings.id(sheet));
                regions.u32(strings.id(range));
            }
            Location::Page { index } => {
                regions.u8(1);
                regions.u32(*index);
            }
            Location::TextSpan {
                paragraph,
                start,
                end,
            } => {
                regions.u8(2);
                regions.u32(*paragraph);
                regions.u32(*start);
                regions.u32(*end);
            }
            Location::Slide { index, shape } => {
                regions.u8(3);
                regions.u32(*index);
                match shape {
                    Some(id) => {
                        regions.u8(1);
                        regions.u32(strings.id(id));
                    }
                    None => regions.u8(0),
                }
            }
        }
    }

    let mut out = Out(Vec::with_capacity(
        HEADER_LEN
            + 20
            + strings.bytes.len()
            + fonts.0.len()
            + images.0.len()
            + items.0.len()
            + regions.0.len(),
    ));
    out.0.extend_from_slice(&MAGIC);
    let shadows = list.items.iter().any(|i| matches!(i, Item::Shadow { .. }));
    let version = if shadows {
        VERSION
    } else if list.regions.is_empty() {
        VERSION_1
    } else {
        VERSION_2
    };
    out.u16(version);
    out.u16(0);
    out.f32(list.width);
    out.f32(list.height);
    out.u32(strings.count);
    out.0.extend_from_slice(&strings.bytes);
    out.len(list.fonts.len());
    out.0.extend_from_slice(&fonts.0);
    out.len(list.images.len());
    out.0.extend_from_slice(&images.0);
    out.len(list.items.len());
    out.0.extend_from_slice(&items.0);
    if version >= VERSION_2 {
        out.len(list.regions.len());
        out.0.extend_from_slice(&regions.0);
    }
    out.0
}

fn encode_item(o: &mut Out, strings: &mut Strings, item: &Item) {
    match item {
        Item::FillRect { rect, color } => {
            o.u8(op::FILL_RECT);
            o.rect(rect);
            o.u32(color.0);
        }
        Item::StrokeRect {
            rect,
            stroke,
            color,
        } => {
            o.u8(op::STROKE_RECT);
            o.rect(rect);
            o.u32(color.0);
            o.stroke(stroke);
        }
        Item::FillPath { path, rule, color } => {
            o.u8(op::FILL_PATH);
            o.u32(color.0);
            o.u8(*rule as u8);
            o.path(path);
        }
        Item::StrokePath {
            path,
            stroke,
            color,
        } => {
            o.u8(op::STROKE_PATH);
            o.u32(color.0);
            o.stroke(stroke);
            o.path(path);
        }
        Item::Glyphs(run) => {
            o.u8(op::GLYPHS);
            o.u32(run.font.0);
            o.f32(run.size);
            o.u32(run.color.0);
            o.f32(run.x);
            o.f32(run.y);
            o.f32(run.letter_spacing);
            o.u32(strings.id(&run.text));
            o.len(run.glyphs.len());
            for g in &run.glyphs {
                o.u16(g.id);
                o.f32(g.x);
                o.f32(g.y);
            }
        }
        Item::Image { image, dest, crop } => {
            o.u8(op::IMAGE);
            o.u32(image.0);
            o.rect(dest);
            match crop {
                Some(c) => {
                    o.u8(1);
                    o.rect(c);
                }
                None => o.u8(0),
            }
        }
        Item::PushClip(Clip::Rect(r)) => {
            o.u8(op::PUSH_CLIP_RECT);
            o.rect(r);
        }
        Item::PushClip(Clip::Path(p, rule)) => {
            o.u8(op::PUSH_CLIP_PATH);
            o.u8(*rule as u8);
            o.path(p);
        }
        Item::PushTransform(t) => {
            o.u8(op::PUSH_TRANSFORM);
            for v in [t.a, t.b, t.c, t.d, t.e, t.f] {
                o.f32(v);
            }
        }
        Item::PushOpacity(a) => {
            o.u8(op::PUSH_OPACITY);
            o.f32(*a);
        }
        Item::Pop => o.u8(op::POP),
        Item::Shadow {
            path,
            rule,
            dx,
            dy,
            blur,
            color,
        } => {
            o.u8(op::SHADOW);
            o.u32(color.0);
            o.u8(*rule as u8);
            o.f32(*dx);
            o.f32(*dy);
            o.f32(*blur);
            o.path(path);
        }
    }
}

// ─── Decoder ───

struct Rd<'a> {
    b: &'a [u8],
    at: usize,
}

impl Rd<'_> {
    fn err(&self, what: impl std::fmt::Display) -> DisplayError {
        DisplayError::Malformed(format!("{what} at byte {}", self.at))
    }
    fn take(&mut self, n: usize) -> Result<&[u8], DisplayError> {
        let end = self
            .at
            .checked_add(n)
            .filter(|&e| e <= self.b.len())
            .ok_or_else(|| self.err("truncated"))?;
        let s = &self.b[self.at..end];
        self.at = end;
        Ok(s)
    }
    fn arr<const N: usize>(&mut self) -> Result<[u8; N], DisplayError> {
        let mut a = [0u8; N];
        a.copy_from_slice(self.take(N)?);
        Ok(a)
    }
    fn u8(&mut self) -> Result<u8, DisplayError> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, DisplayError> {
        Ok(u16::from_le_bytes(self.arr()?))
    }
    fn u32(&mut self) -> Result<u32, DisplayError> {
        Ok(u32::from_le_bytes(self.arr()?))
    }
    fn f32(&mut self) -> Result<f32, DisplayError> {
        let v = f32::from_le_bytes(self.arr()?);
        if v.is_finite() {
            Ok(v)
        } else {
            Err(self.err("non-finite number"))
        }
    }
    /// A count no larger than `cap` whose records (at least `min_size` bytes each) fit in the
    /// remaining input, so allocation is bounded by the input size.
    fn count(&mut self, cap: u32, min_size: usize) -> Result<usize, DisplayError> {
        let n = self.u32()?;
        let left = self.b.len() - self.at;
        if n > cap || (n as usize).saturating_mul(min_size) > left {
            return Err(self.err(format_args!("count {n} too large")));
        }
        Ok(n as usize)
    }
    fn rect(&mut self) -> Result<Rect, DisplayError> {
        Ok(Rect::new(
            self.f32()?,
            self.f32()?,
            self.f32()?,
            self.f32()?,
        ))
    }
    fn rule(&mut self) -> Result<FillRule, DisplayError> {
        match self.u8()? {
            0 => Ok(FillRule::NonZero),
            1 => Ok(FillRule::EvenOdd),
            v => Err(self.err(format_args!("bad fill rule {v}"))),
        }
    }
    fn stroke(&mut self) -> Result<Stroke, DisplayError> {
        let width = self.f32()?;
        let cap = match self.u8()? {
            0 => LineCap::Butt,
            1 => LineCap::Round,
            2 => LineCap::Square,
            v => return Err(self.err(format_args!("bad line cap {v}"))),
        };
        let join = match self.u8()? {
            0 => LineJoin::Miter,
            1 => LineJoin::Round,
            2 => LineJoin::Bevel,
            v => return Err(self.err(format_args!("bad line join {v}"))),
        };
        let (miter_limit, dash_offset) = (self.f32()?, self.f32()?);
        let n = self.count(MAX_RUN, 4)?;
        let dash = (0..n).map(|_| self.f32()).collect::<Result<_, _>>()?;
        Ok(Stroke {
            width,
            cap,
            join,
            miter_limit,
            dash,
            dash_offset,
        })
    }
    fn path(&mut self) -> Result<Path, DisplayError> {
        let n = self.count(MAX_RUN, 1)?;
        let mut cmds = Vec::with_capacity(n);
        for _ in 0..n {
            cmds.push(match self.u8()? {
                0 => PathCmd::MoveTo(self.f32()?, self.f32()?),
                1 => PathCmd::LineTo(self.f32()?, self.f32()?),
                2 => PathCmd::QuadTo(self.f32()?, self.f32()?, self.f32()?, self.f32()?),
                3 => PathCmd::CubicTo(
                    self.f32()?,
                    self.f32()?,
                    self.f32()?,
                    self.f32()?,
                    self.f32()?,
                    self.f32()?,
                ),
                4 => PathCmd::Close,
                v => return Err(self.err(format_args!("bad path verb {v}"))),
            });
        }
        Ok(Path { cmds })
    }
}

/// Reads a display list written by [`encode`]. The result passes [`DisplayList::validate`].
pub fn decode(bytes: &[u8]) -> Result<DisplayList, DisplayError> {
    let mut r = Rd { b: bytes, at: 0 };
    if r.take(4).map_err(|_| DisplayError::BadMagic)? != MAGIC {
        return Err(DisplayError::BadMagic);
    }
    let version = r.u16()?;
    if !(VERSION_1..=VERSION).contains(&version) {
        return Err(DisplayError::UnsupportedVersion(version));
    }
    let _flags = r.u16()?;
    let (width, height) = (r.f32()?, r.f32()?);

    let n = r.count(MAX_COUNT, 4)?;
    let mut strings = Vec::with_capacity(n);
    for _ in 0..n {
        let len = r.count(u32::MAX, 1)?;
        let at = r.at;
        let s = std::str::from_utf8(r.take(len)?)
            .map_err(|_| DisplayError::Malformed(format!("string is not UTF-8 at byte {at}")))?;
        strings.push(s.to_string());
    }
    let s = |r: &mut Rd<'_>| -> Result<String, DisplayError> {
        let i = r.u32()?;
        strings
            .get(i as usize)
            .cloned()
            .ok_or_else(|| r.err(format_args!("bad string index {i}")))
    };

    let n = r.count(MAX_COUNT, 16)?;
    let mut fonts = Vec::with_capacity(n);
    for _ in 0..n {
        let family = s(&mut r)?;
        let weight = r.u16()?;
        let flags = r.u8()?;
        r.u8()?;
        let face = FaceId(r.u32()?);
        let wght = r.f32()?;
        fonts.push(ResolvedFont {
            face,
            family,
            weight,
            italic: flags & FONT_ITALIC != 0,
            wght: (flags & FONT_WGHT != 0).then_some(wght),
            synthetic_bold: flags & FONT_SYNTH_BOLD != 0,
            synthetic_italic: flags & FONT_SYNTH_ITALIC != 0,
        });
    }

    let n = r.count(MAX_COUNT, 8)?;
    let mut images = Vec::with_capacity(n);
    for _ in 0..n {
        let mime = s(&mut r)?;
        let len = r.count(u32::MAX, 1)?;
        images.push(Image {
            mime,
            data: r.take(len)?.to_vec(),
        });
    }

    let n = r.count(MAX_COUNT, 1)?;
    let mut items = Vec::with_capacity(n);
    for _ in 0..n {
        let item = match r.u8()? {
            op::FILL_RECT => Item::FillRect {
                rect: r.rect()?,
                color: Rgba(r.u32()?),
            },
            op::STROKE_RECT => {
                let (rect, color) = (r.rect()?, Rgba(r.u32()?));
                Item::StrokeRect {
                    rect,
                    stroke: r.stroke()?,
                    color,
                }
            }
            op::FILL_PATH => {
                let (color, rule) = (Rgba(r.u32()?), r.rule()?);
                Item::FillPath {
                    path: r.path()?,
                    rule,
                    color,
                }
            }
            op::STROKE_PATH => {
                let (color, stroke) = (Rgba(r.u32()?), r.stroke()?);
                Item::StrokePath {
                    path: r.path()?,
                    stroke,
                    color,
                }
            }
            op::GLYPHS => {
                let (font, size, color) = (FontId(r.u32()?), r.f32()?, Rgba(r.u32()?));
                let (x, y, letter_spacing) = (r.f32()?, r.f32()?, r.f32()?);
                let text = s(&mut r)?;
                let n = r.count(MAX_RUN, 10)?;
                let mut glyphs = Vec::with_capacity(n);
                for _ in 0..n {
                    glyphs.push(RunGlyph {
                        id: r.u16()?,
                        x: r.f32()?,
                        y: r.f32()?,
                    });
                }
                Item::Glyphs(GlyphRun {
                    font,
                    size,
                    color,
                    x,
                    y,
                    letter_spacing,
                    text,
                    glyphs,
                })
            }
            op::IMAGE => {
                let (image, dest) = (ImageId(r.u32()?), r.rect()?);
                let crop = match r.u8()? {
                    0 => None,
                    1 => Some(r.rect()?),
                    v => return Err(r.err(format_args!("bad crop flag {v}"))),
                };
                Item::Image { image, dest, crop }
            }
            op::PUSH_CLIP_RECT => Item::PushClip(Clip::Rect(r.rect()?)),
            op::PUSH_CLIP_PATH => {
                let rule = r.rule()?;
                Item::PushClip(Clip::Path(r.path()?, rule))
            }
            op::PUSH_TRANSFORM => Item::PushTransform(Affine {
                a: r.f32()?,
                b: r.f32()?,
                c: r.f32()?,
                d: r.f32()?,
                e: r.f32()?,
                f: r.f32()?,
            }),
            op::PUSH_OPACITY => Item::PushOpacity(r.f32()?),
            op::POP => Item::Pop,
            op::SHADOW if version >= VERSION => {
                let color = Rgba(r.u32()?);
                let rule = r.rule()?;
                let (dx, dy, blur) = (r.f32()?, r.f32()?, r.f32()?);
                Item::Shadow {
                    path: r.path()?,
                    rule,
                    dx,
                    dy,
                    blur,
                    color,
                }
            }
            v => return Err(r.err(format_args!("unknown opcode {v}"))),
        };
        items.push(item);
    }
    let mut regions = Vec::new();
    if version >= 2 {
        let n = r.count(MAX_COUNT, 21)?;
        regions.reserve(n);
        for _ in 0..n {
            let rect = r.rect()?;
            let location = match r.u8()? {
                0 => Location::Cells {
                    sheet: s(&mut r)?,
                    range: s(&mut r)?,
                },
                1 => Location::Page { index: r.u32()? },
                2 => Location::TextSpan {
                    paragraph: r.u32()?,
                    start: r.u32()?,
                    end: r.u32()?,
                },
                3 => {
                    let index = r.u32()?;
                    let shape = match r.u8()? {
                        0 => None,
                        1 => Some(s(&mut r)?),
                        v => return Err(r.err(format_args!("bad shape flag {v}"))),
                    };
                    Location::Slide { index, shape }
                }
                v => return Err(r.err(format_args!("unknown location kind {v}"))),
            };
            regions.push(HitRegion { rect, location });
        }
    }
    if r.at != bytes.len() {
        return Err(DisplayError::Malformed(format!(
            "{} trailing bytes",
            bytes.len() - r.at
        )));
    }
    let list = DisplayList {
        width,
        height,
        fonts,
        images,
        items,
        regions,
        ..DisplayList::default()
    };
    list.validate()?;
    Ok(list)
}
