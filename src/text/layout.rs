//! Line breaking and positioning: greedy fill on UAX #14 opportunities, tabs, alignment,
//! justification, line heights, spans, decorations and caret stops.

use super::fonts::Metrics;
use super::model::{
    Align, LineSpacing, Paragraph, ParagraphProps, RunStyle, TabKind, TabLeader, TabStop,
};
use super::output::{
    CaretStop, Decoration, DecorationKind, Glyph, GlyphSpan, LaidParagraph, Line, LineEnd, SpanKind,
};
use super::shape::{prepare, shape_glyphs, Atom, AtomKind, Brk, Faces, Prepared};
use super::turn::turned;
use super::{FontLibrary, TextError};

/// Tolerance for "fits" comparisons, points.
const EPS: f32 = 0.001;

/// Lays out one paragraph in a box `width` points wide.
///
/// The result's coordinates start at the box's top-left corner: x = 0 is the box's left
/// edge (indents are inside the box) and y = 0 is the top of `space_before`.
pub fn layout_paragraph(
    lib: &FontLibrary,
    para: &Paragraph,
    width: f32,
) -> Result<LaidParagraph, TextError> {
    layout_paragraph_with(&mut Faces::new(lib), para, width)
}

/// [`layout_paragraph`] with the faces of the paragraphs before it.
pub(crate) fn layout_paragraph_with(
    faces: &mut Faces<'_>,
    para: &Paragraph,
    width: f32,
) -> Result<LaidParagraph, TextError> {
    let p = prepare(faces, para)?;
    let mut stops: Vec<TabStop> = para
        .props
        .tabs
        .iter()
        .copied()
        .filter(|t| t.pos.is_finite())
        .collect();
    stops.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    let ctx = Ctx {
        p: &p,
        props: &para.props,
        stops,
        width,
    };
    let breaks = ctx.break_lines();
    let mut y = para.props.space_before;
    let mut lines = Vec::with_capacity(breaks.len());
    let last = breaks.len() - 1;
    for (k, &(s, e, end)) in breaks.iter().enumerate() {
        let line = ctx.build_line(s, e, end, k == 0, k == last, y);
        y += line.height;
        lines.push(line);
    }
    Ok(LaidParagraph {
        text: p.text.clone(),
        run_ranges: p.run_ranges.clone(),
        width,
        lines,
        height: y + para.props.space_after,
    })
}

/// The text after a right, center or decimal tab while a line is being filled.
#[derive(Clone, Copy)]
struct AlignedSeg {
    /// How far the segment may run: the stop, or the right indent if that is further.
    limit: f32,
    /// The last break opportunity on the line before the tab.
    break_before: Option<usize>,
}

struct Ctx<'p, 'a> {
    p: &'p Prepared<'a>,
    props: &'p ParagraphProps,
    stops: Vec<TabStop>,
    width: f32,
}

impl Ctx<'_, '_> {
    fn left(&self, first: bool) -> f32 {
        self.props.indent_left + if first { self.props.first_line } else { 0.0 }
    }

    fn right(&self) -> f32 {
        self.width - self.props.indent_right
    }

    /// The stop a tab at `x` goes to.
    fn next_stop(&self, x: f32, first: bool) -> TabStop {
        let mut best: Option<TabStop> = self.stops.iter().copied().find(|t| t.pos > x + EPS);
        if first && self.props.first_line < 0.0 && self.props.indent_left > x + EPS {
            let implicit = TabStop::new(self.props.indent_left, TabKind::Left);
            if best.is_none_or(|b| implicit.pos < b.pos) {
                best = Some(implicit);
            }
        }
        best.unwrap_or_else(|| {
            let d = self.props.default_tab_interval;
            let pos = if d > EPS {
                ((x + EPS) / d).floor() * d + d
            } else {
                x
            };
            TabStop::new(pos, TabKind::Left)
        })
    }

