//! The content stream of one page: walks the display list, tracks clip, transform and opacity
//! frames, and writes glyph runs (text or outlines) with their copy-out mapping.

use super::*;

enum Frame {
    /// A clip or transform: `Q` restores it (and the transform in force before).
    State(Affine),
    /// An opacity group: the stream it interrupts, its opacity and the transform at its start.
    Group(Out, f32, Affine),
}

/// Writes the content stream of one page.
pub(super) struct PagePainter<'r, 'a> {
    res: &'r mut Resources<'a>,
    list: &'a DisplayList,
    out: Out,
    stack: Vec<Frame>,
    transform: Affine,
    width: f32,
    height: f32,
}

impl<'r, 'a> PagePainter<'r, 'a> {
    pub(super) fn run(res: &'r mut Resources<'a>, list: &'a DisplayList) -> Vec<u8> {
        let (width, height) = page_size(list);
        let mut p = PagePainter {
            res,
            list,
            out: Out::new(true),
            stack: Vec::new(),
            transform: Affine::IDENTITY,
            width,
            height,
        };
        nums(&mut p.out.buf, &[1.0, 0.0, 0.0, -1.0, 0.0, height], "cm");
        for item in &list.items {
            p.item(item);
        }
        while !p.stack.is_empty() {
            p.pop();
        }
        p.out.buf
    }

    fn item(&mut self, item: &'a Item) {
        match item {
            Item::FillRect { rect, color } => {
                if rect.w > 0.0 && rect.h > 0.0 {
                    self.out.fill(self.res, *color);
                    nums(&mut self.out.buf, &[rect.x, rect.y, rect.w, rect.h], "re f");
                }
            }
            Item::StrokeRect {
                rect,
                stroke,
                color,
            } => {
                self.out.stroke(self.res, *color, LineState::of(stroke));
                nums(&mut self.out.buf, &[rect.x, rect.y, rect.w, rect.h], "re S");
            }
            Item::FillPath { path, rule, color } => {
                let mut buf = Vec::new();
                if write_path(&mut buf, path) {
                    self.out.fill(self.res, *color);
                    self.out.buf.extend_from_slice(&buf);
                    self.out
                        .buf
                        .extend_from_slice(if *rule == FillRule::EvenOdd {
                            b"f*\n"
                        } else {
                            b"f\n"
                        });
                }
            }
            Item::StrokePath {
                path,
                stroke,
                color,
            } => {
                let mut buf = Vec::new();
                if write_path(&mut buf, path) {
                    self.out.stroke(self.res, *color, LineState::of(stroke));
                    self.out.buf.extend_from_slice(&buf);
                    self.out.buf.extend_from_slice(b"S\n");
                }
            }
            Item::Glyphs(run) => self.glyphs(run),
            Item::Image { image, dest, crop } => self.image(image.0, *dest, *crop),
            Item::PushClip(clip) => {
                self.out.save();
                let b = &mut self.out.buf;
                match clip {
                    Clip::Rect(r) => nums(b, &[r.x, r.y, r.w, r.h], "re W n"),
                    Clip::Path(p, rule) => {
                        // A clip with no area hides everything, as in the raster.
                        if !write_path(b, p) {
                            b.extend_from_slice(b"0 0 0 0 re\n");
                        }
                        b.extend_from_slice(if *rule == FillRule::EvenOdd {
                            b"W* n\n"
                        } else {
                            b"W n\n"
                        });
                    }
                }
                self.stack.push(Frame::State(self.transform));
            }
            Item::PushTransform(a) => {
                self.out.save();
                nums(&mut self.out.buf, &[a.a, a.b, a.c, a.d, a.e, a.f], "cm");
                self.stack.push(Frame::State(self.transform));
                self.transform = self.transform.then_after(*a);
            }
            Item::PushOpacity(a) => {
                let outer = std::mem::replace(&mut self.out, Out::new(false));
                self.stack.push(Frame::Group(outer, *a, self.transform));
            }
            Item::Pop => self.pop(),
            Item::Shadow {
                path,
                rule,
                dx,
                dy,
                blur,
                color,
            } => self.shadow(path, *rule, (*dx, *dy), *blur, *color),
        }
    }

