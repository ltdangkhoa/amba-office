//! Text bodies (`p:txBody`, `a:txBody`): paragraphs and runs styled through the inherited
//! list levels, laid out with the crate's text engine inside the shape's insets, anchored top,
//! middle or bottom, and fitted by `a:normAutofit`.
//!
//! * Runs: size, bold, italic, underline, strike-through, colour, highlight, font (theme
//!   fonts `+mj-lt`, `+mn-lt`, … resolved), character spacing, superscript and subscript,
//!   all caps; `a:br` breaks the line; `a:fld` shows its cached text (`slidenum` shows the slide
//!   number).
//! * Paragraphs: alignment, left margin and first-line indent, line spacing (percentage or
//!   exact points), space before and after (the first paragraph's space before is ignored, as
//!   PowerPoint does), bullets (characters, symbol-font characters mapped to Unicode, and
//!   auto-numbering with restarts per level).
//! * Autofit: `fontScale` and `lnSpcReduction` stored in the file; when the file has
//!   `normAutofit` without them and the text overflows, the text is shrunk (line spacing first,
//!   then the font scale in steps of 10 %) until it fits.

use std::sync::Arc;

use unicode_normalization::UnicodeNormalization;

use crate::verifier::xml::El;

use super::lines::LocalParagraph;
use super::style::{
    autonum_label, Anchor, Autofit, BodyProps, Bullet, Levels, Overflow, ParaProps, RunProps,
    Spacing,
};
use super::theme::Colors;
use super::{SlideTextLook, SlideTextRun};
use crate::color::Rgba;
use crate::display::{css_font, Affine, DisplayListBuilder, Rect};
use crate::docx_layout::TextOffsets;
use crate::text::{
    layout_paragraph, Baseline, FontLibrary, LaidParagraph, LineSpacing, Paragraph, ParagraphProps,
    Run, RunStyle, SpanKind, TextError,
};

/// Width given to unwrapped text (`wrap="none"`) before it is measured.
const NO_WRAP: f32 = 100_000.0;

/// What the text engine needs besides the body itself.
pub(crate) struct TextCtx<'a, 'c> {
    pub fonts: &'a FontLibrary,
    pub colors: &'a Colors<'c>,
    /// 1-based slide number, for `slidenum` fields.
    pub slide_number: u32,
    /// Keep the paragraphs for the text lines of an editor.
    pub lines: bool,
}

/// One laid-out line, in the coordinates the text was drawn in.
#[derive(Clone, Debug)]
pub(crate) struct LocalLine {
    /// Index of the paragraph in the body.
    pub paragraph: usize,
    /// First character of the line in the paragraph's text (Unicode scalar values, bullet
    /// excluded).
    pub start: u32,
    /// In the letters of the file.
    pub text: String,
    pub rect: Rect,
    /// Character offsets in the paragraph's text with their caret x.
    pub carets: Vec<(u32, f32)>,
    /// The looks of its characters.
    pub runs: Vec<SlideTextRun>,
}

impl LocalLine {
    pub fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }
}

/// A laid-out text body.
#[derive(Clone, Debug, Default)]
pub(crate) struct LaidText {
    pub lines: Vec<LocalLine>,
    /// Every paragraph's text (bullets excluded).
    pub paragraphs: Vec<String>,
    /// The transform the lines are in, relative to the caller's (vertical text).
    pub transform: Option<Affine>,
    /// Hyperlinked text: the rectangle of each linked span in the coordinates the lines are
    /// in, and its relationship id (resolved by the slide walker, which knows the part).
    pub links: Vec<(Rect, String)>,
    /// The paragraphs as laid out, when [`TextCtx::lines`] asks for them.
    pub bodies: Vec<LocalParagraph>,
    /// What cuts the text off, in the same coordinates.
    pub clip: Option<Rect>,
}

/// A paragraph ready for layout, with the byte length of its bullet label.
struct Prepared {
    para: Paragraph,
    label_bytes: usize,
    /// The largest font size in the paragraph, points (for percentage spacing).
    size: f32,
    line: Option<Spacing>,
    before: Option<Spacing>,
    after: Option<Spacing>,
    /// The hyperlink relationship id (`a:hlinkClick`) of each run of `para`, by run index.
    links: Vec<Option<String>>,
    /// Which runs are drawn in capitals, by run index.
    capitals: Vec<bool>,
    /// The text without the bullet, in the letters of the file.
    own: String,
    /// The offsets in `own` of the characters as they are drawn.
    offsets: TextOffsets,
}

