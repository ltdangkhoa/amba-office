//! Line-break goldens, Unicode handling, alignment, justification and indents.

use unicode_normalization::UnicodeNormalization;

use super::*;

pub(super) const VI: &str = "Báo cáo tài chính hợp nhất cho năm tài chính kết thúc ngày 31 tháng 12 năm 2025 được lập theo Chuẩn mực kế toán Việt Nam, Chế độ kế toán doanh nghiệp Việt Nam và các quy định pháp lý có liên quan đến việc lập và trình bày báo cáo tài chính hợp nhất.";
pub(super) const EN: &str = "The quick brown fox jumps over the lazy dog. Pack my box with five dozen liquor jugs, then measure twice and cut once.";

fn assert_golden(l: &LaidParagraph, want: &[(&str, f32)]) {
    let got = line_texts(l);
    assert_eq!(got.len(), want.len(), "line count: {got:?}");
    for ((gt, gw), (wt, ww)) in got.iter().zip(want) {
        assert_eq!(gt, wt);
        assert!((gw - ww).abs() < 0.01, "{gt:?}: width {gw} != {ww}");
    }
}

#[test]
fn english_breaks_golden() {
    let l = layout_paragraph(&lib(), &Paragraph::plain(EN, noto(11.0)), 240.0).unwrap();
    // No kerning, as in Office (TASK-770).
    assert_golden(
        &l,
        &[
            ("The quick brown fox jumps over the lazy dog. ", 234.058),
            ("Pack my box with five dozen liquor jugs, then ", 233.079),
            ("measure twice and cut once.", 147.521),
        ],
    );
    // With the font's kerning the lines are a little narrower (the TASK-761 goldens).
    let kerned = RunStyle {
        kerning: true,
        ..noto(11.0)
    };
    let k = layout_paragraph(&lib(), &Paragraph::plain(EN, kerned), 240.0).unwrap();
    assert_golden(
        &k,
        &[
            ("The quick brown fox jumps over the lazy dog. ", 233.178),
            ("Pack my box with five dozen liquor jugs, then ", 232.749),
            ("measure twice and cut once.", 147.301),
        ],
    );
    assert_eq!(
        l.lines.iter().map(|l| l.end).collect::<Vec<_>>(),
        [LineEnd::Wrap, LineEnd::Wrap, LineEnd::End]
    );
    // Natural line height of Noto Sans: (ascender 1069 + descender 293) / 1000 em.
    assert!((l.lines[0].height - 14.982).abs() < 0.01);
    assert!((l.height - 3.0 * 14.982).abs() < 0.02);
}

#[test]
fn vietnamese_breaks_golden() {
    let l = layout_paragraph(&lib(), &Paragraph::plain(VI, noto(11.0)), 240.0).unwrap();
    assert_golden(
        &l,
        &[
            ("Báo cáo tài chính hợp nhất cho năm tài chính ", 232.870),
            ("kết thúc ngày 31 tháng 12 năm 2025 được lập ", 236.104),
            ("theo Chuẩn mực kế toán Việt Nam, Chế độ kế ", 234.388),
            ("toán doanh nghiệp Việt Nam và các quy định ", 231.143),
            ("pháp lý có liên quan đến việc lập và trình bày ", 231.418),
            ("báo cáo tài chính hợp nhất.", 140.514),
        ],
    );
}

#[test]
fn nfd_input_gives_identical_output() {
    let lib = lib();
    let nfd: String = VI.nfd().collect();
    assert_ne!(nfd, VI);
    let props = ParagraphProps {
        align: Align::Justify,
        ..ParagraphProps::default()
    };
    let a = layout_paragraph(
        &lib,
        &Paragraph::plain(VI, noto(11.0)).with_props(props.clone()),
        200.0,
    )
    .unwrap();
    let b = layout_paragraph(
        &lib,
        &Paragraph::plain(nfd, noto(11.0)).with_props(props),
        200.0,
    )
    .unwrap();
    assert_eq!(a, b);
}

