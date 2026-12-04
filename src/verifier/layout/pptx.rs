//! Geometric layout check of a deck (ADR-065 a):
//! - every shape's frame resolved through slide → layout → master placeholders and groups;
//! - text height estimated per text body ([`super::pptx_text`]);
//! - `normAutofit` applies only when a `fontScale` is written (PowerPoint and ONLYOFFICE show
//!   unscaled text until it is edited); otherwise the shrink a renderer would need is
//!   recorded; `spAutoFit` grows the shape; table rows grow with their content.
//!
//! Rules: `textOverflow` (text taller than its frame by > 15 % and > half a line),
//! `offSlide` (text extent / grown table > 2 %, chart > 5 %, picture > 25 % outside),
//! `overlap` (text extents of two shapes, or text under a later picture/chart, > 10 %),
//! `tinyFont` (a run of ≥ 3 characters below 10 pt after the written scale).

use super::ph::{cnv, placeholder, sp_tree};
use super::pptx_ctx::{num, own_frame, Parts, Pkg, Rect, SlideCtx, Xf, EMU_PT};
use super::pptx_text::{layout_body, shrink_to_fit, Lay, TextStyle};
use super::{hash_el, Finding, Metrics, OFF_SLIDE, OVERLAP, TEXT_OVERFLOW, TINY_FONT};
use crate::verifier::xml::El;

/// Estimated text height must exceed the usable frame height by this factor to overflow.
pub const OVERFLOW_TOL: f64 = 1.15;
pub const TINY_PT: f64 = 10.0;
const META: [&str; 4] = ["dt", "ftr", "sldNum", "hdr"];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Text,
    Pic,
    Table,
    Chart,
}

#[derive(Clone, Debug)]
struct Item {
    id: String,
    name: String,
    kind: Kind,
    meta: bool,
    fit: String,
    frame: Rect,
    /// Where the text (or the grown table) is drawn.
    extent: Rect,
    lay: Option<Lay>,
    /// Height the text may use before it shows past the frame edge (pt).
    avail_pt: f64,
    font_scale: Option<f64>,
    ph: Option<String>,
    hash: String,
}

impl Item {
    fn label(&self) -> String {
        format!(
            "'{}'#{}",
            self.name.chars().take(40).collect::<String>(),
            self.id
        )
    }
    fn has_text(&self) -> bool {
        self.lay.as_ref().is_some_and(|l| l.has_text)
    }
}

