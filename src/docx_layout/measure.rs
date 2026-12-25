//! Measuring paragraphs: a [`Para`] becomes one or more [`MPara`] segments (split at page
//! and column breaks inside the paragraph), each laid out by the text engine at a given
//! width.
//!
//! Inline pictures sit in the line as a box on the baseline: each is a one-character
//! placeholder run (U+FFFC at a negligible size, widened to the picture's width by letter
//! spacing), so the text engine breaks lines around it like around a word; the line then
//! grows so the picture fits above the baseline. The placeholder is one character of the
//! paragraph text ([`super::read::OBJECT_CH`]), where the editor's caret steps over it. Lines beside floating objects are laid out
//! piece by piece with wider indents ([`measure_wrapped`]).

use std::sync::Arc;

use super::drawing::Float;
use super::floats::Beside;
use super::lines::{Capitals, LineStyle, TextOffsets};
use super::numbering::Suffix;
use super::props::{LineRule, ParaFmt, RunFmt, VertAlign};
use super::read::{FieldKind, Inline, Para};
use crate::color::Rgba;
use crate::text::{
    Baseline, FontLibrary, LaidParagraph, LineSpacing, Paragraph, ParagraphProps, Run, RunStyle,
    TabStop, TextError,
};

/// What fills a page-number field while measuring or painting.
pub(crate) type FieldText<'a> = &'a dyn Fn(FieldKind, &str) -> String;

/// The placeholder character of an inline picture.
const OBJECT: &str = "\u{FFFC}";
const _: () = assert!(super::read::OBJECT_CH as u32 == 0xFFFC);
/// Font size of a placeholder, points (its own advance and height are negligible).
const OBJECT_SIZE: f32 = 0.01;
/// Most pieces a paragraph is cut into beside floating objects.
const MAX_PIECES: usize = 400;

/// One line of a measured paragraph, relative to the paragraph's first line top.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct LineBox {
    pub top: f32,
    pub bottom: f32,
    /// Piece of [`MPara::laid`] and line in it.
    pub piece: usize,
    pub line: usize,
    /// Characters of the paragraph text (label excluded) on this line.
    pub chars: (u32, u32),
    /// How far pictures taller than the text push the baseline down.
    pub rise: f32,
    /// Inline pictures: part, x from the box's left edge, width, height, and the picture's
    /// character in the paragraph text.
    pub objects: Vec<(String, f32, f32, f32, u32)>,
    /// Notes referenced on this line.
    pub notes: Vec<usize>,
    /// Markup view: the line holds a tracked change (it gets a change bar).
    pub bar: bool,
}

/// A break that starts a segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Brk {
    None,
    Page,
    Column,
}

/// A measured paragraph segment.
#[derive(Clone, Debug)]
pub(crate) struct MPara {
    pub id: Option<u32>,
    /// The story paragraph id of a header, footer or text-box paragraph.
    pub sid: Option<u32>,
    /// The text engine's pieces: one, or one per run of lines beside a floating object.
    pub laid: Vec<Arc<LaidParagraph>>,
    /// Per piece: input runs that are picture placeholders (not drawn as text).
    pub hidden: Vec<Vec<usize>>,
    /// Per piece: input runs inside a hyperlink, with its target.
    pub links: Vec<Vec<(usize, Arc<str>)>>,
    pub lines: Vec<LineBox>,
    /// Space before (first segment only) and after (last segment only).
    pub before: f32,
    pub after: f32,
    pub fmt: ParaFmt,
    pub style: Option<String>,
    /// The break in front of this segment (a page or column break inside the paragraph).
    pub break_before: Brk,
    pub heading: Option<u32>,
    pub section_end: Option<usize>,
    /// The paragraph's list label, if any (first segment).
    pub label: Option<String>,
    /// Width of the layout box.
    pub width: f32,
    /// Where the first line's text starts after the list label, from the box's left (first
    /// segment of a labelled paragraph): the caret of an empty item stands there.
    pub text_x: Option<f32>,
    /// The default tab stop interval the paragraph was measured with.
    pub default_tab: f32,
    /// Floating objects anchored here (first segment).
    pub floats: Vec<Arc<Float>>,
    /// A segment without text: the paragraph mark's CSS font and size, points (text typed
    /// into it is drawn so before the next layout).
    pub mark: Option<(String, f32)>,
    /// Offsets in the paragraph's text of the characters shown ([`LineBox::chars`]), when text
    /// lines are asked for.
    pub offsets: TextOffsets,
    /// No other segment follows in the paragraph.
    pub last: bool,
    /// A segment without text (line breaks, a list label or pictures at most): the look of text
    /// typed into it, when text lines are asked for.
    pub typed: Option<LineStyle>,
    /// Which of the runs are drawn in capitals, when text lines are asked for; empty when none is.
    pub capitals: Arc<[Capitals]>,
    /// Which segment of the paragraph it is.
    pub segment: u32,
    /// The objects its lines were laid out beside.
    pub beside: Option<Arc<Beside>>,
}

