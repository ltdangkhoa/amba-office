//! Drawing: items, determinism and raster pixels.

use super::*;
use crate::chart::{render, DrawOptions};
use crate::color::Rgba;
use crate::display::{self, DisplayList, Item, Rect};
use crate::text::FontLibrary;

const CATS: [&str; 3] = ["Q1", "Q2", "Q3"];
const BLUE: Rgba = Rgba::rgb(0x44, 0x72, 0xC4);
const ORANGE: Rgba = Rgba::rgb(0xED, 0x7D, 0x31);

fn opts() -> DrawOptions {
    DrawOptions {
        background: Some(Rgba::WHITE),
        ..DrawOptions::default()
    }
}

fn draw(xml: &str, w: f32, h: f32) -> DisplayList {
    let fonts = FontLibrary::bundled();
    render(&parse(xml).unwrap(), &fonts, w, h, &opts())
}

fn rects(l: &DisplayList, c: Rgba) -> Vec<Rect> {
    l.items
        .iter()
        .filter_map(|i| match i {
            Item::FillRect { rect, color } if *color == c => Some(*rect),
            _ => None,
        })
        .collect()
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.items
        .iter()
        .filter_map(|i| match i {
            Item::Glyphs(g) => Some(g.text.clone()),
            _ => None,
        })
        .collect()
}

fn pixel(p: &tiny_skia::Pixmap, x: f32, y: f32) -> Rgba {
    let c = p.pixel(x as u32, y as u32).unwrap().demultiply();
    Rgba::rgb(c.red(), c.green(), c.blue())
}

fn two_series() -> String {
    part(
        r#"<c:legend><c:legendPos val="b"/></c:legend>"#,
        &columns(
            &(ser(0, "Doanh thu", &CATS, &[20.0, 60.0, 100.0], "")
                + &ser(1, "Chi phí", &CATS, &[10.0, 30.0, 50.0], "")),
            "clustered",
        ),
    )
}

#[test]
fn clustered_columns_are_drawn_in_series_colours_and_proportion() {
    let l = draw(&two_series(), 400.0, 300.0);
    let (a, b) = (rects(&l, BLUE), rects(&l, ORANGE));
    // Three bars per series plus one legend key each.
    assert_eq!((a.len(), b.len()), (4, 4), "{a:?} {b:?}");
    let bars: Vec<Rect> = a.iter().copied().filter(|r| r.h > 12.0).collect();
    assert_eq!(bars.len(), 3);
    // Heights in proportion to the values, on one baseline, left to right.
    assert!((bars[1].h / bars[0].h - 3.0).abs() < 0.01, "{bars:?}");
    assert!((bars[2].h / bars[0].h - 5.0).abs() < 0.01);
    assert!((bars[0].bottom() - bars[2].bottom()).abs() < 0.01);
    assert!(bars[0].x < bars[1].x && bars[1].x < bars[2].x);
    // The orange bar of a category sits right of the blue one, half as high.
    let ob = b.iter().find(|r| r.h > 12.0 && r.x > bars[2].x).unwrap();
    assert!((ob.x - bars[2].right()).abs() < 0.01);
    assert!((ob.h * 2.0 - bars[2].h).abs() < 0.01);
    // Axis labels 0…120 by 20, categories and legend text.
    let t = texts(&l);
    for s in ["0", "20", "120", "Q1", "Q3", "Doanh thu", "Chi phí"] {
        assert!(t.contains(&s.to_string()), "{s} in {t:?}");
    }
    assert!(!t.contains(&"140".to_string()));
    // The list is valid and survives the canvas codec.
    l.validate().unwrap();
    assert_eq!(display::decode(&display::encode(&l)).unwrap(), l);
}

#[test]
fn drawing_is_deterministic() {
    let a = draw(&two_series(), 400.0, 300.0);
    let b = draw(&two_series(), 400.0, 300.0);
    assert_eq!(display::encode(&a), display::encode(&b));
}

#[test]
fn raster_shows_the_bars_in_their_colours() {
    let fonts = FontLibrary::bundled();
    let l = draw(&two_series(), 400.0, 300.0);
    let p = display::render_pixmap(&l, &fonts, 1.0).unwrap();
    let blue: Vec<Rect> = rects(&l, BLUE).into_iter().filter(|r| r.h > 12.0).collect();
    let orange: Vec<Rect> = rects(&l, ORANGE)
        .into_iter()
        .filter(|r| r.h > 12.0)
        .collect();
    for r in &blue {
        assert_eq!(pixel(&p, r.x + r.w / 2.0, r.y + r.h / 2.0), BLUE);
    }
    for r in &orange {
        assert_eq!(pixel(&p, r.x + r.w / 2.0, r.y + r.h / 2.0), ORANGE);
    }
    // Background white at the top-left corner.
    assert_eq!(pixel(&p, 2.0, 2.0), Rgba::WHITE);
}

