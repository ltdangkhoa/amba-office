//! Which header each page shows (first page, even pages, inheritance across sections) and how
//! far a header pushes the body down (BIN40).

use super::fixture::{p, Fx, A4};
use super::{layout, page_text, runs};

#[test]
fn doc_first_and_even_headers_follow_each_section() {
    let doc = crate::doc::test_frames::headers_doc();
    let c = crate::doc::convert(&crate::doc::test_writer::write(&doc)).unwrap();
    let d = layout(&c.docx);
    let shown: Vec<String> = d.pages.iter().map(|pg| page_text(&pg.list)).collect();
    let want = [
        ("Page A", "First one"),
        ("Page B", "Even one"),
        ("Page C", "Odd one"),
        ("Page D", "Even one"),
        ("Page E", "Odd two"),
    ];
    assert_eq!(shown.len(), want.len(), "{shown:?}");
    for (text, (body, header)) in shown.iter().zip(want) {
        assert!(
            text.contains(body) && text.contains(header),
            "{text:?}: {header}"
        );
        let others = ["First one", "Even one", "Odd one", "Odd two"];
        assert_eq!(
            others.iter().filter(|h| text.contains(*h)).count(),
            1,
            "{text:?}"
        );
    }
}

/// Baseline of the first body line under a header four lines tall.
fn body_y(top: &str, ppr: &str) -> f32 {
    let lines: String = (1..=4)
        .map(|i| p(None, ppr, &format!("Head {i}")))
        .collect();
    let fx = Fx {
        body: p(None, "", "Body"),
        sect: format!(
            r#"<w:headerReference w:type="default" r:id="rIdH1"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="{top}" w:right="850" w:bottom="1134" w:left="1701" w:header="709" w:footer="709" w:gutter="0"/>"#
        ),
        headers: vec![lines],
        ..Fx::default()
    };
    let d = layout(&fx.build());
    runs(&d.pages[0].list)
        .into_iter()
        .find(|g| g.text.starts_with("Body"))
        .map(|g| g.y)
        .unwrap()
}

#[test]
fn a_negative_top_margin_keeps_the_body_under_it() {
    // 567 twips = 28.35 pt: a tall header pushes the body down, unless the margin is exact.
    let grown = body_y("567", "");
    let fixed = body_y("-567", "");
    assert!(grown > 80.0, "{grown}");
    assert!(fixed < 50.0, "{fixed}");
}

#[test]
fn a_header_frame_anchored_to_its_text_keeps_the_header_height() {
    let frame = r#"<w:framePr w:xAlign="center" w:vAnchor="text" w:y="1" w:hAnchor="margin" w:wrap="around"/>"#;
    assert!((body_y("567", frame) - body_y("567", "")).abs() < 0.5);
}

/// Baselines of the page number and of the last body line, for a footer of `ftr`.
fn footer_page(ftr: String) -> (f32, f32) {
    let body: String = (1..=80)
        .map(|i| p(None, "", &format!("Line {i}")))
        .collect();
    let fx = Fx {
        body,
        sect: r#"<w:footerReference w:type="default" r:id="rIdF1"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:right="850" w:bottom="567" w:left="1701" w:header="709" w:footer="709" w:gutter="0"/>"#.into(),
        footers: vec![ftr],
        ..Fx::default()
    };
    let d = layout(&fx.build());
    let glyphs = runs(&d.pages[0].list);
    let num = glyphs.iter().find(|g| g.text == "7").map(|g| g.y).unwrap();
    let last = glyphs
        .iter()
        .filter(|g| g.text.starts_with("Line"))
        .map(|g| g.y)
        .fold(0.0, f32::max);
    (num, last)
}

#[test]
fn a_page_number_frame_floats_over_the_empty_footer_line_after_it() {
    // Word 97's page number: a framed paragraph, then an empty one it floats over.
    let frame = r#"<w:framePr w:xAlign="center" w:vAnchor="text" w:y="1" w:hAnchor="margin" w:wrap="around"/>"#;
    let framed = footer_page(format!("{}{}", p(None, frame, "7"), p(None, "", "")));
    let plain = footer_page(p(None, "", "7"));
    assert!((framed.0 - plain.0).abs() < 0.5, "{framed:?} {plain:?}");
    assert!((framed.1 - plain.1).abs() < 0.5, "{framed:?} {plain:?}");
}

#[test]
fn a_page_without_a_header_starts_at_the_top_margin() {
    // Top margin 284 twips (14.2 pt) under a header distance of 709: with no header the
    // distance does not count (BIN43).
    let fx = Fx {
        body: p(None, "", "Body"),
        sect: r#"<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="284" w:right="850" w:bottom="1134" w:left="1701" w:header="709" w:footer="709" w:gutter="0"/>"#.into(),
        ..Fx::default()
    };
    let d = layout(&fx.build());
    let y = runs(&d.pages[0].list)
        .into_iter()
        .find(|g| g.text.starts_with("Body"))
        .map(|g| g.y)
        .unwrap();
    assert!(y < 14.2 + 14.0, "{y}");
}

#[test]
fn header_frames_without_a_width_take_their_text_width() {
    // Word 97 headers: three frames on one line, right, centred and left (BIN43).
    let frame = |align: &str| {
        format!(r#"<w:framePr {align} w:vAnchor="text" w:y="1" w:hAnchor="margin"/>"#)
    };
    let header = [
        p(None, &frame(r#"w:xAlign="right""#), "Right"),
        p(None, &frame(r#"w:xAlign="center""#), "Middle"),
        p(None, &frame(""), "Left"),
        p(None, "", ""),
    ]
    .concat();
    let fx = Fx {
        body: p(None, "", "Body"),
        sect: format!(r#"<w:headerReference w:type="default" r:id="rIdH1"/>{A4}"#),
        headers: vec![header],
        ..Fx::default()
    };
    let d = layout(&fx.build());
    let glyphs = runs(&d.pages[0].list);
    let x = |t: &str| glyphs.iter().find(|g| g.text == t).map(|g| g.x).unwrap();
    // Text area: 85.05 to 552.8 pt, centre 318.9.
    assert!((x("Left") - 85.05).abs() < 1.0, "{}", x("Left"));
    assert!(
        x("Middle") > 280.0 && x("Middle") < 318.9,
        "{}",
        x("Middle")
    );
    assert!(x("Right") > 500.0, "{}", x("Right"));
}

#[test]
fn a_footer_ending_in_a_frame_places_the_frame() {
    // The page number frame is the footer's last paragraph, placed 802 pt down the page.
    let frame =
        r#"<w:framePr w:w="567" w:xAlign="center" w:vAnchor="page" w:y="16046" w:hAnchor="page"/>"#;
    let (num, _) = footer_page(p(None, frame, "7"));
    assert!(num > 802.0 && num < 820.0, "{num}");
}