/// The space between two paragraphs: the larger of the first one's space after and the
/// second one's space before, as Word lays out (the two do not add up).
pub(crate) fn para_gap(after: f32, before: f32) -> f32 {
    after.max(before)
}

impl MPara {
    /// Height of the lines (spacing excluded).
    pub(crate) fn height(&self) -> f32 {
        self.lines.last().map(|l| l.bottom).unwrap_or(0.0)
    }

    /// A segment with nothing but the paragraph mark: no text and no anchored object.
    pub(crate) fn is_bare_mark(&self) -> bool {
        self.floats.is_empty() && self.laid.iter().all(|l| l.text.is_empty())
    }

    /// Height of the first `n` lines.
    pub(crate) fn height_of(&self, n: usize) -> f32 {
        if n == 0 {
            return 0.0;
        }
        self.lines
            .get(n.min(self.lines.len()) - 1)
            .map(|l| l.bottom)
            .unwrap_or(0.0)
    }
}

/// The text engine style of a run.
pub(crate) fn run_style(f: &RunFmt) -> RunStyle {
    let mut size = f.size.max(1.0);
    if f.small_caps {
        size *= 0.8;
    }
    RunStyle {
        family: f.font.clone(),
        size_pt: size,
        bold: f.bold,
        italic: f.italic,
        underline: f.underline,
        strike: f.strike,
        color: f.color.unwrap_or(Rgba::BLACK),
        letter_spacing: f.spacing,
        baseline: match f.vert {
            VertAlign::Baseline => Baseline::Normal,
            VertAlign::Super => Baseline::Super,
            VertAlign::Sub => Baseline::Sub,
        },
        highlight: f.highlight,
        lang: f
            .lang
            .as_ref()
            .map(|l| l.split('-').next().unwrap_or(l).to_ascii_lowercase()),
        east_asian_lang: f.east_asian_lang.clone(),
        kerning: f.kern,
    }
}

pub(super) fn shown(text: &str, f: &RunFmt) -> String {
    if f.caps || f.small_caps {
        text.to_uppercase()
    } else {
        text.to_string()
    }
}

/// How much Word 2013 and later let the spaces of a justified line shrink so that one more
/// word fits on it.
const JUSTIFY_SHRINK: f32 = 0.2;

/// Paragraph properties for the text engine (spacing is handled by the page flow).
pub(crate) fn para_props(f: &ParaFmt, default_tab: f32, lang: Option<&str>) -> ParagraphProps {
    ParagraphProps {
        align: f.align,
        indent_left: f.ind_left,
        indent_right: f.ind_right,
        first_line: f.first_line,
        line_spacing: match f.line {
            LineRule::Auto(m) if (m - 1.0).abs() < 0.001 => LineSpacing::Single,
            LineRule::Auto(m) => LineSpacing::Multiple(m),
            LineRule::Exact(v) => LineSpacing::Exact(v),
            LineRule::AtLeast(v) => LineSpacing::AtLeast(v),
        },
        space_before: 0.0,
        space_after: 0.0,
        tabs: f
            .tabs
            .iter()
            .map(|t| TabStop::new(t.pos, t.kind).with_leader(t.leader))
            .collect(),
        default_tab_interval: default_tab,
        decimal_separator: if lang.is_some_and(|l| l.starts_with("vi")) {
            ','
        } else {
            '.'
        },
        rtl: false,
        justify_shrink: if f.justify_shrink {
            JUSTIFY_SHRINK
        } else {
            0.0
        },
    }
}

/// What an input run is.
#[derive(Clone, Debug)]
enum RunKind {
    Label,
    Text,
    /// Text inside a hyperlink (`#bookmark` or an address).
    Link(Arc<str>),
    /// An inline picture placeholder: part, width, height.
    Object(String, f32, f32),
    Note(usize),
}

/// A segment ready for the text engine.
struct Prep {
    runs: Vec<Run>,
    kinds: Vec<RunKind>,
    /// Those that [`shown`] changes.
    capitals: Vec<Capitals>,
    props: ParagraphProps,
    exact: bool,
}

