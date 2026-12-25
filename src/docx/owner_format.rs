//! Formatting from the Word page view's format bar:
//! the owner formats a selection, or the paragraph at the caret, with the same core styling
//! the agent's `format_runs` / `format_paragraphs` ops use ([`super::format`]).
//!
//! A [`Span`] runs from a character of one body paragraph to a character of the same or a
//! later one (layout indexes and offsets, as the light text edit's); both ends are checked
//! against the text the viewer read. Run formatting (font, size, bold, italic, underline,
//! strike, colour, highlight) splits the runs at the selection's edges, so the text outside
//! keeps its runs and every other property of the text inside stays; a paragraph mark inside
//! the selection (and the mark of an empty paragraph at the caret) is formatted too, so new
//! text there follows. Paragraph formatting (alignment, line spacing, space before/after,
//! indent steps or values ([`super::owner_indent`]), paragraph style, bullets and numbering of a
//! kind ([`super::list_kinds`])) covers every paragraph the span
//! touches. A built-in style the file lacks (Title, Heading 1-3, Caption) is added with
//! Word's definition ([`super::builtin_styles`]) in the same edit; other styles are only
//! referenced. A list kind the document defines nowhere gets a definition ([`super::owner_list`]).
//!
//! Refused, with nothing changed, as the light text edit refuses typing
//! ([`super::para_edit`]): fields, notes, tracked changes, content controls, objects and other
//! inline content it does not handle, in any paragraph of the span.
//!
//! [`read_format`] is the bar's readout: the resolved run and paragraph formatting at the
//! caret or over a selection (document defaults, paragraph style, character style, direct
//! formatting, as the page layout resolves them); a property that differs inside the
//! selection reads as `None` (indeterminate).

use crate::verifier::xml::{write_el, El, Node};
use serde::{Deserialize, Serialize};

use super::build::set_ppr;
use super::builtin_styles;
use super::format::{format_para, format_rpr, para_format, run_format, FormatLine};
use super::list_kinds::{kind_of_num, NumberKind};
use super::owner_indent::{set_indents, IndentSet};
use super::owner_list::{
    declare as declare_numbering, list_num_for, list_num_for_kind, numbered_start,
};
use super::para_content::Mode;
use super::para_edit::{
    check_content_in, inspect_in, paragraph_path, LayoutText, ParaError, ParaRefusal,
};
use super::para_split::{at_mut, done};
use super::replace::split_run;
use super::revise::ensure_ppr;
use super::text::{at_path_mut, segments, set_rpr};
use super::{child_val, nth_el, p_style, Document};

use crate::docx_layout::props::{ParaFmt, RunFmt};
use crate::docx_layout::styles::StyleSheet;
use crate::edit_docx::DocEdited;

use crate::xlsx::style_table::Theme;

/// Paragraphs one format action or readout may span.
pub const MAX_FORMAT_PARAS: u32 = 2000;
/// One indent step, twips (Word's 1.27 cm).
const INDENT_STEP: i64 = 720;

/// From character `from_offset` of body paragraph `from` to `to_offset` of `to` (`from <= to`;
/// equal ends are a caret). The texts are the paragraphs' as the viewer read them.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Span {
    pub from: u32,
    pub from_text: String,
    pub from_offset: usize,
    pub to: u32,
    pub to_text: String,
    pub to_offset: usize,
}

/// One format bar action: the properties to set (any subset; usually one).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatChange {
    pub font: Option<String>,
    /// Points.
    pub size: Option<f64>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    /// `RRGGBB`, or `auto`.
    pub color: Option<String>,
    /// `RRGGBB`, or `none`.
    pub highlight: Option<String>,
    /// `left`, `center`, `right`, `justify`.
    pub align: Option<String>,
    /// Line spacing as a multiple of single.
    pub line: Option<f64>,
    /// Points.
    pub space_before: Option<f64>,
    pub space_after: Option<f64>,
    /// Indent steps: 1 more, -1 less.
    pub indent: Option<i32>,
    /// A paragraph style id (or name) of the document.
    pub style: Option<String>,
    /// `bullet` or `number` (toggled), or `none`.
    pub list: Option<String>,
    /// With `list: number`: the numbering kind to set (not toggled).
    pub number_kind: Option<NumberKind>,
    /// Left and right indents, twips.
    pub left_indent: Option<i64>,
    pub right_indent: Option<i64>,
    /// Twips: positive a first-line indent, negative a hanging one, 0 neither.
    pub first_line: Option<i64>,
}

