//! Page setup of a section (`set_page`): `w:pgSz` (size in twips, `w:orient`) and `w:pgMar`
//! (all seven margins, in twips) of the section's `w:sectPr`. Only page size and margins
//! change; the scope records the block in `page_setup`, and the gate allows exactly those
//! two elements (and a tracked `w:sectPrChange`) to differ. With tracked changes the old
//! section properties go into `w:sectPrChange`.

use crate::verifier::xml::{El, Node};
use serde::Deserialize;
use serde_json::json;

use super::{attr, hf, Document};
use crate::opc::EResult;

const TWIPS_PER_MM: f64 = 1440.0 / 25.4;
/// Word's largest page side (22 in).
const MAX_SIDE_MM: f64 = 558.8;
const MIN_SIDE_MM: f64 = 25.0;
/// The text area a page must keep inside its margins.
const MIN_TEXT_MM: f64 = 20.0;

/// Named paper sizes, portrait, in twips.
const NAMED: [(&str, i64, i64); 4] = [
    ("A4", 11906, 16838),
    ("A5", 8391, 11906),
    ("Letter", 12240, 15840),
    ("Legal", 12240, 20160),
];

/// `"A4"` or `{"w_mm": 210, "h_mm": 297}`.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum PageSize {
    Named(String),
    Mm { w_mm: f64, h_mm: f64 },
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarginsMm {
    #[serde(default)]
    pub top: Option<f64>,
    #[serde(default)]
    pub bottom: Option<f64>,
    #[serde(default)]
    pub left: Option<f64>,
    #[serde(default)]
    pub right: Option<f64>,
    #[serde(default)]
    pub header: Option<f64>,
    #[serde(default)]
    pub footer: Option<f64>,
    #[serde(default)]
    pub gutter: Option<f64>,
}

/// Margin attributes of `w:pgMar` with Word's defaults when absent.
const MARGINS: [(&str, i64); 7] = [
    ("top", 1440),
    ("right", 1440),
    ("bottom", 1440),
    ("left", 1440),
    ("header", 720),
    ("footer", 720),
    ("gutter", 0),
];

fn mm_to_twips(mm: f64) -> i64 {
    (mm * TWIPS_PER_MM).round() as i64
}

fn twips_to_mm(t: i64) -> f64 {
    (t as f64 / TWIPS_PER_MM * 10.0).round() / 10.0
}

fn num(e: Option<&El>, k: &str) -> Option<i64> {
    e.and_then(|e| attr(e, k))
        .and_then(|v| v.parse::<f64>().ok())
        .map(|v| v.round() as i64)
}

fn size_name(w: i64, h: i64) -> String {
    let (a, b) = (w.min(h), w.max(h));
    NAMED
        .iter()
        .find(|(_, nw, nh)| (a - nw).abs() <= 20 && (b - nh).abs() <= 20)
        .map(|x| x.0.to_string())
        .unwrap_or_else(|| "custom".into())
}

fn sect_mut(b: &mut El) -> EResult<&mut El> {
    if b.local() == "sectPr" {
        return Ok(b);
    }
    b.child_mut("pPr")
        .and_then(|p| p.child_mut("sectPr"))
        .ok_or_else(|| "section properties missing".to_string())
}

/// Puts `el` into `sectPr` in schema order, replacing an element of the same name.
fn put(sect: &mut El, el: El) {
    const ORDER: [&str; 22] = [
        "headerReference",
        "footerReference",
        "footnotePr",
        "endnotePr",
        "type",
        "pgSz",
        "pgMar",
        "paperSrc",
        "pgBorders",
        "lnNumType",
        "pgNumType",
        "cols",
        "formProt",
        "vAlign",
        "noEndnote",
        "titlePg",
        "textDirection",
        "bidi",
        "rtlGutter",
        "docGrid",
        "printerSettings",
        "sectPrChange",
    ];
    let local = el.local().to_string();
    sect.children
        .retain(|n| !matches!(n, Node::El(e) if e.local() == local));
    let rank = |l: &str| ORDER.iter().position(|x| *x == l).unwrap_or(ORDER.len());
    let me = rank(&local);
    let pos = sect
        .children
        .iter()
        .position(|n| matches!(n, Node::El(e) if rank(e.local()) > me))
        .unwrap_or(sect.children.len());
    sect.children.insert(pos, Node::El(el));
}

