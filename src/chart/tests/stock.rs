//! Stock charts: high-low-close and open-high-low-close, up and down bars, volume combined.

use super::*;
use crate::chart::{render, DrawOptions, Kind};
use crate::color::Rgba;
use crate::display::{DisplayList, Item, PathCmd};
use crate::text::FontLibrary;

const DAYS: [&str; 4] = ["Mon", "Tue", "Wed", "Thu"];
const UP: Rgba = Rgba::rgb(0x00, 0xB0, 0x50);
const DOWN: Rgba = Rgba::rgb(0xC0, 0x00, 0x00);
const HL: Rgba = Rgba::rgb(0x40, 0x40, 0x40);

const NO_LINE: &str = r#"<c:spPr><a:ln w="19050"><a:noFill/></a:ln></c:spPr><c:marker><c:symbol val="none"/></c:marker>"#;
const CLOSE: &str = r#"<c:spPr><a:ln w="19050"><a:noFill/></a:ln></c:spPr><c:marker><c:symbol val="dash"/><c:size val="5"/></c:marker>"#;

/// Open, high, low, close: Mon and Wed close up, Tue and Thu close down.
fn ohlc_series() -> String {
    ser(0, "Open", &DAYS, &[10.0, 14.0, 11.0, 15.0], NO_LINE)
        + &ser(1, "High", &DAYS, &[15.0, 16.0, 17.0, 18.0], NO_LINE)
        + &ser(2, "Low", &DAYS, &[9.0, 10.0, 10.0, 12.0], NO_LINE)
        + &ser(3, "Close", &DAYS, &[14.0, 11.0, 15.0, 13.0], CLOSE)
}

fn stock_group(series: &str, axes: (u32, u32)) -> String {
    format!(
        r#"<c:stockChart>{series}<c:hiLowLines><c:spPr><a:ln w="9525"><a:solidFill><a:srgbClr val="404040"/></a:solidFill></a:ln></c:spPr></c:hiLowLines><c:upDownBars><c:gapWidth val="150"/><c:upBars><c:spPr><a:solidFill><a:srgbClr val="00B050"/></a:solidFill></c:spPr></c:upBars><c:downBars><c:spPr><a:solidFill><a:srgbClr val="C00000"/></a:solidFill></c:spPr></c:downBars></c:upDownBars><c:axId val="{}"/><c:axId val="{}"/></c:stockChart>"#,
        axes.0, axes.1
    )
}

fn draw(xml: &str) -> DisplayList {
    let fonts = FontLibrary::bundled();
    let opts = DrawOptions {
        background: Some(Rgba::WHITE),
        ..DrawOptions::default()
    };
    render(&parse(xml).unwrap(), &fonts, 480.0, 300.0, &opts)
}

fn fills(l: &DisplayList, c: Rgba) -> usize {
    l.items
        .iter()
        .filter(|i| matches!(i, Item::FillRect { color, .. } if *color == c))
        .count()
}

/// Vertical segments of the stroked paths in colour `c`: (x, top, bottom).
fn segments(l: &DisplayList, c: Rgba) -> Vec<(f32, f32, f32)> {
    let mut out = Vec::new();
    for i in &l.items {
        let Item::StrokePath { path, color, .. } = i else {
            continue;
        };
        if *color != c {
            continue;
        }
        let mut from = None;
        for cmd in &path.cmds {
            match *cmd {
                PathCmd::MoveTo(x, y) => from = Some((x, y)),
                PathCmd::LineTo(x, y) => {
                    if let Some((x0, y0)) = from {
                        out.push((x0, y0.min(y), y0.max(y)));
                        assert!((x - x0).abs() < 0.01, "a high-low line is vertical");
                    }
                }
                _ => {}
            }
        }
    }
    out
}

#[test]
fn ohlc_parses_as_a_stock_group_with_its_lines_and_bars() {
    let c = parse(&part("", &(stock_group(&ohlc_series(), (1, 2)) + AXES))).unwrap();
    let g = &c.groups[0];
    let Kind::Stock { hi_low, up_down } = g.kind else {
        panic!("{:?}", g.kind)
    };
    assert_eq!(hi_low.unwrap().color, HL);
    assert!((hi_low.unwrap().width - 0.75).abs() < 1e-4);
    let u = up_down.unwrap();
    assert_eq!((u.up, u.down, u.gap), (Some(UP), Some(DOWN), 150.0));
    assert_eq!(g.series.len(), 4);
    // `a:ln/a:noFill`: no line; the close keeps its dash markers.
    assert!(g.series.iter().all(|s| s.line.is_none()));
    assert!(g.series[0].marker.is_none());
    assert_eq!(
        g.series[3].marker.unwrap().symbol,
        crate::chart::Symbol::Dash
    );
}