impl FormatChange {
    fn has_run(&self) -> bool {
        self.font.is_some()
            || self.size.is_some()
            || self.bold.is_some()
            || self.italic.is_some()
            || self.underline.is_some()
            || self.strike.is_some()
            || self.color.is_some()
            || self.highlight.is_some()
    }

    fn has_para(&self) -> bool {
        self.align.is_some()
            || self.line.is_some()
            || self.space_before.is_some()
            || self.space_after.is_some()
            || self.indent.is_some()
            || self.style.is_some()
            || self.list.is_some()
            || self.left_indent.is_some()
            || self.right_indent.is_some()
            || self.first_line.is_some()
    }
}

/// A formatted span: the package ready for the gate.
pub struct Formatted {
    pub edited: DocEdited,
}

const HIGHLIGHTS: [(&str, &str); 16] = [
    ("yellow", "FFFF00"),
    ("green", "00FF00"),
    ("cyan", "00FFFF"),
    ("magenta", "FF00FF"),
    ("blue", "0000FF"),
    ("red", "FF0000"),
    ("darkBlue", "000080"),
    ("darkCyan", "008080"),
    ("darkGreen", "008000"),
    ("darkMagenta", "800080"),
    ("darkRed", "800000"),
    ("darkYellow", "808000"),
    ("darkGray", "808080"),
    ("lightGray", "C0C0C0"),
    ("black", "000000"),
    ("white", "FFFFFF"),
];

fn hex6(s: &str) -> Option<String> {
    let c = s.trim().trim_start_matches('#');
    (c.len() == 6 && c.chars().all(|x| x.is_ascii_hexdigit())).then(|| c.to_ascii_uppercase())
}

pub(super) fn bad(m: impl Into<String>) -> ParaError {
    ParaError::Failed(m.into())
}

/// The document's style sheet as the page layout resolves it.
pub(super) fn style_sheet(doc: &mut Document) -> Result<(StyleSheet, Option<El>), ParaError> {
    let main = doc.main.clone();
    let rels = doc.rels_of(&main)?;
    let target = |kind: &str| {
        rels.iter()
            .find(|r| r.kind == kind && !r.external)
            .map(|r| r.target.clone())
    };
    let theme = match target("theme").filter(|p| doc.has_part(p)) {
        Some(p) => Theme::parse(&doc.read_raw(&p)?).unwrap_or_else(|_| Theme::office()),
        None => Theme::office(),
    };
    let root = match target("styles").filter(|p| doc.has_part(p)) {
        Some(p) => Some(doc.doc(&p)?.root.clone()),
        None => None,
    };
    Ok((StyleSheet::new(root.as_ref(), theme.into()), root))
}

/// Paths of body paragraphs `from..=to` (refused when one is missing or in a content control).
pub(super) fn paths(doc: &mut Document, span: &Span) -> Result<Vec<Vec<usize>>, ParaError> {
    if span.to < span.from || span.to - span.from >= MAX_FORMAT_PARAS {
        return Err(bad(format!(
            "select 1–{MAX_FORMAT_PARAS} paragraphs to format"
        )));
    }
    (span.from..=span.to)
        .map(|i| paragraph_path(doc, i))
        .collect()
}

pub(super) fn para_ref<'a>(doc: &'a mut Document, path: &[usize]) -> Result<&'a El, ParaError> {
    let b = doc.block(path[0])?;
    path[1..]
        .iter()
        .try_fold(b, |e, &i| nth_el(e, i))
        .ok_or_else(|| "paragraph path".into())
}

