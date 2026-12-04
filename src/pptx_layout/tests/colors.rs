//! Theme colours, the colour map and colour transforms; theme fonts.

use crate::verifier::xml::parse;

use super::super::theme::{Colors, Theme};
use super::fixture::THEME;
use crate::color::Rgba;

fn theme() -> Theme {
    Theme::read(&parse(THEME.as_bytes()).unwrap().root)
}

fn color(colors: &Colors<'_>, xml: &str) -> Rgba {
    let el = parse(
        format!(
            r#"<a:x xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main">{xml}</a:x>"#
        )
        .as_bytes(),
    )
    .unwrap()
    .root;
    colors.child_color(&el).unwrap()
}

fn near(a: Rgba, b: Rgba) -> bool {
    let d = |x: u8, y: u8| (x as i32 - y as i32).abs() <= 2;
    d(a.r(), b.r()) && d(a.g(), b.g()) && d(a.b(), b.b()) && d(a.a(), b.a())
}

#[test]
fn scheme_colours_go_through_the_colour_map_and_its_override() {
    let t = theme();
    let map = parse(br#"<p:clrMap xmlns:p="p" bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2"/>"#)
        .unwrap()
        .root;
    let mut c = Colors::new(&t, Some(&map));
    assert_eq!(color(&c, r#"<a:schemeClr val="tx1"/>"#), Rgba::BLACK);
    assert_eq!(color(&c, r#"<a:schemeClr val="bg1"/>"#), Rgba::WHITE);
    assert_eq!(
        color(&c, r#"<a:schemeClr val="tx2"/>"#),
        Rgba::rgb(0x1F, 0x2A, 0x44)
    );
    assert_eq!(
        color(&c, r#"<a:schemeClr val="accent1"/>"#),
        Rgba::rgb(0x1F, 0x4E, 0x79)
    );
    // A dark slide: the override swaps text and background.
    let ovr = parse(br#"<p:clrMapOvr xmlns:p="p" xmlns:a="a"><a:overrideClrMapping bg1="dk1" tx1="lt1" bg2="dk2" tx2="lt2"/></p:clrMapOvr>"#).unwrap().root;
    c.override_with(Some(&ovr));
    assert_eq!(color(&c, r#"<a:schemeClr val="tx1"/>"#), Rgba::WHITE);
    assert_eq!(color(&c, r#"<a:schemeClr val="bg1"/>"#), Rgba::BLACK);
    // phClr is the style reference's colour.
    let ph = c.with_ph(Some(Rgba::rgb(1, 2, 3)));
    assert_eq!(
        color(&ph, r#"<a:schemeClr val="phClr"/>"#),
        Rgba::rgb(1, 2, 3)
    );
}

#[test]
fn colour_transforms_follow_powerpoint() {
    let t = theme();
    let c = Colors::new(&t, None);
    // "Accent 1, darker 25%": lumMod 75 % of the HSL luminance.
    let darker = color(
        &c,
        r#"<a:schemeClr val="accent1"><a:lumMod val="75000"/></a:schemeClr>"#,
    );
    assert!(near(darker, Rgba::rgb(0x17, 0x3A, 0x5B)), "{darker:?}");
    // "White, darker 15%" and "Black, lighter 50%".
    assert!(near(
        color(
            &c,
            r#"<a:schemeClr val="bg1"><a:lumMod val="85000"/></a:schemeClr>"#
        ),
        Rgba::rgb(0xD9, 0xD9, 0xD9)
    ));
    assert!(near(
        color(
            &c,
            r#"<a:schemeClr val="tx1"><a:lumMod val="50000"/><a:lumOff val="50000"/></a:schemeClr>"#
        ),
        Rgba::rgb(0x80, 0x80, 0x80)
    ));
    // Tint towards white and shade towards black (linear RGB).
    let tint = color(
        &c,
        r#"<a:srgbClr val="000000"><a:tint val="50000"/></a:srgbClr>"#,
    );
    assert!(near(tint, Rgba::rgb(0xBC, 0xBC, 0xBC)), "{tint:?}");
    let shade = color(
        &c,
        r#"<a:srgbClr val="FFFFFF"><a:shade val="50000"/></a:srgbClr>"#,
    );
    assert!(near(shade, Rgba::rgb(0xBC, 0xBC, 0xBC)), "{shade:?}");
    // Alpha keeps the colour and sets the alpha byte.
    let a = color(
        &c,
        r#"<a:srgbClr val="FF0000"><a:alpha val="40000"/></a:srgbClr>"#,
    );
    assert_eq!((a.r(), a.g(), a.b(), a.a()), (255, 0, 0, 102));
    assert_eq!(color(&c, r#"<a:prstClr val="red"/>"#), Rgba::rgb(255, 0, 0));
    assert_eq!(
        color(&c, r#"<a:sysClr val="window" lastClr="FEFEFE"/>"#),
        Rgba::rgb(0xFE, 0xFE, 0xFE)
    );
}

#[test]
fn theme_fonts_resolve_by_script() {
    let mut t = theme();
    assert_eq!(t.font("+mj-lt"), "Cambria");
    assert_eq!(t.font("+mn-lt"), "Calibri");
    // An empty East Asian face falls back to the Latin one.
    assert_eq!(t.font("+mn-ea"), "Calibri");
    t.minor[1] = "Yu Gothic".into();
    assert_eq!(t.font("+mn-ea"), "Yu Gothic");
    assert_eq!(t.font("Arial"), "Arial");
}
