//! Text height of one `txBody`: paragraph and run properties resolved through the shape's
//! `lstStyle`, the layout/master placeholders, `txStyles` / `defaultTextStyle`; greedy line
//! breaking per paragraph; `spcBef` / `spcAft` / `lnSpc`; an autofit scale when given.

use super::pptx_ctx::{num, SlideCtx, EMU_PT};
use super::text::{wrap, Run};
use super::Metrics;
use crate::verifier::xml::El;

/// Height (pt), widest line (pt), smallest font (pt) of a text body.
#[derive(Clone, Debug, Default)]
pub struct Lay {
    pub height_pt: f64,
    pub max_line_pt: f64,
    pub min_size_pt: f64,
    pub has_text: bool,
    pub first_line_pt: f64,
    pub align: String,
    /// `normAutofit` without a written scale: font scale a shrinking renderer would need.
    pub shrink_needed: f64,
    pub shrunk_min_pt: f64,
    /// Height of each paragraph incl. its spacing (pt), in order.
    pub paras: Vec<f64>,
}

pub struct TextStyle<'a> {
    pub ctx: &'a SlideCtx,
    pub lists: Vec<Option<El>>,
    pub title: bool,
}

/// `lvlNpPr` of each list style in the chain (closest first).
fn lvl_chain(lists: &[Option<El>], lvl: usize) -> Vec<El> {
    let key = format!("lvl{lvl}pPr");
    lists
        .iter()
        .flatten()
        .filter_map(|l| l.child(&key).cloned())
        .collect()
}

fn first_attr<'a>(own: Option<&'a El>, chain: &'a [El], k: &str) -> Option<&'a str> {
    own.and_then(|e| e.get(k))
        .or_else(|| chain.iter().find_map(|e| e.get(k)))
}

fn first_child<'a>(own: Option<&'a El>, chain: &'a [El], k: &str) -> Option<&'a El> {
    own.and_then(|e| e.child(k))
        .or_else(|| chain.iter().find_map(|e| e.child(k)))
}

fn spacing_pt(e: Option<&El>, size: f64) -> Option<f64> {
    let e = e?;
    if let Some(v) = num(e.child("spcPts"), "val") {
        return Some(v / 100.0);
    }
    num(e.child("spcPct"), "val").map(|v| v / 100_000.0 * size)
}

/// Lays out `tx` at `avail_pt` wide with font `scale` and line-spacing reduction `ln_red`.
pub fn layout_body(
    m: &dyn Metrics,
    tx: &El,
    st: &TextStyle<'_>,
    avail_pt: f64,
    wrap_on: bool,
    scale: f64,
    ln_red: f64,
) -> Lay {
    let mut lay = Lay {
        min_size_pt: f64::MAX,
        ..Default::default()
    };
    let paras: Vec<&El> = tx.els().filter(|e| e.local() == "p").collect();
    for (i, p) in paras.iter().enumerate() {
        let ppr = p.child("pPr");
        let lvl = num(ppr, "lvl").unwrap_or(0.0) as usize + 1;
        let chain = lvl_chain(&st.lists, lvl);
        let def_size = chain
            .iter()
            .find_map(|e| num(e.child("defRPr"), "sz"))
            .unwrap_or(1800.0)
            / 100.0;
        let def_face = chain
            .iter()
            .find_map(|e| {
                e.child("defRPr")
                    .and_then(|d| d.child("latin"))
                    .and_then(|l| l.get("typeface"))
            })
            .unwrap_or(if st.title { "+mj-lt" } else { "+mn-lt" })
            .to_string();
        let def_bold = chain
            .iter()
            .find_map(|e| e.child("defRPr"))
            .and_then(|d| d.get("b"))
            == Some("1");
        let mar_l = first_attr(ppr, &chain, "marL")
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0)
            / EMU_PT;
        if i == 0 {
            lay.align = first_attr(ppr, &chain, "algn").unwrap_or("l").to_string();
        }
        let mut runs = Vec::new();
        let mut para_max = 0.0f64;
        for c in p.els() {
            let (rpr, text) = match c.local() {
                "r" | "fld" => (
                    c.child("rPr"),
                    c.child("t").map(|t| t.text()).unwrap_or_default(),
                ),
                "br" => (c.child("rPr"), "\n".to_string()),
                _ => continue,
            };
            let size = num(rpr, "sz").map(|s| s / 100.0).unwrap_or(def_size) * scale;
            let face = rpr
                .and_then(|r| r.child("latin"))
                .and_then(|l| l.get("typeface"))
                .unwrap_or(&def_face);
            let bold = rpr
                .and_then(|r| r.get("b"))
                .map(|b| b == "1")
                .unwrap_or(def_bold);
            if text.trim().chars().count() >= 3 {
                lay.min_size_pt = lay.min_size_pt.min(size);
            }
            if !text.trim().is_empty() {
                lay.has_text = true;
            }
            para_max = para_max.max(size);
            runs.push(Run {
                text,
                size_pt: size,
                family: st.ctx.family(face),
                bold,
            });
        }
        if para_max == 0.0 {
            para_max = num(p.child("endParaRPr"), "sz")
                .map(|s| s / 100.0)
                .unwrap_or(def_size)
                * scale;
        }
        let w = wrap(m, &runs, avail_pt - mar_l, wrap_on);
        let ln = first_child(ppr, &chain, "lnSpc");
        let line_h = match ln.and_then(|l| num(l.child("spcPts"), "val")) {
            Some(pts) => pts / 100.0,
            None => {
                let pct =
                    num(ln.and_then(|l| l.child("spcPct")), "val").unwrap_or(100_000.0) / 100_000.0;
                para_max * 1.2 * (pct - ln_red).max(0.5)
            }
        };
        let bef = if i == 0 {
            0.0
        } else {
            spacing_pt(first_child(ppr, &chain, "spcBef"), para_max).unwrap_or(0.0)
        };
        // The last paragraph's space-after does not push text past the frame.
        let aft = if i + 1 == paras.len() {
            0.0
        } else {
            spacing_pt(first_child(ppr, &chain, "spcAft"), para_max).unwrap_or(0.0)
        };
        let h = bef + w.lines as f64 * line_h + aft;
        lay.height_pt += h;
        lay.paras.push(h);
        lay.max_line_pt = lay.max_line_pt.max(w.max_line_pt + mar_l);
        if i == 0 {
            lay.first_line_pt = line_h;
        }
    }
    if lay.min_size_pt == f64::MAX {
        lay.min_size_pt = 0.0;
    }
    lay
}

/// `normAutofit` without a written scale: the font scale (step 2.5 %, ≥ 25 %) at which the
/// text fits `inner_h_pt`, and the smallest font at that scale.
pub fn shrink_to_fit(
    m: &dyn Metrics,
    tx: &El,
    st: &TextStyle<'_>,
    inner_w: f64,
    inner_h_pt: f64,
    wrap_on: bool,
    full: &Lay,
) -> (f64, f64) {
    let mut s = 1.0f64;
    let mut cur = full.clone();
    while cur.height_pt > inner_h_pt && s > 0.25 {
        s -= 0.025;
        let red = ((1.0 - s) * 0.8).min(0.2);
        cur = layout_body(m, tx, st, inner_w, wrap_on, s, red);
    }
    (s, cur.min_size_pt)
}