/// The layout range `[a, b)` of paragraph `k` of the span and whether its mark is selected.
pub(super) fn part(span: &Span, k: u32, len: usize) -> (usize, usize, bool) {
    let a = if k == span.from {
        span.from_offset.min(len)
    } else {
        0
    };
    let b = if k == span.to {
        span.to_offset.min(len)
    } else {
        len
    };
    (a, b.max(a), k < span.to || len == 0)
}

/// Splits the run holding run-text index `k` so a run starts there.
fn split_at(p: &mut El, k: usize) {
    let segs = segments(p).1;
    let Some(s) = segs.iter().find(|s| k >= s.start && k < s.start + s.len) else {
        return;
    };
    let off = if s.is_text { k - s.start } else { 0 };
    split_run(at_path_mut(p, &s.path), s.run, s.item, off);
}

/// Child paths (container path, run index) of the runs holding run text `[s, e)`.
pub(super) fn runs_in(p: &El, s: usize, e: usize) -> Vec<(Vec<usize>, usize)> {
    let mut out: Vec<(Vec<usize>, usize)> = Vec::new();
    for g in segments(p).1 {
        let inside = g.len > 0 && g.start < e && g.start + g.len > s;
        if inside && !out.iter().any(|(path, r)| *path == g.path && *r == g.run) {
            out.push((g.path, g.run));
        }
    }
    out
}

/// The run's `w:rPr`, created when missing.
fn rpr_mut(r: &mut El) -> &mut El {
    if r.child("rPr").is_none() {
        r.children.insert(0, Node::El(El::new("w:rPr")));
    }
    r.child_mut("rPr").expect("rPr")
}

/// The validated run part of a change.
pub(super) struct RunChange {
    base: Option<super::format::RunFormat>,
    strike: Option<bool>,
    auto_color: bool,
    highlight: Option<Option<String>>,
    /// The toggles the change turns off (`b`, `i`, `u`, `strike`).
    off: Vec<&'static str>,
}

pub(super) fn run_change(c: &FormatChange) -> Result<RunChange, ParaError> {
    let hex = match c.color.as_deref() {
        None | Some("auto") => None,
        Some(x) => {
            Some(hex6(x).ok_or_else(|| bad(format!("colour '{x}' must be RRGGBB or auto")))?)
        }
    };
    let base = if c.font.is_some()
        || c.size.is_some()
        || c.bold.is_some()
        || c.italic.is_some()
        || c.underline.is_some()
        || hex.is_some()
    {
        Some(
            run_format(
                c.size,
                c.font.as_deref(),
                c.bold,
                c.italic,
                c.underline,
                hex.as_deref(),
            )
            .map_err(bad)?,
        )
    } else {
        None
    };
    let highlight = match c.highlight.as_deref() {
        None => None,
        Some("none") => Some(None),
        Some(x) => Some(Some(hex6(x).ok_or_else(|| {
            bad(format!("highlight '{x}' must be RRGGBB or none"))
        })?)),
    };
    let off = [
        (c.bold, "b"),
        (c.italic, "i"),
        (c.underline, "u"),
        (c.strike, "strike"),
    ]
    .into_iter()
    .filter(|(v, _)| *v == Some(false))
    .map(|(_, k)| k)
    .collect();
    Ok(RunChange {
        base,
        strike: c.strike,
        auto_color: c.color.as_deref() == Some("auto"),
        highlight,
        off,
    })
}

/// The run format the styles give a run (or paragraph mark) with properties `rpr`: the
/// paragraph's `base` and the run's character style, without its direct formatting.
fn inherited(sheet: &StyleSheet, base: &RunFmt, rpr: Option<&El>) -> RunFmt {
    let mut f = base.clone();
    if let Some(cs) = rpr.and_then(|r| child_val(r, "rStyle")) {
        sheet.apply_char_style(&cs, &mut f);
    }
    f
}

