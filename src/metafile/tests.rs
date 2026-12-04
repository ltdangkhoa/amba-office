use super::writer::{dib24, rgb, Emf, Wmf};
use super::*;
use crate::display::{self, DisplayListBuilder, Item, Rect};
use crate::text::FontLibrary;

fn fonts() -> FontLibrary {
    FontLibrary::bundled()
}

fn play(bytes: &[u8]) -> Rendered {
    render(bytes, &fonts(), &Limits::default()).expect("renders")
}

/// RGBA of the pixel under point (`x`, `y`) at one pixel per point.
fn at(r: &Rendered, x: u32, y: u32) -> [u8; 4] {
    let pm = display::render_pixmap(&r.list, &fonts(), 1.0).unwrap();
    let p = pm.pixel(x, y).unwrap();
    [p.red(), p.green(), p.blue(), p.alpha()]
}

/// Whether two pixels agree within a few levels (pictures are resampled).
fn near(a: [u8; 4], b: [u8; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 8)
}

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const NONE: [u8; 4] = [0, 0, 0, 0];

/// A solid red brush and no pen, ready to fill.
fn red_fill(m: &mut Wmf) {
    m.create_pen(5, 0, 0).select(0);
    m.create_brush(0, rgb(0xFF0000)).select(1);
}

#[test]
fn wmf_rectangle_and_ellipse_fill_where_they_should() {
    let mut m = Wmf::placeable(200, 100, 72);
    red_fill(&mut m);
    m.rectangle(10, 10, 110, 60);
    m.create_brush(0, rgb(0x0000FF)).select(2);
    m.ellipse(120, 10, 190, 90);
    let r = play(&m.finish());
    assert_eq!((r.list.width, r.list.height), (200.0, 100.0));
    assert_eq!(at(&r, 50, 30), RED);
    assert_eq!(at(&r, 5, 30), NONE);
    assert_eq!(at(&r, 155, 50), BLUE);
    // The corner of the ellipse's box is outside the ellipse.
    assert_eq!(at(&r, 122, 12), NONE);
    assert_eq!(r.report.skipped, 0);
}

#[test]
fn wmf_scales_the_window_onto_the_frame() {
    // A 100 x 50 window drawn on a 200 x 100 pt frame: everything doubles.
    let mut m = Wmf::placeable(100, 50, 36);
    red_fill(&mut m);
    m.rectangle(10, 5, 30, 25);
    let r = play(&m.finish());
    assert_eq!((r.list.width, r.list.height), (200.0, 100.0));
    assert_eq!(at(&r, 40, 20), RED);
    assert_eq!(at(&r, 70, 20), NONE);
}

#[test]
fn wmf_without_a_placeable_header_uses_its_window() {
    let mut m = Wmf::bare();
    m.window(0, 0, 300, 200);
    red_fill(&mut m);
    m.polygon(&[(0, 0), (300, 0), (0, 200)]);
    let r = play(&m.finish());
    assert_eq!((r.list.width, r.list.height), (300.0, 200.0));
    assert_eq!(at(&r, 50, 40), RED);
    assert_eq!(at(&r, 250, 180), NONE);
}

#[test]
fn wmf_pens_draw_lines() {
    let mut m = Wmf::placeable(100, 100, 72);
    m.create_pen(0, 6, rgb(0x0000FF)).select(0);
    m.move_to(10, 50).line_to(90, 50);
    let r = play(&m.finish());
    assert_eq!(at(&r, 50, 50), BLUE);
    assert_eq!(at(&r, 50, 60), NONE);
}

#[test]
fn wmf_clip_and_restore() {
    let mut m = Wmf::placeable(100, 100, 72);
    red_fill(&mut m);
    m.save().clip(0, 0, 50, 100).rectangle(0, 0, 100, 100);
    m.restore(-1).rectangle(80, 0, 100, 20);
    let r = play(&m.finish());
    assert_eq!(at(&r, 25, 50), RED);
    assert_eq!(at(&r, 75, 50), NONE);
    assert_eq!(at(&r, 90, 10), RED, "the clip ended with the restore");
}

#[test]
fn wmf_object_slots_are_reused_after_delete() {
    let mut m = Wmf::placeable(100, 100, 72);
    m.create_pen(5, 0, 0).create_brush(0, rgb(0xFF0000));
    m.select(0).select(1);
    // Deleting the brush frees slot 1; the next brush takes it.
    m.delete(1);
    m.create_brush(0, rgb(0x0000FF)).select(1);
    m.rectangle(0, 0, 100, 100);
    let r = play(&m.finish());
    assert_eq!(at(&r, 50, 50), BLUE);
}

