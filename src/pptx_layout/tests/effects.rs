//! Outer shadows on slides: from the shape's own effect list, from the theme's effect style
//! through `p:style/a:effectRef`, or none (an empty effect list, or no fill).

use super::fixture::{shape, DeckSpec, SlideSpec};
use crate::color::Rgba;
use crate::display::Item;
use crate::pptx_layout::effects::outer_shadow;
use crate::pptx_layout::theme::{Colors, Theme};
use crate::verifier::xml::{self, El};

const NS: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;

fn el(s: &str) -> El {
    xml::parse(s.as_bytes()).unwrap().root
}

fn shadows(tree: String) -> Vec<Item> {
    let deck = DeckSpec::default()
        .with_slide(SlideSpec::new(tree))
        .layout();
    deck.slides[0]
        .list
        .items
        .iter()
        .filter(|i| matches!(i, Item::Shadow { .. }))
        .cloned()
        .collect()
}

pub(super) const SHADOW: &str = r#"<a:effectLst><a:outerShdw blurRad="76200" dist="38100" dir="2700000" algn="tl" rotWithShape="0"><a:srgbClr val="000000"><a:alpha val="40000"/></a:srgbClr></a:outerShdw></a:effectLst>"#;

#[test]
fn a_shape_draws_its_own_outer_shadow_under_its_fill() {
    let fill = r#"<a:prstGeom prst="heart"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#;
    let tree = shape(
        2,
        (100.0, 100.0, 120.0, 80.0),
        &format!("{fill}{SHADOW}"),
        None,
    );
    let deck = DeckSpec::default()
        .with_slide(SlideSpec::new(tree))
        .layout();
    let items = &deck.slides[0].list.items;
    let at = items
        .iter()
        .position(|i| matches!(i, Item::Shadow { .. }))
        .expect("shadow");
    let fill_at = items
        .iter()
        .position(|i| matches!(i, Item::FillPath { color, .. } if *color == Rgba::rgb(255, 0, 0)))
        .unwrap();
    assert!(at < fill_at);
    let Item::Shadow {
        dx,
        dy,
        blur,
        color,
        ..
    } = &items[at]
    else {
        unreachable!()
    };
    // 3 pt at 45°: (2.12, 2.12); blur 6 pt; black at 40 %.
    assert!(
        (dx - 2.121).abs() < 0.01 && (dy - 2.121).abs() < 0.01,
        "{dx} {dy}"
    );
    assert!((blur - 6.0).abs() < 0.01);
    assert_eq!(*color, Rgba(0x0000_0066));
    // No fill: no shadow (text shadows are not drawn).
    let bare = shape(
        3,
        (10.0, 10.0, 50.0, 50.0),
        &format!("<a:noFill/>{SHADOW}"),
        None,
    );
    assert!(shadows(bare).is_empty());
}

#[test]
fn an_empty_effect_list_means_no_shadow_even_with_a_theme_effect() {
    let theme = el(&format!(
        r#"<a:theme {NS}><a:themeElements><a:fmtScheme><a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst><a:outerShdw blurRad="57150" dist="19050" dir="5400000" algn="ctr" rotWithShape="0"><a:srgbClr val="000000"><a:alpha val="63000"/></a:srgbClr></a:outerShdw></a:effectLst></a:effectStyle></a:effectStyleLst></a:fmtScheme></a:themeElements></a:theme>"#
    ));
    let theme = Theme::read(&theme);
    let colors = Colors::new(&theme, None);
    let style = el(&format!(
        r#"<p:style {NS}><a:lnRef idx="1"><a:schemeClr val="accent1"/></a:lnRef><a:fillRef idx="3"><a:schemeClr val="accent1"/></a:fillRef><a:effectRef idx="3"><a:schemeClr val="accent1"/></a:effectRef><a:fontRef idx="minor"/></p:style>"#
    ));
    let plain = el(&format!(r#"<p:spPr {NS}/>"#));
    let sh = outer_shadow(&[&plain], Some(&style), &colors).expect("theme shadow");
    assert_eq!((sh.dist, sh.dir, sh.blur), (19_050.0, 90.0, 57_150.0));
    assert_eq!(sh.color, Rgba(0x0000_00A1));
    assert_eq!(sh.anchor, (0.5, 0.5));
    assert!(!sh.rot_with_shape);
    let empty = el(&format!(r#"<p:spPr {NS}><a:effectLst/></p:spPr>"#));
    assert_eq!(outer_shadow(&[&empty, &plain], Some(&style), &colors), None);
    // effectRef 1 names an empty style; idx 0 is no effect.
    let one = el(&format!(
        r#"<p:style {NS}><a:effectRef idx="1"/></p:style>"#
    ));
    assert_eq!(outer_shadow(&[&plain], Some(&one), &colors), None);
}

#[test]
fn a_turned_shape_keeps_a_page_fixed_shadow_offset() {
    let fill = r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill>"#;
    let turned = shape(
        2,
        (100.0, 100.0, 100.0, 60.0),
        &format!("{fill}{SHADOW}"),
        None,
    )
    .replace("<a:xfrm>", r#"<a:xfrm rot="5400000">"#);
    let found = shadows(turned);
    let Some(Item::Shadow { dx, dy, .. }) = found.first() else {
        panic!("no shadow")
    };
    // Turned a quarter, the local offset is turned back so the page sees (2.12, 2.12).
    assert!(
        (dx - 2.121).abs() < 0.01 && (dy + 2.121).abs() < 0.01,
        "{dx} {dy}"
    );
}
