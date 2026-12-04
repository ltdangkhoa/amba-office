//! Formatting of existing content (TASK-849): `format_paragraphs` merges alignment, spacing,
//! line spacing, indents and keep/page-break flags into each paragraph's `w:pPr`;
//! `format_runs` merges size, font, bold, italic, underline and colour into every run's
//! `w:rPr` and into the paragraph marks (`w:pPr/w:rPr`, so empty lines follow). Both take a
//! [`Target`] and reach paragraphs inside tables and block-level content controls. Field
//! codes (runs between `fldChar begin` and `separate`, `instrText`) are never touched, nor
//! is a paragraph's section break (`w:sectPr`). `insert_page_break` inserts a paragraph that
//! holds only `<w:br w:type="page"/>` before a block. With tracked changes the old
//! properties are kept in `w:pPrChange` / `w:rPrChange` and the page-break paragraph is an
//! insertion.

use crate::verifier::xml::{local, El, Node};
use serde::Deserialize;
use serde_json::Value;

use super::apply::{clip, Run};
use super::build::set_ppr;
use super::revise::{ensure_ppr, Rev};
use super::select::{self, ParaSel};
use super::text::{at_path_mut, para_text, set_rpr};
use crate::opc::EResult;

/// Which blocks a format op covers: `{"block": i}`, `{"blocks": [from, to]}` (inclusive,
/// 1-based), `{"heading": "…", "occurrence"?: n}` (the heading and its section up to the
/// next heading of the same or a higher level) or `"body"` (every block).
#[derive(Debug, Clone, Deserialize)]
#[serde(try_from = "Value")]
pub enum Target {
    Block(usize),
    Blocks(usize, usize),
    Heading {
        heading: String,
        occurrence: Option<usize>,
    },
    Body,
}

const TARGET_SHAPE: &str =
    r#"'target' must be {"block": n}, {"blocks": [from, to]}, {"heading": "…"} or "body""#;