#[test]
fn wmf_text_draws_glyphs() {
    let mut m = Wmf::placeable(200, 100, 72);
    m.create_font(-24, "Arial").select(0);
    m.bk_mode(1);
    m.text_out(10, 10, "Hello");
    let r = play(&m.finish());
    let glyphs = r
        .list
        .items
        .iter()
        .filter(|i| matches!(i, Item::Glyphs(_)))
        .count();
    assert!(glyphs >= 1);
    let pm = display::render_pixmap(&r.list, &fonts(), 1.0).unwrap();
    let ink = (10..80)
        .flat_map(|x| (10..40).map(move |y| (x, y)))
        .filter(|&(x, y)| pm.pixel(x, y).unwrap().alpha() > 0)
        .count();
    assert!(ink > 50, "text leaves ink, got {ink}");
}

#[test]
fn wmf_picture_is_decoded_and_placed() {
    // 2 x 2: red, green / blue, white, stretched over 100 x 100.
    let px = [0xFF0000, 0x00FF00, 0x0000FF, 0xFFFFFF];
    let dib = dib24(2, 2, 0, Some(&px));
    let mut m = Wmf::placeable(200, 100, 72);
    m.stretch_dib(&dib, (0, 0, 2, 2), (20, 0, 100, 100));
    let r = play(&m.finish());
    assert!(near(at(&r, 40, 25), RED));
    assert!(near(at(&r, 100, 25), [0, 255, 0, 255]));
    assert!(near(at(&r, 40, 75), BLUE));
    assert_eq!(at(&r, 10, 50), NONE);
}

fn emf_fill(e: &mut Emf) {
    e.create_pen(1, 5, 0, 0).select(1);
    e.create_brush(2, rgb(0xFF0000)).select(2);
}

#[test]
fn emf_maps_device_pixels_to_points() {
    // 192 x 96 px at 96 dpi is 144 x 72 pt.
    let mut e = Emf::new(192, 96);
    emf_fill(&mut e);
    e.rectangle(16, 16, 96, 64);
    let r = play(&e.finish());
    assert!((r.list.width - 144.0).abs() < 0.1 && (r.list.height - 72.0).abs() < 0.1);
    // Pixel (40, 30) is point (30, 22.5).
    assert_eq!(at(&r, 30, 22), RED);
    assert_eq!(at(&r, 100, 22), NONE);
}

#[test]
fn emf_paths_fill_and_stroke() {
    let mut e = Emf::new(200, 200);
    emf_fill(&mut e);
    e.begin_path()
        .move_to(20, 20)
        .line_to(180, 20)
        .line_to(20, 180)
        .record(61, &[])
        .end_path()
        .fill_path();
    let r = play(&e.finish());
    assert_eq!(at(&r, 30, 30), RED);
    assert_eq!(at(&r, 140, 140), NONE);
    assert_eq!(r.report.skipped, 0);
}

#[test]
fn emf_bezier_and_polyline() {
    let mut e = Emf::new(200, 200);
    e.create_pen(1, 0, 6, rgb(0x0000FF)).select(1);
    e.polyline16(&[(10, 100), (190, 100)]);
    e.poly_bezier16(&[(10, 150), (60, 100), (140, 200), (190, 150)]);
    let r = play(&e.finish());
    // The polyline is 6 px wide at y = 100 px = 75 pt.
    assert_eq!(at(&r, 75, 75), BLUE);
    assert!(r
        .list
        .items
        .iter()
        .any(|i| matches!(i, Item::StrokePath { path, .. } if path.cmds.iter().any(|c| matches!(c, display::PathCmd::CubicTo(..))))));
}

#[test]
fn emf_world_transform_moves_the_drawing() {
    let mut e = Emf::new(200, 200);
    emf_fill(&mut e);
    // Scale by 2 and shift 20 px right.
    e.world([2.0, 0.0, 0.0, 2.0, 20.0, 0.0]);
    e.rectangle(0, 0, 40, 40);
    let r = play(&e.finish());
    // The rectangle covers x 20..100 px, y 0..80 px: points 15..75, 0..60.
    assert_eq!(at(&r, 50, 30), RED);
    assert_eq!(at(&r, 10, 30), NONE);
    assert_eq!(at(&r, 50, 70), NONE);
}

#[test]
fn emf_mapping_modes_flip_and_scale() {
    // Anisotropic: window 100 x 100 onto 200 x 200 px.
    let mut e = Emf::new(200, 200);
    emf_fill(&mut e);
    e.map_mode(8).window_viewport(100, 100, 200, 200);
    e.rectangle(0, 0, 50, 50);
    let r = play(&e.finish());
    assert_eq!(at(&r, 50, 50), RED);
    assert_eq!(at(&r, 100, 100), NONE);
}

