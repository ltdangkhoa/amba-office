//! Raster output: pixel counts and ink boxes instead of stored images (anti-aliasing may
//! differ in the last bit between SIMD paths).

use super::*;
use crate::text::{layout_paragraph, LaidParagraph, Paragraph, RunStyle};

const RED: Rgba = Rgba::rgb(255, 0, 0);
const BLUE: Rgba = Rgba::rgb(0, 0, 255);

fn render(list: &DisplayList, scale: f32) -> tiny_skia::Pixmap {
    render_pixmap(list, &lib(), scale).unwrap()
}

fn is(c: Rgba) -> impl Fn(u8, u8, u8, u8) -> bool {
    move |r, g, b, a| a > 250 && r == c.r() && g == c.g() && b == c.b()
}

fn any_ink(_: u8, _: u8, _: u8, a: u8) -> bool {
    a > 0
}

/// Bounding box of pixels with alpha above 96, in pixels: (x0, y0, x1, y1) inclusive.
fn ink_box(p: &tiny_skia::Pixmap) -> Option<(u32, u32, u32, u32)> {
    let mut bb: Option<(u32, u32, u32, u32)> = None;
    for y in 0..p.height() {
        for x in 0..p.width() {
            if p.pixel(x, y).unwrap().alpha() > 96 {
                let b = bb.get_or_insert((x, y, x, y));
                *b = (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y));
            }
        }
    }
    bb
}

const ALL: (u32, u32, u32, u32) = (0, 0, u32::MAX, u32::MAX);

#[test]
fn fills_a_rect_at_scale() {
    let mut b = DisplayListBuilder::new(50.0, 40.0);
    b.fill_rect(Rect::new(10.0, 10.0, 30.0, 20.0), RED);
    let p = render(&b.finish(), 2.0);
    assert_eq!((p.width(), p.height()), (100, 80));
    assert_eq!(count(&p, (20, 20, 80, 60), is(RED)), 60 * 40);
    assert_eq!(count(&p, ALL, any_ink), 60 * 40, "nothing outside the rect");
}

#[test]
fn clips_to_rects_paths_and_their_intersection() {
    let mut b = DisplayListBuilder::new(100.0, 100.0);
    b.push_clip_rect(Rect::new(10.0, 10.0, 20.0, 20.0));
    b.fill_rect(Rect::new(0.0, 0.0, 100.0, 100.0), BLUE);
    b.pop();
    // Ellipse clip of radius 20 at (70, 70), intersected with the left half of it.
    b.push_clip_path(
        Path::ellipse(Rect::new(50.0, 50.0, 40.0, 40.0)),
        FillRule::NonZero,
    );
    b.push_clip_rect(Rect::new(0.0, 0.0, 70.0, 100.0));
    b.fill_rect(Rect::new(0.0, 0.0, 100.0, 100.0), RED);
    let p = render(&b.finish(), 1.0);
    assert_eq!(count(&p, ALL, is(BLUE)), 400);
    assert_eq!(count(&p, (10, 10, 30, 30), is(BLUE)), 400);
    let half_disc = std::f64::consts::PI * 400.0 / 2.0; // ≈ 628
    let red = count(&p, ALL, |r, g, b, a| r > 200 && g < 50 && b < 50 && a > 128) as f64;
    assert!((red - half_disc).abs() < half_disc * 0.05, "red {red}");
    assert_eq!(
        count(&p, (70, 0, 100, 100), any_ink),
        0,
        "right half clipped away"
    );
}

#[test]
fn transforms_nest_and_pop() {
    let mut b = DisplayListBuilder::new(100.0, 100.0);
    b.push_transform(Affine::translate(50.0, 0.0));
    b.push_transform(Affine::scale(2.0, 3.0));
    b.fill_rect(Rect::new(0.0, 0.0, 10.0, 10.0), RED); // → (50, 0) 20 × 30
    b.pop();
    b.fill_rect(Rect::new(0.0, 50.0, 5.0, 5.0), BLUE); // → (50, 50) 5 × 5
    b.pop();
    // A quarter turn clockwise about (20, 80): a 10 × 4 bar becomes 4 wide and 10 tall.
    b.push_transform(Affine::translate(20.0, 80.0).then_after(Affine::rotate(90.0)));
    b.fill_rect(Rect::new(0.0, 0.0, 10.0, 4.0), RED);
    let p = render(&b.finish(), 1.0);
    assert_eq!(count(&p, (50, 0, 70, 30), is(RED)), 600);
    assert_eq!(count(&p, (50, 50, 55, 55), is(BLUE)), 25);
    assert_eq!(count(&p, (16, 80, 20, 90), is(RED)), 40);
    assert_eq!(count(&p, ALL, any_ink), 600 + 25 + 40);
}

