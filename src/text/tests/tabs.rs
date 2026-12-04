//! Tab stops: left/center/right/decimal, leaders, default and implicit stops.

use super::*;

fn with_tabs(text: &str, tabs: Vec<TabStop>) -> LaidParagraph {
    let props = ParagraphProps {
        tabs,
        decimal_separator: ',',
        ..ParagraphProps::default()
    };
    layout_paragraph(
        &lib(),
        &Paragraph::plain(text, noto(11.0)).with_props(props),
        400.0,
    )
    .unwrap()
}

fn span<'a>(l: &'a LaidParagraph, text: &str) -> &'a GlyphSpan {
    l.lines[0]
        .spans
        .iter()
        .find(|s| s.text == text)
        .unwrap_or_else(|| panic!("no span {text:?}: {:?}", l.lines[0].spans))
}

#[test]
fn toc_line_with_dot_leader_and_right_tab() {
    let l = with_tabs(
        "1.2  Chính sách kế toán áp dụng\t12",
        vec![TabStop::new(300.0, TabKind::Right).with_leader(TabLeader::Dot)],
    );
    let ln = &l.lines[0];
    let kinds: Vec<SpanKind> = ln.spans.iter().map(|s| s.kind).collect();
    assert_eq!(
        kinds,
        [
            SpanKind::Text,
            SpanKind::Tab,
            SpanKind::Leader,
            SpanKind::Text
        ]
    );
    let page = span(&l, "12");
    assert!(
        (page.right() - 300.0).abs() < 0.01,
        "page number ends at the stop: {}",
        page.right()
    );
    let tab = &ln.spans[1];
    let leader = &ln.spans[2];
    assert!((tab.right() - page.x).abs() < 1e-3);
    assert!(leader.text.chars().all(|c| c == '.') && leader.text.len() > 20);
    assert_eq!(leader.glyphs.len(), leader.text.len());
    assert!(
        leader.x >= tab.x && (leader.right() - tab.right()).abs() < 1e-3,
        "leader ends at the stop side of the gap"
    );
    assert_eq!(leader.range, tab.range);
    // Dots are evenly spaced.
    let dx: Vec<f32> = leader.glyphs.windows(2).map(|w| w[1].x - w[0].x).collect();
    assert!(dx.iter().all(|d| (d - dx[0]).abs() < 1e-4));
}

#[test]
fn decimal_tabs_align_a_number_column() {
    let stop = vec![TabStop::new(200.0, TabKind::Decimal)];
    for text in [
        "Doanh thu\t1.234.567,89",
        "Giá vốn\t(98.765,4)",
        "Lãi\t12,5",
    ] {
        let l = with_tabs(text, stop.clone());
        let num = l.lines[0].spans.last().unwrap();
        let comma = num
            .glyphs
            .iter()
            .find(|g| l.text[g.cluster..].starts_with(','))
            .unwrap();
        assert!(
            (num.x + comma.x - 200.0).abs() < 0.01,
            "{text}: comma at {}",
            num.x + comma.x
        );
    }
    // No separator: the number ends at the stop.
    let l = with_tabs("Cổ tức\t100", stop);
    assert!((l.lines[0].spans.last().unwrap().right() - 200.0).abs() < 0.01);
}

#[test]
fn left_and_center_tabs() {
    let l = with_tabs(
        "a\tb\tc",
        vec![
            TabStop::new(100.0, TabKind::Left),
            TabStop::new(250.0, TabKind::Center),
        ],
    );
    assert!((span(&l, "b").x - 100.0).abs() < 1e-3);
    let c = span(&l, "c");
    assert!((c.x + c.width / 2.0 - 250.0).abs() < 0.01);
}

#[test]
fn default_tab_stops_follow_the_interval() {
    let l = with_tabs("a\tb\t\tc", vec![]);
    assert!((span(&l, "b").x - 36.0).abs() < 1e-3);
    assert!((span(&l, "c").x - 108.0).abs() < 1e-3);
    // After the last explicit stop, default stops continue past it.
    let l = with_tabs("a\tb\tc", vec![TabStop::new(50.0, TabKind::Left)]);
    assert!((span(&l, "b").x - 50.0).abs() < 1e-3);
    assert!((span(&l, "c").x - 72.0).abs() < 1e-3);
}