    /// A soft shadow as a few stacked translucent copies, each one a fill plus a round stroke
    /// a little narrower than the last, so the edge fades over about `blur`.
    fn shadow(&mut self, path: &Path, rule: FillRule, d: (f32, f32), blur: f32, color: Rgba) {
        const STEPS: usize = 4;
        let mut buf = Vec::new();
        if !write_path(&mut buf, path) || color.a() == 0 {
            return;
        }
        self.out.save();
        nums(&mut self.out.buf, &[1.0, 0.0, 0.0, 1.0, d.0, d.1], "cm");
        let even = rule == FillRule::EvenOdd;
        if blur <= 0.0 {
            self.out.fill(self.res, color);
            self.out.buf.extend_from_slice(&buf);
            self.out
                .buf
                .extend_from_slice(if even { b"f*\n" } else { b"f\n" });
        } else {
            let a = color.a() as f32 / 255.0;
            let per = 1.0 - (1.0 - a).powf(1.0 / STEPS as f32);
            let c = Rgba((color.0 & !0xFF) | ((per * 255.0).round().clamp(1.0, 255.0) as u32));
            for i in 0..STEPS {
                let width = blur * (STEPS - i) as f32 / STEPS as f32;
                let line = LineState {
                    width,
                    cap: LineCap::Round,
                    join: LineJoin::Round,
                    miter: 1.0,
                    dash: Vec::new(),
                    offset: 0.0,
                };
                self.out.fill(self.res, c);
                self.out.stroke(self.res, c, line);
                self.out.buf.extend_from_slice(&buf);
                self.out
                    .buf
                    .extend_from_slice(if even { b"B*\n" } else { b"B\n" });
            }
        }
        self.out.restore();
    }

    fn pop(&mut self) {
        match self.stack.pop() {
            Some(Frame::State(prev)) => {
                self.out.restore();
                self.transform = prev;
            }
            Some(Frame::Group(outer, opacity, t)) => {
                let inner = std::mem::replace(&mut self.out, outer);
                if inner.buf.is_empty() || opacity <= 0.0 {
                    return;
                }
                let Some(bbox) = self.group_bbox(t) else {
                    return;
                };
                let n = self.res.forms.len();
                self.res.forms.push(Form {
                    content: inner.buf,
                    bbox,
                });
                let g = self.res.gstate(alpha_key(opacity));
                let _ = writeln!(self.out.buf, "q\n/GS{g} gs\n/Fm{n} Do\nQ");
            }
            None => {}
        }
    }

