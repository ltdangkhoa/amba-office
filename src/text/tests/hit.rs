//! Hit testing and caret geometry.

use unicode_segmentation::UnicodeSegmentation;

use super::breaking::VI;
use super::*;

fn justified() -> LaidParagraph {
    let props = ParagraphProps {
        align: Align::Justify,
        indent_left: 12.0,
        first_line: 18.0,
        ..ParagraphProps::default()
    };
    layout_paragraph(
        &lib(),
        &Paragraph::plain(VI, noto(11.0)).with_props(props),
        220.0,
    )
    .unwrap()
}

#[test]
fn carets_are_grapheme_boundaries() {
    let l = justified();
    let bounds: Vec<usize> = l
        .text
        .grapheme_indices(true)
        .map(|(i, _)| i)
        .chain([l.text.len()])
        .collect();
    let mut all = Vec::new();
    for ln in &l.lines {
        assert!(ln
            .carets
            .windows(2)
            .all(|w| w[0].x <= w[1].x && w[0].offset < w[1].offset));
        all.extend(ln.carets.iter().map(|c| c.offset));
    }
    for o in &all {
        assert!(
            bounds.binary_search(o).is_ok(),
            "{o} is not a grapheme boundary"
        );
    }
    // Every boundary is reachable; wrap offsets appear twice (end of a line, start of the next).
    let mut dedup = all.clone();
    dedup.dedup();
    assert_eq!(dedup, bounds);
    assert_eq!(all.len() - dedup.len(), l.lines.len() - 1);
}

#[test]
fn hit_test_and_caret_rect_round_trip() {
    let l = justified();
    let mut checked = 0;
    for (k, ln) in l.lines.iter().enumerate() {
        let mid = ln.y_top + ln.height / 2.0;
        for c in &ln.carets {
            let aff = if c.offset == ln.range.end && ln.end == LineEnd::Wrap {
                Affinity::Upstream
            } else {
                Affinity::Downstream
            };
            let r = caret_rect(&l, c.offset, aff);
            assert!(
                (r.x - c.x).abs() < 1e-4,
                "line {k} offset {}: caret x {} != {}",
                c.offset,
                r.x,
                c.x
            );
            assert!((r.y - (ln.baseline - ln.ascent)).abs() < 1e-4);
            assert_eq!(hit_test(&l, c.x, mid), (c.offset, aff), "line {k}");
            checked += 1;
        }
    }
    assert!(checked > 200);
}

#[test]
fn wrap_boundary_affinity() {
    let l = justified();
    let (a, b) = (&l.lines[0], &l.lines[1]);
    assert_eq!(a.range.end, b.range.start);
    let up = caret_rect(&l, a.range.end, Affinity::Upstream);
    let down = caret_rect(&l, a.range.end, Affinity::Downstream);
    assert!(up.y < down.y);
    assert!((down.x - b.carets[0].x).abs() < 1e-4);
    assert!(up.x > down.x);
}

#[test]
fn hit_test_outside_the_text() {
    let l = justified();
    // Above the paragraph: the first line; left of it: its start.
    assert_eq!(hit_test(&l, -50.0, -10.0), (0, Affinity::Downstream));
    // Below the paragraph, far right: the end of the text.
    assert_eq!(
        hit_test(&l, 1000.0, l.height + 50.0),
        (l.text.len(), Affinity::Downstream)
    );
    // Far right of a wrapped line: its end, upstream.
    let ln = &l.lines[1];
    assert_eq!(
        hit_test(&l, 1000.0, ln.y_top + 1.0),
        (ln.range.end, Affinity::Upstream)
    );
    // Offsets past the text clamp to the end.
    let end = caret_rect(&l, usize::MAX, Affinity::Downstream);
    assert!((end.x - l.lines.last().unwrap().carets.last().unwrap().x).abs() < 1e-4);
}

#[test]
fn hit_test_picks_the_nearest_boundary() {
    let lib = lib();
    let l = layout_paragraph(&lib, &Paragraph::plain("Mười", noto(20.0)), 300.0).unwrap();
    let c = &l.lines[0].carets;
    assert_eq!(c.len(), 5);
    let y = l.lines[0].baseline;
    // Just left / right of the midpoint between "M" and "ư".
    let mid = (c[1].x + c[2].x) / 2.0;
    assert_eq!(hit_test(&l, mid - 0.1, y).0, c[1].offset);
    assert_eq!(hit_test(&l, mid + 0.1, y).0, c[2].offset);
    // A line break: the caret after "\n" is on the next line.
    let l = layout_paragraph(&lib, &Paragraph::plain("ab\ncd", noto(11.0)), 300.0).unwrap();
    let r = caret_rect(&l, 3, Affinity::Upstream);
    assert!((r.y - (l.lines[1].baseline - l.lines[1].ascent)).abs() < 1e-4);
    assert_eq!(
        hit_test(&l, 1000.0, l.lines[0].baseline),
        (2, Affinity::Downstream)
    );
}
