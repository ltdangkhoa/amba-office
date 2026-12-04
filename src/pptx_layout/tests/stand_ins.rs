//! Stand-ins for charts that are not drawn natively and have no usable picture, SmartArt and
//! embedded objects (TASK-806): charts in groups and placeholders, title extraction, labels.

use crate::verifier::xml;

use super::super::stand_in::{chart_title, labels, StandIn};
use super::super::{layout_pptx, SlideDeck, SlideOptions};
use super::fixture::{runs, DeckSpec, SlideSpec};
use crate::display::{DisplayList, Item, Rect};
use crate::text::FontLibrary;

const NS_CHART: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";

pub(super) fn options(locale: &str) -> SlideOptions {
    SlideOptions {
        locale: locale.into(),
        ..SlideOptions::default()
    }
}

pub(super) fn texts(l: &DisplayList) -> Vec<String> {
    runs(l).into_iter().map(|r| r.text.clone()).collect()
}

/// The stand-in box: a light fill over the whole frame.
pub(super) fn boxes(l: &DisplayList) -> Vec<Rect> {
    l.items
        .iter()
        .filter_map(|i| match i {
            Item::FillRect { rect, color }
                if *color == crate::color::Rgba::rgb(0xF3, 0xF5, 0xF9) =>
            {
                Some(*rect)
            }
            _ => None,
        })
        .collect()
}

pub(super) fn near(a: Rect, b: Rect) -> bool {
    (a.x - b.x).abs() < 0.5
        && (a.y - b.y).abs() < 0.5
        && (a.w - b.w).abs() < 0.5
        && (a.h - b.h).abs() < 0.5
}

pub(super) fn chart_frame(id: u32, nv_pr: &str, xfrm: &str) -> String {
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="Biểu đồ {id}"/><p:cNvGraphicFramePr/><p:nvPr>{nv_pr}</p:nvPr></p:nvGraphicFramePr>{xfrm}<a:graphic><a:graphicData uri="{NS_CHART}"><c:chart r:id="rIdC"/></a:graphicData></a:graphic></p:graphicFrame>"#
    )
}

pub(super) fn with_chart(
    tree: String,
    layout_tree: &str,
    chart_xml: &str,
    locale: &str,
) -> SlideDeck {
    let mut s = SlideSpec::new(tree);
    s.rels
        .push(("rIdC".into(), "chart".into(), "../charts/chart1.xml".into()));
    let bytes = DeckSpec {
        layout_tree: layout_tree.into(),
        parts: vec![(
            "ppt/charts/chart1.xml".into(),
            chart_xml.as_bytes().to_vec(),
        )],
        ..DeckSpec::default()
    }
    .with_slide(s)
    .bytes();
    layout_pptx(&bytes, &FontLibrary::bundled(), &options(locale)).unwrap()
}

const UNTITLED: &str = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:autoTitleDeleted val="1"/></c:chart></c:chartSpace>"#;

#[test]
fn a_chart_in_a_placeholder_takes_the_layout_position_and_one_in_a_group_is_mapped() {
    // The slide's frame has no position of its own: the layout's content placeholder gives it.
    let layout = r#"<p:sp><p:nvSpPr><p:cNvPr id="3" name="Content"/><p:cNvSpPr/><p:nvPr><p:ph idx="1"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="6350000" cy="3810000"/></a:xfrm></p:spPr></p:sp>"#;
    let deck = with_chart(
        chart_frame(4, r#"<p:ph idx="1"/>"#, "<p:xfrm/>"),
        layout,
        UNTITLED,
        "ja",
    );
    let l = &deck.slides[0].list;
    assert!(
        boxes(l)
            .iter()
            .any(|b| near(*b, Rect::new(100.0, 100.0, 500.0, 300.0))),
        "{:?}",
        boxes(l)
    );
    let t = texts(l);
    assert!(t.contains(&"グラフ: Biểu đồ 4".to_string()), "{t:?}");

    // In a group whose child space is twice its size: the frame lands at half scale.
    let group = format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="9" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="2540000" cy="2540000"/><a:chOff x="0" y="0"/><a:chExt cx="5080000" cy="5080000"/></a:xfrm></p:grpSpPr>{}</p:grpSp>"#,
        chart_frame(
            5,
            "",
            r#"<p:xfrm><a:off x="0" y="0"/><a:ext cx="5080000" cy="2540000"/></p:xfrm>"#
        )
    );
    let deck = with_chart(group, "", UNTITLED, "ko");
    let l = &deck.slides[0].list;
    assert!(
        boxes(l)
            .iter()
            .any(|b| near(*b, Rect::new(100.0, 100.0, 200.0, 100.0))),
        "{:?}",
        boxes(l)
    );
    assert!(texts(l).contains(&"차트: Biểu đồ 5".to_string()));
}