#[test]
fn emf_text_and_font() {
    let mut e = Emf::new(300, 100);
    e.create_font(1, -32, "Calibri").select(1);
    e.bk_mode(1);
    e.text_color(rgb(0xFF0000));
    e.text_out(10, 10, "Xin chào");
    let r = play(&e.finish());
    let pm = display::render_pixmap(&r.list, &fonts(), 1.0).unwrap();
    let red_ink = (0..200)
        .flat_map(|x| (0..60).map(move |y| (x, y)))
        .filter(|&(x, y)| {
            let p = pm.pixel(x, y).unwrap();
            p.alpha() > 0 && p.red() > p.blue()
        })
        .count();
    assert!(red_ink > 30, "red text, got {red_ink} pixels");
}

#[test]
fn emf_picture_and_comments() {
    let px = [0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00];
    let dib = dib24(2, 2, 0, Some(&px));
    let mut e = Emf::new(200, 200);
    e.comment(b"EMF+\x01\x02\x03\x04");
    e.stretch_dibits(&dib, (0, 0, 2, 2), (0, 0, 200, 200));
    let r = play(&e.finish());
    assert!(near(at(&r, 30, 30), RED));
    assert!(near(at(&r, 120, 120), [255, 255, 0, 255]));
    assert_eq!(r.report.skipped, 0, "comments are opaque, not skipped");
}

#[test]
fn unknown_records_are_skipped_and_counted() {
    let mut e = Emf::new(100, 100);
    emf_fill(&mut e);
    e.record(0x7777, &[0; 8]).record(0x7778, &[]);
    e.rectangle(0, 0, 50, 50);
    let r = play(&e.finish());
    assert_eq!(r.report.skipped, 2);
    let mut m = Wmf::placeable(100, 100, 72);
    red_fill(&mut m);
    m.record(0x7F00, &[1, 2]).rectangle(0, 0, 50, 50);
    assert_eq!(play(&m.finish()).report.skipped, 1);
}

#[test]
fn a_drawing_that_draws_nothing_is_refused() {
    let m = Wmf::placeable(100, 100, 72);
    assert_eq!(
        render(&m.finish(), &fonts(), &Limits::default()).unwrap_err(),
        MetafileError::Empty
    );
}

#[test]
fn limits_refuse_instead_of_panicking() {
    let tight = Limits {
        max_records: 5,
        ..Limits::default()
    };
    let mut e = Emf::new(100, 100);
    for _ in 0..10 {
        e.rectangle(0, 0, 10, 10);
    }
    let bytes = e.finish();
    assert!(matches!(
        render(&bytes, &fonts(), &tight),
        Err(MetafileError::Limit(_))
    ));
    assert!(matches!(
        check(&bytes, &tight),
        Err(MetafileError::Limit(_))
    ));

    let mut e = Emf::new(100, 100);
    e.create_pen(70_000, 0, 1, 0);
    e.rectangle(0, 0, 10, 10);
    assert!(matches!(
        render(&e.finish(), &fonts(), &Limits::default()),
        Err(MetafileError::Limit(_))
    ));

    let mut e = Emf::new(100, 100);
    for _ in 0..300 {
        e.save();
    }
    e.rectangle(0, 0, 10, 10);
    assert!(matches!(
        render(&e.finish(), &fonts(), &Limits::default()),
        Err(MetafileError::Limit(_))
    ));

    let too_big = Limits {
        max_bytes: 100,
        ..Limits::default()
    };
    assert!(matches!(
        render(&bytes, &fonts(), &too_big),
        Err(MetafileError::Limit(_))
    ));
}

#[test]
fn an_oversized_bitmap_is_a_grey_box_not_a_failure() {
    // A header that claims 30000 x 30000 pixels with no pixel data.
    let mut dib = dib24(1, 1, 0, None);
    dib[4..8].copy_from_slice(&30_000u32.to_le_bytes());
    dib[8..12].copy_from_slice(&30_000u32.to_le_bytes());
    let mut m = Wmf::placeable(100, 100, 72);
    m.stretch_dib(&dib, (0, 0, 30_000, 30_000), (0, 0, 100, 100));
    let r = play(&m.finish());
    assert_eq!(r.report.skipped, 1);
    assert_eq!(at(&r, 50, 50), [0xE6, 0xE6, 0xE6, 255]);
}

