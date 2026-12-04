//! The format bar's readout (TASK-862): the resolved run and paragraph formatting at the
//! caret or over a selection, as the page layout resolves it (document defaults, paragraph
//! style, character style, direct formatting); a property that differs inside the selection
//! reads as `None`. Split from [`super`] for size.

use crate::verifier::xml::{El, Node};
use serde::Serialize;

use super::super::list_kinds::{kind_of_num, NumberKind};
use super::{list_kind, para_fmt, para_ref, paths, runs_in, style_sheet, Span};
use crate::color::Rgba;
use crate::docx::builtin_styles::PICKER;
use crate::docx::para_edit::{LayoutText, ParaError};
use crate::docx::text::{path_ref, segments};
use crate::docx::{attr, child_val, p_style, Document};
use crate::docx_layout::props::{LineRule, RunFmt};
use crate::docx_layout::styles::StyleSheet;
use crate::text::Align;

/// Paragraph styles the picker lists at most.
const MAX_STYLES: usize = 60;

fn rgb_hex(c: Rgba) -> String {
    format!("{:06X}", c.0 >> 8)
}

/// A paragraph style the picker offers.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StyleChoice {
    pub id: String,
    pub name: String,
    /// `normal`, `title`, `heading1`…`heading3`, `caption` for Word's built-in ones (shown translated).
    pub builtin: Option<String>,
}

/// The format bar's readout; `None` where the selection is mixed.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FormatReadout {
    pub font: Option<String>,
    pub size: Option<f32>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    /// `RRGGBB` or `auto`.
    pub color: Option<String>,
    /// `RRGGBB` or `none`.
    pub highlight: Option<String>,
    /// `left`, `center`, `right`, `justify`.
    pub align: Option<String>,
    /// Multiple of single line spacing (None also for exact / at-least spacing).
    pub line: Option<f32>,
    pub space_before: Option<f32>,
    pub space_after: Option<f32>,
    /// Left indent, points.
    pub indent_left: Option<f32>,
    /// Right indent, points.
    pub indent_right: Option<f32>,
    /// Points: positive a first-line indent, negative a hanging one.
    pub indent_first: Option<f32>,
    /// Paragraph style id.
    pub style: Option<String>,
    /// `bullet`, `number` or `none`.
    pub list: Option<String>,
    /// The list level (0–8) of the paragraphs in a list, when they share one.
    pub list_level: Option<u32>,
    /// The numbering kind of the paragraphs' numbered list, when they share one of the picker's.
    pub number_kind: Option<NumberKind>,
    pub styles: Vec<StyleChoice>,
    /// The list buttons can be used (a document with no such list gets one).
    pub can_bullet: bool,
    pub can_number: bool,
}

/// A value over the selection: none seen yet, one value, or mixed.
enum Agg<T> {
    Empty,
    One(T),
    Mixed,
}

impl<T: PartialEq> Agg<T> {
    fn add(&mut self, v: T) {
        match self {
            Agg::Empty => *self = Agg::One(v),
            Agg::One(x) if *x == v => {}
            _ => *self = Agg::Mixed,
        }
    }

    fn get(self) -> Option<T> {
        match self {
            Agg::One(v) => Some(v),
            _ => None,
        }
    }
}

/// The run element of run-text index `k` of `p`, if any.
fn run_at(p: &El, k: usize) -> Option<&El> {
    let g = segments(p)
        .1
        .into_iter()
        .find(|g| k >= g.start && k < g.start + g.len)?;
    match path_ref(p, &g.path).children.get(g.run) {
        Some(Node::El(r)) => Some(r),
        _ => None,
    }
}

/// Runs of `p` overlapping run text `[s, e)`.
fn runs_over(p: &El, s: usize, e: usize) -> Vec<&El> {
    runs_in(p, s, e)
        .into_iter()
        .filter_map(|(path, run)| match path_ref(p, &path).children.get(run) {
            Some(Node::El(r)) => Some(r),
            _ => None,
        })
        .collect()
}

fn run_fmt(sheet: &StyleSheet, base: &RunFmt, rpr: Option<&El>) -> RunFmt {
    let mut f = base.clone();
    if let Some(r) = rpr {
        if let Some(cs) = child_val(r, "rStyle") {
            sheet.apply_char_style(&cs, &mut f);
        }
        f.apply(r, &sheet.theme);
    }
    f
}