/// The relationship id of an `a:hlinkClick` child of `el`, if it has a link.
pub(crate) fn hlink_rid(el: &El) -> Option<String> {
    el.child("hlinkClick")?
        .attrs
        .iter()
        .find(|(k, _)| k.ends_with(":id"))
        .map(|(_, v)| v.clone())
        .filter(|v| !v.is_empty())
}

/// Whether text is drawn in capitals, whatever letters the file has.
fn is_capitals(rp: &RunProps) -> bool {
    rp.caps.as_deref() == Some("all")
}

fn symbol_bullet(c: char, font: Option<&str>) -> char {
    let symbol = font.is_some_and(|f| {
        let f = f.to_ascii_lowercase();
        f.contains("wingdings") || f.contains("symbol") || f.contains("webdings")
    });
    let code = c as u32;
    let code = if symbol && code < 0x100 {
        code | 0xF000
    } else {
        code
    };
    match code {
        0xF0B7 | 0x00B7 => '•',
        0xF0A7 | 0xF06E => '▪',
        0xF0A8 | 0xF071 | 0xF06F => '□',
        0xF0D8 => '➢',
        0xF076 => '❖',
        0xF0FC => '✓',
        0xF0E0 => '→',
        0xF02D => '-',
        0xF000..=0xF0FF => '•',
        _ => c,
    }
}

impl<'a, 'c> TextCtx<'a, 'c> {
    fn family(&self, rp: &RunProps, text: &str) -> String {
        let theme = self.colors.theme;
        let wide = text.chars().any(|c| {
            ('\u{3000}'..='\u{9FFF}').contains(&c) || ('\u{AC00}'..='\u{D7AF}').contains(&c)
        });
        let face = if wide {
            rp.ea.as_ref().or(rp.latin.as_ref())
        } else {
            rp.latin.as_ref()
        };
        match face {
            Some(f) if !f.is_empty() => theme.font(f),
            _ => theme.font("+mn-lt"),
        }
    }

    /// The look of text typed with `rp`; `None` when there is no font at all.
    pub(crate) fn look(&self, rp: &RunProps) -> Option<SlideTextLook> {
        let s = self.run_style(rp, "", 1.0);
        let font = self.fonts.resolve(&s.family, s.bold, s.italic)?;
        let size = s.effective_size();
        Some(SlideTextLook {
            font: css_font(&font, size),
            size,
            shift: -s.rise(),
            color: s.color,
            underline: s.underline,
            strike: s.strike,
            capitals: is_capitals(rp),
        })
    }

    fn run_style(&self, rp: &RunProps, text: &str, scale: f32) -> RunStyle {
        let color = if rp.no_fill == Some(true) {
            Rgba(0)
        } else {
            rp.color
                .as_ref()
                .and_then(|c| self.colors.resolve(c))
                .unwrap_or(Rgba::BLACK)
        };
        let mut s = RunStyle::new(self.family(rp, text), rp.size.unwrap_or(18.0) * scale);
        s.bold = rp.bold.unwrap_or(false);
        s.italic = rp.italic.unwrap_or(false);
        s.underline = rp.underline.unwrap_or(false);
        s.strike = rp.strike.unwrap_or(false);
        s.color = color;
        s.letter_spacing = rp.spacing.unwrap_or(0.0) * scale;
        s.baseline = match rp.baseline {
            Some(b) if b > 0.0 => Baseline::Super,
            Some(b) if b < 0.0 => Baseline::Sub,
            _ => Baseline::Normal,
        };
        s.highlight = rp.highlight.as_ref().and_then(|c| self.colors.resolve(c));
        s
    }