    /// Width of the tab atom `j` when it starts at `x`, and its stop.
    fn tab_width(&self, j: usize, x: f32, first: bool) -> (f32, TabStop) {
        let mut stop = self.next_stop(x, first);
        // A left stop past the right indent (a dot leader in a narrow table cell, or a
        // default stop near the margin) ends at the right indent, as in Word, instead of
        // pushing the tab and the word before it onto a line of their own.
        if stop.kind == TabKind::Left && stop.pos > self.right() && x < self.right() {
            stop.pos = self.right();
        }
        let atoms = &self.p.atoms;
        // The segment after the tab: up to the next tab or line break.
        let mut seg = 0.0f32;
        let mut seg_trimmed = 0.0f32;
        let mut before_decimal: Option<f32> = None;
        for a in atoms[j + 1..]
            .iter()
            .take_while(|a| !matches!(a.kind, AtomKind::Tab | AtomKind::Newline))
        {
            if stop.kind == TabKind::Decimal
                && before_decimal.is_none()
                && self.p.text[a.range.clone()].contains(self.props.decimal_separator)
            {
                before_decimal = Some(seg);
            }
            seg += a.width;
            if a.kind != AtomKind::Space {
                seg_trimmed = seg;
            }
        }
        let gap = stop.pos - x;
        let w = match stop.kind {
            TabKind::Left => gap,
            TabKind::Right => gap - seg_trimmed,
            TabKind::Center => gap - seg_trimmed / 2.0,
            TabKind::Decimal => gap - before_decimal.unwrap_or(seg_trimmed),
        };
        (w.max(0.0), stop)
    }

    /// Greedy line breaking: (first atom, end atom, why it ended) per line.
    fn break_lines(&self) -> Vec<(usize, usize, LineEnd)> {
        let atoms = &self.p.atoms;
        let n = atoms.len();
        let mut out = Vec::new();
        let mut i = 0;
        while i < n {
            let first = out.is_empty();
            let right = self.right();
            let mut x = self.left(first);
            let mut last_break: Option<usize> = None;
            // Width of the spaces a justified line may give back (after the last tab).
            let shrink = if self.props.align == Align::Justify {
                self.props.justify_shrink.clamp(0.0, 0.5)
            } else {
                0.0
            };
            let mut spaces = 0.0f32;
            // The segment after a right, center or decimal tab, as in Word: it may run up to
            // the stop even past the right indent (a TOC page number), and when it does not
            // fit, the line wraps before the tab so the tab moves down with its last word.
            let mut aligned: Option<AlignedSeg> = None;
            let mut j = i;
            let mut end = LineEnd::End;
            let mut stop = n;
            while j < n {
                let a = &atoms[j];
                if a.kind == AtomKind::Newline {
                    stop = j + 1;
                    end = LineEnd::Break;
                    break;
                }
                let w = if a.kind == AtomKind::Tab {
                    let (w, st) = self.tab_width(j, x, first);
                    aligned = (st.kind != TabKind::Left).then_some(AlignedSeg {
                        limit: right.max(st.pos),
                        break_before: last_break.filter(|&b| b >= i),
                    });
                    w
                } else {
                    a.width
                };
                let limit = aligned.map_or(right, |s| s.limit);
                if a.kind != AtomKind::Space && x + w - shrink * spaces > limit + EPS && j > i {
                    stop = match (aligned.and_then(|s| s.break_before), last_break) {
                        (Some(b), _) | (None, Some(b)) => b + 1,
                        (None, None) => j, // a word wider than the line breaks between graphemes
                    };
                    end = LineEnd::Wrap;
                    break;
                }
                x += w;
                match a.kind {
                    AtomKind::Space => spaces += w,
                    AtomKind::Tab => spaces = 0.0,
                    _ => {}
                }
                if a.brk != Brk::None {
                    last_break = Some(j);
                }
                j += 1;
            }
            if end == LineEnd::End {
                stop = n;
            }
            out.push((i, stop, end));
            i = stop;
        }
        // An empty paragraph, or one that ends with a line break, ends with an empty line.
        if out.last().is_none_or(|l| l.2 == LineEnd::Break) {
            out.push((n, n, LineEnd::End));
        }
        // The paragraph's last line always ends with `End`.
        if let Some(l) = out.last_mut() {
            l.2 = LineEnd::End;
        }
        out
    }

    fn style(&self, run: usize) -> &RunStyle {
        &self.p.styles[run]
    }

