//! [`DisplayListBuilder`]: ergonomic construction, resource deduplication, and the adapter
//! from text layout output to items.

use std::collections::HashMap;

use sha2::{Digest, Sha256};

use super::model::{
    Affine, Anchor, Clip, DisplayList, FillRule, FontId, GlyphRun, HitRegion, Image, ImageBytes,
    ImageId, Item, Link, LinkTarget, OutlineEntry, Path, Rect, RunGlyph, Stroke,
};
use crate::color::Rgba;
use crate::location::Location;
use crate::text::{DecorationKind, GlyphSpan, LaidParagraph, ResolvedFont, SpanKind};

/// Builds a [`DisplayList`].
///
/// Fonts and images are added to the resource tables once: [`DisplayListBuilder::font`]
/// returns the same id for an equal font, [`DisplayListBuilder::image`] the same id for equal
/// bytes and media type. [`DisplayListBuilder::finish`] closes any state left open, so the
/// result always passes [`DisplayList::validate`] when every number given was finite.
#[derive(Debug, Default)]
pub struct DisplayListBuilder {
    list: DisplayList,
    font_ids: HashMap<FontKey, FontId>,
    image_ids: HashMap<(String, [u8; 32]), ImageId>,
    depth: usize,
}

#[derive(Debug, PartialEq, Eq, Hash)]
struct FontKey {
    face: u32,
    family: String,
    weight: u16,
    italic: bool,
    wght: Option<u32>,
    synthetic_bold: bool,
    synthetic_italic: bool,
}

impl FontKey {
    fn of(f: &ResolvedFont) -> FontKey {
        FontKey {
            face: f.face.0,
            family: f.family.clone(),
            weight: f.weight,
            italic: f.italic,
            wght: f.wght.map(f32::to_bits),
            synthetic_bold: f.synthetic_bold,
            synthetic_italic: f.synthetic_italic,
        }
    }
}

impl DisplayListBuilder {
    /// A builder for a page `width` × `height` points.
    pub fn new(width: f32, height: f32) -> DisplayListBuilder {
        DisplayListBuilder {
            list: DisplayList {
                width,
                height,
                ..DisplayList::default()
            },
            ..Default::default()
        }
    }

    /// Changes the page size (for content whose size is known only after it is read).
    pub fn set_size(&mut self, width: f32, height: f32) -> &mut Self {
        self.list.width = width;
        self.list.height = height;
        self
    }

    /// Draws all of `other` (its items, fonts and images) scaled into `dest`, clipped to it.
    /// Hit regions, links and anchors of `other` are not carried over.
    pub fn draw_list(&mut self, other: &DisplayList, dest: Rect) -> &mut Self {
        if !(other.width > 0.0 && other.height > 0.0 && dest.w > 0.0 && dest.h > 0.0) {
            return self;
        }
        let fonts: Vec<FontId> = other.fonts.iter().map(|f| self.font(f)).collect();
        let images: Vec<ImageId> = other.images.iter().map(|i| self.shared_image(i)).collect();
        self.push_clip_rect(dest);
        self.push_transform(Affine {
            a: dest.w / other.width,
            b: 0.0,
            c: 0.0,
            d: dest.h / other.height,
            e: dest.x,
            f: dest.y,
        });
        let base = self.depth;
        for item in &other.items {
            let mut item = item.clone();
            match &mut item {
                Item::Pop if self.depth <= base => continue,
                Item::Glyphs(run) => match fonts.get(run.font.0 as usize) {
                    Some(id) => run.font = *id,
                    None => continue,
                },
                Item::Image { image, .. } => match images.get(image.0 as usize) {
                    Some(id) => *image = *id,
                    None => continue,
                },
                _ => {}
            }
            self.push_item(item);
        }
        // Pushes `other` left open are closed with the two above.
        while self.depth > base {
            self.pop();
        }
        self.pop();
        self.pop();
        self
    }

    /// The finished list. States still open are popped.
    pub fn finish(mut self) -> DisplayList {
        for _ in 0..self.depth {
            self.list.items.push(Item::Pop);
        }
        self.list
    }

    /// The items added so far.
    pub fn items(&self) -> &[Item] {
        &self.list.items
    }

    /// How many states are open (pushes not yet popped).
    pub fn depth(&self) -> usize {
        self.depth
    }

    /// Appends an item as is (a push or pop also updates [`DisplayListBuilder::depth`]; a pop
    /// with nothing open is ignored).
    pub fn push_item(&mut self, item: Item) -> &mut Self {
        match item {
            Item::PushClip(_) | Item::PushTransform(_) | Item::PushOpacity(_) => self.depth += 1,
            Item::Pop if self.depth == 0 => return self,
            Item::Pop => self.depth -= 1,
            _ => {}
        }
        self.list.items.push(item);
        self
    }