    /// The paragraphs of a body with their merged properties.
    fn prepare(&self, tx: &El, levels: &Levels, scale: f32) -> Vec<Prepared> {
        let mut counters = [0u32; 9];
        let mut out = Vec::new();
        for p in tx.els().filter(|e| e.local() == "p") {
            let ppr = p.child("pPr");
            let lvl = ppr
                .and_then(|e| e.get("lvl"))
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(0)
                .min(8);
            let mut props: ParaProps = levels.0[lvl].clone();
            if let Some(e) = ppr {
                props.merge(&ParaProps::read(e));
            }
            let mut runs = Vec::new();
            let mut links: Vec<Option<String>> = Vec::new();
            let mut capitals = Vec::new();
            let mut own = Vec::new();
            let mut max_size: f32 = 0.0;
            for r in p.els() {
                let (text, rpr) = match r.local() {
                    "r" => (
                        r.child("t").map(|t| t.text()).unwrap_or_default(),
                        r.child("rPr"),
                    ),
                    "br" => ("\n".to_string(), r.child("rPr")),
                    "fld" => {
                        let t = if r.get("type") == Some("slidenum") {
                            self.slide_number.to_string()
                        } else {
                            r.child("t").map(|t| t.text()).unwrap_or_default()
                        };
                        (t, r.child("rPr"))
                    }
                    _ => continue,
                };
                let mut rp = props.def_run.clone();
                if let Some(e) = rpr {
                    rp.merge(&RunProps::read(e));
                }
                let in_capitals = is_capitals(&rp);
                // As the text engine composes it.
                own.push(text.nfc().collect::<String>());
                capitals.push(in_capitals);
                let text = match in_capitals {
                    true => text.to_uppercase(),
                    false => text,
                };
                max_size = max_size.max(rp.size.unwrap_or(18.0));
                runs.push(Run::new(text.clone(), self.run_style(&rp, &text, scale)));
                links.push(rpr.and_then(hlink_rid));
            }
            let parts = own.iter().map(String::as_str);
            let offsets = TextOffsets::of_parts(parts.zip(capitals.iter().copied()));
            let has_text = runs.iter().any(|r| !r.text.trim().is_empty());
            if runs.is_empty() {
                let mut rp = props.def_run.clone();
                if let Some(e) = p.child("endParaRPr") {
                    rp.merge(&RunProps::read(e));
                }
                max_size = rp.size.unwrap_or(18.0);
                runs.push(Run::new("", self.run_style(&rp, "", scale)));
                links.push(None);
            }
            // Auto-numbers count per level; a paragraph restarts the deeper levels.
            for c in counters.iter_mut().skip(lvl + 1) {
                *c = 0;
            }
            let label = match (&props.bullet, has_text) {
                (Some(Bullet::Char(ch)), true) => {
                    let font = props.bu_font.clone().flatten();
                    Some(
                        ch.chars()
                            .map(|c| symbol_bullet(c, font.as_deref()))
                            .collect::<String>(),
                    )
                }
                (Some(Bullet::AutoNum { scheme, start }), true) => {
                    counters[lvl] += 1;
                    Some(autonum_label(scheme, start + counters[lvl] - 1))
                }
                _ => {
                    if !matches!(props.bullet, Some(Bullet::AutoNum { .. })) {
                        counters[lvl] = 0;
                    }
                    None
                }
            };
            let mut label_bytes = 0;
            if let Some(label) = label {
                let first = runs.first().map(|r| r.style.clone()).unwrap_or_default();
                let mut st = first.clone();
                st.size_pt = first.size_pt * props.bu_size.unwrap_or(1.0);
                st.underline = false;
                st.strike = false;
                st.highlight = None;
                if let Some(Some(font)) = &props.bu_font {
                    let f = self.colors.theme.font(font);
                    let lower = f.to_ascii_lowercase();
                    if !(lower.contains("wingdings") || lower.contains("symbol")) {
                        st.family = f;
                    }
                }
                if let Some(Some(c)) = &props.bu_color {
                    if let Some(c) = self.colors.resolve(c) {
                        st.color = c;
                    }
                }
                let text = format!("{label}\t");
                label_bytes = text.len();
                runs.insert(0, Run::new(text, st));
                links.insert(0, None);
                capitals.insert(0, false);
            }
            let mar_l = props.mar_l.unwrap_or(0.0);
            let para = Paragraph {
                runs,
                props: ParagraphProps {
                    align: props.align.unwrap_or_default(),
                    indent_left: mar_l.max(0.0),
                    first_line: props.indent.unwrap_or(0.0).max(-mar_l.max(0.0)),
                    default_tab_interval: 72.0,
                    ..ParagraphProps::default()
                },
            };
            out.push(Prepared {
                para,
                label_bytes,
                size: if max_size > 0.0 {
                    max_size * scale
                } else {
                    18.0 * scale
                },
                line: props.line,
                before: props.before,
                after: props.after,
                links,
                capitals,
                own: own.concat(),
                offsets,
            });
        }
        out
    }

