//! Geometric layout checks of a written deck or Word document, without rendering
//! (ADR-065 option a, promoted from `spikes/render-verify`, TASK-464).
//!
//! The crate stays font-free: text widths come from a [`Metrics`] the caller injects (the
//! app measures with its bundled Noto Sans), scaled by a measured per-family width factor
//! ([`WIDTH_FACTORS`], data). Findings carry a position-free `key` (sub-kind + hash of the
//! shape's or block's XML) so a guard can subtract what the source already had.
//!
//! pptx sub-kinds: `textOverflow`, `offSlide`, `overlap`, `tinyFont`;
//! docx sub-kinds: `imageTooWide`, `tableTooWide`, `longString`.

mod docx;
pub mod ph;
mod pptx;
mod pptx_ctx;
mod pptx_text;
mod text;

#[cfg(test)]
mod tests;

pub use docx::{check_docx, BlockFit};
pub use pptx::{check_pptx, PptxReport, ShapeFit};
pub use text::{wrap, Run, Wrapped};

use crate::verifier::xml::El;
use sha2::{Digest, Sha256};

pub const TEXT_OVERFLOW: &str = "textOverflow";
pub const OFF_SLIDE: &str = "offSlide";
pub const OVERLAP: &str = "overlap";
pub const TINY_FONT: &str = "tinyFont";
pub const IMAGE_TOO_WIDE: &str = "imageTooWide";
pub const TABLE_TOO_WIDE: &str = "tableTooWide";
pub const LONG_STRING: &str = "longString";

/// Text advances of the face the caller measures with (one em = font size).
pub trait Metrics {
    /// Advance of `c` in em units, before the family factor.
    fn advance_em(&self, c: char) -> f64;
    /// Average advance of `family` relative to the measured face.
    fn width_factor(&self, family: &str) -> f64 {
        width_factor(family)
    }
}

/// A face-free estimate (0.55 em per Latin character): tests and callers without fonts.
pub struct ApproxMetrics;

impl Metrics for ApproxMetrics {
    fn advance_em(&self, c: char) -> f64 {
        if is_wide(c) {
            1.0
        } else if c == ' ' {
            0.26
        } else {
            0.55
        }
    }
}

/// Average advance of a family relative to Noto Sans. Measured against metric-compatible
/// faces (Carlito for Calibri, …) by the spike's `factors` command; the entries after
/// `noto sans` are estimates. Unknown families count as 1.0 (wide, safe).
pub const WIDTH_FACTORS: &[(&str, f64)] = &[
    ("calibri", 0.86),
    ("carlito", 0.86),
    ("arial narrow", 0.78),
    ("arial", 0.95),
    ("helvetica", 0.95),
    ("liberation sans", 0.95),
    ("times new roman", 0.87),
    ("times", 0.87),
    ("georgia", 0.94),
    ("verdana", 1.10),
    ("tahoma", 0.96),
    ("courier new", 1.21),
    ("noto sans", 1.00),
    ("aptos", 0.90),
    ("segoe ui", 0.94),
    ("cambria", 0.88),
    ("garamond", 0.82),
    ("century gothic", 1.04),
    ("consolas", 1.00),
];

pub fn width_factor(family: &str) -> f64 {
    let f = family.trim().to_ascii_lowercase();
    WIDTH_FACTORS
        .iter()
        .find(|(k, _)| f.starts_with(k))
        .map(|(_, v)| *v)
        .unwrap_or(1.0)
}

/// East Asian wide/fullwidth characters (CJK, kana, hangul, fullwidth forms): one em.
pub fn is_wide(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x115F | 0x2E80..=0x303E | 0x3041..=0x33FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF |
        0xA960..=0xA97F | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 |
        0xFFE0..=0xFFE6 | 0x20000..=0x2FFFD)
}

/// Width in points of `s` at `size_pt` in `family` (bold adds about 6 %).
pub fn width_pt(m: &dyn Metrics, s: &str, size_pt: f64, family: &str, bold: bool) -> f64 {
    let factor = m.width_factor(family) * if bold { 1.06 } else { 1.0 };
    s.chars()
        .map(|c| {
            if c == '\t' {
                2.0
            } else if is_wide(c) {
                1.0
            } else {
                m.advance_em(c)
            }
        })
        .sum::<f64>()
        * size_pt
        * factor
}

/// One layout defect.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    /// Sub-kind (`textOverflow`, …).
    pub sub: &'static str,
    /// Slide number (pptx) or body block number (docx), 1-based.
    pub at: usize,
    /// Shape (`name#id`) or block description.
    pub shape: String,
    pub detail: String,
    /// Position-free identity: sub-kind + hash of the shape/block XML.
    pub key: String,
}

impl Finding {
    pub fn message(&self) -> String {
        let at = if self.sub == IMAGE_TOO_WIDE
            || self.sub == TABLE_TOO_WIDE
            || self.sub == LONG_STRING
        {
            "block"
        } else {
            "slide"
        };
        format!(
            "{at} {}: {} {} ({})",
            self.at,
            describe(self.sub),
            self.shape,
            self.detail
        )
    }
}

fn describe(sub: &str) -> &'static str {
    match sub {
        TEXT_OVERFLOW => "text overflows",
        OFF_SLIDE => "content outside the slide in",
        OVERLAP => "text covered in",
        TINY_FONT => "text below 10 pt in",
        IMAGE_TOO_WIDE => "picture wider than the page column:",
        TABLE_TOO_WIDE => "table wider than the page column:",
        LONG_STRING => "unbroken text wider than the page column in",
        _ => "layout problem in",
    }
}

/// Stable hash of an element's XML (16 hex digits).
pub fn hash_el(e: &El) -> String {
    let mut s = String::new();
    crate::verifier::xml::write_el(e, &mut s);
    Sha256::digest(s.as_bytes())
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect()
}