#[test]
fn ohlc_draws_high_low_lines_and_up_and_down_bars() {
    let l = draw(&part("", &(stock_group(&ohlc_series(), (1, 2)) + AXES)));
    // One high-low line per day, from the low to the high, left to right.
    let hl = segments(&l, HL);
    assert_eq!(hl.len(), 4, "{hl:?}");
    assert!(hl.windows(2).all(|w| w[0].0 < w[1].0));
    let (_, top0, bottom0) = hl[0];
    let (_, top3, bottom3) = hl[3];
    // Mon spans 9..15 (6), Thu 12..18 (6): the same length, Thu higher.
    assert!(((bottom0 - top0) - (bottom3 - top3)).abs() < 0.5);
    assert!(top3 < top0);
    // Two up days and two down days (the legend has no bar keys).
    assert_eq!((fills(&l, UP), fills(&l, DOWN)), (2, 2));
    let bars: Vec<_> = l
        .items
        .iter()
        .filter_map(|i| match i {
            Item::FillRect { rect, color } if *color == UP || *color == DOWN => Some(*rect),
            _ => None,
        })
        .collect();
    // Each bar is centred on its high-low line and spans open..close (Mon 10..14 = 4/6 of 9..15).
    for (r, (x, top, bottom)) in bars.iter().zip(&hl) {
        assert!((r.x + r.w / 2.0 - x).abs() < 0.5, "{r:?} {x}");
        assert!(r.y >= *top - 0.01 && r.bottom() <= *bottom + 0.01);
    }
    assert!((bars[0].h / (hl[0].2 - hl[0].1) - 4.0 / 6.0).abs() < 0.02);
}

#[test]
fn high_low_close_without_bars_and_default_line_colours() {
    let hlc = ser(0, "High", &DAYS, &[15.0, 16.0, 17.0, 18.0], NO_LINE)
        + &ser(1, "Low", &DAYS, &[9.0, 10.0, 10.0, 12.0], NO_LINE)
        + &ser(2, "Close", &DAYS, &[14.0, 11.0, 15.0, 13.0], CLOSE);
    let g = format!(
        r#"<c:stockChart>{hlc}<c:hiLowLines/><c:axId val="1"/><c:axId val="2"/></c:stockChart>{AXES}"#
    );
    let c = parse(&part("", &g)).unwrap();
    let Kind::Stock { hi_low, up_down } = c.groups[0].kind else {
        panic!()
    };
    assert!(up_down.is_none());
    let grey = hi_low.expect("a default high-low line").color;
    let l = draw(&part("", &g));
    assert_eq!(segments(&l, grey).len(), 4);
}

#[test]
fn volume_columns_combine_with_a_stock_group_on_a_secondary_axis() {
    let vol = ser(0, "Volume", &DAYS, &[1200.0, 900.0, 1500.0, 700.0], "");
    let bars = format!(
        r#"<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>{vol}<c:gapWidth val="150"/><c:axId val="1"/><c:axId val="2"/></c:barChart>"#
    );
    let second = r#"<c:catAx><c:axId val="3"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="1"/><c:axPos val="b"/><c:crossAx val="4"/><c:crosses val="autoZero"/></c:catAx><c:valAx><c:axId val="4"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:delete val="0"/><c:axPos val="r"/><c:numFmt formatCode="General" sourceLinked="1"/><c:crossAx val="3"/><c:crosses val="max"/><c:crossBetween val="between"/></c:valAx>"#;
    let xml = part(
        "",
        &format!(
            "{bars}{}{AXES}{second}",
            stock_group(&ohlc_series(), (3, 4))
        ),
    );
    let c = parse(&xml).unwrap();
    assert_eq!(c.groups.len(), 2);
    let l = draw(&xml);
    assert_eq!(segments(&l, HL).len(), 4);
    assert_eq!((fills(&l, UP), fills(&l, DOWN)), (2, 2));
}