/// The page a section ends up with, for the op's result line.
fn report(number: usize, sect: &El) -> String {
    format!("page of section {number}: {}", report_value(number, sect))
}

/// The page of a section as JSON: size name, orientation, mm sizes and the seven margins.
fn report_value(number: usize, sect: &El) -> serde_json::Value {
    let pg = sect.child("pgSz");
    let mar = sect.child("pgMar");
    let (w, h) = (num(pg, "w").unwrap_or(11906), num(pg, "h").unwrap_or(16838));
    let landscape = pg.and_then(|p| attr(p, "orient")) == Some("landscape");
    let m = |k: &str, d: i64| num(mar, k).unwrap_or(d);
    let margins: serde_json::Map<String, serde_json::Value> = MARGINS
        .iter()
        .map(|(k, d)| (k.to_string(), json!(twips_to_mm(m(k, *d)))))
        .collect();
    let text_w = w - m("left", 1440) - m("right", 1440) - m("gutter", 0);
    let text_h = h - m("top", 1440).abs() - m("bottom", 1440).abs();
    json!({
        "section": number,
        "size": size_name(w, h),
        "orientation": if landscape { "landscape" } else { "portrait" },
        "w_mm": twips_to_mm(w),
        "h_mm": twips_to_mm(h),
        "margins_mm": margins,
        "text_w_mm": twips_to_mm(text_w),
        "text_h_mm": twips_to_mm(text_h),
    })
}

/// The page of section `section` (1-based, default the last) for the owner's dialog, and the
/// number of sections: `(section, sections, page)`.
pub fn read_section(
    doc: &mut Document,
    section: Option<usize>,
) -> EResult<(usize, usize, serde_json::Value)> {
    let secs = hf::sections(doc)?;
    let count = secs.len();
    let sec = match section {
        Some(n) => secs.get(n.wrapping_sub(1)),
        None => secs.last(),
    }
    .ok_or_else(|| "the section does not exist".to_string())?;
    let (number, block) = (sec.number, sec.block);
    let b = doc.block_raw_mut(block)?;
    let sect = sect_mut(b)?;
    Ok((number, count, report_value(number, sect)))
}

fn check_mm(what: &str, v: f64, lo: f64, hi: f64) -> EResult<f64> {
    if !v.is_finite() || v < lo || v > hi {
        return Err(format!("{what} {v} mm is out of range ({lo}–{hi} mm)"));
    }
    Ok(v)
}