#[test]
fn hanging_indent_has_an_implicit_stop() {
    let props = ParagraphProps {
        indent_left: 36.0,
        first_line: -18.0,
        ..ParagraphProps::default()
    };
    let para = Paragraph::plain(
        "1.\tThuyết minh này là một bộ phận hợp thành của báo cáo tài chính hợp nhất",
        noto(11.0),
    )
    .with_props(props);
    let l = layout_paragraph(&lib(), &para, 240.0).unwrap();
    assert!((l.lines[0].spans[0].x - 18.0).abs() < 1e-3);
    let body = l.lines[0]
        .spans
        .iter()
        .find(|s| s.text.starts_with("Thuyết"))
        .unwrap();
    assert!(
        (body.x - 36.0).abs() < 1e-3,
        "text after the number starts at the left indent"
    );
    assert!((l.lines[1].spans[0].x - 36.0).abs() < 1e-3);
}

#[test]
fn underlined_tab_gap_is_decorated() {
    let style = RunStyle {
        underline: true,
        ..noto(11.0)
    };
    let props = ParagraphProps {
        tabs: vec![TabStop::new(150.0, TabKind::Left)],
        ..ParagraphProps::default()
    };
    let l = layout_paragraph(
        &lib(),
        &Paragraph::plain("Ký tên\tx", style).with_props(props),
        300.0,
    )
    .unwrap();
    let tab = l.lines[0]
        .spans
        .iter()
        .find(|s| s.kind == SpanKind::Tab)
        .unwrap();
    assert_eq!(tab.decorations.len(), 1);
    assert!((tab.decorations[0].x1 - 150.0).abs() < 1e-3);
}

/// A TOC2-like entry: hanging indent, right indent, right tab with dots at the text width.
fn toc_entry(heading: &str, indent_right: f32) -> LaidParagraph {
    let props = ParagraphProps {
        indent_left: 40.0,
        first_line: -40.0,
        indent_right,
        tabs: vec![TabStop::new(400.0, TabKind::Right).with_leader(TabLeader::Dot)],
        ..ParagraphProps::default()
    };
    let text = format!("6.1.4\t{heading}\t13");
    let para = Paragraph::plain(&text, noto(11.0)).with_props(props);
    layout_paragraph(&lib(), &para, 400.0).unwrap()
}

fn page_number_line(l: &LaidParagraph) -> usize {
    let k = l
        .lines
        .iter()
        .position(|ln| ln.spans.iter().any(|s| s.text == "13"))
        .expect("page number laid out");
    let ln = &l.lines[k];
    let kinds: Vec<SpanKind> = ln.spans.iter().rev().take(3).map(|s| s.kind).collect();
    assert_eq!(
        kinds,
        [SpanKind::Text, SpanKind::Leader, SpanKind::Tab],
        "tab, dots and number share a line: {:?}",
        ln.spans
    );
    let num = ln.spans.last().unwrap();
    assert!(
        (num.right() - 400.0).abs() < 0.01,
        "ends at the stop: {}",
        num.right()
    );
    k
}

#[test]
fn right_tab_past_the_right_indent_holds_the_page_number() {
    let l = toc_entry("Threats to the delivery of the public key services", 20.0);
    assert_eq!(l.lines.len(), 1, "{:?}", l.lines);
    assert_eq!(page_number_line(&l), 0);
}

#[test]
fn toc_entry_wraps_the_heading_not_the_page_number() {
    let words = "Threats to the delivery of the public key infrastructure services in the region and its neighbours, over time";
    let mut wrapped = 0;
    for n in 8..=words.split(' ').count() {
        let heading: Vec<&str> = words.split(' ').take(n).collect();
        let l = toc_entry(&heading.join(" "), 20.0);
        assert!(l.lines.len() <= 2, "{n} words: {} lines", l.lines.len());
        assert_eq!(page_number_line(&l), l.lines.len() - 1);
        if l.lines.len() == 2 {
            wrapped += 1;
            let first = &l.lines[1].spans[0];
            assert!((first.x - 40.0).abs() < 1e-3, "under the hanging indent");
            assert_eq!(first.kind, SpanKind::Text, "a word moves down with the tab");
        }
    }
    assert!(wrapped >= 3);
}

#[test]
fn left_tab_past_the_right_indent_ends_at_it() {
    // A table cell 300 pt wide whose dot-leader stop sits a little past the cell's edge.
    let props = ParagraphProps {
        tabs: vec![TabStop::new(310.0, TabKind::Left).with_leader(TabLeader::Dot)],
        ..ParagraphProps::default()
    };
    let para = Paragraph::plain("für das 9. Patentjahr\t", noto(8.0)).with_props(props);
    let l = layout_paragraph(&lib(), &para, 300.0).unwrap();
    assert_eq!(l.lines.len(), 1, "{:?}", l.lines);
    let tab = l.lines[0]
        .spans
        .iter()
        .find(|s| s.kind == SpanKind::Tab)
        .unwrap();
    assert!((tab.right() - 300.0).abs() < 0.01, "{}", tab.right());
}
