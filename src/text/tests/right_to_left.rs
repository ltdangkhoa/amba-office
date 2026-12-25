//! Text written from right to left: the room of its letters, and where they are drawn in it.
//! In a font that has the letters.

use super::*;

fn laid(text: &str, width: f32) -> LaidParagraph {
    let style = RunStyle::new("Liberation Sans", 10.0);
    layout_paragraph(&lib(), &Paragraph::plain(text, style), width).unwrap()
}

/// Each glyph's character and left edge, from left to right.
fn drawn(l: &LaidParagraph, line: usize) -> Vec<(char, f32)> {
    let spans = l.lines[line].spans.iter();
    let glyphs = spans.flat_map(|sp| sp.glyphs.iter().map(move |g| (g.cluster, sp.x + g.x)));
    let mut out: Vec<_> = glyphs
        .map(|(at, x)| (l.text[at..].chars().next().unwrap(), x))
        .collect();
    out.sort_by(|a, b| a.1.total_cmp(&b.1));
    out
}

fn read(l: &LaidParagraph, line: usize) -> String {
    drawn(l, line).iter().map(|g| g.0).collect()
}

/// With the bundled fonts: how full the lines are depends on the width of the letters.
#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn a_long_paragraph_wraps() {
    for words in [19, 20] {
        let l = laid(&"מילה ארוכה מאוד ".repeat(words), 200.0);
        assert!(l.lines.len() > 3, "{} lines", l.lines.len());
        for line in &l.lines {
            assert!(line.width_used <= 200.0, "{}", line.width_used);
        }
        let used: f32 = l.lines.iter().map(|l| l.width_used).sum();
        assert!(used > 180.0 * (l.lines.len() - 1) as f32, "{used}");
    }
}

#[test]
fn every_letter_has_the_room_it_has_alone() {
    let width = |t: &str| laid(t, 1000.0).lines[0].width_used;
    let text = "שלום";
    let alone: f32 = text.chars().map(|c| width(&c.to_string())).sum();
    for all in [text, "שלוםש"] {
        let l = laid(all, 1000.0);
        let stops = &l.lines[0].carets;
        assert!(stops.windows(2).all(|w| w[1].x - w[0].x > 1.0), "{stops:?}");
        assert!((stops[4].x - alone).abs() < 0.01, "{alone} {stops:?}");
    }
}

#[test]
fn text_after_it_stands_and_reads_as_it_would_alone() {
    let l = laid("שלום sau cùng.", 1000.0);
    assert_eq!(read(&l, 0), "םולש sau cùng.");
    let alone = laid(" sau cùng.", 1000.0);
    let from = l.lines[0].carets[4].x;
    assert!(from > 15.0);
    for (a, b) in drawn(&l, 0)[4..].iter().zip(drawn(&alone, 0)) {
        assert!((a.1 - from - b.1).abs() < 0.01, "{a:?} {b:?}");
    }
}

#[test]
fn it_reads_from_the_right_end_of_its_room() {
    let reads = |t: &str| read(&laid(t, 1000.0), 0);
    assert_eq!(reads("a שלום עולם b"), "a םלוע םולש b");
    assert_eq!(reads("שלום"), "םולש");
    assert_eq!(reads("שלום 12.5% עולם"), "םלוע 12.5% םולש");
    // Each line for itself.
    let l = laid("שלום עולם", 25.0);
    assert_eq!((read(&l, 0).trim(), read(&l, 1).as_str()), ("םולש", "םלוע"));
}

#[test]
fn text_without_it_is_shaped_as_one() {
    // The pair is kerned: the text is not cut between the letters.
    let width = |t: &str| {
        let style = RunStyle {
            kerning: true,
            ..RunStyle::new("Liberation Sans", 10.0)
        };
        let laid = layout_paragraph(&lib(), &Paragraph::plain(t, style), 1000.0);
        laid.unwrap().lines[0].width_used
    };
    assert!(width("AV") < width("A") + width("V") - 0.1);
}

/// Text with names and numbers pasted from elsewhere has such marks.
#[test]
fn a_mark_without_letters_turns_nothing() {
    let marks = "\u{61C}\u{200E}\u{200F}\u{202A}\u{202B}\u{202C}\u{202D}\u{202E}\u{2066}\u{2067}\u{2068}\u{2069}";
    for mark in marks.chars() {
        let plain = "Kris Luu hello +84 90-123";
        let l = laid(&format!("{mark}Kris Luu{mark} hello +84 90-123"), 1000.0);
        let shown: String = read(&l, 0).chars().filter(|c| *c != mark).collect();
        assert_eq!(shown, plain, "{mark:?}");
        let glyphs = l.lines[0].spans.iter().flat_map(|sp| &sp.glyphs);
        let clusters: Vec<usize> = glyphs.map(|g| g.cluster).collect();
        assert!(clusters.is_sorted(), "{mark:?}: {clusters:?}");
    }
}

#[test]
fn a_date_after_it_is_drawn_as_written() {
    let reads = |t: &str| read(&laid(t, 1000.0), 0);
    assert_eq!(reads("שלום 2026-12-23"), "2026-12-23 םולש");
    assert_eq!(
        reads("\u{2068}שלום\u{2069} hello").replace(['\u{2068}', '\u{2069}'], ""),
        "םולש hello"
    );
}