fn align_name(a: Align) -> &'static str {
    match a {
        Align::Center => "center",
        Align::Right => "right",
        Align::Justify | Align::Distributed => "justify",
        _ => "left",
    }
}

fn builtin_key(name: &str) -> Option<&'static str> {
    let k: String = name
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    Some(match k.as_str() {
        "normal" => "normal",
        "title" => "title",
        "heading1" => "heading1",
        "heading2" => "heading2",
        "heading3" => "heading3",
        "caption" => "caption",
        _ => return None,
    })
}

/// Paragraph styles for the picker: the built-in ones the document has first (Normal, Title,
/// Heading 1–3), then its quick styles and the styles its body uses.
fn style_choices(root: Option<&El>, used: &[String]) -> Vec<StyleChoice> {
    let Some(root) = root else { return Vec::new() };
    let mut builtin: Vec<(usize, StyleChoice)> = Vec::new();
    let mut other: Vec<StyleChoice> = Vec::new();
    for e in root
        .els()
        .filter(|e| e.local() == "style" && attr(e, "type").unwrap_or("paragraph") == "paragraph")
    {
        let Some(id) = attr(e, "styleId") else {
            continue;
        };
        let name = child_val(e, "name").unwrap_or_else(|| id.to_string());
        let key = builtin_key(&name).or_else(|| builtin_key(id));
        let hidden = e.child("semiHidden").is_some() || e.child("hidden").is_some();
        let choice = StyleChoice {
            id: id.to_string(),
            name: name.clone(),
            builtin: key.map(String::from),
        };
        if let Some(k) = key {
            let rank = [
                "normal", "title", "heading1", "heading2", "heading3", "caption",
            ]
            .iter()
            .position(|x| *x == k)
            .unwrap_or(9);
            if !builtin.iter().any(|(_, c)| c.builtin.as_deref() == Some(k)) {
                builtin.push((rank, choice));
            }
        } else if (!hidden && e.child("qFormat").is_some()) || used.iter().any(|u| u == id) {
            other.push(choice);
        }
    }
    // Word's own styles the file lacks are offered too: using one adds its definition.
    for (rank, m) in PICKER.iter().enumerate() {
        if !builtin
            .iter()
            .any(|(_, c)| c.builtin.as_deref() == Some(m.key))
        {
            builtin.push((
                rank + 1,
                StyleChoice {
                    id: m.id.into(),
                    name: m.name.into(),
                    builtin: Some(m.key.into()),
                },
            ));
        }
    }
    builtin.sort_by_key(|(r, _)| *r);
    other.sort_by_key(|a| a.name.to_lowercase());
    builtin
        .into_iter()
        .map(|(_, c)| c)
        .chain(other)
        .take(MAX_STYLES)
        .collect()
}