    fn build_line(
        &self,
        s: usize,
        e: usize,
        end: LineEnd,
        first: bool,
        last: bool,
        y_top: f32,
    ) -> Line {
        let p = self.p;
        let atoms = &p.atoms[s..e];
        let left = self.left(first);
        let right = self.right();

        // Natural positions (tabs resolved).
        let mut xs = Vec::with_capacity(atoms.len());
        let mut ws = Vec::with_capacity(atoms.len());
        let mut tab_stops: Vec<Option<TabStop>> = Vec::with_capacity(atoms.len());
        let mut x = left;
        for (k, a) in atoms.iter().enumerate() {
            xs.push(x);
            let (w, st) = if a.kind == AtomKind::Tab {
                let (w, st) = self.tab_width(s + k, x, first);
                (w, Some(st))
            } else {
                (a.width, None)
            };
            tab_stops.push(st);
            ws.push(w);
            x += w;
        }
        let content_end = atoms
            .iter()
            .rposition(|a| !matches!(a.kind, AtomKind::Space | AtomKind::Newline))
            .map_or(0, |k| k + 1);
        let content_x = if content_end > 0 {
            xs[content_end - 1] + ws[content_end - 1]
        } else {
            left
        };
        let width_used = content_x - left;
        let after_tab = atoms[..content_end]
            .iter()
            .rposition(|a| a.kind == AtomKind::Tab)
            .map_or(0, |k| k + 1);
        // Text right-aligned at a stop past the right indent ends at that stop.
        let right = match after_tab.checked_sub(1).and_then(|k| tab_stops[k]) {
            Some(t) if t.kind != TabKind::Left => right.max(t.pos),
            _ => right,
        };
        let extra = (right - left) - width_used;

        // Alignment and justification.
        let mut grow = vec![0.0f32; atoms.len()];
        let distributed = self.props.align == Align::Distributed;
        if extra > EPS {
            let gaps: Vec<usize> = match self.props.align {
                Align::Justify if !last => (after_tab..content_end)
                    .filter(|&k| atoms[k].kind == AtomKind::Space)
                    .collect(),
                Align::Distributed if content_end > after_tab + 1 => {
                    (after_tab..content_end - 1).collect()
                }
                _ => Vec::new(),
            };
            if !gaps.is_empty() {
                let each = extra / gaps.len() as f32;
                for k in gaps {
                    grow[k] = each;
                }
            }
        } else if extra < -EPS && self.props.align == Align::Justify {
            // A line that fits only with its spaces shrunk (see `justify_shrink`).
            let gaps: Vec<usize> = (after_tab..content_end)
                .filter(|&k| atoms[k].kind == AtomKind::Space)
                .collect();
            let total: f32 = gaps.iter().map(|&k| ws[k]).sum();
            if total > EPS {
                for k in gaps {
                    grow[k] = extra * ws[k] / total;
                }
            }
        }
        let shift = match self.props.align {
            Align::Center => (extra / 2.0).max(0.0),
            Align::Right => extra.max(0.0),
            _ => 0.0,
        };
        let mut acc = shift;
        for k in 0..atoms.len() {
            xs[k] += acc;
            ws[k] += grow[k];
            acc += grow[k];
        }
        let content_x = content_x + shift + grow[..content_end].iter().sum::<f32>();

        // Vertical metrics.
        let (mut asc, mut desc, mut gap) = (0.0f32, 0.0f32, 0.0f32);
        let mut any = false;
        for a in atoms {
            let font = p.run_fonts.get(a.run).copied().unwrap_or(a.font);
            let m = p.fonts[font].metrics(a.size);
            asc = asc.max(m.ascent + a.rise);
            desc = desc.max(m.descent - a.rise);
            gap = gap.max(m.gap);
            any = true;
        }
        if !any {
            let style = p.end_run.map(|r| self.style(r).clone()).unwrap_or_default();
            let m = p.fonts[p.end_font].metrics(style.effective_size());
            asc = m.ascent + style.rise();
            desc = m.descent - style.rise();
            gap = m.gap;
        }
        let natural = asc + desc + gap;
        let height = match self.props.line_spacing {
            LineSpacing::Single => natural,
            LineSpacing::Multiple(m) => natural * m,
            LineSpacing::Exact(h) => h,
            LineSpacing::AtLeast(h) => natural.max(h),
        };
        let baseline = y_top + height - desc;

        // Spans and caret stops.
        let mut spans: Vec<GlyphSpan> = Vec::new();
        let mut carets = Vec::new();
        let mut prev_split = true;
        for (k, a) in atoms.iter().enumerate() {
            let n = a.graphemes.len().max(1) as f32;
            for (gi, &g) in a.graphemes.iter().enumerate() {
                carets.push(CaretStop {
                    offset: g,
                    x: xs[k] + ws[k] * gi as f32 / n,
                });
            }
            if a.kind == AtomKind::Newline {
                prev_split = true;
                continue;
            }
            let style = self.style(a.run);
            let font = &p.fonts[a.font];
            if a.kind == AtomKind::Tab {
                let leader = tab_stops[k].map_or(TabLeader::None, |t| t.leader);
                let mut tab = self.span(
                    SpanKind::Tab,
                    a.run,
                    a.font,
                    a.size,
                    a.rise,
                    xs[k],
                    a.range.clone(),
                    "\t",
                );
                tab.width = ws[k];
                spans.push(tab);
                if let Some(ch) = leader.char() {
                    let unit = shape_glyphs(font, &ch.to_string(), a.size, style);
                    let adv: f32 = unit.iter().map(|g| g.advance).sum();
                    if adv > EPS && ws[k] >= adv {
                        let count = (ws[k] / adv).floor() as usize;
                        let x0 = xs[k] + ws[k] - count as f32 * adv;
                        let mut sp = self.span(
                            SpanKind::Leader,
                            a.run,
                            a.font,
                            a.size,
                            a.rise,
                            x0,
                            a.range.clone(),
                            "",
                        );
                        sp.text = ch.to_string().repeat(count);
                        for c in 0..count {
                            for g in &unit {
                                sp.glyphs.push(Glyph {
                                    id: g.id,
                                    x: c as f32 * adv + g.dx,
                                    y_offset: g.dy,
                                    advance: g.advance,
                                    cluster: a.range.start,
                                });
                            }
                        }
                        sp.width = count as f32 * adv;
                        spans.push(sp);
                    }
                }
                prev_split = true;
                continue;
            }
            let start_new = prev_split
                || spans.last().is_none_or(|sp| {
                    sp.kind != SpanKind::Text || sp.run != a.run || sp.range.end != a.range.start
                })
                || spans.last().is_none_or(|sp| sp.font != font.resolved);
            if start_new {
                spans.push(self.span(
                    SpanKind::Text,
                    a.run,
                    a.font,
                    a.size,
                    a.rise,
                    xs[k],
                    a.range.start..a.range.start,
                    "",
                ));
            }
            let sp = spans.last_mut().expect("span pushed");
            let base = xs[k] - sp.x;
            let last_g = a.glyphs.len().saturating_sub(1);
            for (gi, g) in a.glyphs.iter().enumerate() {
                sp.glyphs.push(Glyph {
                    id: g.id,
                    x: base + g.dx,
                    y_offset: g.dy,
                    advance: g.advance + if gi == last_g { grow[k] } else { 0.0 },
                    cluster: g.cluster,
                });
            }
            sp.range.end = a.range.end;
            sp.width = xs[k] + ws[k] - sp.x;
            prev_split = grow[k] > 0.0 || distributed;
        }
        for sp in &mut spans {
            sp.text = match sp.kind {
                SpanKind::Text => p.text[sp.range.clone()].to_string(),
                SpanKind::Tab => "\t".to_string(),
                SpanKind::Leader => std::mem::take(&mut sp.text),
            };
            if sp.kind == SpanKind::Text {
                turn(sp, atoms, &xs, &ws);
            }
            self.decorate(sp, content_x);
        }

        let range = match (atoms.first(), atoms.last()) {
            (Some(f), Some(l)) => f.range.start..l.range.end,
            _ => p.text.len()..p.text.len(),
        };
        if atoms.is_empty() {
            let x = match self.props.align {
                Align::Center => (left + right) / 2.0,
                Align::Right => right,
                _ => left,
            };
            carets.push(CaretStop {
                offset: range.start,
                x,
            });
        } else if end != LineEnd::Break {
            let x_end = xs.last().copied().unwrap_or(left) + ws.last().copied().unwrap_or(0.0);
            // After the trailing spaces (which may hang past the right indent, as in Word).
            carets.push(CaretStop {
                offset: range.end,
                x: x_end,
            });
        }
        Line {
            y_top,
            baseline,
            height,
            ascent: asc,
            descent: desc,
            width_used,
            range,
            end,
            spans,
            carets,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn span(
        &self,
        kind: SpanKind,
        run: usize,
        font: usize,
        size: f32,
        rise: f32,
        x: f32,
        range: std::ops::Range<usize>,
        text: &str,
    ) -> GlyphSpan {
        let style = self.style(run);
        GlyphSpan {
            kind,
            x,
            width: 0.0,
            range,
            text: text.to_string(),
            run,
            font: self.p.fonts[font].resolved.clone(),
            size,
            baseline_shift: -rise,
            letter_spacing: style.letter_spacing,
            color: style.color,
            glyphs: Vec::new(),
            decorations: Vec::new(),
        }
    }

    /// Adds highlight, underline and strike-through rectangles; nothing past `content_x`
    /// (trailing spaces at the line end stay undecorated).
    fn decorate(&self, sp: &mut GlyphSpan, content_x: f32) {
        let style = self.style(sp.run);
        if sp.kind == SpanKind::Leader
            || !(style.underline || style.strike || style.highlight.is_some())
        {
            return;
        }
        let x0 = sp.x;
        let x1 = sp.right().min(content_x);
        if x1 <= x0 + EPS {
            return;
        }
        let font = self
            .p
            .fonts
            .iter()
            .find(|f| f.resolved == sp.font)
            .expect("span font is an entry");
        let m: Metrics = font.metrics(sp.size);
        let shift = sp.baseline_shift;
        if let Some(color) = style.highlight {
            let y = shift - m.ascent;
            sp.decorations.push(Decoration {
                kind: DecorationKind::Highlight,
                x0,
                x1,
                y,
                thickness: m.ascent + m.descent,
                color,
            });
        }
        if style.underline {
            let y = shift + m.underline_pos;
            sp.decorations.push(Decoration {
                kind: DecorationKind::Underline,
                x0,
                x1,
                y,
                thickness: m.underline_size,
                color: style.color,
            });
        }
        if style.strike {
            let y = shift - m.strike_pos;
            sp.decorations.push(Decoration {
                kind: DecorationKind::Strike,
                x0,
                x1,
                y,
                thickness: m.strike_size,
                color: style.color,
            });
        }
    }
}

/// Moves the glyphs of the right-to-left text in `sp` so that it reads from the right end of the
/// room its atoms have. `xs` and `ws` are the places and widths of the line's `atoms`.
fn turn(sp: &mut GlyphSpan, atoms: &[Atom], xs: &[f32], ws: &[f32]) {
    for part in turned(&sp.text) {
        let numbers = part.numbers;
        let start = sp.range.start + part.range.start;
        let end = sp.range.start + part.range.end;
        let first = atoms.partition_point(|a| a.range.start < start);
        let after = atoms.partition_point(|a| a.range.start < end);
        if first == after {
            continue;
        }
        // Which number an atom is in: the atoms of one number stay in order.
        let of = |k: usize| {
            let at = atoms[k].range.start - sp.range.start;
            let i = numbers.partition_point(|r| r.end <= at);
            numbers.get(i).filter(|r| r.contains(&at)).map(|_| i)
        };
        // The glyphs stand in the order of their atoms.
        let mut g = sp.glyphs.partition_point(|g| g.cluster < start);
        let mut right = xs[after - 1] + ws[after - 1];
        let mut k = first;
        while k < after {
            let mut to = k + 1;
            while to < after && of(k).is_some() && of(to) == of(k) {
                to += 1;
            }
            right -= ws[k..to].iter().sum::<f32>();
            let mut x = right;
            for i in k..to {
                while let Some(own) = sp.glyphs.get_mut(g) {
                    if own.cluster >= atoms[i].range.end {
                        break;
                    }
                    own.x += x - xs[i];
                    g += 1;
                }
                x += ws[i];
            }
            k = to;
        }
    }
}
