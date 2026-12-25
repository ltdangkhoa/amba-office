//! Text bodies: autofit, anchoring, wrapping, bullets and numbering, spacing and run styles.
//!
//! `one` writes the body properties into `<a:bodyPr …/>`; a test that needs a child element
//! (an autofit) closes the element itself and leaves a second, ignored `a:bodyPr`.

use super::fixture::{runs, shape, DeckSpec, SlideSpec};
use crate::color::Rgba;

fn one(body_pr: &str, paras: &str, (w, h): (f32, f32)) -> super::super::Slide {
    let deck = DeckSpec::default()
        .with_slide(SlideSpec::new(shape(
            2,
            (50.0, 50.0, w, h),
            r#"<a:prstGeom prst="rect"/>"#,
            Some((body_pr, paras)),
        )))
        .layout();
    deck.slides.into_iter().next().unwrap()
}

fn many(n: usize, size: u32) -> String {
    (0..n)
        .map(|i| format!("<a:p><a:r><a:rPr sz=\"{size}\"/><a:t>Dòng thứ {i} của nội dung trình bày</a:t></a:r></a:p>"))
        .collect()
}

#[test]
fn stored_autofit_scales_fonts_and_line_spacing() {
    let s = one(r#"wrap="square""#, &many(2, 2400), (600.0, 300.0));
    assert!(runs(&s.list).iter().all(|r| r.size == 24.0));
    let s = one(
        r#"wrap="square"><a:normAutofit fontScale="50000" lnSpcReduction="20000"/></a:bodyPr><a:bodyPr dummy="1""#,
        &many(2, 2400),
        (600.0, 300.0),
    );
    let sizes: Vec<f32> = runs(&s.list).iter().map(|r| r.size).collect();
    assert!(sizes.iter().all(|v| (*v - 12.0).abs() < 0.01), "{sizes:?}");
}

#[test]
fn normautofit_without_a_stored_scale_shrinks_overflowing_text_to_fit() {
    let overflowing = many(12, 2800);
    let shrunk = one(
        r#"wrap="square"><a:normAutofit/></a:bodyPr><a:bodyPr dummy="1""#,
        &overflowing,
        (600.0, 200.0),
    );
    let sizes: Vec<f32> = runs(&shrunk.list).iter().map(|r| r.size).collect();
    assert!(sizes.iter().all(|v| *v < 28.0), "{sizes:?}");
    let bottom = shrunk
        .texts
        .iter()
        .map(|t| t.rect.bottom())
        .fold(0.0, f32::max);
    assert!(
        bottom <= 50.0 + 200.0 + 1.0 || sizes[0] <= 28.0 * 0.4 + 0.01,
        "fits: {bottom}"
    );
    // Without autofit the text keeps its size and overflows.
    let kept = one(
        r#"wrap="square"><a:noAutofit/></a:bodyPr><a:bodyPr dummy="1""#,
        &overflowing,
        (600.0, 200.0),
    );
    assert!(runs(&kept.list).iter().all(|r| r.size == 28.0));
    assert!(
        kept.texts
            .iter()
            .map(|t| t.rect.bottom())
            .fold(0.0, f32::max)
            > 250.0
    );
}

#[test]
fn anchors_insets_and_unwrapped_text() {
    let p = "<a:p><a:r><a:rPr sz=\"1800\"/><a:t>Một dòng</a:t></a:r></a:p>";
    let top = one(r#"anchor="t" lIns="0" tIns="0""#, p, (300.0, 200.0));
    let bottom = one(r#"anchor="b""#, p, (300.0, 200.0));
    let t = &top.texts[0].rect;
    let b = &bottom.texts[0].rect;
    assert!(
        (t.y - 50.0).abs() < 0.5 && (t.x - 50.0).abs() < 0.5,
        "{t:?}"
    );
    assert!((b.bottom() - (250.0 - 3.6)).abs() < 1.0, "{b:?}");
    // wrap="none": one line even when wider than the box, centred on it.
    let long = "<a:p><a:pPr algn=\"ctr\"/><a:r><a:rPr sz=\"2000\"/><a:t>Một câu dài hơn nhiều so với hộp chứa nó rất hẹp</a:t></a:r></a:p>";
    let s = one(r#"wrap="none""#, long, (60.0, 40.0));
    assert_eq!(s.texts.len(), 1);
    let r = s.texts[0].rect;
    assert!(r.w > 60.0, "{r:?}");
    assert!(
        (r.x + r.w / 2.0 - 80.0).abs() < 2.0,
        "centred on the box: {r:?}"
    );
}

#[test]
fn bullets_numbering_and_spacing() {
    let paras = r#"<a:p><a:pPr marL="342900" indent="-342900"><a:buFont typeface="+mj-lt"/><a:buAutoNum type="arabicPeriod"/></a:pPr><a:r><a:t>Một</a:t></a:r></a:p><a:p><a:pPr marL="342900" indent="-342900"><a:buAutoNum type="arabicPeriod"/></a:pPr><a:r><a:t>Hai</a:t></a:r></a:p><a:p><a:pPr lvl="1" marL="742950" indent="-285750"><a:buAutoNum type="alphaLcParenR"/></a:pPr><a:r><a:t>Con</a:t></a:r></a:p><a:p><a:pPr marL="342900" indent="-342900"><a:buAutoNum type="arabicPeriod"/></a:pPr><a:r><a:t>Ba</a:t></a:r></a:p><a:p><a:pPr marL="342900" indent="-342900"><a:buFont typeface="Wingdings"/><a:buChar char="§"/></a:pPr><a:r><a:t>Ô vuông</a:t></a:r></a:p><a:p><a:pPr><a:lnSpc><a:spcPts val="3000"/></a:lnSpc><a:spcBef><a:spcPts val="1200"/></a:spcBef></a:pPr><a:r><a:rPr sz="1200" b="1" i="1" u="sng"><a:solidFill><a:srgbClr val="C00000"/></a:solidFill></a:rPr><a:t>Đậm</a:t></a:r><a:r><a:rPr sz="1200" baseline="30000"/><a:t>2</a:t></a:r></a:p>"#;
    let s = one("", paras, (500.0, 400.0));
    let texts: Vec<String> = runs(&s.list).iter().map(|r| r.text.clone()).collect();
    let starts = |p: &str| texts.iter().any(|t| t.starts_with(p));
    assert!(starts("1."), "{texts:?}");
    assert!(starts("2."), "{texts:?}");
    assert!(starts("a)"), "{texts:?}");
    assert!(
        starts("3."),
        "numbering continues after a deeper level: {texts:?}"
    );
    assert!(starts("▪"), "a Wingdings bullet maps to Unicode: {texts:?}");
    // Text lines exclude labels; the numbered text starts at the margin (27 pt + inset).
    let one_line = s.texts.iter().find(|t| t.text == "Một").unwrap();
    assert!(
        (one_line.rect.x - (50.0 + 7.2 + 27.0)).abs() < 1.0,
        "{:?}",
        one_line.rect
    );
    // Exact line spacing (30 pt) and 12 pt before.
    let bold = s.texts.iter().find(|t| t.text.starts_with("Đậm")).unwrap();
    assert!((bold.rect.h - 30.0).abs() < 0.5, "{:?}", bold.rect);
    let rs = runs(&s.list);
    let b = rs.iter().find(|r| r.text == "Đậm").unwrap();
    assert_eq!(b.color, Rgba::rgb(0xC0, 0, 0));
    let f = &s.list.fonts[b.font.0 as usize];
    assert_eq!(f.weight, 700);
    assert!(f.italic);
    let sup = rs.iter().find(|r| r.text == "2").unwrap();
    assert!(
        sup.size < 12.0 && sup.y < b.y,
        "superscript is smaller and raised"
    );
    // Underline draws as a rectangle in the run colour.
    assert!(s.list.items.iter().any(|i| matches!(i, crate::display::Item::FillRect { color, .. } if *color == Rgba::rgb(0xC0, 0, 0))));
}

#[test]
fn rotated_text_turns_with_its_shape() {
    let sp = r#"<p:sp><p:nvSpPr><p:cNvPr id="3" name="Turned"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm rot="5400000"><a:off x="1270000" y="1270000"/><a:ext cx="2540000" cy="635000"/></a:xfrm><a:prstGeom prst="rect"/></p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:t>Dọc</a:t></a:r></a:p></p:txBody></p:sp>"#;
    let deck = DeckSpec::default().with_slide(SlideSpec::new(sp)).layout();
    let t = &deck.slides[0].texts[0];
    assert_eq!(t.text, "Dọc");
    assert!(
        t.rect.h > t.rect.w,
        "the line's box is upright: {:?}",
        t.rect
    );
    assert!(t.carets.is_empty(), "no carets for turned text");
}

#[test]
fn text_lines_carry_the_paragraph_index_the_owner_edit_addresses() {
    let s = one(r#"wrap="square""#, &many(3, 2000), (600.0, 300.0));
    let own: Vec<Option<u32>> = s.texts.iter().map(|t| t.shape_para).collect();
    assert_eq!(own, vec![Some(0), Some(1), Some(2)]);
    assert_eq!(
        s.texts.iter().map(|t| t.paragraph).collect::<Vec<_>>(),
        vec![0, 1, 2]
    );
}

#[test]
fn a_line_says_how_its_characters_look() {
    let runs_xml = r#"<a:p><a:pPr><a:buChar char="•"/></a:pPr><a:r><a:rPr sz="2400" b="1"><a:solidFill><a:srgbClr val="C00000"/></a:solidFill></a:rPr><a:t>Đỏ </a:t></a:r><a:r><a:rPr sz="2400" u="sng"/><a:t>gạch</a:t></a:r><a:r><a:rPr sz="2400" baseline="30000"/><a:t>2</a:t></a:r></a:p>"#;
    let s = one(r#"wrap="square""#, runs_xml, (600.0, 300.0));
    let line = &s.texts[0];
    assert_eq!(line.text, "Đỏ gạch2");
    let at: Vec<_> = line.runs.iter().map(|r| (r.start, r.end)).collect();
    assert_eq!(at, [(0, 3), (3, 7), (7, 8)], "without the bullet");
    let look = |i: usize| &line.runs[i].look;
    assert_eq!((look(0).size, look(0).color), (24.0, Rgba::rgb(0xC0, 0, 0)));
    assert!(look(1).underline && !look(0).underline && !look(1).strike);
    assert!(look(2).size < 24.0 && look(2).shift < 0.0, "{:?}", look(2));
    // The font is the one the slide is drawn with.
    let drawn = runs(&s.list);
    let red = drawn.iter().find(|r| r.text.starts_with("Đỏ")).unwrap();
    let font = &s.list.fonts[red.font.0 as usize];
    assert_eq!(look(0).font, crate::display::css_font(font, red.size));
}

#[test]
fn every_wrapped_line_has_the_looks_of_its_own_characters() {
    let s = one(r#"wrap="square""#, &many(1, 2400), (150.0, 300.0));
    assert!(s.texts.len() > 1);
    for t in &s.texts {
        let end = t.start + t.text.chars().count() as u32;
        let at: Vec<_> = t.runs.iter().map(|r| (r.start, r.end)).collect();
        assert_eq!(at, [(t.start, end)], "{:?}", t.text);
    }
}

/// "Báo cáo **2026** quý ß", a break and "cuối", in capitals, as a shape's own style has them.
fn in_capitals(cap: &str) -> String {
    let run = |bold: &str, text: &str| {
        format!(r#"<a:r><a:rPr sz="2400" {bold} cap="{cap}"/><a:t>{text}</a:t></a:r>"#)
    };
    let (a, b, c) = (
        run("", "Báo cáo "),
        run(r#"b="1""#, "2026"),
        run("", " quý ß,"),
    );
    format!("<a:p>{a}{b}{c}<a:br/>{}</a:p>", run("", "cuối"))
}

#[test]
fn text_drawn_in_capitals_has_the_letters_of_the_file() {
    let s = one(r#"wrap="square""#, &in_capitals("all"), (600.0, 300.0));
    let drawn: String = runs(&s.list).iter().map(|r| r.text.as_str()).collect();
    assert_eq!(drawn.replace(' ', ""), "BÁOCÁO2026QUÝSS,CUỐI");
    let texts: Vec<_> = s.texts.iter().map(|t| (t.start, &t.text[..])).collect();
    assert_eq!(texts, [(0, "Báo cáo 2026 quý ß,"), (20, "cuối")]);
    let line = &s.texts[0];
    let places: Vec<u32> = line.carets.iter().map(|c| c.0).collect();
    assert_eq!(places, (0..=19).collect::<Vec<_>>());
    let x = |i: usize| line.carets[i].1;
    assert!(x(18) - x(17) > x(1) - x(0), "as wide as SS");
    let at: Vec<_> = line.runs.iter().map(|r| (r.start, r.end)).collect();
    assert_eq!(at, [(0, 8), (8, 12), (12, 19)]);
    assert!(line.runs.iter().all(|r| r.look.capitals));
}

#[test]
fn accents_that_stand_apart_in_the_file_count_with_their_letter() {
    let text = "Vie\u{302}\u{323}t ß";
    let run = |cap: &str| format!(r#"<a:p><a:r><a:rPr {cap}/><a:t>{text}</a:t></a:r></a:p>"#);
    for cap in ["", r#"cap="all""#] {
        let s = one(r#"wrap="square""#, &run(cap), (600.0, 300.0));
        let line = &s.texts[0];
        assert_eq!(line.text, "Việt ß", "{cap}");
        let places: Vec<u32> = line.carets.iter().map(|c| c.0).collect();
        assert_eq!(places, [0, 1, 2, 3, 4, 5, 6]);
    }
}

#[test]
fn small_capitals_leave_the_text_alone_too() {
    let s = one(r#"wrap="square""#, &in_capitals("small"), (600.0, 300.0));
    assert_eq!(s.texts[0].text, "Báo cáo 2026 quý ß,");
    assert_eq!(s.texts[1].start, 20);
}

fn slide_of(bytes: &[u8]) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut part = String::new();
    let mut file = zip.by_name("ppt/slides/slide1.xml").unwrap();
    std::io::Read::read_to_string(&mut file, &mut part).unwrap();
    part
}

/// What typing on the slide does: the paragraph's text goes back with one letter more.
#[test]
fn a_letter_typed_into_capitals_changes_nothing_else_in_the_file() {
    use crate::pptx::para_edit::edit_paragraph_text;
    for cap in ["all", "small"] {
        let tree = shape(
            2,
            (50.0, 50.0, 600.0, 300.0),
            r#"<a:prstGeom prst="rect"/>"#,
            Some((r#"wrap="square""#, &in_capitals(cap))),
        );
        let deck = DeckSpec::default().with_slide(SlideSpec::new(tree));
        let texts = deck.layout().slides.remove(0).texts;
        let shown = format!("{}\u{b}{}", texts[0].text, texts[1].text);
        let typed = edit_paragraph_text(&deck.bytes(), 1, 2, 0, &format!("{shown}g")).unwrap();
        assert_eq!(typed.previous, shown);
        let part = slide_of(&typed.bytes);
        for text in ["Báo cáo ", "2026", " quý ß,", "cuốig"] {
            assert!(
                part.contains(&format!(">{text}</a:t>")),
                "{cap} {text:?}: {part}"
            );
        }
        assert_eq!(part.matches(r#"b="1""#).count(), 1);
        let back = edit_paragraph_text(&typed.bytes, 1, 2, 0, &shown).unwrap();
        assert_eq!(slide_of(&back.bytes), part.replace("cuốig", "cuối"));
    }
}

#[test]
fn a_replacement_in_capitals_has_its_own_letters_and_leaves_the_rest_of_the_run() {
    use crate::edit_pptx::edit_pptx_bytes;
    use crate::pptx::apply::Inputs;
    use crate::pptx::ops::parse_ops;
    for cap in ["all", "small"] {
        let tree = shape(
            2,
            (50.0, 50.0, 600.0, 300.0),
            r#"<a:prstGeom prst="rect"/>"#,
            Some((r#"wrap="square""#, &in_capitals(cap))),
        );
        let deck = DeckSpec::default().with_slide(SlideSpec::new(tree));
        let line = |bytes: &[u8]| {
            let options = crate::pptx_layout::SlideOptions::default();
            let fonts = crate::text::FontLibrary::bundled();
            let deck = crate::pptx_layout::layout_pptx(bytes, &fonts, &options).unwrap();
            deck.slides[0].texts[0].text.clone()
        };
        let replace = |find: &str| {
            let op =
                serde_json::json!([{ "op": "replace_text", "find": find, "replace": "Kỳ Groß" }]);
            edit_pptx_bytes(
                &deck.bytes(),
                &parse_ops(&op).unwrap(),
                &Inputs::default(),
                true,
            )
        };
        // What is found on the slide is what the file has.
        let shown = line(&deck.bytes());
        let found = &shown[shown.find("quý").unwrap()..shown.find(',').unwrap()];
        assert_eq!(found, "quý ß");
        let edited = replace(found).unwrap();
        assert_eq!(line(&edited.bytes), "Báo cáo 2026 Kỳ Groß,");
        let part = slide_of(&edited.bytes);
        for text in ["Báo cáo ", "2026", " Kỳ Groß,", "cuối"] {
            assert!(
                part.contains(&format!(">{text}</a:t>")),
                "{cap} {text:?}: {part}"
            );
        }
        assert_eq!(part.matches(r#"b="1""#).count(), 1);
        assert_eq!(part.matches(&format!(r#"cap="{cap}""#)).count(), 4);
        assert!(
            replace("QUÝ SS").is_err(),
            "the capitals are not in the file"
        );
    }
}