    /// The page box in the coordinates of a group started under transform `t`; `None` when
    /// `t` is singular (nothing in the group can show).
    fn group_bbox(&self, t: Affine) -> Option<[f32; 4]> {
        let det = t.a as f64 * t.d as f64 - t.b as f64 * t.c as f64;
        if det.abs() < 1e-12 {
            return None;
        }
        let inv = |x: f32, y: f32| {
            let (x, y) = ((x - t.e) as f64, (y - t.f) as f64);
            (
                ((t.d as f64 * x - t.c as f64 * y) / det) as f32,
                ((-t.b as f64 * x + t.a as f64 * y) / det) as f32,
            )
        };
        let pts = [
            inv(0.0, 0.0),
            inv(self.width, 0.0),
            inv(0.0, self.height),
            inv(self.width, self.height),
        ];
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for (x, y) in pts {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
        [x0, y0, x1, y1]
            .iter()
            .all(|v| v.is_finite())
            .then_some([x0, y0, x1, y1])
    }

    fn image(&mut self, id: u32, dest: Rect, crop: Option<Rect>) {
        if !(dest.w > 0.0 && dest.h > 0.0) {
            return;
        }
        let Some(n) = self.res.image(self.list, id) else {
            return;
        };
        let c = crop.unwrap_or(Rect::new(0.0, 0.0, 1.0, 1.0));
        if c.w <= 0.0 || c.h <= 0.0 {
            return;
        }
        let (w, h) = (dest.w / c.w, dest.h / c.h);
        let (x0, y0) = (dest.x - c.x * w, dest.y - c.y * h);
        self.out.alpha(self.res, 10_000);
        let b = &mut self.out.buf;
        b.extend_from_slice(b"q\n");
        if crop.is_some() {
            nums(b, &[dest.x, dest.y, dest.w, dest.h], "re W n");
        }
        // The image's unit square, top row first, onto the uncropped image rectangle.
        nums(b, &[w, 0.0, 0.0, -h, x0, y0 + h], "cm");
        let _ = writeln!(b, "/Im{n} Do\nQ");
    }

    fn glyphs(&mut self, run: &GlyphRun) {
        if run.glyphs.is_empty() || run.size <= 0.0 {
            return;
        }
        let Some(font) = self.list.fonts.get(run.font.0 as usize) else {
            return;
        };
        self.res.note_missing(run, font.face);
        let Some(fi) = self.res.font(font.face, font.wght) else {
            return;
        };
        let slant = if font.synthetic_italic {
            SYNTHETIC_SLANT
        } else {
            0.0
        };
        let bold = font.synthetic_bold;
        self.out.fill(self.res, run.color);
        if bold {
            let line = LineState::of(&Stroke {
                miter_limit: 4.0,
                ..Stroke::new(SYNTHETIC_BOLD * run.size)
            });
            self.out.stroke(self.res, run.color, line);
        }
        let f = &mut self.res.fonts[fi];
        let mut b = std::mem::take(&mut self.out.buf);
        match &f.kind {
            Kind::Embedded { .. } => {
                let glyphs: Vec<_> = run.glyphs.iter().filter(|g| g.id < f.num_glyphs).collect();
                if glyphs.is_empty() {
                    self.out.buf = b;
                    return;
                }
                let gids: Vec<u16> = glyphs.iter().map(|g| g.id).collect();
                let (strings, complete) = align(&run.text, &gids, |g| f.chars_of(g).to_vec());
                // Each CID copies as its own string, so the ToUnicode map gives the strings'
                // concatenation. When that is not exactly the run's text (characters no glyph
                // accounts for, a glyph with no text), a span with `/ActualText` holds the text.
                let actual = !complete || copy_out(&strings, &run.text) != CopyOut::Exact;
                if actual {
                    actual_text(&mut b, &run.text);
                }
                // Mark glyphs whose characters went to their base glyph (`Some("")`) copy as
                // nothing: they are drawn as outlines after the text, so no extractor sees a
                // character (or a gap) for them. Every other glyph is text.
                let is_mark: Vec<bool> = strings.iter().map(|s| s.as_deref() == Some("")).collect();
                let marks: Vec<usize> = (0..glyphs.len()).filter(|i| is_mark[*i]).collect();
                let kept = glyphs;
                let glyphs: Vec<_> = kept
                    .iter()
                    .zip(&is_mark)
                    .filter(|(_, m)| !**m)
                    .map(|(g, _)| *g)
                    .collect();
                let cids: Vec<u16> = gids
                    .iter()
                    .zip(&strings)
                    .filter(|(_, s)| s.as_deref() != Some(""))
                    .map(|(g, s)| f.cid(*g, s.as_deref()))
                    .collect();
                let mark_paths: Vec<(usize, Vec<u8>)> = f
                    .embedded_face()
                    .map(|face| {
                        marks
                            .iter()
                            .filter_map(|&i| {
                                let mut path = Vec::new();
                                outline(&face, gids[i], &mut path).then_some((i, path))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let _ = write!(b, "BT\n/F{} ", f.n);
                write_num(&mut b, run.size);
                let _ = writeln!(b, " Tf\n{} Tr", if bold { 2 } else { 0 });
                let k = run.size / 1000.0;
                let (mut pen, mut seg_x) = (0.0f32, 0.0f32);
                for (i, (g, cid)) in glyphs.iter().zip(&cids).enumerate() {
                    if i == 0 || g.y != glyphs[i - 1].y {
                        if i > 0 {
                            b.extend_from_slice(b"] TJ\n");
                        }
                        nums(
                            &mut b,
                            &[1.0, 0.0, slant, -1.0, run.x + g.x, run.y + g.y],
                            "Tm",
                        );
                        b.push(b'[');
                        pen = 0.0;
                        seg_x = g.x;
                    } else {
                        let adj = ((pen - (g.x - seg_x)) / k * 1000.0).round() / 1000.0;
                        if adj != 0.0 {
                            b.push(b' ');
                            write_num(&mut b, adj);
                            b.push(b' ');
                            pen -= adj * k;
                        }
                    }
                    let _ = write!(b, "<{cid:04X}>");
                    pen += f.widths[*cid as usize] * k;
                }
                if !glyphs.is_empty() {
                    b.extend_from_slice(b"] TJ\n");
                }
                b.extend_from_slice(b"ET\n");
                let k = run.size / f.upem;
                for (i, path) in &mark_paths {
                    let g = kept[*i];
                    glyph_path(
                        &mut b,
                        path,
                        k,
                        slant,
                        (run.x + g.x, run.y + g.y),
                        bold.then_some(SYNTHETIC_BOLD * run.size),
                    );
                }
                if actual {
                    b.extend_from_slice(b"EMC\n");
                }
            }
            Kind::Outlines(face) => {
                actual_text(&mut b, &run.text);
                let k = run.size / f.upem;
                for g in &run.glyphs {
                    let mut path = Vec::new();
                    if outline(face, g.id, &mut path) {
                        glyph_path(
                            &mut b,
                            &path,
                            k,
                            slant,
                            (run.x + g.x, run.y + g.y),
                            bold.then_some(SYNTHETIC_BOLD * run.size),
                        );
                    }
                }
                b.extend_from_slice(b"EMC\n");
            }
        }
        self.out.buf = b;
    }
}

/// Fills a glyph outline (`path` in font units, y up) scaled by `k`, slanted, at `at`, as the
/// raster does; with `bold`, also strokes it that wide (points).
fn glyph_path(b: &mut Vec<u8>, path: &[u8], k: f32, slant: f32, at: (f32, f32), bold: Option<f32>) {
    b.extend_from_slice(b"q\n");
    nums(b, &[k, 0.0, slant * k, -k, at.0, at.1], "cm");
    if let Some(w) = bold {
        nums(b, &[w / k], "w");
    }
    b.extend_from_slice(path);
    b.extend_from_slice(if bold.is_some() { b"B\nQ\n" } else { b"f\nQ\n" });
}

/// What copying glyphs whose CIDs map to `strings` gives, compared with `text`.
fn copy_out(strings: &[Option<String>], text: &str) -> CopyOut {
    let mut out = String::new();
    for s in strings {
        match s {
            Some(s) => out.push_str(s),
            None => return CopyOut::Wrong,
        }
    }
    if out == text {
        CopyOut::Exact
    } else if out.nfc().eq(text.nfc()) {
        CopyOut::Equivalent
    } else {
        CopyOut::Wrong
    }
}

/// Opens a marked-content span whose `/ActualText` is `text` (closed by `EMC`).
fn actual_text(b: &mut Vec<u8>, text: &str) {
    b.extend_from_slice(b"/Span <</ActualText <FEFF");
    for u in text.encode_utf16() {
        let _ = write!(b, "{u:04X}");
    }
    b.extend_from_slice(b">>> BDC\n");
}