#[test]
fn horizontal_stacked_bars_stack_along_x() {
    let bar = format!(
        r#"<c:barChart><c:barDir val="bar"/><c:grouping val="stacked"/>{}{}<c:overlap val="100"/><c:axId val="1"/><c:axId val="2"/></c:barChart>{AXES}"#,
        ser(0, "A", &CATS, &[1.0, 2.0, 3.0], ""),
        ser(1, "B", &CATS, &[1.0, 1.0, 1.0], "")
    )
    .replace(r#"<c:axPos val="b"/>"#, r#"<c:axPos val="l"/>"#);
    let l = draw(&part("", &bar), 400.0, 300.0);
    let a = rects(&l, BLUE);
    let b = rects(&l, ORANGE);
    assert_eq!((a.len(), b.len()), (3, 3));
    for (x, y) in a.iter().zip(&b) {
        // B starts where A ends, on the same row.
        assert!((y.x - x.right()).abs() < 0.01 && (y.y - x.y).abs() < 0.01);
        assert!(x.w > x.h * 0.0);
    }
    // Q1 is the lowest row.
    assert!(a[0].y > a[2].y);
}

#[test]
fn percent_stacked_columns_fill_the_axis_and_label_percentages() {
    let l = draw(
        &part(
            "",
            &columns(
                &(ser(0, "A", &CATS, &[1.0, 3.0, 1.0], "")
                    + &ser(1, "B", &CATS, &[3.0, 1.0, 1.0], "")),
                "percentStacked",
            ),
        ),
        300.0,
        200.0,
    );
    let (a, b) = (rects(&l, BLUE), rects(&l, ORANGE));
    for i in 0..3 {
        // Each category's stack has the same total height.
        let t0 = a[0].h + b[0].h;
        assert!((a[i].h + b[i].h - t0).abs() < 0.01);
    }
    assert!((a[1].h / b[1].h - 3.0).abs() < 0.01);
    let t = texts(&l);
    assert!(
        t.contains(&"100%".to_string()) && t.contains(&"0%".to_string()),
        "{t:?}"
    );
}

#[test]
fn pies_draw_one_slice_per_point_with_labels() {
    let lbls = r#"<c:dLbls><c:showVal val="0"/><c:showPercent val="1"/><c:showCatName val="1"/></c:dLbls>"#;
    let xml = part(
        r#"<c:legend><c:legendPos val="r"/></c:legend>"#,
        &format!(
            r#"<c:pieChart><c:varyColors val="1"/>{}<c:firstSliceAng val="0"/></c:pieChart>"#,
            ser(0, "Share", &CATS, &[50.0, 25.0, 25.0], lbls)
        ),
    );
    let fonts = FontLibrary::bundled();
    let l = draw(&xml, 400.0, 300.0);
    let slices: Vec<Rgba> = l
        .items
        .iter()
        .filter_map(|i| match i {
            Item::FillPath { color, .. } => Some(*color),
            _ => None,
        })
        .collect();
    assert_eq!(slices, vec![BLUE, ORANGE, Rgba::rgb(0xA5, 0xA5, 0xA5)]);
    let t = texts(&l);
    assert!(t.iter().any(|s| s == "Q1, 50%"), "{t:?}");
    assert!(t.contains(&"Q3".to_string()), "legend {t:?}");
    // The first slice is the right half (from 12 o'clock clockwise to 6 o'clock).
    let p = display::render_pixmap(&l, &fonts, 1.0).unwrap();
    let blue_right = (0..400)
        .filter(|x| pixel(&p, *x as f32, 150.0) == BLUE)
        .count();
    assert!(blue_right > 40, "{blue_right}");
}

#[test]
fn lines_areas_and_a_secondary_axis_draw_together() {
    let area = format!(
        r#"<c:areaChart><c:grouping val="standard"/>{}<c:axId val="1"/><c:axId val="2"/></c:areaChart>"#,
        ser(0, "A", &CATS, &[10.0, 20.0, 15.0], "")
    );
    let line = format!(
        r#"<c:lineChart><c:grouping val="standard"/>{}<c:marker val="1"/><c:axId val="3"/><c:axId val="4"/></c:lineChart>"#,
        ser(1, "Rate", &CATS, &[0.1, 0.25, 0.2], "")
    );
    let second = r#"<c:catAx><c:axId val="3"/><c:scaling/><c:delete val="1"/><c:axPos val="b"/><c:crossAx val="4"/></c:catAx><c:valAx><c:axId val="4"/><c:scaling/><c:delete val="0"/><c:axPos val="r"/><c:numFmt formatCode="0%" sourceLinked="0"/><c:crossAx val="3"/><c:crosses val="max"/></c:valAx>"#;
    let l = draw(
        &part("", &format!("{area}{line}{AXES}{second}")),
        400.0,
        300.0,
    );
    let t = texts(&l);
    // Secondary labels in percent, primary in numbers.
    assert!(
        t.contains(&"30%".to_string()) && t.contains(&"25".to_string()),
        "{t:?}"
    );
    let strokes = l
        .items
        .iter()
        .filter(|i| matches!(i, Item::StrokePath { color, .. } if *color == ORANGE))
        .count();
    assert!(strokes >= 1);
    let fills = l
        .items
        .iter()
        .filter(|i| matches!(i, Item::FillPath { color, .. } if *color == BLUE))
        .count();
    assert_eq!(fills, 1);
}

#[test]
fn a_tiny_rectangle_draws_nothing_and_long_categories_turn() {
    let fonts = FontLibrary::bundled();
    let c = parse(&two_series()).unwrap();
    let l = render(&c, &fonts, 1.0, 1.0, &opts());
    assert!(l.items.is_empty());
    let long: Vec<String> = (0..12).map(|i| format!("Chi nhánh số {i}")).collect();
    let cats: Vec<&str> = long.iter().map(String::as_str).collect();
    let vals: Vec<f64> = (0..12).map(|i| i as f64).collect();
    let l = draw(
        &part("", &columns(&ser(0, "A", &cats, &vals, ""), "clustered")),
        300.0,
        200.0,
    );
    let turned = l
        .items
        .iter()
        .filter(|i| matches!(i, Item::PushTransform(t) if t.b.abs() > 0.5))
        .count();
    assert!(turned >= 1);
}