impl TryFrom<Value> for Target {
    type Error = String;
    fn try_from(v: Value) -> Result<Self, String> {
        let pos = |x: &Value| x.as_u64().filter(|n| *n >= 1).map(|n| n as usize);
        match &v {
            Value::String(s) if s == "body" => Ok(Target::Body),
            Value::Object(o) if o.len() == 1 && o.contains_key("block") => pos(&o["block"])
                .map(Target::Block)
                .ok_or_else(|| "'target.block' must be a block number from 1".into()),
            Value::Object(o) if o.len() == 1 && o.contains_key("blocks") => {
                match o["blocks"]
                    .as_array()
                    .map(|a| a.iter().map(pos).collect::<Vec<_>>())
                {
                    Some(a) if a.len() == 2 && a.iter().all(Option::is_some) => {
                        Ok(Target::Blocks(a[0].unwrap(), a[1].unwrap()))
                    }
                    _ => Err("'target.blocks' must be [from, to], block numbers from 1".into()),
                }
            }
            Value::Object(o)
                if o.contains_key("heading")
                    && o.keys().all(|k| k == "heading" || k == "occurrence") =>
            {
                let heading = o["heading"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .ok_or("'target.heading' must be the heading's text or numbering")?
                    .to_string();
                let occurrence = match o.get("occurrence") {
                    None | Some(Value::Null) => None,
                    Some(x) => Some(pos(x).ok_or("'target.occurrence' must be a number from 1")?),
                };
                Ok(Target::Heading {
                    heading,
                    occurrence,
                })
            }
            _ => Err(TARGET_SHAPE.into()),
        }
    }
}

/// Line spacing: `auto` takes a multiple (1.15 → `w:line="276" w:lineRule="auto"`),
/// `exact` and `at_least` take points.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FormatLine {
    pub rule: String,
    pub value: f64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndentMm {
    #[serde(default)]
    pub left: Option<f64>,
    #[serde(default)]
    pub right: Option<f64>,
    #[serde(default)]
    pub first_line: Option<f64>,
    #[serde(default)]
    pub hanging: Option<f64>,
}

/// Paragraph formatting in WordprocessingML units (twips), validated.
#[derive(Debug, Default)]
pub(crate) struct ParaFormat {
    jc: Option<&'static str>,
    before: Option<i64>,
    after: Option<i64>,
    line: Option<(i64, &'static str)>,
    ind: [Option<i64>; 4],
    keep_next: Option<bool>,
    keep_lines: Option<bool>,
    page_break_before: Option<bool>,
}

/// Run formatting, validated (`size` in half-points).
#[derive(Debug, Default)]
pub(crate) struct RunFormat {
    size: Option<String>,
    font: Option<String>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    color: Option<String>,
}

fn ranged(what: &str, v: f64, lo: f64, hi: f64, unit: &str) -> EResult<f64> {
    if !v.is_finite() || v < lo || v > hi {
        return Err(format!(
            "{what} {v} {unit} is out of range ({lo}–{hi} {unit})"
        ));
    }
    Ok(v)
}

fn mm(v: f64) -> i64 {
    (v * 1440.0 / 25.4).round() as i64
}

fn pt(v: f64) -> i64 {
    (v * 20.0).round() as i64
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn para_format(
    align: Option<&str>,
    before: Option<f64>,
    after: Option<f64>,
    line: Option<&FormatLine>,
    indent: Option<&IndentMm>,
    keep_next: Option<bool>,
    keep_lines: Option<bool>,
    page_break_before: Option<bool>,
) -> EResult<ParaFormat> {
    let mut f = ParaFormat {
        keep_next,
        keep_lines,
        page_break_before,
        ..Default::default()
    };
    f.jc = match align {
        None => None,
        Some("left") => Some("left"),
        Some("center") => Some("center"),
        Some("right") => Some("right"),
        Some("justify") => Some("both"),
        Some(o) => {
            return Err(format!(
                "'align' must be left, center, right or justify, not '{o}'"
            ))
        }
    };
    f.before = before
        .map(|v| ranged("space_before_pt", v, 0.0, 1584.0, "pt").map(pt))
        .transpose()?;
    f.after = after
        .map(|v| ranged("space_after_pt", v, 0.0, 1584.0, "pt").map(pt))
        .transpose()?;
    f.line = match line {
        None => None,
        Some(l) => Some(match l.rule.as_str() {
            "auto" => (
                (ranged("line multiple", l.value, 0.25, 10.0, "lines")? * 240.0).round() as i64,
                "auto",
            ),
            "exact" => (
                pt(ranged("exact line", l.value, 1.0, 1584.0, "pt")?),
                "exact",
            ),
            "at_least" => (
                pt(ranged("at_least line", l.value, 1.0, 1584.0, "pt")?),
                "atLeast",
            ),
            o => {
                return Err(format!(
                    "'line.rule' must be auto, exact or at_least, not '{o}'"
                ))
            }
        }),
    };
    if let Some(i) = indent {
        if i.first_line.is_some() && i.hanging.is_some() {
            return Err("give 'first_line' or 'hanging', not both".into());
        }
        let side = |n: &str, v: Option<f64>| {
            v.map(|v| ranged(n, v, -100.0, 500.0, "mm").map(mm))
                .transpose()
        };
        let first = |n: &str, v: Option<f64>| {
            v.map(|v| ranged(n, v, 0.0, 500.0, "mm").map(mm))
                .transpose()
        };
        f.ind = [
            side("indent left", i.left)?,
            side("indent right", i.right)?,
            first("indent first_line", i.first_line)?,
            first("indent hanging", i.hanging)?,
        ];
    }
    if f.jc.is_none()
        && f.before.is_none()
        && f.after.is_none()
        && f.line.is_none()
        && f.ind.iter().all(Option::is_none)
        && keep_next.is_none()
        && keep_lines.is_none()
        && page_break_before.is_none()
    {
        return Err("give at least one of align, space_before_pt, space_after_pt, line, indent_mm, keep_next, keep_lines, page_break_before".into());
    }
    Ok(f)
}

pub(crate) fn run_format(
    size_pt: Option<f64>,
    font: Option<&str>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    color: Option<&str>,
) -> EResult<RunFormat> {
    let size = size_pt
        .map(|v| {
            ranged("size_pt", v, 1.0, 1638.0, "pt").map(|v| ((v * 2.0).round() as i64).to_string())
        })
        .transpose()?;
    let font = match font.map(str::trim) {
        None => None,
        Some(f) if f.is_empty() || f.len() > 64 || f.chars().any(|c| c.is_control()) => {
            return Err(format!("font name '{f}' is not valid"))
        }
        Some(f) => Some(f.to_string()),
    };
    let color = match color.map(|c| c.trim().trim_start_matches('#')) {
        None => None,
        Some(c) if c.len() != 6 || !c.chars().all(|x| x.is_ascii_hexdigit()) => {
            return Err(format!("colour '{c}' must be 6 hex digits (RRGGBB)"))
        }
        Some(c) => Some(c.to_ascii_uppercase()),
    };
    let f = RunFormat {
        size,
        font,
        bold,
        italic,
        underline,
        color,
    };
    if f.size.is_none()
        && f.font.is_none()
        && bold.is_none()
        && italic.is_none()
        && underline.is_none()
        && f.color.is_none()
    {
        return Err("give at least one of size_pt, font, bold, italic, underline, color".into());
    }
    Ok(f)
}

/// Sets attribute `w:{k}` after removing every attribute named `k` or one of `drop`.
fn set_attr(e: &mut El, k: &str, v: i64, drop: &[&str]) {
    e.attrs
        .retain(|(a, _)| local(a) != k && !drop.contains(&local(a)));
    e.set(&format!("w:{k}"), &v.to_string());
}

fn on_off(name: &str, on: bool) -> El {
    if on {
        El::new(name)
    } else {
        El::new(name).with_attr("w:val", "0")
    }
}

pub(crate) fn format_para(p: &mut El, f: &ParaFormat, rev: Option<&mut Rev>) {
    let old = p.clone();
    let ppr = ensure_ppr(p);
    for (name, v) in [
        ("keepNext", f.keep_next),
        ("keepLines", f.keep_lines),
        ("pageBreakBefore", f.page_break_before),
    ] {
        if let Some(on) = v {
            set_ppr(ppr, name, Some(on_off(&format!("w:{name}"), on)));
        }
    }
    if f.before.is_some() || f.after.is_some() || f.line.is_some() {
        let mut sp = ppr
            .child("spacing")
            .cloned()
            .unwrap_or_else(|| El::new("w:spacing"));
        if let Some(v) = f.before {
            set_attr(&mut sp, "before", v, &["beforeAutospacing", "beforeLines"]);
        }
        if let Some(v) = f.after {
            set_attr(&mut sp, "after", v, &["afterAutospacing", "afterLines"]);
        }
        if let Some((v, rule)) = f.line {
            set_attr(&mut sp, "line", v, &["lineRule"]);
            sp.set("w:lineRule", rule);
        }
        set_ppr(ppr, "spacing", Some(sp));
    }
    if f.ind.iter().any(Option::is_some) {
        let mut ind = ppr
            .child("ind")
            .cloned()
            .unwrap_or_else(|| El::new("w:ind"));
        let [left, right, first, hanging] = f.ind;
        if let Some(v) = left {
            set_attr(&mut ind, "left", v, &["start", "leftChars", "startChars"]);
        }
        if let Some(v) = right {
            set_attr(&mut ind, "right", v, &["end", "rightChars", "endChars"]);
        }
        if let Some(v) = first {
            set_attr(
                &mut ind,
                "firstLine",
                v,
                &["hanging", "firstLineChars", "hangingChars"],
            );
        }
        if let Some(v) = hanging {
            set_attr(
                &mut ind,
                "hanging",
                v,
                &["firstLine", "firstLineChars", "hangingChars"],
            );
        }
        set_ppr(ppr, "ind", Some(ind));
    }
    if let Some(j) = f.jc {
        set_ppr(ppr, "jc", Some(El::new("w:jc").with_attr("w:val", j)));
    }
    if let Some(rv) = rev {
        rv.record_ppr_change(&old, p);
    }
}

pub(crate) fn format_rpr(rpr: &mut El, f: &RunFormat) {
    if let Some(font) = &f.font {
        let mut rf = rpr
            .child("rFonts")
            .cloned()
            .unwrap_or_else(|| El::new("w:rFonts"));
        const FONT_ATTRS: [&str; 8] = [
            "ascii",
            "hAnsi",
            "cs",
            "eastAsia",
            "asciiTheme",
            "hAnsiTheme",
            "cstheme",
            "eastAsiaTheme",
        ];
        rf.attrs.retain(|(a, _)| !FONT_ATTRS.contains(&local(a)));
        for k in ["ascii", "hAnsi", "eastAsia", "cs"] {
            rf.set(&format!("w:{k}"), font);
        }
        set_rpr(rpr, "rFonts", Some(rf));
    }
    if let Some(b) = f.bold {
        set_rpr(rpr, "b", Some(on_off("w:b", b)));
        set_rpr(rpr, "bCs", Some(on_off("w:bCs", b)));
    }
    if let Some(i) = f.italic {
        set_rpr(rpr, "i", Some(on_off("w:i", i)));
        set_rpr(rpr, "iCs", Some(on_off("w:iCs", i)));
    }
    if let Some(c) = &f.color {
        set_rpr(rpr, "color", Some(El::new("w:color").with_attr("w:val", c)));
    }
    if let Some(half) = &f.size {
        set_rpr(rpr, "sz", Some(El::new("w:sz").with_attr("w:val", half)));
        set_rpr(
            rpr,
            "szCs",
            Some(El::new("w:szCs").with_attr("w:val", half)),
        );
    }
    if let Some(u) = f.underline {
        set_rpr(
            rpr,
            "u",
            Some(El::new("w:u").with_attr("w:val", if u { "single" } else { "none" })),
        );
    }
}

/// Formats one run's (or paragraph mark's) properties. Tracked: the old properties go
/// into `w:rPrChange`.
fn format_props(rpr: &mut El, f: &RunFormat, rev: Option<&mut Rev>) {
    let old = rpr.clone();
    format_rpr(rpr, f);
    if let Some(rv) = rev {
        rv.record_rpr_change(&old, rpr);
    }
}

/// Field state while walking runs: one entry per open field, true while in its code.
#[derive(Default)]
struct Fields {
    open: Vec<bool>,
    formatted: usize,
    skipped: usize,
}

fn format_runs_in(e: &mut El, f: &RunFormat, st: &mut Fields, mut rev: Option<&mut Rev>) {
    for n in e.children.iter_mut() {
        let Node::El(c) = n else { continue };
        match c.local() {
            "r" => {
                let mut code = st.open.iter().any(|x| *x);
                for x in c.els() {
                    match x.local() {
                        "instrText" | "delInstrText" => code = true,
                        "fldChar" => {
                            code = true;
                            match super::attr(x, "fldCharType") {
                                Some("begin") => st.open.push(true),
                                Some("separate") => {
                                    if let Some(t) = st.open.last_mut() {
                                        *t = false;
                                    }
                                }
                                Some("end") => {
                                    st.open.pop();
                                }
                                _ => {}
                            }
                        }
                        _ => {}
                    }
                }
                if code {
                    st.skipped += 1;
                    continue;
                }
                if c.child("rPr").is_none() {
                    c.children.insert(0, Node::El(El::new("w:rPr")));
                }
                let rpr = c.child_mut("rPr").expect("rPr");
                format_props(rpr, f, rev.as_deref_mut());
                st.formatted += 1;
            }
            "hyperlink" | "ins" | "smartTag" | "sdt" | "sdtContent" | "fldSimple" | "customXml"
            | "moveTo" | "dir" | "bdo" => {
                format_runs_in(c, f, st, rev.as_deref_mut());
            }
            _ => {}
        }
    }
}

fn format_para_runs(p: &mut El, f: &RunFormat, st: &mut Fields, mut rev: Option<&mut Rev>) {
    format_runs_in(p, f, st, rev.as_deref_mut());
    let ppr = ensure_ppr(p);
    if ppr.child("rPr").is_none() {
        set_ppr(ppr, "rPr", Some(El::new("w:rPr")));
    }
    let rpr = ppr.child_mut("rPr").expect("rPr");
    format_props(rpr, f, rev);
}

/// A paragraph holding only a page break.
pub(crate) fn page_break_paragraph() -> El {
    let mut r = El::new("w:r");
    r.children
        .push(Node::El(El::new("w:br").with_attr("w:type", "page")));
    let mut p = El::new("w:p");
    p.children.push(Node::El(r));
    p
}

impl Run<'_> {
    /// Top-level block range (0-based, end exclusive) of a target and its description.
    fn target_range(&mut self, t: &Target) -> EResult<(usize, usize, String)> {
        let content = self.doc.content_blocks()?;
        if content == 0 {
            return Err("the document body has no blocks".into());
        }
        let check = |n: usize| {
            if n == 0 || n > content {
                Err(format!(
                    "block {n} does not exist (the body has {content} blocks)"
                ))
            } else {
                Ok(n)
            }
        };
        Ok(match t {
            Target::Body => (0, content, "the body".into()),
            Target::Block(n) => (check(*n)? - 1, *n, format!("block {n}")),
            Target::Blocks(a, b) => {
                if a > b {
                    return Err(format!("'target.blocks' [{a}, {b}]: from is after to"));
                }
                (check(*a)? - 1, check(*b)?, format!("blocks {a}–{b}"))
            }
            Target::Heading {
                heading,
                occurrence,
            } => {
                let sel = ParaSel {
                    heading: Some(heading.clone()),
                    occurrence: *occurrence,
                    ..Default::default()
                };
                let loc = select::find(self.doc, &sel)?;
                if !loc.path.is_empty() {
                    return Err(format!(
                        "heading '{heading}' is inside a table or content control; target its block instead"
                    ));
                }
                let styles = self.doc.styles()?.clone();
                let end = select::section_end(self.doc.body()?, loc.block, &styles).min(content);
                (
                    loc.block,
                    end,
                    format!(
                        "section '{}' (blocks {}–{end})",
                        clip(heading),
                        loc.block + 1
                    ),
                )
            }
        })
    }

    /// Paragraph paths per top-level block of a range.
    fn paths(&mut self, from: usize, to: usize) -> EResult<Vec<(usize, Vec<Vec<usize>>)>> {
        let body = self.doc.body()?;
        Ok(body
            .els()
            .enumerate()
            .skip(from)
            .take(to - from)
            .map(|(i, b)| (i, select::paragraph_paths(b)))
            .filter(|(_, p)| !p.is_empty())
            .collect())
    }

    pub(super) fn format_paragraphs(&mut self, t: &Target, f: &ParaFormat) -> EResult<String> {
        let (from, to, what) = self.target_range(t)?;
        let blocks = self.paths(from, to)?;
        let mut rev = self.doc.rev.take();
        let mut n = 0;
        let res = (|| -> EResult<()> {
            for (bi, paths) in &blocks {
                let b = self.doc.block_mut(*bi)?;
                for path in paths {
                    format_para(at_path_mut(b, path), f, rev.as_mut());
                    n += 1;
                }
            }
            Ok(())
        })();
        self.doc.rev = rev;
        res?;
        if n == 0 {
            return Err(format!("{what} holds no paragraph"));
        }
        Ok(format!("formatted {n} paragraph(s) of {what}"))
    }

    pub(super) fn format_runs(&mut self, t: &Target, f: &RunFormat) -> EResult<String> {
        let (from, to, what) = self.target_range(t)?;
        let blocks = self.paths(from, to)?;
        let mut rev = self.doc.rev.take();
        let mut st = Fields::default();
        let mut paras = 0;
        let res = (|| -> EResult<()> {
            for (bi, paths) in &blocks {
                let b = self.doc.block_mut(*bi)?;
                for path in paths {
                    format_para_runs(at_path_mut(b, path), f, &mut st, rev.as_mut());
                    paras += 1;
                }
            }
            Ok(())
        })();
        self.doc.rev = rev;
        res?;
        if paras == 0 {
            return Err(format!("{what} holds no paragraph"));
        }
        let skipped = if st.skipped > 0 {
            format!("; {} field-code run(s) left as they are", st.skipped)
        } else {
            String::new()
        };
        Ok(format!(
            "formatted {} run(s) in {paras} paragraph(s) of {what}{skipped}",
            st.formatted
        ))
    }

    pub(super) fn insert_page_break(&mut self, before: usize) -> EResult<String> {
        let content = self.doc.content_blocks()?;
        if before == 0 || before > content {
            return Err(format!(
                "block {before} does not exist (the body has {content} blocks)"
            ));
        }
        let next = clip(&para_text(self.doc.block(before - 1)?));
        let mut p = page_break_paragraph();
        if let Some(rv) = self.doc.rev.as_mut() {
            rv.insert_block(&mut p);
        }
        self.doc.insert_block(before - 1, p)?;
        Ok(format!(
            "page break inserted before block {before} ('{next}'); it is now block {before} and that block is {}",
            before + 1
        ))
    }
}