/// Free horizontal space of a band of lines, or no text in it before `until`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Band {
    /// Extra left and right indents.
    Free(f32, f32),
    /// No line fits until this y (paragraph coordinates).
    Blocked(f32),
}

/// The band of lines between two y values (paragraph coordinates).
pub(crate) type Bands<'a> = &'a dyn Fn(f32, f32) -> Band;

fn segments(p: &Para) -> Vec<(Vec<&Inline>, Brk)> {
    let mut segments: Vec<(Vec<&Inline>, Brk)> = vec![(Vec::new(), Brk::None)];
    for i in &p.inlines {
        match i {
            Inline::PageBreak => segments.push((Vec::new(), Brk::Page)),
            Inline::ColumnBreak => segments.push((Vec::new(), Brk::Column)),
            _ => {
                if let Some(s) = segments.last_mut() {
                    s.0.push(i);
                }
            }
        }
    }
    segments
}

/// How many segments `p` has: one, and one more for each page or column break in it.
pub(crate) fn segment_count(p: &Para) -> usize {
    let breaks = |i: &&Inline| matches!(i, Inline::PageBreak | Inline::ColumnBreak);
    1 + p.inlines.iter().filter(breaks).count()
}

fn prepare(p: &Para, seg: &[&Inline], first: bool, default_tab: f32, field: FieldText<'_>) -> Prep {
    let mut runs: Vec<Run> = Vec::new();
    let mut kinds = Vec::new();
    let mut capitals = Vec::new();
    let mut lang = p.mark.lang.clone();
    if first {
        if let Some((text, f, suffix)) = &p.label {
            let mut t = text.clone();
            match suffix {
                Suffix::Tab => t.push('\t'),
                Suffix::Space => t.push(' '),
                Suffix::Nothing => {}
            }
            runs.push(Run::new(t, run_style(f)));
            kinds.push(RunKind::Label);
        }
    }
    for i in seg {
        match i {
            Inline::Text(t, f) => {
                if lang.is_none() {
                    lang = f.lang.clone();
                }
                capitals.resize(runs.len(), Capitals::default());
                capitals.push((f.caps, f.small_caps));
                runs.push(Run::new(shown(t, f), run_style(f)));
                kinds.push(text_kind(f));
            }
            Inline::Field(k, f, cached) => {
                capitals.resize(runs.len(), Capitals::default());
                capitals.push((f.caps, f.small_caps));
                runs.push(Run::new(shown(&field(*k, cached), f), run_style(f)));
                kinds.push(text_kind(f));
            }
            Inline::NoteRef { note, label, fmt } => {
                runs.push(Run::new(label.clone(), run_style(fmt)));
                kinds.push(RunKind::Note(*note));
            }
            Inline::Image { part, w, h } => {
                let mut style = run_style(&p.mark);
                style.size_pt = OBJECT_SIZE;
                style.letter_spacing = *w;
                style.underline = false;
                style.strike = false;
                style.highlight = None;
                style.baseline = Baseline::Normal;
                runs.push(Run::new(OBJECT, style));
                kinds.push(RunKind::Object(part.clone(), *w, *h));
            }
            Inline::PageBreak | Inline::ColumnBreak | Inline::Float(_) => {}
        }
    }
    if !runs.iter().any(|r| !r.text.is_empty()) {
        runs.push(Run::new("", run_style(&p.mark)));
        kinds.push(RunKind::Text);
    }
    capitals.resize(runs.len(), Capitals::default());
    Prep {
        runs,
        kinds,
        capitals,
        props: para_props(&p.fmt, default_tab, lang.as_deref()),
        exact: matches!(p.fmt.line, LineRule::Exact(_)),
    }
}

fn text_kind(f: &RunFmt) -> RunKind {
    match &f.link {
        Some(l) => RunKind::Link(l.clone()),
        None => RunKind::Text,
    }
}

/// Input runs inside a hyperlink, with its target.
fn links_of(kinds: &[RunKind]) -> Vec<(usize, Arc<str>)> {
    kinds
        .iter()
        .enumerate()
        .filter_map(|(i, k)| match k {
            RunKind::Link(l) => Some((i, l.clone())),
            _ => None,
        })
        .collect()
}