/// Removes from `holder`'s `w:rPr` the toggles `rc` turned off where the styles leave them off
/// anyway, and the `w:rPr` when that empties it: bold then not bold gives back the run (WB-fix).
fn drop_plain_offs(holder: &mut El, rc: &RunChange, styled: &RunFmt) {
    let Some(rpr) = holder.child_mut("rPr") else {
        return;
    };
    let plain = |k: &str| match k {
        "b" | "bCs" => rc.off.contains(&"b") && !styled.bold,
        "i" | "iCs" => rc.off.contains(&"i") && !styled.italic,
        "u" => rc.off.contains(&"u") && !styled.underline,
        "strike" => rc.off.contains(&"strike") && !styled.strike,
        _ => false,
    };
    let off = |e: &El| match super::attr(e, "val") {
        Some(v) => matches!(v, "0" | "false" | "off" | "none"),
        None => false,
    };
    rpr.children
        .retain(|n| !matches!(n, Node::El(e) if plain(e.local()) && off(e)));
    if rpr.attrs.is_empty() && !rpr.children.iter().any(|n| matches!(n, Node::El(_))) {
        holder
            .children
            .retain(|n| !matches!(n, Node::El(e) if e.local() == "rPr"));
    }
}

fn apply_run(rpr: &mut El, rc: &RunChange) {
    if let Some(f) = &rc.base {
        format_rpr(rpr, f);
    }
    if let Some(on) = rc.strike {
        set_rpr(rpr, "dstrike", None);
        set_rpr(
            rpr,
            "strike",
            Some(if on {
                El::new("w:strike")
            } else {
                El::new("w:strike").with_attr("w:val", "0")
            }),
        );
    }
    if rc.auto_color {
        set_rpr(
            rpr,
            "color",
            Some(El::new("w:color").with_attr("w:val", "auto")),
        );
    }
    if let Some(h) = &rc.highlight {
        set_rpr(rpr, "highlight", None);
        set_rpr(rpr, "shd", None);
        match h.as_deref().map(|x| {
            HIGHLIGHTS
                .iter()
                .find(|(_, v)| *v == x)
                .map(|(n, _)| *n)
                .ok_or(x)
        }) {
            None => {}
            Some(Ok(name)) => set_rpr(
                rpr,
                "highlight",
                Some(El::new("w:highlight").with_attr("w:val", name)),
            ),
            Some(Err(fill)) => set_rpr(
                rpr,
                "shd",
                Some(
                    El::new("w:shd")
                        .with_attr("w:val", "clear")
                        .with_attr("w:color", "auto")
                        .with_attr("w:fill", fill),
                ),
            ),
        }
    }
}

/// Formats run text `[s, e)` of `p` (runs split at the edges) and, with `mark`, its mark. With
/// `styles` (the sheet and the paragraph's run format) a toggle turned off where the styles
/// leave it off is removed, not written as off.
pub(super) fn format_part(
    p: &mut El,
    s: usize,
    e: usize,
    mark: bool,
    rc: &RunChange,
    styles: Option<(&StyleSheet, &RunFmt)>,
) {
    if s < e {
        split_at(p, e);
        split_at(p, s);
        for (path, run) in runs_in(p, s, e) {
            if let Some(Node::El(r)) = at_path_mut(p, &path).children.get_mut(run) {
                let styled = styles.map(|(sheet, base)| inherited(sheet, base, r.child("rPr")));
                apply_run(rpr_mut(r), rc);
                if let Some(f) = styled {
                    drop_plain_offs(r, rc, &f);
                }
            }
        }
    }
    if mark {
        let ppr = ensure_ppr(p);
        if ppr.child("rPr").is_none() {
            set_ppr(ppr, "rPr", Some(El::new("w:rPr")));
        }
        apply_run(ppr.child_mut("rPr").expect("rPr"), rc);
        if let Some((sheet, base)) = styles {
            let styled = inherited(sheet, base, ppr.child("rPr"));
            drop_plain_offs(ppr, rc, &styled);
        }
    }
}

/// The resolved paragraph formatting of `p`.
pub(super) fn para_fmt(sheet: &mut StyleSheet, p: &El) -> (ParaFmt, RunFmt) {
    let style = p_style(p);
    let (mut pf, rf) = sheet.para(style.as_deref(), None);
    if let Some(ppr) = p.child("pPr") {
        pf.apply(ppr, &sheet.theme);
    }
    (pf, rf)
}