    fn lay(
        &self,
        prepared: &mut [Prepared],
        width: f32,
        ln_red: f32,
    ) -> Result<(Vec<LaidParagraph>, f32), TextError> {
        let mut laid = Vec::with_capacity(prepared.len());
        let mut total = 0.0;
        for (i, p) in prepared.iter_mut().enumerate() {
            let sp = |s: Option<Spacing>, size: f32| match s {
                Some(Spacing::Pts(v)) => v,
                Some(Spacing::Pct(v)) => v * size * 1.2,
                None => 0.0,
            };
            p.para.props.line_spacing = match p.line {
                Some(Spacing::Pct(v)) => LineSpacing::Multiple((v - ln_red).max(0.1)),
                Some(Spacing::Pts(v)) => LineSpacing::Exact(v * (1.0 - ln_red)),
                None if ln_red > 0.0 => LineSpacing::Multiple(1.0 - ln_red),
                None => LineSpacing::Single,
            };
            p.para.props.space_before = if i == 0 { 0.0 } else { sp(p.before, p.size) };
            p.para.props.space_after = sp(p.after, p.size);
            let l = layout_paragraph(self.fonts, &p.para, width)?;
            total += l.height;
            laid.push(l);
        }
        Ok((laid, total))
    }

    /// Height of the body `tx` laid out in a box `width` points wide, insets included (table
    /// rows grow to it).
    pub fn height(
        &self,
        tx: &El,
        levels: &Levels,
        body: &BodyProps,
        width: f32,
    ) -> Result<f32, TextError> {
        let [li, ti, ri, bi] = body.insets();
        let mut prepared = self.prepare(tx, levels, 1.0);
        if prepared.is_empty() {
            return Ok(ti + bi);
        }
        let (_, h) = self.lay(&mut prepared, (width - li - ri).max(1.0), 0.0)?;
        Ok(h + ti + bi)
    }

