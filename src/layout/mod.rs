//! Layout estimates of decks and Word documents in the app (ADR-065 a, TASK-464): the
//! `crate::verifier::layout` checks measured with the bundled Noto Sans (the face the PDF
//! compiler embeds) times the crate's per-family width factors. Used by the office
//! deliverable guard, `presentation_inspect` / `document_inspect` and `pptx_write`.

use crate::verifier::layout::{self, Metrics, PptxReport};
use std::collections::BTreeMap;
use std::sync::OnceLock;

pub use crate::verifier::layout::{BlockFit, Finding, ShapeFit};

pub type Parts = BTreeMap<String, Vec<u8>>;

/// Advances of the bundled Noto Sans (default instance of the variable face).
pub struct NotoMetrics;

/// The bundled Noto Sans; `None` without the `fallback-fonts` feature (estimates then use a
/// flat average advance).
fn face() -> Option<&'static ttf_parser::Face<'static>> {
    static F: OnceLock<Option<ttf_parser::Face<'static>>> = OnceLock::new();
    #[cfg(feature = "fallback-fonts")]
    let parse = || ttf_parser::Face::parse(crate::fonts::NOTO_SANS_TTF, 0).ok();
    #[cfg(not(feature = "fallback-fonts"))]
    let parse = || None;
    F.get_or_init(parse).as_ref()
}

impl Metrics for NotoMetrics {
    fn advance_em(&self, c: char) -> f64 {
        let Some(f) = face() else { return 0.55 };
        let upm = f64::from(f.units_per_em());
        f.glyph_index(c)
            .and_then(|g| f.glyph_hor_advance(g))
            .map(|a| f64::from(a) / upm)
            .unwrap_or(0.6)
    }
}

pub fn pptx(parts: &Parts) -> PptxReport {
    layout::check_pptx(parts, &NotoMetrics)
}

pub fn docx(parts: &Parts) -> (Vec<Finding>, Vec<BlockFit>) {
    layout::check_docx(parts, &NotoMetrics)
}

/// Rounds to one decimal for tool output.
pub fn r1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// `presentation_inspect` estimate of one text shape.
pub fn shape_json(s: &ShapeFit) -> serde_json::Value {
    let mut v = serde_json::json!({
        "fits": s.fits,
        "textPt": r1(s.text_pt),
        "availPt": r1(s.avail_pt),
        "fillPct": if s.avail_pt > 0.0 { (s.text_pt / s.avail_pt * 100.0).round() } else { 0.0 },
        "autofit": s.autofit,
    });
    if s.overflow_pt > 0.0 {
        v["overflowPt"] = serde_json::json!(r1(s.overflow_pt));
    }
    if let Some(m) = s.min_font_pt {
        v["minFontPt"] = serde_json::json!(r1(m));
    }
    if let Some(k) = s.shrink_needed {
        v["shrinkNeededPct"] = serde_json::json!((k * 100.0).round());
    }
    if let Some(k) = s.font_scale {
        v["fontScalePct"] = serde_json::json!((k * 100.0).round());
    }
    v
}

#[cfg(test)]
mod tests;
#[cfg(any(test, feature = "test-support"))]
// Only `bullets` is used outside the crate's own tests.
#[cfg_attr(not(test), allow(dead_code))]
mod variants;

/// `n` long bullets (12 words each) for layout tests elsewhere.
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub fn variants_bullets(n: usize) -> Vec<String> {
    variants::bullets(n, 12)
}