#[test]
fn vietnamese_diacritics_shape_as_one_cluster() {
    let lib = lib();
    // Precomposed after NFC: one glyph per letter.
    let l = layout_paragraph(
        &lib,
        &Paragraph::plain("Vie\u{323}\u{302}t", noto(20.0)),
        500.0,
    )
    .unwrap();
    assert_eq!(l.text, "Việt");
    let glyphs: Vec<&Glyph> = l.lines[0].spans.iter().flat_map(|s| &s.glyphs).collect();
    assert_eq!(glyphs.len(), 4);
    assert!(glyphs.iter().all(|g| g.id != 0));
    // No precomposed form: base + mark, the mark positioned by GPOS on the base.
    let l = layout_paragraph(
        &lib,
        &Paragraph::plain("q\u{323}\u{302}x", noto(20.0)),
        500.0,
    )
    .unwrap();
    let sp = &l.lines[0].spans[0];
    let q: Vec<&Glyph> = sp.glyphs.iter().filter(|g| g.cluster == 0).collect();
    assert_eq!(q.len(), 3, "{:?}", sp.glyphs);
    assert!(q.iter().all(|g| g.id != 0));
    let base_adv = q[0].advance;
    assert!(base_adv > 5.0);
    assert!(
        q[1].advance.abs() < 0.01 && q[2].advance.abs() < 0.01,
        "marks have no advance"
    );
    // The marks' ink sits over/under the base's ink (GPOS mark-to-base), dot below the
    // baseline, circumflex above the x-height.
    let face = lib.face(FaceId(0), None).unwrap();
    let k = 20.0 / face.units_per_em() as f32;
    let ink = |g: &Glyph| {
        let b = face
            .glyph_bounding_box(rustybuzz::ttf_parser::GlyphId(g.id))
            .unwrap();
        (
            g.x + b.x_min as f32 * k,
            g.x + b.x_max as f32 * k,
            g.y_offset - b.y_max as f32 * k,
            g.y_offset - b.y_min as f32 * k,
        )
    };
    let (bx0, bx1, _, _) = ink(q[0]);
    for m in &q[1..] {
        let (x0, x1, top, bottom) = ink(m);
        let cx = (x0 + x1) / 2.0;
        assert!(
            cx > bx0 && cx < bx1,
            "mark centre {cx} outside base ink {bx0}..{bx1}"
        );
        assert!(
            top > 0.0 || bottom < -9.0,
            "mark neither below the baseline nor above x-height: {top}..{bottom}"
        );
    }
    // One caret stop for the whole grapheme, then "x", then the end.
    let offsets: Vec<usize> = l.lines[0].carets.iter().map(|c| c.offset).collect();
    assert_eq!(offsets, [0, "q\u{323}\u{302}".len(), l.text.len()]);
}

#[test]
fn long_word_breaks_between_graphemes() {
    let lib = lib();
    let word = "Siêuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuuudàiiiiiiiiiiiiiiiiiiiiiiiii";
    let l = layout_paragraph(&lib, &Paragraph::plain(word, noto(11.0)), 60.0).unwrap();
    assert!(l.lines.len() >= 3);
    let mut joined = String::new();
    for ln in &l.lines {
        assert!(ln.width_used <= 60.0 + 0.001, "{}", ln.width_used);
        assert!(ln.width_used > 50.0 || ln.end == LineEnd::End);
        joined.push_str(&l.text[ln.range.clone()]);
    }
    assert_eq!(joined, l.text);
}

#[test]
fn trailing_spaces_do_not_count() {
    let lib = lib();
    let a = layout_paragraph(&lib, &Paragraph::plain("abc", noto(11.0)), 300.0).unwrap();
    let b = layout_paragraph(&lib, &Paragraph::plain("abc     ", noto(11.0)), 300.0).unwrap();
    assert!((a.lines[0].width_used - b.lines[0].width_used).abs() < 1e-4);
    // Right alignment puts the last letter, not the spaces, at the edge.
    let props = ParagraphProps {
        align: Align::Right,
        ..ParagraphProps::default()
    };
    let r = layout_paragraph(
        &lib,
        &Paragraph::plain("abc     ", noto(11.0)).with_props(props),
        300.0,
    )
    .unwrap();
    let sp = &r.lines[0].spans[0];
    assert!((sp.x + a.lines[0].width_used - 300.0).abs() < 0.01);
}

fn aligned(align: Align) -> LaidParagraph {
    let props = ParagraphProps {
        align,
        indent_left: 10.0,
        indent_right: 20.0,
        ..ParagraphProps::default()
    };
    layout_paragraph(
        &lib(),
        &Paragraph::plain(EN, noto(11.0)).with_props(props),
        260.0,
    )
    .unwrap()
}

fn content_right(ln: &Line, text: &str) -> f32 {
    // Right edge of the last non-space glyph cluster.
    let sp = ln
        .spans
        .iter()
        .rev()
        .find(|s| !text[s.range.clone()].trim().is_empty())
        .unwrap();
    let trailing = text[sp.range.clone()].len() - text[sp.range.clone()].trim_end().len();
    let keep = sp.glyphs.len() - trailing;
    let g = &sp.glyphs[keep - 1];
    sp.x + g.x + g.advance
}

