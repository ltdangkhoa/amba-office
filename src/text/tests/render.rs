//! PNG renderer: pixel statistics instead of a stored image (anti-aliasing may differ in the
//! last bit between SIMD paths, so the checks have a tolerance).

use super::breaking::VI;
use super::*;

/// (dark pixel count, bounding box of dark pixels, red pixels, yellow pixels)
fn stats(p: &tiny_skia::Pixmap) -> (usize, (u32, u32, u32, u32), usize, usize) {
    let (mut dark, mut red, mut yellow) = (0, 0, 0);
    let mut bb = (u32::MAX, u32::MAX, 0, 0);
    for (i, px) in p.pixels().iter().enumerate() {
        let (r, g, b) = (px.red(), px.green(), px.blue());
        let (x, y) = (i as u32 % p.width(), i as u32 / p.width());
        if r < 128 && g < 128 && b < 128 {
            dark += 1;
            bb = (bb.0.min(x), bb.1.min(y), bb.2.max(x), bb.3.max(y));
        }
        if r > 200 && g < 60 && b < 60 {
            red += 1;
        }
        if r > 230 && g > 230 && b < 60 {
            yellow += 1;
        }
    }
    (dark, bb, red, yellow)
}

fn sample() -> Vec<LaidParagraph> {
    let lib = lib();
    let title = Paragraph::plain("Thuyết minh báo cáo tài chính", noto(16.0).bold()).with_props(
        ParagraphProps {
            align: Align::Center,
            space_after: 6.0,
            ..ParagraphProps::default()
        },
    );
    let body = Paragraph::plain(VI, noto(11.0)).with_props(ParagraphProps {
        align: Align::Justify,
        first_line: 18.0,
        space_after: 6.0,
        ..ParagraphProps::default()
    });
    let marked = Paragraph::default()
        .with_run(
            "Đã kiểm toán ",
            RunStyle {
                highlight: Some(crate::color::Rgba::rgb(255, 255, 0)),
                ..noto(11.0)
            },
        )
        .with_run(
            "số liệu cũ",
            RunStyle {
                strike: true,
                color: crate::color::Rgba::rgb(220, 0, 0),
                ..noto(11.0)
            },
        )
        .with_run(
            " và ghi chú",
            RunStyle {
                underline: true,
                ..noto(11.0).italic()
            },
        );
    layout_paragraphs(&lib, &[title, body, marked], 300.0).unwrap()
}

#[test]
fn png_render_pixel_stats() {
    let lib = lib();
    let paras = sample();
    let png = render_png(&lib, &paras, 300.0, 2.0).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let pix = render_pixmap(&lib, &paras, 300.0, 2.0).unwrap();
    let height: f32 = paras.iter().map(|p| p.height).sum();
    assert_eq!(
        (pix.width(), pix.height()),
        (600, (height * 2.0).ceil() as u32)
    );
    let (dark, bb, red, yellow) = stats(&pix);
    eprintln!(
        "dark={dark} bbox={bb:?} red={red} yellow={yellow} h={}",
        pix.height()
    );
    // Golden statistics (bundled fonts, 2 px/pt), with a 3% tolerance on counts.
    let near = |v: usize, want: usize| (v as f64 - want as f64).abs() <= want as f64 * 0.03;
    assert!(near(dark, GOLDEN_DARK), "dark pixels {dark}");
    assert!(near(red, GOLDEN_RED), "red pixels {red}");
    assert!(near(yellow, GOLDEN_YELLOW), "yellow pixels {yellow}");
    let (x0, y0, x1, y1) = GOLDEN_BBOX;
    assert!(
        bb.0.abs_diff(x0) <= 1
            && bb.1.abs_diff(y0) <= 1
            && bb.2.abs_diff(x1) <= 1
            && bb.3.abs_diff(y1) <= 1,
        "{bb:?}"
    );
}

const GOLDEN_DARK: usize = 17_496;
const GOLDEN_RED: usize = 342;
const GOLDEN_YELLOW: usize = 3_250;
const GOLDEN_BBOX: (u32, u32, u32, u32) = (0, 8, 599, 245);

#[test]
fn justified_text_reaches_both_edges_in_pixels() {
    let lib = lib();
    let props = ParagraphProps {
        align: Align::Justify,
        ..ParagraphProps::default()
    };
    let laid = layout_paragraph(
        &lib,
        &Paragraph::plain(VI, noto(11.0)).with_props(props),
        200.0,
    )
    .unwrap();
    let pix = render_pixmap(&lib, std::slice::from_ref(&laid), 200.0, 4.0).unwrap();
    // First line only: ink from the left edge to the right edge.
    let ln = &laid.lines[0];
    let (ya, yb) = (
        (ln.y_top * 4.0) as u32,
        ((ln.y_top + ln.height) * 4.0) as u32,
    );
    let mut xs = (u32::MAX, 0);
    for y in ya..yb {
        for x in 0..pix.width() {
            let p = pix.pixel(x, y).unwrap();
            if p.red() < 128 {
                xs = (xs.0.min(x), xs.1.max(x));
            }
        }
    }
    assert!(xs.0 <= 4, "left ink at {}", xs.0);
    assert!(xs.1 >= 800 - 6, "right ink at {}", xs.1);
}