/// Character index (label excluded; a picture's placeholder is one character) of every byte
/// offset of `base.text`.
fn char_index(base: &LaidParagraph, kinds: &[RunKind]) -> Vec<u32> {
    let mut skip = vec![false; base.text.len() + 1];
    for (r, k) in base.run_ranges.iter().zip(kinds) {
        if matches!(k, RunKind::Label) {
            for s in skip
                .iter_mut()
                .take(r.end.min(base.text.len()))
                .skip(r.start)
            {
                *s = true;
            }
        }
    }
    let mut out = vec![0u32; base.text.len() + 1];
    let mut n = 0u32;
    let mut it = base.text.char_indices().peekable();
    for (b, slot) in out.iter_mut().enumerate() {
        while let Some(&(cb, _)) = it.peek() {
            if cb < b {
                if !skip[cb] {
                    n += 1;
                }
                it.next();
            } else {
                break;
            }
        }
        *slot = n;
    }
    out
}

/// The runs of `prep` from byte `from` of `base.text` on, and their kinds.
fn slice(prep: &Prep, base: &LaidParagraph, from: usize) -> (Vec<Run>, Vec<RunKind>) {
    let mut runs = Vec::new();
    let mut kinds = Vec::new();
    for ((r, run), k) in base.run_ranges.iter().zip(&prep.runs).zip(&prep.kinds) {
        if r.end <= from {
            continue;
        }
        let s = r.start.max(from);
        runs.push(Run::new(&base.text[s..r.end], run.style.clone()));
        kinds.push(k.clone());
    }
    if runs.is_empty() {
        runs.push(Run::new("", prep.runs[0].style.clone()));
        kinds.push(RunKind::Text);
    }
    (runs, kinds)
}

/// Lines of one piece (starting at byte `from` of the base text) as line boxes from y = 0,
/// pictures and notes resolved.
fn piece_lines(
    lp: &LaidParagraph,
    kinds: &[RunKind],
    piece: usize,
    from: usize,
    index: &[u32],
    exact: bool,
) -> Vec<LineBox> {
    let mut out = Vec::with_capacity(lp.lines.len());
    let mut shift = 0.0f32;
    let n = lp.lines.len();
    for (li, l) in lp.lines.iter().enumerate() {
        let at = |b: usize| index[(from + b).min(index.len() - 1)];
        let mut objects = Vec::new();
        let mut notes = Vec::new();
        for (ri, k) in kinds.iter().enumerate() {
            match k {
                RunKind::Object(part, w, h) => {
                    if let Some(sp) = l.spans.iter().find(|s| s.run == ri) {
                        let ch = at(lp.run_ranges.get(ri).map_or(0, |r| r.start));
                        objects.push((part.clone(), sp.x, *w, *h, ch));
                    }
                }
                RunKind::Note(note) => {
                    let start = lp.run_ranges.get(ri).map(|r| r.start).unwrap_or(0);
                    let on = start >= l.range.start
                        && (start < l.range.end || (li + 1 == n && start <= l.range.end));
                    if on {
                        notes.push(*note);
                    }
                }
                _ => {}
            }
        }
        let asc = l.baseline - l.y_top;
        let tallest = objects.iter().map(|o| o.3).fold(0.0f32, f32::max);
        let rise = if exact { 0.0 } else { (tallest - asc).max(0.0) };
        out.push(LineBox {
            top: l.y_top + shift,
            bottom: l.y_top + l.height + shift + rise,
            piece,
            line: li,
            chars: (at(l.range.start), at(l.range.end)),
            rise,
            objects,
            notes,
            bar: false,
        });
        shift += rise;
    }
    out
}

fn layout(
    fonts: &FontLibrary,
    runs: Vec<Run>,
    props: ParagraphProps,
    width: f32,
) -> Result<Arc<LaidParagraph>, TextError> {
    super::cache::laid(fonts, &Paragraph { runs, props }, width.max(1.0))
}

/// Measures a paragraph at `width` points; one segment per page or column break inside it.
pub(crate) fn measure_para(
    fonts: &FontLibrary,
    p: &Para,
    width: f32,
    default_tab: f32,
    field: FieldText<'_>,
) -> Result<Vec<MPara>, TextError> {
    let segs = segments(p);
    let n = segs.len();
    let mut out = Vec::with_capacity(n);
    for si in 0..n {
        out.push(measure_wrapped(
            fonts,
            p,
            si,
            width,
            default_tab,
            field,
            None,
        )?);
    }
    Ok(out)
}