/// The list kind of a resolved paragraph (`bullet`, `number`, `none`).
pub(super) fn list_kind(styles: &super::styles::Styles, pf: &ParaFmt) -> &'static str {
    match &pf.num {
        Some((id, lvl)) if id != "0" && styles.nums.contains_key(id) => {
            if styles.is_bullet(id, *lvl) {
                "bullet"
            } else {
                "number"
            }
        }
        _ => "none",
    }
}

/// The validated paragraph part of a change.
fn para_change(c: &FormatChange) -> Result<Option<super::format::ParaFormat>, ParaError> {
    if c.align.is_none() && c.line.is_none() && c.space_before.is_none() && c.space_after.is_none()
    {
        return Ok(None);
    }
    let line = c.line.map(|v| FormatLine {
        rule: "auto".into(),
        value: v,
    });
    para_format(
        c.align.as_deref(),
        c.space_before,
        c.space_after,
        line.as_ref(),
        None,
        None,
        None,
        None,
    )
    .map(Some)
    .map_err(bad)
}

fn set_indent(p: &mut El, left: i64) {
    let ppr = ensure_ppr(p);
    let mut ind = ppr
        .child("ind")
        .cloned()
        .unwrap_or_else(|| El::new("w:ind"));
    ind.attrs.retain(|(k, _)| {
        !matches!(
            crate::verifier::xml::local(k),
            "left" | "start" | "leftChars" | "startChars"
        )
    });
    ind.set("w:left", &left.to_string());
    set_ppr(ppr, "ind", Some(ind));
}

fn set_list(p: &mut El, num: Option<&str>, style_has_num: bool) {
    let ppr = ensure_ppr(p);
    match num {
        Some(id) => {
            let lvl = ppr
                .child("numPr")
                .and_then(|n| child_val(n, "ilvl"))
                .unwrap_or_else(|| "0".into());
            let np = El::new("w:numPr")
                .with_child(El::new("w:ilvl").with_attr("w:val", &lvl))
                .with_child(El::new("w:numId").with_attr("w:val", id));
            set_ppr(ppr, "numPr", Some(np));
        }
        None if style_has_num => {
            set_ppr(
                ppr,
                "numPr",
                Some(El::new("w:numPr").with_child(El::new("w:numId").with_attr("w:val", "0"))),
            );
        }
        None => set_ppr(ppr, "numPr", None),
    }
}

fn xml_of(e: &El) -> String {
    let mut s = String::new();
    write_el(e, &mut s);
    s
}

/// The resolved formatting of the paragraph before body paragraph `from`, if any.
fn prev_fmt(doc: &mut Document, sheet: &mut StyleSheet, from: u32) -> Option<ParaFmt> {
    let path = paragraph_path(doc, from.checked_sub(1)?).ok()?;
    para_ref(doc, &path).ok().map(|e| para_fmt(sheet, e).0)
}