    /// The id of `font` in the font table, adding it if new.
    pub fn font(&mut self, font: &ResolvedFont) -> FontId {
        let key = FontKey::of(font);
        if let Some(&id) = self.font_ids.get(&key) {
            return id;
        }
        let id = FontId(self.list.fonts.len() as u32);
        self.list.fonts.push(font.clone());
        self.font_ids.insert(key, id);
        id
    }

    /// The id of an image in the image table, adding it if these bytes with this media type
    /// are new.
    pub fn image(&mut self, mime: &str, data: &[u8]) -> ImageId {
        self.add_image(mime, data, || data.into())
    }

    /// [`DisplayListBuilder::image`] for a picture that other lists draw too: the bytes are
    /// shared with `image`, not copied.
    pub fn shared_image(&mut self, image: &Image) -> ImageId {
        self.add_image(&image.mime, &image.data, || image.data.clone())
    }

    fn add_image(&mut self, mime: &str, data: &[u8], own: impl FnOnce() -> ImageBytes) -> ImageId {
        let key = (mime.to_string(), Sha256::digest(data).into());
        if let Some(&id) = self.image_ids.get(&key) {
            return id;
        }
        let id = ImageId(self.list.images.len() as u32);
        self.list.images.push(Image {
            mime: mime.to_string(),
            data: own(),
        });
        self.image_ids.insert(key, id);
        id
    }