#[test]
fn a_fallback_picture_that_cannot_be_drawn_shows_the_chart_stand_in() {
    let tree = format!(
        r#"<mc:AlternateContent><mc:Choice Requires="cx1">{}</mc:Choice><mc:Fallback><p:pic><p:nvPicPr><p:cNvPr id="7" name="Pic"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rIdMissing"/></p:blipFill><p:spPr><a:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="2540000" cy="2540000"/></a:xfrm></p:spPr></p:pic></mc:Fallback></mc:AlternateContent>"#,
        chart_frame(
            7,
            "",
            r#"<p:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="2540000" cy="2540000"/></p:xfrm>"#
        )
    );
    let deck = with_chart(tree, "", UNTITLED, "en");
    let l = &deck.slides[0].list;
    assert!(boxes(l)
        .iter()
        .any(|b| near(*b, Rect::new(100.0, 100.0, 200.0, 200.0))));
    assert_eq!(deck.fallbacks.get("chart"), Some(&1));
}

#[test]
fn smartart_and_objects_without_a_picture_draw_a_named_stand_in() {
    let frame = |id: u32, uri: &str| {
        format!(
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="Quy trình"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="{}"/><a:ext cx="2540000" cy="1270000"/></p:xfrm><a:graphic><a:graphicData uri="{uri}"/></a:graphic></p:graphicFrame>"#,
            id as i64 * 1_270_000
        )
    };
    let tree = frame(
        2,
        "http://schemas.openxmlformats.org/drawingml/2006/diagram",
    ) + &frame(
        3,
        "http://schemas.openxmlformats.org/presentationml/2006/ole",
    );
    let deck = with_chart(tree, "", UNTITLED, "vi");
    let t = texts(&deck.slides[0].list);
    assert!(t.contains(&"SmartArt: Quy trình".to_string()), "{t:?}");
    assert!(t.contains(&"Đối tượng: Quy trình".to_string()), "{t:?}");
    assert_eq!(boxes(&deck.slides[0].list).len(), 2);
}

fn title_of(chart: &str) -> Option<String> {
    let doc = xml::parse(
        format!(
            r#"<c:chartSpace xmlns:c="{NS_CHART}" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><c:chart>{chart}</c:chart></c:chartSpace>"#
        )
        .as_bytes(),
    )
    .unwrap();
    chart_title(&doc.root)
}

#[test]
fn chart_titles_come_from_rich_text_or_the_cached_cell_text() {
    assert_eq!(
        title_of(r#"<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:t>Doanh </a:t></a:r><a:r><a:t>thu</a:t></a:r></a:p><a:p><a:r><a:t>2026</a:t></a:r></a:p></c:rich></c:tx></c:title>"#).as_deref(),
        Some("Doanh thu 2026")
    );
    assert_eq!(
        title_of(r#"<c:title><c:tx><c:strRef><c:f>Sheet1!$B$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Chi phí</c:v></c:pt></c:strCache></c:strRef></c:tx></c:title>"#).as_deref(),
        Some("Chi phí")
    );
    // A title with no text (PowerPoint's automatic title), none, or only an axis title: none.
    assert_eq!(title_of(r#"<c:title><c:overlay val="0"/></c:title>"#), None);
    assert_eq!(title_of(r#"<c:autoTitleDeleted val="1"/>"#), None);
    assert_eq!(
        title_of(
            r#"<c:plotArea><c:valAx><c:title><c:tx><c:rich><a:p><a:r><a:t>Tỷ đồng</a:t></a:r></a:p></c:rich></c:tx></c:title></c:valAx></c:plotArea>"#
        ),
        None
    );
}

#[test]
fn stand_in_labels_follow_the_ui_language() {
    let l = |k, t, loc| labels(k, t, loc);
    assert_eq!(
        l(StandIn::Chart, Some("Doanh thu"), "vi"),
        (
            "Biểu đồ: Doanh thu".into(),
            "Mở bằng PowerPoint để xem".into()
        )
    );
    assert_eq!(l(StandIn::Chart, None, "en-US").0, "Chart");
    assert_eq!(l(StandIn::Chart, Some("  "), "ko").0, "차트");
    assert_eq!(
        l(StandIn::Object, Some("Bảng tính"), "ja").0,
        "オブジェクト: Bảng tính"
    );
    assert_eq!(
        l(StandIn::SmartArt, None, "fr").1,
        "Open in PowerPoint to view"
    );
    assert_eq!(StandIn::of_uri(NS_CHART), StandIn::Chart);
    assert_eq!(
        StandIn::of_uri("http://schemas.microsoft.com/office/drawing/2014/chartex"),
        StandIn::Chart
    );
    assert_eq!(
        StandIn::of_uri("http://schemas.openxmlformats.org/drawingml/2006/diagram"),
        StandIn::SmartArt
    );
}