#[test]
fn left_center_right_alignment() {
    let l = aligned(Align::Left);
    for ln in &l.lines {
        assert!((ln.spans[0].x - 10.0).abs() < 1e-4);
    }
    let c = aligned(Align::Center);
    for ln in &c.lines {
        let expect = 10.0 + (230.0 - ln.width_used) / 2.0;
        assert!((ln.spans[0].x - expect).abs() < 0.01);
    }
    let r = aligned(Align::Right);
    for ln in &r.lines {
        assert!((content_right(ln, &r.text) - 240.0).abs() < 0.01);
    }
    // Same breaks whatever the alignment.
    let ranges = |l: &LaidParagraph| l.lines.iter().map(|x| x.range.clone()).collect::<Vec<_>>();
    assert_eq!(ranges(&l), ranges(&c));
    assert_eq!(ranges(&l), ranges(&r));
}

#[test]
fn justify_stretches_all_but_the_last_line() {
    let j = aligned(Align::Justify);
    let n = j.lines.len();
    assert!(n >= 3);
    for (k, ln) in j.lines.iter().enumerate() {
        let right = content_right(ln, &j.text);
        if k + 1 < n {
            assert!((right - 240.0).abs() < 0.01, "line {k} ends at {right}");
            // One span per word: every span but the last ends with its (stretched) space.
            let words = j.text[ln.range.clone()].split_whitespace().count();
            assert_eq!(ln.spans.len(), words);
            for w in ln.spans.windows(2) {
                assert!((w[0].right() - w[1].x).abs() < 1e-3);
                assert!(w[0].text.ends_with(' '));
            }
        } else {
            assert!(right < 239.0);
            assert_eq!(ln.spans.len(), 1);
        }
    }
}

#[test]
fn distributed_stretches_the_last_line_too() {
    let d = aligned(Align::Distributed);
    for ln in &d.lines {
        assert!((content_right(ln, &d.text) - 240.0).abs() < 0.01);
    }
}

#[test]
fn indents_first_line_and_hanging() {
    let lib = lib();
    let run = |first_line: f32| {
        let props = ParagraphProps {
            indent_left: 36.0,
            first_line,
            ..ParagraphProps::default()
        };
        layout_paragraph(
            &lib,
            &Paragraph::plain(EN, noto(11.0)).with_props(props),
            240.0,
        )
        .unwrap()
    };
    let first = run(18.0);
    assert!((first.lines[0].spans[0].x - 54.0).abs() < 1e-4);
    assert!((first.lines[1].spans[0].x - 36.0).abs() < 1e-4);
    assert!(first.lines[0].width_used <= 240.0 - 54.0);
    let hanging = run(-18.0);
    assert!((hanging.lines[0].spans[0].x - 18.0).abs() < 1e-4);
    assert!((hanging.lines[1].spans[0].x - 36.0).abs() < 1e-4);
    assert!(hanging.lines[1].width_used <= 240.0 - 36.0);
}

#[test]
fn line_breaks_inside_a_paragraph() {
    let lib = lib();
    let l = layout_paragraph(
        &lib,
        &Paragraph::plain("một\nhai\r\nba\n", noto(11.0)),
        300.0,
    )
    .unwrap();
    let texts: Vec<&str> = l.lines.iter().map(|ln| &l.text[ln.range.clone()]).collect();
    assert_eq!(texts, ["một\n", "hai\r\n", "ba\n", ""]);
    assert_eq!(
        l.lines.iter().map(|l| l.end).collect::<Vec<_>>(),
        [LineEnd::Break, LineEnd::Break, LineEnd::Break, LineEnd::End]
    );
    assert!((l.lines[3].height - l.lines[0].height).abs() < 1e-4);
    // Justify stretches a line ended by a line break (Word's default), not the last line.
    let props = ParagraphProps {
        align: Align::Justify,
        ..ParagraphProps::default()
    };
    let j = layout_paragraph(
        &lib,
        &Paragraph::plain("a b\nc d", noto(11.0)).with_props(props),
        100.0,
    )
    .unwrap();
    assert!((content_right(&j.lines[0], &j.text) - 100.0).abs() < 0.01);
    assert!(content_right(&j.lines[1], &j.text) < 50.0);
}