/// Applies `change` to `span` of the document `input` (see the module docs).
pub fn format_span(
    input: &[u8],
    span: &Span,
    change: &FormatChange,
) -> Result<Formatted, ParaError> {
    if !change.has_run() && !change.has_para() {
        return Err(bad("nothing to format"));
    }
    let rc = run_change(change)?;
    let pc = para_change(change)?;
    if change.indent.is_some_and(|n| n == 0 || n.abs() > 10) {
        return Err(bad("'indent' must be a step from -10 to 10, not 0"));
    }
    let indents = IndentSet::checked(change.left_indent, change.right_indent, change.first_line)?;
    if indents.is_some() && change.indent.is_some() {
        return Err(bad("'indent' steps and indent values exclude each other"));
    }
    if change.number_kind.is_some() && change.list.as_deref() != Some("number") {
        return Err(bad("'numberKind' needs 'list': 'number'"));
    }
    let list = match change.list.as_deref() {
        None => None,
        Some(k @ ("bullet" | "number" | "none")) => Some(k),
        Some(o) => {
            return Err(bad(format!(
                "'list' must be bullet, number or none, not '{o}'"
            )))
        }
    };
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.report_blocks()?;
    let paths = paths(&mut doc, span)?;
    // A built-in style the file lacks gets Word's definition (declared with the edit below).
    let added_style = match change.style.as_deref().and_then(builtin_styles::find) {
        Some(b) => builtin_styles::ensure(&mut doc, b)?.and_then(|e| e.added_to),
        None => None,
    };
    let styles = doc.styles()?.clone();
    let style = match change.style.as_deref() {
        None => None,
        Some(s) => {
            let id = styles.resolve(s.trim(), "paragraph").map_err(bad)?;
            Some((
                styles
                    .default_of("paragraph")
                    .map(|d| d.id == id)
                    .unwrap_or(false),
                id,
            ))
        }
    };
    let (mut sheet, _) = style_sheet(&mut doc)?;
    let n = paths.len();
    // The span in the final view (the markup view's texts hold deleted text, WT1).
    let first = para_ref(&mut doc, &paths[0])?.clone();
    let last = para_ref(&mut doc, &paths[n - 1])?;
    let span = &super::para_tracked::final_span(span, &first, last)?;
    // Checks first: nothing is changed unless every paragraph may be formatted.
    let mut lens = Vec::with_capacity(n);
    let mut fmts = Vec::with_capacity(n);
    let mut bases = Vec::with_capacity(n);
    let para_n = if n > 1 && span.to_offset == 0 {
        n - 1
    } else {
        n
    };
    for (k, path) in paths.iter().enumerate() {
        let p = para_ref(&mut doc, path)?;
        if k == 0 {
            inspect_in(p, &span.from_text, Mode::Tracked)?;
        }
        if k == n - 1 {
            inspect_in(p, &span.to_text, Mode::Tracked)?;
        }
        check_content_in(p, Mode::Tracked)?;
        let (a, b, mark) = super::para_notes::span_part(p, span, span.from + k as u32);
        super::para_tracked::check_format(
            p,
            LayoutText::of(p).bounds(a, b),
            change.has_run(),
            mark,
            k < para_n && change.has_para(),
        )?;
        lens.push(LayoutText::of(p).text.chars().count());
        let (pf, base) = para_fmt(&mut sheet, p);
        fmts.push(pf);
        bases.push(base);
    }
    // Paragraph actions skip a last paragraph the selection only reaches the start of.
    let mut num_part = None;
    let list_num = match (list, change.number_kind) {
        (Some("number"), Some(want)) => {
            let mut on = true;
            for f in &fmts[..para_n] {
                let id = f.num.as_ref().map(|n| n.0.clone()).unwrap_or_default();
                on &= list_kind(&styles, f) == "number" && kind_of_num(&mut doc, &id) == Some(want);
            }
            if on {
                None
            } else {
                let (mut id, mut part) = list_num_for_kind(&mut doc, want)?;
                // A list of the same kind just above goes on; a reused definition restarts at 1.
                if part.is_none() {
                    let prev = prev_fmt(&mut doc, &mut sheet, span.from);
                    let prev_id = prev.as_ref().and_then(|p| p.num.clone()).map(|n| n.0);
                    match prev_id {
                        Some(p) if kind_of_num(&mut doc, &p) == Some(want) => id = p,
                        _ => (id, part) = numbered_start(&mut doc, id, None)?,
                    }
                }
                num_part = part;
                Some(Some(id))
            }
        }
        (Some(kind @ ("bullet" | "number")), _) => {
            let on = fmts[..para_n].iter().all(|f| list_kind(&styles, f) == kind);
            if on {
                Some(None)
            } else {
                let (mut id, mut part) = list_num_for(&mut doc, kind)?;
                // A numbered list started here continues the list just above, else restarts at 1.
                if kind == "number" && part.is_none() {
                    let prev = prev_fmt(&mut doc, &mut sheet, span.from);
                    (id, part) = numbered_start(&mut doc, id, prev.as_ref())?;
                }
                num_part = part;
                Some(Some(id))
            }
        }
        (Some(_), _) => Some(None),
        (None, _) => None,
    };
    let mut changed = false;
    for (k, path) in paths.iter().enumerate() {
        let idx = span.from + k as u32;
        let block = doc.block_mut(path[0])?;
        let p = at_mut(block, &path[1..])?;
        let before = xml_of(p);
        if change.has_run() {
            let (a, b, mark) = super::para_notes::span_part(p, span, idx);
            let lt = LayoutText::of(p);
            let (s, e) = lt.bounds(a, b);
            format_part(p, s, e, mark, &rc, Some((&sheet, &bases[k])));
        }
        if k < para_n {
            if let Some(f) = &pc {
                format_para(p, f, None);
            }
            if let Some(step) = change.indent {
                let cur = (fmts[k].ind_left * 20.0).round() as i64;
                let next = if step > 0 {
                    (cur.div_euclid(INDENT_STEP) + i64::from(step)) * INDENT_STEP
                } else {
                    let down = if cur.rem_euclid(INDENT_STEP) == 0 {
                        cur.div_euclid(INDENT_STEP) + i64::from(step)
                    } else {
                        cur.div_euclid(INDENT_STEP) + i64::from(step) + 1
                    };
                    down * INDENT_STEP
                };
                let next = next.clamp(0, 31_680);
                if next != cur {
                    set_indent(p, next);
                }
            }
            if let Some(set) = &indents {
                set_indents(p, set, &mut sheet, fmts[k].num.is_some());
            }
            if let Some((default, id)) = &style {
                let ppr = ensure_ppr(p);
                set_ppr(
                    ppr,
                    "pStyle",
                    (!default).then(|| El::new("w:pStyle").with_attr("w:val", id)),
                );
            }
            if let Some(num) = &list_num {
                let style_has_num = p_style(p)
                    .or_else(|| styles.default_of("paragraph").map(|d| d.id.clone()))
                    .and_then(|s| styles.style_num(&s))
                    .is_some();
                set_list(p, num.as_deref(), style_has_num);
            }
            if p.child("pPr").is_some_and(|x| x.els().next().is_none()) {
                p.children
                    .retain(|c| !matches!(c, Node::El(e) if e.local() == "pPr"));
            }
        }
        changed |= xml_of(p) != before;
    }
    if !changed && added_style.is_none() {
        return Err(ParaRefusal::NoChange.into());
    }
    let what = if n == 1 {
        format!("paragraph {}", span.from + 1)
    } else {
        format!("paragraphs {}–{}", span.from + 1, span.to + 1)
    };
    let mut edited = done(&mut doc, blocks_before, format!("formatted {what}"))?;
    declare_numbering(&mut edited.scope, num_part);
    edited.scope.stories.extend(added_style);
    edited.bytes = doc.save()?;
    Ok(Formatted { edited })
}