#[test]
fn check_and_sniff() {
    let mut m = Wmf::placeable(100, 100, 72);
    red_fill(&mut m);
    m.rectangle(0, 0, 10, 10);
    let wmf = m.finish();
    let mut e = Emf::new(10, 10);
    e.rectangle(0, 0, 5, 5);
    let emf = e.finish();
    assert_eq!(sniff(&wmf), Some(Kind::Wmf));
    assert_eq!(sniff(&emf), Some(Kind::Emf));
    assert_eq!(check(&wmf, &Limits::default()), Ok(Kind::Wmf));
    assert_eq!(check(&emf, &Limits::default()), Ok(Kind::Emf));
    assert!(sniff(b"hello").is_none());
    assert!(matches!(
        check(&[1, 2, 3, 4], &Limits::default()),
        Err(MetafileError::Malformed(_))
    ));
    let mut bare = Wmf::bare();
    bare.rectangle(0, 0, 1, 1);
    assert!(
        check(&bare.finish(), &Limits::default()).is_err(),
        "a bare WMF with no window has no frame"
    );
}

#[test]
fn vietnamese_text_in_the_ansi_code_page_composes() {
    // "Việt Nam" in Windows-1258: V, i, e + dot below + circumflex (0xEA 0xF2), t.
    let s = gdi::decode_ansi(&[b'V', b'i', 0xEA, 0xF2, b't'], 163);
    assert_eq!(s, "Việt");
    assert_eq!(gdi::decode_ansi(&[0x80, b'a', 0xE9], 0), "€aé");
}

#[test]
fn a_metafile_embeds_into_a_page_scaled_and_clipped() {
    let mut m = Wmf::placeable(100, 100, 72);
    red_fill(&mut m);
    m.rectangle(0, 0, 100, 100);
    let r = play(&m.finish());
    let mut b = DisplayListBuilder::new(300.0, 100.0);
    b.draw_list(&r.list, Rect::new(100.0, 0.0, 50.0, 50.0));
    let page = Rendered {
        list: b.finish(),
        report: Report::default(),
    };
    assert_eq!(at(&page, 120, 20), RED);
    assert_eq!(at(&page, 160, 20), NONE);
    assert_eq!(at(&page, 120, 60), NONE);
}

/// A cheap deterministic generator for the damage tests.
fn lcg(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
    *seed >> 33
}

#[test]
fn hostile_files_never_panic() {
    let mut m = Wmf::placeable(200, 100, 72);
    red_fill(&mut m);
    m.rectangle(10, 10, 110, 60)
        .polygon(&[(0, 0), (50, 0), (0, 50)])
        .create_font(-12, "Arial")
        .select(2)
        .text_out(5, 5, "Hi")
        .stretch_dib(&dib24(2, 2, 0xFF0000, None), (0, 0, 2, 2), (0, 0, 20, 20));
    let wmf = m.finish();
    let mut e = Emf::new(200, 100);
    emf_fill(&mut e);
    e.begin_path()
        .move_to(1, 1)
        .line_to(50, 1)
        .line_to(1, 50)
        .end_path()
        .fill_path();
    e.create_font(3, -16, "Arial")
        .select(3)
        .text_out(5, 5, "Hi");
    e.world([1.0, 0.5, 0.0, 1.0, 3.0, 4.0])
        .ellipse(5, 5, 60, 60);
    e.stretch_dibits(&dib24(2, 2, 0xFF0000, None), (0, 0, 2, 2), (0, 0, 20, 20));
    let emf = e.finish();
    let lib = fonts();
    let lim = Limits::default();
    let mut seed = 7u64;
    for seedfile in [&wmf, &emf] {
        assert!(render(seedfile, &lib, &lim).is_ok());
        for cut in (0..seedfile.len()).step_by(7) {
            let _ = render(&seedfile[..cut], &lib, &lim);
            let _ = check(&seedfile[..cut], &lim);
        }
        for _ in 0..3000 {
            let mut bad = seedfile.clone();
            for _ in 0..1 + lcg(&mut seed) % 6 {
                let at = (lcg(&mut seed) as usize) % bad.len();
                bad[at] = lcg(&mut seed) as u8;
            }
            if let Ok(r) = render(&bad, &lib, &lim) {
                r.list.validate().expect("a drawn metafile is a valid list");
                assert!(check(&bad, &lim).is_ok(), "drawn but refused by the check");
            }
        }
    }
    // Random bytes behind a valid header.
    for _ in 0..200 {
        let mut e = emf.clone();
        for b in e.iter_mut().skip(88) {
            *b = lcg(&mut seed) as u8;
        }
        let _ = render(&e, &lib, &lim);
    }
}