#[test]
fn empty_paragraph_has_one_line() {
    let lib = lib();
    let l = layout_paragraph(&lib, &Paragraph::plain("", noto(22.0)), 300.0).unwrap();
    assert_eq!(l.lines.len(), 1);
    assert!(l.lines[0].spans.is_empty());
    assert!((l.lines[0].height - 2.0 * 14.982).abs() < 0.02);
    let none = layout_paragraph(&lib, &Paragraph::default(), 300.0).unwrap();
    assert!(
        (none.height - 14.982).abs() < 0.01,
        "default style is 11 pt"
    );
    assert_eq!(FontLibrary::new().len(), 0);
    assert_eq!(
        layout_paragraph(&FontLibrary::new(), &none_para(), 100.0),
        Err(TextError::NoFonts)
    );
}

fn none_para() -> Paragraph {
    Paragraph::plain("x", noto(11.0))
}

#[test]
fn line_spacing_modes() {
    let lib = lib();
    let natural = 14.982f32;
    let run = |line_spacing: LineSpacing| {
        let props = ParagraphProps {
            line_spacing,
            space_before: 6.0,
            space_after: 4.0,
            ..ParagraphProps::default()
        };
        layout_paragraph(
            &lib,
            &Paragraph::plain(EN, noto(11.0)).with_props(props),
            240.0,
        )
        .unwrap()
    };
    let check = |l: &LaidParagraph, h: f32| {
        assert_eq!(l.lines.len(), 3);
        let mut y = 6.0;
        for ln in &l.lines {
            assert!((ln.y_top - y).abs() < 0.01);
            assert!((ln.height - h).abs() < 0.01, "{} != {h}", ln.height);
            assert!((ln.baseline - (ln.y_top + ln.height - ln.descent)).abs() < 1e-4);
            y += ln.height;
        }
        assert!((l.height - (y + 4.0)).abs() < 0.01);
    };
    check(&run(LineSpacing::Single), natural);
    check(&run(LineSpacing::Multiple(1.5)), natural * 1.5);
    check(&run(LineSpacing::Multiple(2.0)), natural * 2.0);
    check(&run(LineSpacing::Exact(12.0)), 12.0);
    check(&run(LineSpacing::AtLeast(10.0)), natural);
    check(&run(LineSpacing::AtLeast(20.0)), 20.0);
}

#[test]
fn mixed_sizes_share_one_baseline() {
    let lib = lib();
    let para = Paragraph::default()
        .with_run("Nhỏ ", noto(10.0))
        .with_run("LỚN", noto(30.0))
        .with_run(" nhỏ", noto(10.0));
    let l = layout_paragraph(&lib, &para, 400.0).unwrap();
    assert_eq!(l.lines.len(), 1);
    let ln = &l.lines[0];
    assert_eq!(ln.spans.len(), 3);
    assert!(ln.spans.iter().all(|s| s.baseline_shift == 0.0));
    assert_eq!(
        ln.spans.iter().map(|s| s.size).collect::<Vec<_>>(),
        [10.0, 30.0, 10.0]
    );
    // The 30 pt run sets the line's ascent and height.
    assert!((ln.ascent - 30.0 * 1.069).abs() < 0.01);
    assert!((ln.height - 30.0 * 1.362).abs() < 0.01);
    for w in ln.spans.windows(2) {
        assert!((w[0].right() - w[1].x).abs() < 1e-4);
    }
}

#[test]
fn superscript_and_subscript() {
    let lib = lib();
    let sup = RunStyle {
        baseline: Baseline::Super,
        ..noto(12.0)
    };
    let sub = RunStyle {
        baseline: Baseline::Sub,
        ..noto(12.0)
    };
    let para = Paragraph::default()
        .with_run("m", noto(12.0))
        .with_run("2", sup)
        .with_run(" H", noto(12.0))
        .with_run("2", sub)
        .with_run("O", noto(12.0));
    let l = layout_paragraph(&lib, &para, 400.0).unwrap();
    let ln = &l.lines[0];
    let spans: Vec<(&str, f32, f32)> = ln
        .spans
        .iter()
        .map(|s| (s.text.as_str(), s.size, s.baseline_shift))
        .collect();
    let s = 12.0 * SCRIPT_SCALE;
    assert_eq!(spans.len(), 5);
    assert_eq!(spans[1].0, "2");
    assert!((spans[1].1 - s).abs() < 1e-5 && (spans[1].2 + 12.0 * SUPERSCRIPT_RISE).abs() < 1e-5);
    assert!((spans[3].1 - s).abs() < 1e-5 && (spans[3].2 - 12.0 * SUBSCRIPT_DROP).abs() < 1e-5);
    // Line metrics include the shifted runs: the subscript's lowered descent is the deepest.
    let asc = (12.0f32 * 1.069).max(s * 1.069 + 12.0 * SUPERSCRIPT_RISE);
    let desc = (12.0f32 * 0.293).max(s * 0.293 + 12.0 * SUBSCRIPT_DROP);
    assert!((ln.ascent - asc).abs() < 1e-3 && (ln.descent - desc).abs() < 1e-3);
    assert!(desc > 12.0 * 0.293 + 0.1);
    // A larger superscript raises the ascent above the plain run's.
    let big = RunStyle {
        baseline: Baseline::Super,
        ..noto(16.0)
    };
    let l = layout_paragraph(
        &lib,
        &Paragraph::default()
            .with_run("x", noto(12.0))
            .with_run("n", big),
        400.0,
    )
    .unwrap();
    assert!(
        (l.lines[0].ascent - (16.0 * SCRIPT_SCALE * 1.069 + 16.0 * SUPERSCRIPT_RISE)).abs() < 1e-3
    );
}