    /// Lays out and paints the body `tx` in the shape box `rect`.
    pub fn paint(
        &self,
        b: &mut DisplayListBuilder,
        tx: &El,
        levels: &Levels,
        body: &BodyProps,
        rect: Rect,
    ) -> Result<LaidText, TextError> {
        let mut out = LaidText::default();
        if !tx.els().any(|e| e.local() == "p") {
            return Ok(out);
        }
        // Vertical text: lay out in the box turned a quarter, then turn it back.
        let (rect, transform) = match body.vert.as_deref() {
            Some("vert" | "eaVert" | "vert270") => {
                let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
                let deg = if body.vert.as_deref() == Some("vert270") {
                    270.0
                } else {
                    90.0
                };
                let t = Affine::translate(cx, cy)
                    .then_after(Affine::rotate(deg))
                    .then_after(Affine::translate(-cx, -cy));
                (
                    Rect::new(cx - rect.h / 2.0, cy - rect.w / 2.0, rect.h, rect.w),
                    Some(t),
                )
            }
            _ => (rect, None),
        };
        let [li, ti, ri, bi] = body.insets();
        let inner = Rect::new(
            rect.x + li,
            rect.y + ti,
            (rect.w - li - ri).max(1.0),
            (rect.h - ti - bi).max(0.0),
        );
        let wrap = body.wrap.unwrap_or(true);
        let width = if wrap { inner.w } else { NO_WRAP };
        let (scale, red, fit) = match body.autofit {
            Some(Autofit::Normal {
                font_scale,
                ln_reduction,
            }) => {
                let stored = font_scale.is_some() || ln_reduction.is_some();
                (
                    font_scale.unwrap_or(1.0),
                    ln_reduction.unwrap_or(0.0),
                    !stored,
                )
            }
            _ => (1.0, 0.0, false),
        };
        let mut prepared = self.prepare(tx, levels, scale);
        let (mut laid, mut height) = self.lay(&mut prepared, width, red)?;
        if fit && height > inner.h + 0.5 {
            // PowerPoint's shrink on overflow: line spacing first, then the font size.
            let mut steps = vec![(1.0, 0.1), (1.0, 0.2)];
            steps.extend((1..=6).map(|i| (1.0 - 0.1 * i as f32, 0.2)));
            for (s, r) in steps {
                let mut p = self.prepare(tx, levels, s);
                let (l, h) = self.lay(&mut p, width, r)?;
                (prepared, laid, height) = (p, l, h);
                if height <= inner.h + 0.5 {
                    break;
                }
            }
        }
        // Unwrapped text: the box is as wide as the widest line (but never narrower than the
        // shape), so alignment works within it.
        let mut x0 = inner.x;
        if !wrap {
            let widest = laid
                .iter()
                .flat_map(|l| l.lines.iter())
                .map(|l| l.width_used)
                .fold(0.0f32, f32::max);
            let w = widest.max(inner.w);
            let mut relaid = Vec::with_capacity(prepared.len());
            for p in &prepared {
                relaid.push(layout_paragraph(self.fonts, &p.para, w + 0.01)?);
            }
            laid = relaid;
            // Wider text than the box grows on both sides when centred, to the left when
            // right-aligned.
            x0 = match prepared.first().map(|p| p.para.props.align) {
                Some(crate::text::Align::Center) => inner.x + (inner.w - w) / 2.0,
                Some(crate::text::Align::Right) => inner.right() - w,
                _ => inner.x,
            };
        }
        let y0 = match body.anchor.unwrap_or(Anchor::Top) {
            Anchor::Top => inner.y,
            Anchor::Middle => inner.y + (inner.h - height) / 2.0,
            Anchor::Bottom => inner.y + inner.h - height,
        };
        if let Some(t) = transform {
            b.push_transform(t);
        }
        let clip = overflow_clip(body, inner, &laid, y0, height);
        if let Some(c) = clip {
            b.push_clip_rect(c);
        }
        let mut y = y0;
        out.clip = clip;
        for (i, (l, p)) in laid.into_iter().zip(&prepared).enumerate() {
            b.paragraph(&l, x0, y);
            for line in &l.lines {
                for sp in line.spans.iter().filter(|s| s.kind == SpanKind::Text) {
                    if let Some(Some(rid)) = p.links.get(sp.run) {
                        let at = Rect::new(x0 + sp.x, y + line.y_top, sp.width, line.height);
                        out.links.push((at, rid.clone()));
                    }
                }
            }
            let text = &l.text[p.label_bytes.min(l.text.len())..];
            out.paragraphs.push(text.to_string());
            collect_lines(&mut out.lines, self.lines, (i, p), &l, x0, y);
            let height = l.height;
            if self.lines {
                out.bodies.push(LocalParagraph {
                    laid: Arc::new(l),
                    label: p.label_bytes,
                    text: p.own.clone(),
                    offsets: p.offsets.clone(),
                    capitals: p.capitals.clone(),
                    x: x0,
                    y,
                });
            }
            y += height;
        }
        if clip.is_some() {
            b.pop();
        }
        if transform.is_some() {
            b.pop();
        }
        out.transform = transform;
        Ok(out)
    }
}

/// How far text may paint, from `a:bodyPr`'s overflow attributes: `None` when it may
/// overflow both ways (the default). A clipped axis is cut at the inset box `inner`; the
/// other axis is left open. `vertOverflow="ellipsis"` cuts below the last line that fits
/// whole when the text (starting at `y0`, `height` tall) is taller than the box; no
/// ellipsis glyph is drawn.
fn overflow_clip(
    body: &BodyProps,
    inner: Rect,
    laid: &[crate::text::LaidParagraph],
    y0: f32,
    height: f32,
) -> Option<Rect> {
    const OPEN: f32 = 1.0e6;
    let (mut x, mut w) = (inner.x - OPEN, inner.w + 2.0 * OPEN);
    let (mut y, mut h) = (inner.y - OPEN, inner.h + 2.0 * OPEN);
    let mut cut = false;
    if matches!(
        body.horz_overflow,
        Some(Overflow::Clip | Overflow::Ellipsis)
    ) {
        (x, w) = (inner.x, inner.w);
        cut = true;
    }
    match body.vert_overflow {
        Some(Overflow::Clip) => {
            (y, h) = (inner.y, inner.h);
            cut = true;
        }
        Some(Overflow::Ellipsis) if height > inner.h + 0.5 => {
            // Keep the lines whose bottom is inside the box.
            let mut bottom = inner.y;
            let mut top = y0;
            for l in laid {
                for line in &l.lines {
                    let b = top + line.y_top + line.height;
                    if line.y_top + top >= inner.y - 0.5 && b <= inner.bottom() + 0.5 {
                        bottom = bottom.max(b);
                    }
                }
                top += l.height;
            }
            (y, h) = (inner.y, (bottom - inner.y).max(0.0));
            cut = true;
        }
        _ => {}
    }
    cut.then(|| Rect::new(x, y, w, h))
}