#[test]
fn opacity_groups_composite_once() {
    let mut b = DisplayListBuilder::new(60.0, 20.0);
    b.push_opacity(0.5);
    b.fill_rect(Rect::new(0.0, 0.0, 30.0, 20.0), RED);
    b.fill_rect(Rect::new(20.0, 0.0, 30.0, 20.0), BLUE); // overlaps 20..30
    b.pop();
    let p = render(&b.finish(), 1.0);
    let half = |a: u8| a.abs_diff(128) <= 1;
    // Overlap shows only the top colour at half alpha: the group is flattened first.
    assert_eq!(
        count(&p, (20, 0, 30, 20), |r, _, b, a| half(a)
            && r == 0
            && b == 255),
        200
    );
    assert_eq!(
        count(&p, (0, 0, 20, 20), |r, _, _, a| half(a) && r == 255),
        400
    );
    assert_eq!(count(&p, (50, 0, 60, 20), any_ink), 0);
    // Deeper than the layer budget, groups still apply their opacity.
    let mut b = DisplayListBuilder::new(4.0, 4.0);
    for _ in 0..12 {
        b.push_opacity(0.9);
    }
    b.fill_rect(Rect::new(0.0, 0.0, 4.0, 4.0), RED);
    let p = render(&b.finish(), 1.0);
    let a = p.pixel(1, 1).unwrap().alpha() as f32;
    assert!((a - 255.0 * 0.9f32.powi(12)).abs() < 3.0, "alpha {a}");
}

#[test]
fn strokes_and_dashes() {
    let mut b = DisplayListBuilder::new(100.0, 20.0);
    b.stroke_path(
        Path::new().move_to(0.0, 5.0).line_to(100.0, 5.0),
        Stroke::new(2.0),
        RED,
    );
    b.stroke_path(
        Path::new().move_to(0.0, 15.0).line_to(100.0, 15.0),
        Stroke::new(2.0).with_dash(vec![5.0], 0.0),
        BLUE,
    );
    let p = render(&b.finish(), 1.0);
    assert_eq!(count(&p, (0, 4, 100, 6), is(RED)), 200);
    let dashed = count(&p, (0, 14, 100, 16), is(BLUE));
    assert_eq!(dashed, 100, "5 on, 5 off");
    let mut b = DisplayListBuilder::new(20.0, 20.0);
    b.stroke_rect(Rect::new(5.0, 5.0, 10.0, 10.0), Stroke::new(2.0), RED);
    let p = render(&b.finish(), 1.0);
    assert_eq!(count(&p, ALL, is(RED)), 12 * 12 - 8 * 8);
}

fn laid(text: &str, size: f32) -> LaidParagraph {
    layout_paragraph(
        &lib(),
        &Paragraph::plain(text, RunStyle::new("Noto Sans", size)),
        400.0,
    )
    .unwrap()
}

fn text_ink(text: &str, size: f32, scale: f32) -> (LaidParagraph, Option<(u32, u32, u32, u32)>) {
    let l = laid(text, size);
    let mut b = DisplayListBuilder::new(200.0, 60.0);
    b.paragraph(&l, 10.0, 10.0);
    let p = render(&b.finish(), scale);
    (l, ink_box(&p))
}

#[test]
fn glyph_run_draws_ink_inside_its_line_box() {
    let (l, bb) = text_ink("Hello, thế giới", 20.0, 2.0);
    let (x0, y0, x1, y1) = bb.expect("ink");
    let ln = &l.lines[0];
    let px = |v: f32| (v * 2.0) as u32;
    assert!(x0 >= px(10.0) && x0 <= px(10.0) + 6, "left {x0}");
    assert!(
        x1 <= px(10.0 + ln.width_used) + 2 && x1 + 10 >= px(10.0 + ln.width_used),
        "right {x1}"
    );
    assert!(y0 >= px(10.0 + ln.y_top), "top {y0}");
    assert!(y1 <= px(10.0 + ln.y_top + ln.height), "bottom {y1}");
    // The capital H stands on the baseline: some ink reaches it.
    assert!(y1 >= px(10.0 + ln.baseline) - 1);
}

#[test]
fn vietnamese_stacked_marks_reach_above_and_below() {
    // Same position, size and font: the marks extend the ink box of the base letter.
    let (_, e) = text_ink("e", 30.0, 2.0);
    let (_, e_dot_hat) = text_ink("ệ", 30.0, 2.0);
    let (_, o_hat) = text_ink("ô", 30.0, 2.0);
    let (_, o_hat_tilde) = text_ink("ỗ", 30.0, 2.0);
    let (_, o_hat_tilde_nfd) = text_ink("o\u{0302}\u{0303}", 30.0, 2.0); // the same letter, decomposed
    let (e, edh, oh, oht) = (
        e.unwrap(),
        e_dot_hat.unwrap(),
        o_hat.unwrap(),
        o_hat_tilde.unwrap(),
    );
    assert!(edh.1 + 10 < e.1, "circumflex above e: {edh:?} vs {e:?}");
    assert!(edh.3 > e.3 + 4, "dot below the baseline: {edh:?} vs {e:?}");
    assert!(
        oht.1 + 5 < oh.1,
        "tilde stacked on the circumflex: {oht:?} vs {oh:?}"
    );
    assert_eq!(o_hat_tilde_nfd, Some(oht), "NFD draws like NFC");
}