#[test]
fn letter_spacing_adds_per_grapheme() {
    let lib = lib();
    let a = layout_paragraph(&lib, &Paragraph::plain("Việt Nam", noto(11.0)), 400.0).unwrap();
    let spaced = RunStyle {
        letter_spacing: 2.0,
        ..noto(11.0)
    };
    let b = layout_paragraph(&lib, &Paragraph::plain("Việt Nam", spaced), 400.0).unwrap();
    // 8 graphemes; the trailing one's spacing counts too ("m" is the last, not a space).
    assert!((b.lines[0].width_used - a.lines[0].width_used - 16.0).abs() < 0.01);
    assert_eq!(b.lines[0].spans[0].letter_spacing, 2.0);
}

#[test]
fn bold_uses_the_variable_weight_and_italic_is_synthetic() {
    let lib = lib();
    let r = layout_paragraph(
        &lib,
        &Paragraph::plain("Doanh thu thuần", noto(11.0)),
        400.0,
    )
    .unwrap();
    let b = layout_paragraph(
        &lib,
        &Paragraph::plain("Doanh thu thuần", noto(11.0).bold().italic()),
        400.0,
    )
    .unwrap();
    let f = &b.lines[0].spans[0].font;
    assert_eq!(
        (
            f.weight,
            f.wght,
            f.synthetic_bold,
            f.italic,
            f.synthetic_italic
        ),
        (700, Some(700.0), false, true, true)
    );
    assert!(
        b.lines[0].width_used > r.lines[0].width_used + 3.0,
        "wght 700 advances are wider"
    );
    assert_eq!(
        b.lines[0].spans[0].css_font(),
        "italic 700 11px \"Noto Sans\""
    );
    assert_eq!(r.lines[0].spans[0].css_font(), "400 11px \"Noto Sans\"");
    // A static face without bold gets synthetic bold.
    let m = lib.resolve("Fira Mono", true, false).unwrap();
    assert_eq!(
        (m.family.as_str(), m.weight, m.synthetic_bold),
        ("Fira Mono", 700, true)
    );
}

#[test]
fn justified_lines_may_shrink_their_spaces() {
    // TASK-820: Word 2013+ fits one more word on a justified line by shrinking its spaces
    // (up to 20 %); left-aligned text and a smaller allowance keep the natural width.
    let text = "The quick brown fox jumps over the lazy dog.";
    let natural = layout_paragraph(&lib(), &Paragraph::plain(text, noto(11.0)), 1.0e5).unwrap();
    let w = natural.lines[0].width_used;
    let space = layout_paragraph(&lib(), &Paragraph::plain(" ", noto(11.0)), 1.0e5)
        .unwrap()
        .lines[0]
        .spans[0]
        .width;
    // Eight spaces; the box is 10 % of their width too narrow.
    let width = w - 0.1 * 8.0 * space;
    let lay = |align: Align, shrink: f32| {
        let props = ParagraphProps {
            align,
            justify_shrink: shrink,
            ..ParagraphProps::default()
        };
        layout_paragraph(
            &lib(),
            &Paragraph::plain(text, noto(11.0)).with_props(props),
            width,
        )
        .unwrap()
    };
    let j = lay(Align::Justify, 0.2);
    assert_eq!(j.lines.len(), 1, "fits with shrunk spaces");
    let right = content_right(&j.lines[0], &j.text);
    assert!(
        right <= width + 0.01 && right > width - 0.5,
        "{right} vs {width}"
    );
    assert_eq!(
        lay(Align::Justify, 0.05).lines.len(),
        2,
        "5 % is not enough"
    );
    assert_eq!(lay(Align::Justify, 0.0).lines.len(), 2);
    assert_eq!(
        lay(Align::Left, 0.2).lines.len(),
        2,
        "only justified text shrinks"
    );
}