/// The lines of a laid paragraph whose box starts at (`x`, `y`), bullet label excluded. `blank`:
/// also those without a letter or a sign.
fn collect_lines(
    out: &mut Vec<LocalLine>,
    blank: bool,
    (paragraph, p): (usize, &Prepared),
    l: &LaidParagraph,
    x: f32,
    y: f32,
) {
    let label = p.label_bytes;
    // As drawn, and in the file: a letter can have more than one capital.
    let drawn_before = |byte: usize| -> u32 {
        let b = byte.max(label).min(l.text.len());
        l.text[label.min(l.text.len())..b].chars().count() as u32
    };
    let chars_before = |byte: usize| p.offsets.floor(drawn_before(byte));
    for line in &l.lines {
        let s = line.range.start.max(label);
        let e = line.range.end.max(s);
        let drawn = l.text.get(s..e).unwrap_or("");
        let drawn = drawn.trim_end_matches(['\n', '\r']);
        let start = chars_before(s);
        let end = chars_before(s + drawn.len());
        let text = p.own.chars().skip(start as usize);
        let text: String = text.take((end - start) as usize).collect();
        if !blank && text.trim().is_empty() {
            continue;
        }
        let carets = line
            .carets
            .iter()
            .filter(|c| c.offset >= label)
            .filter_map(|c| Some((p.offsets.get(drawn_before(c.offset))?, x + c.x)))
            .collect::<Vec<_>>();
        let x_start = carets.first().map(|c| c.1).unwrap_or(x);
        let x_end = carets.last().map(|c| c.1).unwrap_or(x).max(x_start + 1.0);
        let mut runs: Vec<SlideTextRun> = Vec::new();
        let drawn = line.spans.iter().filter(|sp| sp.kind != SpanKind::Leader);
        for sp in drawn {
            let from = chars_before(sp.range.start).clamp(start, end);
            let to = chars_before(sp.range.end).clamp(start, end);
            if from >= to {
                continue;
            }
            let of = p.para.runs.get(sp.run).map(|r| &r.style);
            let look = SlideTextLook {
                font: sp.css_font(),
                size: sp.size,
                shift: sp.baseline_shift,
                color: sp.color,
                underline: of.is_some_and(|s| s.underline),
                strike: of.is_some_and(|s| s.strike),
                capitals: p.capitals.get(sp.run).copied().unwrap_or_default(),
            };
            match runs.last_mut() {
                Some(r) if r.end == from && r.look == look => r.end = to,
                _ => runs.push(SlideTextRun {
                    start: from,
                    end: to,
                    look,
                }),
            }
        }
        runs.sort_by_key(|r| r.start);
        out.push(LocalLine {
            paragraph,
            start,
            text,
            rect: Rect::new(x_start, y + line.y_top, x_end - x_start, line.height),
            carets,
            runs,
        });
    }
}

/// The plain text of a body's paragraphs (no layout), for notes and titles.
pub(crate) fn body_text(tx: &El) -> Vec<String> {
    tx.els()
        .filter(|e| e.local() == "p")
        .map(|p| {
            p.els()
                .filter_map(|r| match r.local() {
                    "r" | "fld" => r.child("t").map(|t| t.text()),
                    "br" => Some("\n".to_string()),
                    _ => None,
                })
                .collect::<String>()
        })
        .collect()
}
