//! Slide charts whose parts carry no cached data (TASK-808): the series are read from the
//! chart's embedded workbook (`c:externalData`), and without one the frame keeps its
//! stand-in instead of drawing nothing.

use super::super::{layout_pptx, SlideDeck};
use super::fixture::{DeckSpec, SlideSpec};
use super::stand_ins::{boxes, chart_frame, near, options, texts};
use crate::color::Rgba;
use crate::display::{DisplayList, Item, Rect};
use crate::text::FontLibrary;

const GREEN: Rgba = Rgba::rgb(0x10, 0xA0, 0x40);

/// A python-pptx style column chart (negative axis ids) whose references have no cache.
const NO_CACHE: &str = r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:barChart><c:barDir val="col"/><c:grouping val="clustered"/><c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:strRef><c:f>Sheet1!$B$1</c:f></c:strRef></c:tx><c:spPr><a:solidFill><a:srgbClr val="10A040"/></a:solidFill></c:spPr><c:cat><c:strRef><c:f>Sheet1!$A$2:$A$4</c:f></c:strRef></c:cat><c:val><c:numRef><c:f>Sheet1!$B$2:$B$4</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val="0"/></c:numCache></c:numRef></c:val></c:ser><c:axId val="-5"/><c:axId val="-6"/></c:barChart><c:catAx><c:axId val="-5"/><c:scaling/><c:delete val="0"/><c:axPos val="b"/><c:crossAx val="-6"/></c:catAx><c:valAx><c:axId val="-6"/><c:scaling/><c:delete val="0"/><c:axPos val="l"/><c:crossAx val="-5"/></c:valAx></c:plotArea></c:chart><c:externalData r:id="rId1"><c:autoUpdate val="0"/></c:externalData></c:chartSpace>"#;

/// The embedded workbook: categories in A2:A4, the series name in B1, values in B2:B4.
fn workbook() -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet().set_name("Sheet1").unwrap();
    ws.write_string(0, 1, "Doanh thu").unwrap();
    for (i, (c, v)) in [("Q1", 2.0), ("Q2", 4.0), ("Q3", 6.0)].iter().enumerate() {
        ws.write_string(i as u32 + 1, 0, *c).unwrap();
        ws.write_number(i as u32 + 1, 1, *v).unwrap();
    }
    wb.save_to_buffer().unwrap()
}

fn deck(embedded: bool) -> SlideDeck {
    let xfrm =
        r#"<p:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="5080000" cy="2540000"/></p:xfrm>"#;
    let mut s = SlideSpec::new(chart_frame(4, "", xfrm));
    s.rels
        .push(("rIdC".into(), "chart".into(), "../charts/chart1.xml".into()));
    let mut parts = vec![("ppt/charts/chart1.xml".into(), NO_CACHE.as_bytes().to_vec())];
    if embedded {
        parts.push((
            "ppt/charts/_rels/chart1.xml.rels".into(),
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/package" Target="../embeddings/Microsoft_Excel_Sheet1.xlsx"/></Relationships>"#.to_vec(),
        ));
        parts.push((
            "ppt/embeddings/Microsoft_Excel_Sheet1.xlsx".into(),
            workbook(),
        ));
    }
    let bytes = DeckSpec {
        parts,
        ..DeckSpec::default()
    }
    .with_slide(s)
    .bytes();
    layout_pptx(&bytes, &FontLibrary::bundled(), &options("en")).unwrap()
}

fn fills(l: &DisplayList, c: Rgba) -> Vec<Rect> {
    l.items
        .iter()
        .filter_map(|i| match i {
            Item::FillRect { rect, color } if *color == c => Some(*rect),
            _ => None,
        })
        .collect()
}

#[test]
fn a_chart_without_caches_reads_its_embedded_workbook() {
    let deck = deck(true);
    assert!(
        !deck.fallbacks.contains_key("chart"),
        "{:?}",
        deck.fallbacks
    );
    let l = &deck.slides[0].list;
    assert!(boxes(l).is_empty());
    let bars = fills(l, GREEN);
    assert_eq!(bars.len(), 3, "{bars:?}");
    assert!((bars[1].h / bars[0].h - 2.0).abs() < 0.01, "{bars:?}");
    assert!((bars[2].h / bars[0].h - 3.0).abs() < 0.01);
    let t = texts(l);
    for s in ["Q1", "Q2", "Q3"] {
        assert!(t.contains(&s.to_string()), "{s} in {t:?}");
    }
}

#[test]
fn a_chart_without_caches_or_workbook_keeps_its_stand_in() {
    let deck = deck(false);
    assert_eq!(deck.fallbacks.get("chart"), Some(&1));
    let l = &deck.slides[0].list;
    assert!(boxes(l)
        .iter()
        .any(|b| near(*b, Rect::new(100.0, 100.0, 400.0, 200.0))));
    assert!(fills(l, GREEN).is_empty());
}