/// Applies `set_page`; returns the section's original block (for the scope) and the result line.
pub(crate) fn set_page(
    doc: &mut Document,
    section: Option<usize>,
    size: Option<&PageSize>,
    orientation: Option<&str>,
    margins: Option<&MarginsMm>,
) -> EResult<(Option<usize>, String)> {
    if size.is_none() && orientation.is_none() && margins.is_none() {
        return Err("give at least one of size, orientation or margins_mm".into());
    }
    let secs = hf::sections(doc)?;
    if secs.is_empty() {
        return Err("the document has no section properties (w:sectPr)".into());
    }
    let sec = match section {
        Some(n) => secs.get(n.wrapping_sub(1)).ok_or_else(|| {
            format!(
                "section {n} does not exist (the document has {} section(s))",
                secs.len()
            )
        })?,
        None => secs.last().expect("a section"),
    };
    let (number, block) = (sec.number, sec.block);
    let landscape_wanted = match orientation {
        None => None,
        Some("portrait") => Some(false),
        Some("landscape") => Some(true),
        Some(o) => {
            return Err(format!(
                "'orientation' must be portrait or landscape, not '{o}'"
            ))
        }
    };
    let new_size: Option<(i64, i64, bool)> = match size {
        None => None,
        Some(PageSize::Named(n)) => {
            let hit = NAMED
                .iter()
                .find(|(x, _, _)| x.eq_ignore_ascii_case(n.trim()))
                .ok_or_else(|| {
                    format!("'size' must be A4, A5, Letter, Legal or {{w_mm, h_mm}}, not '{n}'")
                })?;
            Some((hit.1, hit.2, true))
        }
        Some(PageSize::Mm { w_mm, h_mm }) => {
            check_mm("page width", *w_mm, MIN_SIDE_MM, MAX_SIDE_MM)?;
            check_mm("page height", *h_mm, MIN_SIDE_MM, MAX_SIDE_MM)?;
            Some((mm_to_twips(*w_mm), mm_to_twips(*h_mm), false))
        }
    };

    let mut rev = doc.rev.take();
    let res = (|| -> EResult<String> {
        let b = doc.block_raw_mut(block)?;
        let sect = sect_mut(b)?;
        let old = sect.clone();
        let pg = sect.child("pgSz").cloned();
        let cur_w = num(pg.as_ref(), "w").unwrap_or(11906);
        let cur_h = num(pg.as_ref(), "h").unwrap_or(16838);
        let cur_land = pg.as_ref().and_then(|p| attr(p, "orient")) == Some("landscape")
            || (pg.as_ref().and_then(|p| attr(p, "orient")).is_none() && cur_w > cur_h);
        let (mut w, mut h, named) = new_size.unwrap_or((cur_w, cur_h, true));
        // A named size keeps the section's orientation unless one is given; a size in mm
        // is taken as given unless an orientation is given.
        let land = landscape_wanted.unwrap_or(if named { cur_land } else { w > h });
        if land {
            (w, h) = (w.max(h), w.min(h));
        } else {
            (w, h) = (w.min(h), w.max(h));
        }
        let mut pg_el = pg.unwrap_or_else(|| El::new("w:pgSz"));
        pg_el.set("w:w", &w.to_string());
        pg_el.set("w:h", &h.to_string());
        // A new size drops the printer paper code of the old one.
        let drop_code = size.is_some();
        pg_el.attrs.retain(|(k, _)| {
            let l = crate::verifier::xml::local(k);
            l != "orient" && !(drop_code && l == "code")
        });
        if land {
            pg_el.set("w:orient", "landscape");
        }

        let mar = sect.child("pgMar").cloned();
        let mut vals: Vec<(&str, i64)> = MARGINS
            .iter()
            .map(|(k, d)| (*k, num(mar.as_ref(), k).unwrap_or(*d)))
            .collect();
        if let Some(m) = margins {
            let (pw, ph) = (w as f64 / TWIPS_PER_MM, h as f64 / TWIPS_PER_MM);
            let given = [
                ("top", m.top, ph),
                ("right", m.right, pw),
                ("bottom", m.bottom, ph),
                ("left", m.left, pw),
                ("header", m.header, ph),
                ("footer", m.footer, ph),
                ("gutter", m.gutter, pw),
            ];
            for (k, v, side) in given {
                if let Some(v) = v {
                    let v = check_mm(&format!("margin {k}"), v, 0.0, side)?;
                    let t = mm_to_twips(v);
                    if let Some(x) = vals.iter_mut().find(|x| x.0 == k) {
                        x.1 = t;
                    }
                }
            }
        }
        let get = |k: &str| vals.iter().find(|x| x.0 == k).map(|x| x.1).unwrap_or(0);
        let min_text = mm_to_twips(MIN_TEXT_MM);
        if w - get("left") - get("right") - get("gutter") < min_text {
            return Err(format!(
                "the left, right and gutter margins leave less than {MIN_TEXT_MM} mm of text width on a {} mm wide page",
                twips_to_mm(w)
            ));
        }
        if h - get("top").abs() - get("bottom").abs() < min_text {
            return Err(format!(
                "the top and bottom margins leave less than {MIN_TEXT_MM} mm of text height on a {} mm high page",
                twips_to_mm(h)
            ));
        }
        let mut mar_el = mar.unwrap_or_else(|| El::new("w:pgMar"));
        for (k, v) in &vals {
            mar_el
                .attrs
                .retain(|(a, _)| crate::verifier::xml::local(a) != *k);
            mar_el.set(&format!("w:{k}"), &v.to_string());
        }
        put(sect, pg_el);
        put(sect, mar_el);
        if let Some(rv) = rev.as_mut() {
            let mut prev = old;
            prev.children.retain(|n| {
                !matches!(n, Node::El(e) if matches!(e.local(), "headerReference" | "footerReference" | "sectPrChange"))
            });
            prev.attrs.clear();
            prev.name = "w:sectPr".into();
            let mut ch = rv.mark("w:sectPrChange");
            ch.children.push(Node::El(prev));
            put(sect, ch);
        }
        Ok(report(number, sect))
    })();
    doc.rev = rev;
    let msg = res?;
    Ok((doc.origin.get(block).copied().flatten(), msg))
}