    /// The digest and the size of every picture.
    pub(crate) fn pictures(&self) -> impl Iterator<Item = ([u8; 32], usize)> + '_ {
        let size = |id: &ImageId| {
            self.list
                .images
                .get(id.0 as usize)
                .map_or(0, |i| i.data.len())
        };
        self.image_ids
            .iter()
            .map(move |(key, id)| (key.1, size(id)))
    }

    /// Fills a rectangle.
    pub fn fill_rect(&mut self, rect: Rect, color: Rgba) -> &mut Self {
        self.push_item(Item::FillRect { rect, color })
    }

    /// Strokes a rectangle's outline.
    pub fn stroke_rect(&mut self, rect: Rect, stroke: Stroke, color: Rgba) -> &mut Self {
        self.push_item(Item::StrokeRect {
            rect,
            stroke,
            color,
        })
    }

    /// Fills a path.
    pub fn fill_path(&mut self, path: Path, rule: FillRule, color: Rgba) -> &mut Self {
        self.push_item(Item::FillPath { path, rule, color })
    }

    /// Draws a soft shadow of a filled path (see [`Item::Shadow`]).
    pub fn shadow(
        &mut self,
        path: Path,
        rule: FillRule,
        offset: (f32, f32),
        blur: f32,
        color: Rgba,
    ) -> &mut Self {
        self.push_item(Item::Shadow {
            path,
            rule,
            dx: offset.0,
            dy: offset.1,
            blur: blur.max(0.0),
            color,
        })
    }

    /// Strokes a path.
    pub fn stroke_path(&mut self, path: Path, stroke: Stroke, color: Rgba) -> &mut Self {
        self.push_item(Item::StrokePath {
            path,
            stroke,
            color,
        })
    }

    /// Draws a glyph run.
    pub fn glyph_run(&mut self, run: GlyphRun) -> &mut Self {
        self.push_item(Item::Glyphs(run))
    }

    /// Draws an image (from [`DisplayListBuilder::image`]) into `dest`, optionally only the
    /// `crop` part of it (fractions of its size).
    pub fn draw_image(&mut self, image: ImageId, dest: Rect, crop: Option<Rect>) -> &mut Self {
        self.push_item(Item::Image { image, dest, crop })
    }

    /// Clips to a rectangle until the matching [`DisplayListBuilder::pop`].
    pub fn push_clip_rect(&mut self, rect: Rect) -> &mut Self {
        self.push_item(Item::PushClip(Clip::Rect(rect)))
    }

    /// Clips to a path until the matching [`DisplayListBuilder::pop`].
    pub fn push_clip_path(&mut self, path: Path, rule: FillRule) -> &mut Self {
        self.push_item(Item::PushClip(Clip::Path(path, rule)))
    }

    /// Applies a transform until the matching [`DisplayListBuilder::pop`].
    pub fn push_transform(&mut self, t: Affine) -> &mut Self {
        self.push_item(Item::PushTransform(t))
    }

    /// Starts an opacity group (clamped to `0..=1`) until the matching
    /// [`DisplayListBuilder::pop`].
    pub fn push_opacity(&mut self, opacity: f32) -> &mut Self {
        let a = if opacity.is_nan() {
            1.0
        } else {
            opacity.clamp(0.0, 1.0)
        };
        self.push_item(Item::PushOpacity(a))
    }

    /// Tags the page rectangle `rect` (page points, not affected by transforms or clips) with
    /// the place of the document it shows, for [`DisplayList::hit`]. Draws nothing; later
    /// regions lie on top of earlier ones.
    pub fn region(&mut self, rect: Rect, location: Location) -> &mut Self {
        self.list.regions.push(HitRegion { rect, location });
        self
    }

    /// Makes the page rectangle `rect` (page points, like [`Self::region`]) a link to
    /// `target`. A rectangle that continues the previous link to the same target on the same
    /// line (same top and height, touching or overlapping) extends it instead.
    pub fn link(&mut self, rect: Rect, target: LinkTarget) -> &mut Self {
        if !(rect.w > 0.0 && rect.h > 0.0) {
            return self;
        }
        if let Some(last) = self.list.links.last_mut() {
            let same_line =
                (last.rect.y - rect.y).abs() < 0.01 && (last.rect.h - rect.h).abs() < 0.01;
            if last.target == target
                && same_line
                && rect.x <= last.rect.right() + 0.5
                && rect.right() >= last.rect.x - 0.5
            {
                let x0 = last.rect.x.min(rect.x);
                let x1 = last.rect.right().max(rect.right());
                last.rect = Rect::new(x0, last.rect.y, x1 - x0, last.rect.h);
                return self;
            }
        }
        self.list.links.push(Link { rect, target });
        self
    }

    /// Names a place of this page (`y` page points) that internal links jump to.
    pub fn anchor(&mut self, name: impl Into<String>, y: f32) -> &mut Self {
        self.list.anchors.push(Anchor {
            name: name.into(),
            y,
        });
        self
    }

    /// Adds a document outline entry at `y` (page points) of this page.
    pub fn outline(&mut self, level: u32, title: impl Into<String>, y: f32) -> &mut Self {
        self.list.outline.push(OutlineEntry {
            level: level.max(1),
            title: title.into(),
            y,
        });
        self
    }

    /// Ends the most recent push (ignored when nothing is open).
    pub fn pop(&mut self) -> &mut Self {
        self.push_item(Item::Pop)
    }

    /// Runs `f` inside a push, then pops: `b.with(Item::PushOpacity(0.5), |b| { ... })`.
    pub fn with(&mut self, push: Item, f: impl FnOnce(&mut Self)) -> &mut Self {
        let before = self.depth;
        self.push_item(push);
        f(self);
        while self.depth > before {
            self.pop();
        }
        self
    }

    /// Emits a laid-out paragraph whose layout box has its top-left corner at `(x, y)`;
    /// returns the paragraph's height.
    ///
    /// Per line, in the order [`crate::text::render_png`] has always drawn them: every
    /// highlight as a filled rectangle, then each span's glyph run followed by its underline
    /// and strike-through rectangles. Tab spans draw only their decorations; leader spans
    /// draw their leader glyphs.
    pub fn paragraph(&mut self, laid: &LaidParagraph, x: f32, y: f32) -> f32 {
        for line in &laid.lines {
            let base = y + line.baseline;
            for sp in &line.spans {
                for d in sp
                    .decorations
                    .iter()
                    .filter(|d| d.kind == DecorationKind::Highlight)
                {
                    self.fill_rect(
                        Rect::new(x + d.x0, base + d.y, d.x1 - d.x0, d.thickness),
                        d.color,
                    );
                }
            }
            for sp in &line.spans {
                if sp.kind != SpanKind::Tab && !sp.glyphs.is_empty() {
                    let run = self.span_run(sp, x, base);
                    self.glyph_run(run);
                }
                for d in sp
                    .decorations
                    .iter()
                    .filter(|d| d.kind != DecorationKind::Highlight)
                {
                    self.fill_rect(
                        Rect::new(x + d.x0, base + d.y, d.x1 - d.x0, d.thickness),
                        d.color,
                    );
                }
            }
        }
        laid.height
    }

    /// Emits paragraphs stacked top to bottom from `(x, y)`; returns their total height.
    pub fn paragraphs(&mut self, laid: &[LaidParagraph], x: f32, y: f32) -> f32 {
        let mut h = 0.0;
        for p in laid {
            h += self.paragraph(p, x, y + h);
        }
        h
    }

    /// The glyph run of one span whose line baseline is at `base` and box left edge at `x`.
    pub fn span_run(&mut self, sp: &GlyphSpan, x: f32, base: f32) -> GlyphRun {
        GlyphRun {
            font: self.font(&sp.font),
            size: sp.size,
            color: sp.color,
            x: x + sp.x,
            y: base + sp.baseline_shift,
            letter_spacing: sp.letter_spacing,
            text: sp.text.clone(),
            glyphs: sp
                .glyphs
                .iter()
                .map(|g| RunGlyph {
                    id: g.id,
                    x: g.x,
                    y: g.y_offset,
                })
                .collect(),
        }
    }
}