/// Measures segment `seg` of `p`; with `bands`, lines are laid out piece by piece in the
/// free space each band of lines leaves beside floating objects.
pub(crate) fn measure_wrapped(
    fonts: &FontLibrary,
    p: &Para,
    seg: usize,
    width: f32,
    default_tab: f32,
    field: FieldText<'_>,
    bands: Option<Bands<'_>>,
) -> Result<MPara, TextError> {
    let segs = segments(p);
    let n = segs.len();
    let seg = seg.min(n - 1);
    let (inlines, brk) = &segs[seg];
    let first = seg == 0;
    // Characters of earlier segments.
    let mut char_base = 0u32;
    for (s, _) in segs.iter().take(seg) {
        for i in s {
            match i {
                Inline::Text(t, _) => char_base += t.chars().count() as u32,
                Inline::Field(k, _, c) => char_base += field(*k, c).chars().count() as u32,
                Inline::NoteRef { label, .. } => char_base += label.chars().count() as u32,
                Inline::Image { .. } => char_base += 1,
                _ => {}
            }
        }
    }
    let offsets = TextOffsets::of(&p.text_map, &segs, seg, char_base, field);
    let prep = prepare(p, inlines, first, default_tab, field);
    let base = layout(fonts, prep.runs.clone(), prep.props.clone(), width)?;
    let mut index = char_index(&base, &prep.kinds);
    for c in &mut index {
        *c += char_base;
    }
    let hidden_of = |kinds: &[RunKind]| -> Vec<usize> {
        kinds
            .iter()
            .enumerate()
            .filter(|(_, k)| matches!(k, RunKind::Object(..)))
            .map(|(i, _)| i)
            .collect()
    };
    let mut laid = Vec::new();
    let mut hidden = Vec::new();
    let mut links = Vec::new();
    let mut lines = Vec::new();
    match bands {
        None => {
            lines = piece_lines(&base, &prep.kinds, 0, 0, &index, prep.exact);
            hidden.push(hidden_of(&prep.kinds));
            links.push(links_of(&prep.kinds));
            laid.push(base);
        }
        Some(bands) => wrap(
            fonts,
            &prep,
            &base,
            width,
            &index,
            bands,
            (&mut laid, &mut hidden, &mut lines, &mut links),
            &hidden_of,
        )?,
    }
    let text_x = if first && p.label.is_some() {
        label_end(laid.first().map(|l| l.as_ref()))
    } else {
        None
    };
    let floats = if first {
        p.inlines
            .iter()
            .filter_map(|i| match i {
                Inline::Float(f) => Some(super::frames::fit(f, fonts, width, default_tab, field)),
                _ => None,
            })
            .collect()
    } else {
        Vec::new()
    };
    if p.bar_all || !p.bars.is_empty() {
        for l in &mut lines {
            let (lo, hi) = l.chars;
            l.bar = p.bar_all
                || p.bars.iter().any(|&(a, b)| {
                    if a == b {
                        a >= lo && a <= hi
                    } else {
                        a < hi && b > lo
                    }
                });
        }
    }
    let blank = |(r, k): (&Run, &RunKind)| {
        r.text.chars().all(|c| c == '\n') || matches!(k, RunKind::Label | RunKind::Object(..))
    };
    let typed = p.text_map.asked() && prep.runs.iter().zip(&prep.kinds).all(blank);
    let typed = typed.then(|| {
        let style = run_style(&p.mark);
        let font = fonts.resolve(&style.family, style.bold, style.italic)?;
        let capitals = (p.mark.caps, p.mark.small_caps);
        Some(LineStyle::of_run(&style, &font, capitals))
    });
    let in_capitals = p.text_map.asked() && prep.capitals.iter().any(|c| *c != Capitals::default());
    let capitals = match in_capitals {
        true => prep.capitals.into(),
        false => Arc::default(),
    };
    let mark = laid.iter().all(|l| l.text.is_empty()).then(|| {
        let style = run_style(&p.mark);
        fonts
            .resolve(&style.family, style.bold, style.italic)
            .map(|f| (crate::display::css_font(&f, style.size_pt), style.size_pt))
    });
    Ok(MPara {
        id: p.id,
        sid: p.sid,
        laid,
        hidden,
        links,
        lines,
        before: if first { p.fmt.before } else { 0.0 },
        after: if seg + 1 == n { p.fmt.after } else { 0.0 },
        fmt: p.fmt.clone(),
        style: p.style.clone(),
        break_before: *brk,
        heading: if first { p.heading } else { None },
        section_end: if seg + 1 == n { p.section_end } else { None },
        label: if first {
            p.label.as_ref().map(|l| l.0.clone())
        } else {
            None
        },
        width,
        text_x,
        default_tab,
        floats,
        mark: mark.flatten(),
        offsets,
        last: seg + 1 == n,
        typed: typed.flatten(),
        capitals,
        segment: seg as u32,
        beside: None,
    })
}

