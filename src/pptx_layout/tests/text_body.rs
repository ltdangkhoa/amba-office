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
