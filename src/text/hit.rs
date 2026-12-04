//! Hit testing and caret geometry over a laid-out paragraph, by grapheme cluster.

use super::output::{Affinity, LaidParagraph, Line, LineEnd, TextRect};

/// The text position under a point (paragraph coordinates, points).
///
/// Picks the line whose box contains `y` (the first or last line when `y` is above or below
/// the paragraph), then the nearest grapheme boundary on that line. Returns the byte offset in
/// [`LaidParagraph::text`] and its affinity: [`Affinity::Upstream`] only for the end of a
/// wrapped line (the same offset is also the start of the next line).
pub fn hit_test(laid: &LaidParagraph, x: f32, y: f32) -> (usize, Affinity) {
    let Some(line) = laid
        .lines
        .iter()
        .find(|l| y < l.y_top + l.height)
        .or_else(|| laid.lines.last())
    else {
        return (0, Affinity::Downstream);
    };
    let Some(stop) = line
        .carets
        .iter()
        .min_by(|a, b| (a.x - x).abs().total_cmp(&(b.x - x).abs()))
    else {
        return (line.range.start, Affinity::Downstream);
    };
    let upstream = stop.offset == line.range.end
        && line.end == LineEnd::Wrap
        && line.range.end > line.range.start;
    (
        stop.offset,
        if upstream {
            Affinity::Upstream
        } else {
            Affinity::Downstream
        },
    )
}

/// The caret rectangle (zero width) for a byte offset.
///
/// `offset` is clamped to the text and moved back to a grapheme boundary the line knows.
/// At the offset where a line wraps, `Upstream` puts the caret at the end of the upper line
/// and `Downstream` at the start of the lower one. The rectangle spans the line's ascent and
/// descent around its baseline.
pub fn caret_rect(laid: &LaidParagraph, offset: usize, affinity: Affinity) -> TextRect {
    let offset = offset.min(laid.text.len());
    let mut chosen: Option<(&Line, f32)> = None;
    for line in &laid.lines {
        // The last stop at or before `offset` on this line.
        let Some(stop) = line.carets.iter().rev().find(|c| c.offset <= offset) else {
            continue;
        };
        let inside =
            offset < line.range.end || (offset == line.range.end && line.end != LineEnd::Break);
        if offset >= line.range.start && inside {
            chosen = Some((line, stop.x));
            let wraps_here = offset == line.range.end && line.end == LineEnd::Wrap;
            if !(wraps_here && affinity == Affinity::Downstream) {
                break;
            }
        }
    }
    let (line, x) = chosen.unwrap_or_else(|| {
        let line = laid
            .lines
            .last()
            .expect("a paragraph has at least one line");
        (line, line.carets.last().map_or(0.0, |c| c.x))
    });
    TextRect {
        x,
        y: line.baseline - line.ascent,
        width: 0.0,
        height: line.ascent + line.descent,
    }
}