/// Gives characters `[from, to)` of body paragraph `index`, read as `text`, the run format
/// `change`, as [`format_span`] does. `sheet` are the document's styles.
pub(super) fn format_runs_in(
    doc: &mut Document,
    sheet: &mut StyleSheet,
    index: u32,
    text: &str,
    (from, to): (usize, usize),
    change: &FormatChange,
) -> Result<(), ParaError> {
    if change.has_para() || !change.has_run() || from >= to || to > text.chars().count() {
        return Err(bad("typed text takes a run format only"));
    }
    let rc = run_change(change)?;
    let path = paragraph_path(doc, index)?;
    let block = doc.block_mut(path[0])?;
    let p = at_mut(block, &path[1..])?;
    let span = Span {
        from: index,
        from_text: text.to_string(),
        from_offset: from,
        to: index,
        to_text: text.to_string(),
        to_offset: to,
    };
    let span = super::para_tracked::final_span(&span, p, p)?;
    inspect_in(p, &span.from_text, Mode::Tracked)?;
    let (a, b, mark) = super::para_notes::span_part(p, &span, index);
    let (s, e) = LayoutText::of(p).bounds(a, b);
    super::para_tracked::check_format(p, (s, e), true, mark, false)?;
    let (_, base) = para_fmt(sheet, p);
    format_part(p, s, e, mark, &rc, Some((&*sheet, &base)));
    Ok(())
}

#[path = "format_readout.rs"]
mod readout;
pub use readout::{read_format, FormatReadout, StyleChoice};

#[cfg(test)]
#[path = "owner_format_tests.rs"]
mod tests;
