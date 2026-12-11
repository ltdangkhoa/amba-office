//! What a part that does not style itself looks like (P-C5): the OOXML defaults other
//! readers use, so generated charts (python-pptx and the like) look the same everywhere.

use super::*;
use crate::chart::{nice_scale, nice_unit, AxisKind, Symbol};
use crate::color::Rgba;

const CATS: [&str; 3] = ["Q1", "Q2", "Q3"];
const GREY: Rgba = Rgba::rgb(0x86, 0x86, 0x86);

fn plain() -> String {
    part(
        r#"<c:title><c:tx><c:rich><a:p><a:r><a:t>Doanh thu</a:t></a:r></a:p></c:rich></c:tx></c:title>"#,
        &columns(&ser(0, "A", &CATS, &[1.0, 2.0, 3.0], ""), "clustered"),
    )
}

#[test]
fn text_is_tx1_and_titles_are_bold() {
    let c = parse(&plain()).unwrap();
    assert_eq!(c.style.text.color, Rgba::BLACK);
    let t = c.title.unwrap();
    assert!(t.style.bold);
    assert!(c.axes.iter().all(|a| a.text.color == Rgba::BLACK));
    // A title that says it is not bold stays plain (Office 2013+ parts say so).
    let plain_title = plain().replace(
        "<a:p><a:r>",
        r#"<a:p><a:pPr><a:defRPr b="0"/></a:pPr><a:r>"#,
    );
    assert!(!parse(&plain_title).unwrap().title.unwrap().style.bold);
}

#[test]
fn every_axis_and_gridline_defaults_to_office_grey() {
    let c = parse(&plain()).unwrap();
    for a in &c.axes {
        assert_eq!(a.line.as_ref().map(|l| l.color), Some(GREY), "{:?}", a.kind);
    }
    let v = c.axes.iter().find(|a| a.kind == AxisKind::Value).unwrap();
    assert_eq!(
        v.gridlines.as_ref().map(|l| (l.color, l.width)),
        Some((GREY, 0.75))
    );
    // An axis line set to none stays hidden.
    let hidden = plain().replace(
        r#"<c:majorGridlines/>"#,
        r#"<c:majorGridlines/><c:spPr><a:ln><a:noFill/></a:ln></c:spPr>"#,
    );
    let c = parse(&hidden).unwrap();
    assert!(c
        .axes
        .iter()
        .find(|a| a.kind == AxisKind::Value)
        .unwrap()
        .line
        .is_none());
}

#[test]
fn automatic_markers_cycle_shapes_on_line_charts() {
    let line = format!(
        r#"<c:lineChart><c:grouping val="standard"/>{}{}<c:marker val="1"/><c:axId val="1"/><c:axId val="2"/></c:lineChart>{AXES}"#,
        ser(0, "A", &CATS, &[1.0, 2.0, 3.0], ""),
        ser(1, "B", &CATS, &[2.0, 1.0, 3.0], ""),
    );
    let c = parse(&part("", &line)).unwrap();
    let m: Vec<_> = c.groups[0]
        .series
        .iter()
        .map(|s| s.marker.unwrap())
        .collect();
    assert_eq!(
        (m[0].symbol, m[1].symbol),
        (Symbol::Diamond, Symbol::Square)
    );
    assert!(m.iter().all(|m| m.size == 7.0));
}

#[test]
fn a_full_percent_axis_steps_by_ten_percent() {
    assert_eq!(nice_unit(1.0), 0.1);
    assert_eq!(nice_unit(100.0), 10.0);
    assert_eq!(nice_unit(1.05), 0.2);
    let s = nice_scale(0.0, 1.0, Some(0.0), Some(1.0), None);
    assert_eq!((s.min, s.max, s.major), (0.0, 1.0, 0.1));
    assert_eq!(s.ticks().len(), 11);
}