#[test]
fn draws_png_images_with_crop() {
    // A 2 × 2 image: red, green / blue, white.
    let mut img = tiny_skia::Pixmap::new(2, 2).unwrap();
    for (i, c) in [(255, 0, 0), (0, 255, 0), (0, 0, 255), (255, 255, 255)]
        .into_iter()
        .enumerate()
    {
        img.pixels_mut()[i] = tiny_skia::ColorU8::from_rgba(c.0, c.1, c.2, 255).premultiply();
    }
    let png = img.encode_png().unwrap();
    let mut b = DisplayListBuilder::new(60.0, 40.0);
    let id = b.image("image/png", &png);
    b.draw_image(id, Rect::new(0.0, 0.0, 40.0, 40.0), None);
    b.draw_image(
        id,
        Rect::new(44.0, 0.0, 16.0, 16.0),
        Some(Rect::new(0.5, 0.0, 0.5, 0.5)),
    );
    let jpeg = b.image("image/jpeg", b"not decoded");
    b.draw_image(jpeg, Rect::new(44.0, 20.0, 16.0, 16.0), None);
    let p = render(&b.finish(), 1.0);
    let px = |x, y| {
        let c = p.pixel(x, y).unwrap().demultiply();
        (c.red(), c.green(), c.blue(), c.alpha())
    };
    assert_eq!(px(5, 5), (255, 0, 0, 255));
    assert_eq!(px(35, 5), (0, 255, 0, 255));
    assert_eq!(px(5, 35), (0, 0, 255, 255));
    let (r, g, b, a) = px(52, 8);
    assert!(
        r < 24 && g == 255 && b < 24 && a == 255,
        "crop: the top-right pixel only, got {:?}",
        (r, g, b, a)
    );
    assert_eq!(
        count(&p, (44, 20, 60, 36), any_ink),
        0,
        "other types are skipped"
    );
    assert_eq!(
        count(&p, (40, 0, 44, 40), any_ink),
        0,
        "nothing outside dest"
    );
}

#[test]
fn refuses_huge_pixmaps_and_tolerates_unvalidated_lists() {
    let huge = DisplayList {
        width: 1e6,
        height: 1e6,
        ..DisplayList::default()
    };
    assert!(matches!(
        render_pixmap(&huge, &lib(), 1.0),
        Err(DisplayError::Render(_))
    ));
    // Not valid (pop underflow, unknown font and image, unclosed push): drawn without panic.
    let list = DisplayList {
        width: 10.0,
        height: 10.0,
        items: vec![
            Item::Pop,
            Item::Glyphs(GlyphRun {
                font: FontId(9),
                size: 10.0,
                color: RED,
                x: 0.0,
                y: 8.0,
                letter_spacing: 0.0,
                text: "x".into(),
                glyphs: vec![RunGlyph {
                    id: 3,
                    x: 0.0,
                    y: 0.0,
                }],
            }),
            Item::Image {
                image: ImageId(4),
                dest: Rect::new(0.0, 0.0, 5.0, 5.0),
                crop: None,
            },
            Item::PushOpacity(0.5),
            Item::PushClip(Clip::Path(Path::new(), FillRule::NonZero)),
            Item::FillRect {
                rect: Rect::new(0.0, 0.0, 10.0, 10.0),
                color: RED,
            },
        ],
        ..DisplayList::default()
    };
    assert!(list.validate().is_err());
    let p = render(&list, 1.0);
    assert_eq!(count(&p, ALL, any_ink), 0, "an empty clip hides everything");
}

#[test]
fn text_render_png_still_works_through_the_display_list() {
    let l = laid("Thuyết minh", 12.0);
    let png = crate::text::render_png(&lib(), std::slice::from_ref(&l), 100.0, 2.0).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let p = crate::text::render_pixmap(&lib(), std::slice::from_ref(&l), 100.0, 2.0).unwrap();
    assert!(count(&p, ALL, |r, g, b, _| r < 128 && g < 128 && b < 128) > 100);
    assert!(
        count(&p, ALL, |r, g, b, a| a == 255
            && r == 255
            && g == 255
            && b == 255)
            > 3_000,
        "white page"
    );
}