/// The right end of the label run (input run 0) on the first line: the label's tab, space or
/// last glyph.
fn label_end(laid: Option<&LaidParagraph>) -> Option<f32> {
    let line = laid?.lines.first()?;
    line.spans
        .iter()
        .filter(|s| s.run == 0)
        .map(|s| s.x + s.width)
        .reduce(f32::max)
}

type Out<'o> = (
    &'o mut Vec<Arc<LaidParagraph>>,
    &'o mut Vec<Vec<usize>>,
    &'o mut Vec<LineBox>,
    &'o mut Vec<Vec<(usize, Arc<str>)>>,
);

fn same(a: Band, b: Band) -> bool {
    match (a, b) {
        (Band::Free(l1, r1), Band::Free(l2, r2)) => (l1 - l2).abs() < 0.5 && (r1 - r2).abs() < 0.5,
        _ => false,
    }
}

/// Lays the paragraph out piece by piece: each piece takes the lines whose band has the same
/// free space as the piece was laid out for.
#[allow(clippy::too_many_arguments)]
fn wrap(
    fonts: &FontLibrary,
    prep: &Prep,
    base: &Arc<LaidParagraph>,
    width: f32,
    index: &[u32],
    bands: Bands<'_>,
    out: Out<'_>,
    hidden_of: &dyn Fn(&[RunKind]) -> Vec<usize>,
) -> Result<(), TextError> {
    let (laid, hidden, lines, links) = out;
    let mut from = 0usize;
    let mut y = 0.0f32;
    let mut est = base.lines.first().map(|l| l.height).unwrap_or(12.0);
    let mut forced: Option<Band> = None;
    let mut steps = 0usize;
    while laid.len() < MAX_PIECES {
        steps += 1;
        let was_forced = forced.is_some();
        let mut band = forced.take().unwrap_or_else(|| bands(y, y + est));
        if steps > 4 * MAX_PIECES {
            // Never loop on a band function that keeps blocking: lay the rest out freely.
            band = Band::Free(0.0, 0.0);
        }
        let (l, r) = match band {
            Band::Blocked(until) => {
                y = until.max(y + 1.0);
                continue;
            }
            Band::Free(l, r) => (l, r),
        };
        let mut props = prep.props.clone();
        if from > 0 {
            props.first_line = 0.0;
        }
        if l > 0.0 {
            props.indent_left = props.indent_left.max(l - props.first_line.min(0.0));
        }
        props.indent_right = props.indent_right.max(r);
        let (lp, kinds) = if from == 0 && l <= 0.0 && r <= 0.0 {
            (base.clone(), prep.kinds.clone())
        } else {
            let (runs, kinds) = slice(prep, base, from);
            (layout(fonts, runs, props, width)?, kinds)
        };
        let piece = laid.len();
        let pl = piece_lines(&lp, &kinds, piece, from, index, prep.exact);
        let mut take = 0;
        let last_piece = laid.len() + 1 == MAX_PIECES || steps > 4 * MAX_PIECES;
        for lb in &pl {
            if !last_piece && !same(bands(y + lb.top, y + lb.bottom), band) {
                break;
            }
            take += 1;
        }
        if take == 0 {
            let actual = pl
                .first()
                .map(|lb| (lb.top, lb.bottom))
                .unwrap_or((0.0, est));
            let b2 = bands(y + actual.0, y + actual.1);
            match b2 {
                Band::Blocked(until) => {
                    y = until.max(y + 1.0);
                    continue;
                }
                Band::Free(..) if !same(b2, band) && !pl.is_empty() && !was_forced => {
                    // Lay the line out again for the band its real height covers; take it
                    // whatever that band says then.
                    forced = Some(b2);
                    est = actual.1 - actual.0;
                    continue;
                }
                _ => take = 1,
            }
        }
        let take = take.min(pl.len());
        for lb in pl.iter().take(take) {
            let mut lb = lb.clone();
            lb.top += y;
            lb.bottom += y;
            lines.push(lb);
        }
        let last = &pl[take - 1];
        est = (last.bottom - last.top).max(1.0);
        y += last.bottom;
        let end = lp.lines[take - 1].range.end;
        laid.push(lp);
        hidden.push(hidden_of(&kinds));
        links.push(links_of(&kinds));
        if take == pl.len() {
            return Ok(());
        }
        from += end;
    }
    Ok(())
}
