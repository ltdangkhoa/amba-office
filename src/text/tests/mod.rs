//! Tests of the text engine. Bundled fonts only, so every number here is deterministic.

use super::*;

mod bench;
mod breaking;
mod fonts;
mod hit;
mod render;
mod script_fallback;
pub(crate) mod synth_font;
mod tabs;

pub(super) fn lib() -> FontLibrary {
    FontLibrary::bundled()
}

pub(super) fn noto(size: f32) -> RunStyle {
    RunStyle::new("Noto Sans", size)
}

/// `(text, x, width_used)` per line, for goldens.
pub(super) fn line_texts(l: &LaidParagraph) -> Vec<(String, f32)> {
    l.lines
        .iter()
        .map(|ln| (l.text[ln.range.clone()].to_string(), ln.width_used))
        .collect()
}

#[allow(dead_code)] // debugging aid: prints the lines of a layout
pub(super) fn dump(l: &LaidParagraph) {
    for ln in &l.lines {
        eprintln!(
            "{:?} y={:.2} base={:.2} h={:.2} used={:.2} end={:?} spans={}",
            &l.text[ln.range.clone()],
            ln.y_top,
            ln.baseline,
            ln.height,
            ln.width_used,
            ln.end,
            ln.spans
                .iter()
                .map(|s| format!("[{:?} {:.2}+{:.2} {:?}]", s.kind, s.x, s.width, s.text))
                .collect::<String>()
        );
    }
}