/// Layout estimate of one text shape (for `presentation_inspect` and `pptx_write`).
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeFit {
    pub slide: usize,
    pub id: String,
    pub name: String,
    /// Placeholder type (`title`, `body`, `subTitle`, …) of a placeholder shape.
    pub placeholder: Option<String>,
    /// `normAutofit` | `spAutoFit` | `noAutofit`.
    pub autofit: String,
    /// Estimated text height and the height it may use (pt). For `spAutoFit` the shape
    /// grows, so the room is what is left down to the slide's bottom edge.
    pub text_pt: f64,
    pub avail_pt: f64,
    /// No `textOverflow` / `offSlide` finding for this shape.
    pub fits: bool,
    /// Text height past the room it has (pt, 0 when it fits).
    pub overflow_pt: f64,
    /// Smallest run size after the written autofit scale (pt).
    pub min_font_pt: Option<f64>,
    /// `normAutofit` without a written scale: the scale a renderer would need (< 1).
    pub shrink_needed: Option<f64>,
    /// Written `normAutofit/@fontScale` (0–1).
    pub font_scale: Option<f64>,
    /// Height of each paragraph incl. spacing (pt), at the written scale.
    pub para_pt: Vec<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct PptxReport {
    pub findings: Vec<Finding>,
    pub shapes: Vec<ShapeFit>,
}

fn body_chain(own: Option<&El>, inherited: &[El]) -> Vec<El> {
    own.into_iter()
        .cloned()
        .chain(
            inherited
                .iter()
                .filter_map(|e| e.child("txBody").and_then(|t| t.child("bodyPr")).cloned()),
        )
        .collect()
}

/// Text shape: frame, autofit, text extent.
fn text_item(m: &dyn Metrics, e: &El, ctx: &SlideCtx, xf: &Xf, out: &mut Vec<Item>) {
    let (id, name) = cnv(e);
    let ph = placeholder(e);
    let inherited = ph
        .as_ref()
        .map(|(t, i)| ctx.ph_chain(t, i))
        .unwrap_or_default();
    let Some(frame) = own_frame(e).or_else(|| inherited.iter().find_map(own_frame)) else {
        return;
    };
    let mut frame = xf.apply(frame);
    let Some(tx) = e.child("txBody") else { return };
    let bodies = body_chain(tx.child("bodyPr"), &inherited);
    if bodies
        .iter()
        .any(|b| b.get("vert").is_some_and(|v| v != "horz"))
    {
        return;
    }
    let ins = |k: &str, d: f64| bodies.iter().find_map(|b| num(Some(b), k)).unwrap_or(d) * xf.sx;
    let (l, t, r, b) = (
        ins("lIns", 91440.0),
        ins("tIns", 45720.0),
        ins("rIns", 91440.0),
        ins("bIns", 45720.0),
    );
    let wrap_on = bodies
        .iter()
        .find_map(|b| b.get("wrap"))
        .unwrap_or("square")
        != "none";
    let anchor = bodies
        .iter()
        .find_map(|b| b.get("anchor"))
        .unwrap_or("t")
        .to_string();
    let fit = bodies.iter().find_map(|b| {
        b.els()
            .find(|c| matches!(c.local(), "normAutofit" | "spAutoFit" | "noAutofit"))
            .cloned()
    });
    let fit_kind = fit
        .as_ref()
        .map(|f| f.local().to_string())
        .unwrap_or_else(|| "noAutofit".into());
    let ty = ph.as_ref().map(|(t, _)| t.as_str());
    let mut lists: Vec<Option<El>> = vec![tx.child("lstStyle").cloned()];
    lists.extend(
        inherited
            .iter()
            .map(|e| e.child("txBody").and_then(|t| t.child("lstStyle")).cloned()),
    );
    lists.push(ctx.master_style(ty));
    if ph.is_none() {
        lists.push(ctx.defaults.clone());
    }
    let st = TextStyle {
        ctx,
        lists,
        title: matches!(ty, Some("title" | "ctrTitle")),
    };
    let inner_w = (frame.w - l - r) / EMU_PT;
    let inner_h = (frame.h - t - b) / EMU_PT;
    let mut lay = layout_body(m, tx, &st, inner_w, wrap_on, 1.0, 0.0);
    let mut font_scale = None;
    if fit_kind == "normAutofit" {
        match num(fit.as_ref(), "fontScale") {
            Some(scale) => {
                let red = num(fit.as_ref(), "lnSpcReduction").unwrap_or(0.0) / 100_000.0;
                font_scale = Some(scale / 100_000.0);
                lay = layout_body(m, tx, &st, inner_w, wrap_on, scale / 100_000.0, red);
            }
            None => {
                let (s, min) = shrink_to_fit(m, tx, &st, inner_w, inner_h, wrap_on, &lay);
                lay.shrink_needed = s;
                lay.shrunk_min_pt = min;
            }
        }
    }
    let text_h = lay.height_pt * EMU_PT;
    let grows = fit_kind == "spAutoFit";
    if grows && text_h + t + b > frame.h {
        frame.h = text_h + t + b;
    }
    let inner = Rect {
        x: frame.x + l,
        y: frame.y + t,
        w: frame.w - l - r,
        h: frame.h - t - b,
    };
    let ew = if wrap_on {
        (lay.max_line_pt * EMU_PT).min(inner.w)
    } else {
        lay.max_line_pt * EMU_PT
    };
    let ex = match lay.align.as_str() {
        "ctr" => inner.x + (inner.w - ew) / 2.0,
        "r" => inner.x + inner.w - ew,
        _ => inner.x,
    };
    let ey = match anchor.as_str() {
        "ctr" => inner.y + (inner.h - text_h) / 2.0,
        "b" => inner.y + inner.h - text_h,
        _ => inner.y,
    };
    // Visible overflow = text past the frame edge (insets are invisible): the inset on the
    // anchored side still counts, the other one may be used. A growing shape has the room
    // down to the slide's bottom edge.
    let avail = if grows {
        ctx.slide.h - frame.y - t
    } else {
        match anchor.as_str() {
            "ctr" => frame.h,
            "b" => frame.h - b,
            _ => frame.h - t,
        }
    };
    out.push(Item {
        id,
        name,
        kind: Kind::Text,
        meta: ty.is_some_and(|t| META.contains(&t)),
        fit: fit_kind,
        frame,
        extent: Rect {
            x: ex,
            y: ey,
            w: ew,
            h: text_h,
        },
        lay: Some(lay),
        avail_pt: avail / EMU_PT,
        font_scale,
        ph: ph.map(|(t, _)| t),
        hash: hash_el(e),
    });
}

fn table_item(m: &dyn Metrics, e: &El, tbl: &El, ctx: &SlideCtx, xf: &Xf, out: &mut Vec<Item>) {
    let (id, name) = cnv(e);
    let Some(frame) = own_frame(e).map(|f| xf.apply(f)) else {
        return;
    };
    let cols: Vec<f64> = tbl
        .child("tblGrid")
        .map(|g| g.els().filter_map(|c| num(Some(c), "w")).collect())
        .unwrap_or_default();
    let (mut total_h, mut min_size, mut any) = (0.0f64, f64::MAX, false);
    for tr in tbl.els().filter(|e| e.local() == "tr") {
        let mut row_h = num(Some(tr), "h").unwrap_or(0.0);
        let mut col = 0usize;
        for tc in tr.els().filter(|e| e.local() == "tc") {
            let span = num(Some(tc), "gridSpan").unwrap_or(1.0) as usize;
            let w: f64 = cols.iter().skip(col).take(span).sum();
            col += span;
            if tc.get("hMerge") == Some("1")
                || tc.get("vMerge") == Some("1")
                || num(Some(tc), "rowSpan").unwrap_or(1.0) > 1.0
            {
                continue;
            }
            let pr = tc.child("tcPr");
            let mar = |k: &str, d: f64| num(pr, k).unwrap_or(d);
            let Some(tx) = tc.child("txBody") else {
                continue;
            };
            let st = TextStyle {
                ctx,
                lists: vec![tx.child("lstStyle").cloned(), ctx.defaults.clone()],
                title: false,
            };
            let lay = layout_body(
                m,
                tx,
                &st,
                (w - mar("marL", 91440.0) - mar("marR", 91440.0)) / EMU_PT,
                true,
                1.0,
                0.0,
            );
            if lay.has_text {
                any = true;
                if lay.min_size_pt > 0.0 {
                    min_size = min_size.min(lay.min_size_pt);
                }
            }
            row_h = row_h.max(lay.height_pt * EMU_PT + mar("marT", 45720.0) + mar("marB", 45720.0));
        }
        total_h += row_h;
    }
    let width: f64 = cols.iter().sum::<f64>() * xf.sx;
    let extent = Rect {
        x: frame.x,
        y: frame.y,
        w: if width > 0.0 { width } else { frame.w },
        h: (total_h * xf.sy).max(frame.h),
    };
    let lay = Lay {
        has_text: any,
        min_size_pt: if min_size == f64::MAX { 0.0 } else { min_size },
        ..Default::default()
    };
    out.push(Item {
        id,
        name,
        kind: Kind::Table,
        meta: false,
        fit: String::new(),
        frame,
        extent,
        lay: Some(lay),
        avail_pt: 0.0,
        font_scale: None,
        ph: None,
        hash: hash_el(e),
    });
}

fn plain_item(e: &El, kind: Kind, xf: &Xf, out: &mut Vec<Item>) {
    if let Some(f) = own_frame(e) {
        let (id, name) = cnv(e);
        let fr = xf.apply(f);
        out.push(Item {
            id,
            name,
            kind,
            meta: false,
            fit: String::new(),
            frame: fr,
            extent: fr,
            lay: None,
            avail_pt: 0.0,
            font_scale: None,
            ph: None,
            hash: hash_el(e),
        });
    }
}

fn walk(m: &dyn Metrics, tree: &El, ctx: &SlideCtx, xf: Xf, out: &mut Vec<Item>) {
    for e in tree.els() {
        match e.local() {
            "sp" => text_item(m, e, ctx, &xf, out),
            "pic" => plain_item(e, Kind::Pic, &xf, out),
            "graphicFrame" => match e.find_all("tbl").first() {
                Some(tbl) => table_item(m, e, tbl, ctx, &xf, out),
                None => plain_item(e, Kind::Chart, &xf, out),
            },
            "grpSp" => walk(m, e, ctx, xf.group(e), out),
            "AlternateContent" => {
                if let Some(c) = e.child("Choice").or_else(|| e.child("Fallback")) {
                    walk(m, c, ctx, xf, out);
                }
            }
            _ => {}
        }
    }
}

fn finding(sub: &'static str, at: usize, it: &Item, detail: String, other: &str) -> Finding {
    let key = if other.is_empty() {
        format!("{sub}:{}", it.hash)
    } else {
        format!("{sub}:{}:{other}", it.hash)
    };
    Finding {
        sub,
        at,
        shape: it.label(),
        detail,
        key,
    }
}

fn slide_rules(sn: usize, items: &[Item], slide: &Rect) -> Vec<Finding> {
    let mut sf: Vec<Finding> = Vec::new();
    for it in items {
        let lay = it.lay.as_ref();
        if let (Kind::Text, Some(l), false) = (it.kind, lay, it.meta) {
            let avail = it.avail_pt;
            if l.has_text
                && it.fit != "spAutoFit"
                && l.height_pt > avail * OVERFLOW_TOL
                && l.height_pt - avail > l.first_line_pt * 0.5
            {
                let hint = if l.shrink_needed > 0.0 && l.shrink_needed < 1.0 {
                    format!(
                        "; normAutofit not applied yet — needs {:.0}% (≈{:.1}pt)",
                        l.shrink_needed * 100.0,
                        l.shrunk_min_pt
                    )
                } else {
                    String::new()
                };
                sf.push(finding(
                    TEXT_OVERFLOW,
                    sn,
                    it,
                    format!("text ≈{:.0}pt in a {:.0}pt frame{hint}", l.height_pt, avail),
                    "",
                ));
            }
        }
        if let (Kind::Text | Kind::Table, Some(l), false) = (it.kind, lay, it.meta) {
            if l.has_text && l.min_size_pt > 0.0 && l.min_size_pt < TINY_PT {
                sf.push(finding(
                    TINY_FONT,
                    sn,
                    it,
                    format!("{:.1}pt after autofit", l.min_size_pt),
                    "",
                ));
            }
        }
        let probe = match it.kind {
            Kind::Text if it.has_text() => Some((it.extent, 0.02)),
            Kind::Text => None,
            Kind::Pic => Some((it.frame, 0.25)),
            Kind::Table => Some((it.extent, 0.02)),
            Kind::Chart => Some((it.frame, 0.05)),
        };
        if let Some((r, tol)) = probe {
            if r.area() > 0.0 && !it.meta {
                let out = 1.0 - r.inter(slide).area() / r.area();
                if out > tol {
                    sf.push(finding(
                        OFF_SLIDE,
                        sn,
                        it,
                        format!("{:.0}% outside the slide", out * 100.0),
                        "",
                    ));
                }
            }
        }
    }
    // One finding per shape: overflow explains its own off-slide text and collisions.
    let overflowed: Vec<String> = sf
        .iter()
        .filter(|x| x.sub == TEXT_OVERFLOW)
        .map(|x| x.shape.clone())
        .collect();
    sf.retain(|x| x.sub == TEXT_OVERFLOW || !overflowed.contains(&x.shape));
    for (i, a) in items.iter().enumerate() {
        if !(a.kind == Kind::Text && a.has_text() && !a.meta) || overflowed.contains(&a.label()) {
            continue;
        }
        for b in items.iter().skip(i + 1) {
            if overflowed.contains(&b.label()) {
                continue;
            }
            let b_text = matches!(b.kind, Kind::Text | Kind::Table) && b.has_text() && !b.meta;
            let b_cover = matches!(b.kind, Kind::Pic | Kind::Chart);
            if !(b_text || b_cover) {
                continue;
            }
            let x = a.extent.inter(&b.extent);
            let base = if b_text {
                a.extent.area().min(b.extent.area())
            } else {
                a.extent.area()
            };
            if base > 0.0 && x.w > 4.0 * EMU_PT && x.h > 4.0 * EMU_PT && x.area() / base > 0.10 {
                sf.push(finding(
                    OVERLAP,
                    sn,
                    a,
                    format!("{:.0}% overlaps {}", x.area() / base * 100.0, b.label()),
                    &b.hash,
                ));
            }
        }
    }
    sf
}

fn shape_fit(sn: usize, it: &Item, findings: &[Finding]) -> Option<ShapeFit> {
    let l = it
        .lay
        .as_ref()
        .filter(|l| it.kind == Kind::Text && l.has_text && !it.meta)?;
    let label = it.label();
    let fits = !findings
        .iter()
        .any(|f| f.shape == label && (f.sub == TEXT_OVERFLOW || f.sub == OFF_SLIDE));
    Some(ShapeFit {
        slide: sn,
        id: it.id.clone(),
        name: it.name.clone(),
        placeholder: it.ph.clone(),
        autofit: it.fit.clone(),
        text_pt: l.height_pt,
        avail_pt: it.avail_pt,
        fits,
        overflow_pt: (l.height_pt - it.avail_pt).max(0.0),
        min_font_pt: (l.min_size_pt > 0.0).then_some(l.min_size_pt),
        shrink_needed: (l.shrink_needed > 0.0 && l.shrink_needed < 1.0).then_some(l.shrink_needed),
        font_scale: it.font_scale,
        para_pt: l.paras.clone(),
    })
}

/// Findings and per-shape estimates of every slide of a deck.
pub fn check_pptx(parts: &Parts, m: &dyn Metrics) -> PptxReport {
    let mut pkg = Pkg::new(parts);
    let slide = pkg.slide_size();
    let defaults = pkg
        .doc("ppt/presentation.xml")
        .and_then(|d| d.root.child("defaultTextStyle").cloned());
    let mut report = PptxReport::default();
    for (n, part) in pkg.slide_parts().into_iter().enumerate() {
        let sn = n + 1;
        let Some(sd) = pkg.doc(&part) else { continue };
        let ctx = SlideCtx::load(&mut pkg, &part, defaults.clone(), slide);
        let mut items = Vec::new();
        if let Some(tree) = sp_tree(&sd) {
            walk(m, tree, &ctx, Xf::ID, &mut items);
        }
        let sf = slide_rules(sn, &items, &slide);
        report
            .shapes
            .extend(items.iter().filter_map(|it| shape_fit(sn, it, &sf)));
        report.findings.extend(sf);
    }
    report
}