/// The resolved formatting at the caret or over `span` of `input` (see the module docs). The
/// paragraph texts are not checked: a readout only reads.
pub fn read_format(input: &[u8], span: &Span) -> Result<FormatReadout, ParaError> {
    let mut doc = Document::open(input.to_vec())?;
    let paths = paths(&mut doc, span)?;
    let styles = doc.styles()?.clone();
    let (mut sheet, root) = style_sheet(&mut doc)?;
    let default_style = styles.default_of("paragraph").map(|d| d.id.clone());
    let mut used: Vec<String> = Vec::new();
    doc.body()?.walk(&mut |e| {
        if e.local() == "pStyle" {
            if let Some(v) = attr(e, "val") {
                if !used.iter().any(|u| u == v) && used.len() < 200 {
                    used.push(v.to_string());
                }
            }
        }
    });
    let (
        mut font,
        mut size,
        mut bold,
        mut italic,
        mut underline,
        mut strike,
        mut color,
        mut highlight,
    ) = (
        Agg::Empty,
        Agg::Empty,
        Agg::Empty,
        Agg::Empty,
        Agg::Empty,
        Agg::Empty,
        Agg::Empty,
        Agg::Empty,
    );
    let (mut align, mut line, mut before, mut after, mut indent, mut style, mut list, mut level) = (
        Agg::Empty,
        Agg::Empty,
        Agg::Empty,
        Agg::Empty,
        Agg::Empty,
        Agg::Empty,
        Agg::Empty,
        Agg::Empty,
    );
    let (mut right, mut first, mut kinds) = (Agg::Empty, Agg::Empty, Agg::Empty);
    let n = paths.len();
    let para_n = if n > 1 && span.to_offset == 0 {
        n - 1
    } else {
        n
    };
    let caret = span.from == span.to && span.from_offset == span.to_offset;
    let mut runs_seen = 0usize;
    let mut marks: Vec<RunFmt> = Vec::new();
    for (k, path) in paths.iter().enumerate() {
        let idx = span.from + k as u32;
        let p = para_ref(&mut doc, path)?.clone();
        let (pf, base) = para_fmt(&mut sheet, &p);
        if k < para_n {
            align.add(align_name(pf.align));
            line.add(match pf.line {
                LineRule::Auto(m) => Some((m * 100.0).round() / 100.0),
                _ => None,
            });
            before.add(pf.before);
            after.add(pf.after);
            indent.add(pf.ind_left);
            right.add(pf.ind_right);
            first.add(pf.first_line);
            style.add(
                p_style(&p)
                    .or_else(|| default_style.clone())
                    .unwrap_or_default(),
            );
            let kind = list_kind(&styles, &pf);
            list.add(kind);
            if kind != "none" {
                level.add(pf.num.as_ref().map(|n| n.1));
            }
            kinds.add(match (&pf.num, kind) {
                (Some((id, _)), "number") => kind_of_num(&mut doc, id),
                _ => None,
            });
        }
        let lt = LayoutText::of(&p);
        let len = lt.text.chars().count();
        let mut fmts: Vec<RunFmt> = Vec::new();
        if caret {
            let at = super::super::para_notes::span_part(&p, span, idx)
                .0
                .min(len);
            let k = if at > 0 {
                lt.char_at(at - 1)
            } else {
                lt.char_at(0)
            };
            if let Some(r) = k.and_then(|k| run_at(&p, k)) {
                fmts.push(run_fmt(&sheet, &base, r.child("rPr")));
            }
        } else {
            let (a, b, _) = super::super::para_notes::span_part(&p, span, idx);
            let (s, e) = lt.bounds(a, b);
            for r in runs_over(&p, s, e) {
                if runs_seen > 20_000 {
                    break;
                }
                runs_seen += 1;
                fmts.push(run_fmt(&sheet, &base, r.child("rPr")));
            }
        }
        if fmts.is_empty() {
            marks.push(run_fmt(
                &sheet,
                &base,
                p.child("pPr").and_then(|x| x.child("rPr")),
            ));
        }
        for f in fmts {
            add_run(
                &f,
                &mut font,
                &mut size,
                &mut bold,
                &mut italic,
                &mut underline,
                &mut strike,
                &mut color,
                &mut highlight,
            );
        }
    }
    // Only paragraph marks selected (empty paragraphs): their formatting.
    if matches!(font, Agg::Empty) {
        for f in &marks {
            add_run(
                f,
                &mut font,
                &mut size,
                &mut bold,
                &mut italic,
                &mut underline,
                &mut strike,
                &mut color,
                &mut highlight,
            );
        }
    }
    Ok(FormatReadout {
        font: font.get(),
        size: size.get(),
        bold: bold.get(),
        italic: italic.get(),
        underline: underline.get(),
        strike: strike.get(),
        color: color.get(),
        highlight: highlight.get(),
        align: align.get().map(String::from),
        line: line.get().flatten(),
        space_before: before.get(),
        space_after: after.get(),
        indent_left: indent.get(),
        indent_right: right.get(),
        indent_first: first.get(),
        style: style.get().filter(|s| !s.is_empty()),
        list: list.get().map(String::from),
        list_level: level.get().flatten(),
        number_kind: kinds.get().flatten(),
        styles: style_choices(root.as_ref(), &used),
        can_bullet: true,
        can_number: true,
    })
}

#[allow(clippy::too_many_arguments)]
fn add_run(
    f: &RunFmt,
    font: &mut Agg<String>,
    size: &mut Agg<f32>,
    bold: &mut Agg<bool>,
    italic: &mut Agg<bool>,
    underline: &mut Agg<bool>,
    strike: &mut Agg<bool>,
    color: &mut Agg<String>,
    highlight: &mut Agg<String>,
) {
    font.add(f.font.clone());
    size.add((f.size * 2.0).round() / 2.0);
    bold.add(f.bold);
    italic.add(f.italic);
    underline.add(f.underline);
    strike.add(f.strike);
    color.add(f.color.map(rgb_hex).unwrap_or_else(|| "auto".into()));
    highlight.add(f.highlight.map(rgb_hex).unwrap_or_else(|| "none".into()));
}
