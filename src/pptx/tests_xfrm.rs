//! `set_shape_xfrm`: move, resize and rotate one shape; everything else stays byte-identical.

use crate::verifier::xml::{parse, to_bytes};
use serde_json::json;

use super::test_support::*;
use super::xfrm::{own_frame, set_xfrm};

fn shape_json(bytes: &[u8], slide: usize, id: u64) -> serde_json::Value {
    let m = inspect(bytes);
    m["slides"][slide]["shapes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == id)
        .unwrap_or_else(|| panic!("no shape {id}"))
        .clone()
}

fn xml(s: &str) -> crate::verifier::xml::El {
    let wrapped = format!(r#"<r xmlns:a="a" xmlns:p="p">{s}</r>"#);
    parse(wrapped.as_bytes())
        .unwrap()
        .root
        .els()
        .next()
        .unwrap()
        .clone()
}

fn out(e: &crate::verifier::xml::El) -> String {
    let doc = crate::verifier::xml::Doc {
        decl: None,
        root: e.clone(),
    };
    String::from_utf8(to_bytes(&doc)).unwrap()
}

#[test]
fn a_graphic_frame_moves_and_resizes_through_its_own_xfrm() {
    let input = fixture("deck_filled.pptx");
    let e = run(
        &input,
        json!([{ "op": "set_shape_xfrm", "slide": 3, "shape_id": 3, "x": 1000000, "y": 2000000, "cx": 5000000, "cy": 1500000, "rot": 600000 }]),
    );
    assert_eq!(changed(&input, &e.bytes), vec!["ppt/slides/slide3.xml"]);
    let x = part_text(&e.bytes, "ppt/slides/slide3.xml");
    assert!(
        x.contains(r#"<p:xfrm rot="600000"><a:off x="1000000" y="2000000"/><a:ext cx="5000000" cy="1500000"/></p:xfrm>"#),
        "{x}"
    );
    let f = shape_json(&e.bytes, 2, 3)["frame"].clone();
    assert_eq!(
        f,
        json!({ "x": 1000000, "y": 2000000, "cx": 5000000, "cy": 1500000 })
    );
    // The rest of the slide is the old text, byte for byte.
    let before = part_text(&input, "ppt/slides/slide3.xml");
    let strip = |s: &str| {
        let a = s.find("<p:xfrm").unwrap();
        let b = s.find("</p:xfrm>").unwrap();
        format!("{}{}", &s[..a], &s[b..]).replace("\r\n", "\n")
    };
    assert_eq!(strip(&before), strip(&x));
}

#[test]
fn a_placeholder_without_a_frame_gets_the_resolved_one_and_the_rest_stays() {
    let input = fixture("deck_template.pptx");
    let before = inspect(&input);
    assert!(before["slides"][0]["shapes"][0].get("frame").is_none());
    // Only x changes: y, cx and cy are written from the layout.
    let e = run(
        &input,
        json!([{ "op": "set_shape_xfrm", "slide": 1, "placeholder": "title", "x": 123456 }]),
    );
    let f = shape_json(&e.bytes, 0, 2)["frame"].clone();
    assert_eq!(f["x"], 123456);
    for k in ["y", "cx", "cy"] {
        assert!(
            f[k].as_i64().unwrap() > 0,
            "{k} resolved from the layout: {f}"
        );
    }
    let x = part_text(&e.bytes, "ppt/slides/slide1.xml");
    assert!(x.contains("<p:spPr><a:xfrm><a:off"), "{x}");
    // The subtitle did not move and still inherits.
    assert!(shape_json(&e.bytes, 0, 3).get("frame").is_none());
    assert_eq!(changed(&input, &e.bytes), vec!["ppt/slides/slide1.xml"]);
}

#[test]
fn a_picture_is_moved_rotated_and_back_to_upright() {
    let input = fixture("deck_filled.pptx");
    let media = vec![("/p/logo.png".to_string(), png())];
    let (added, g) = try_run_with(
        &input,
        json!([{ "op": "add_picture", "slide": 2, "image": "logo.png", "x": 100, "y": 100, "cx": 400, "cy": 200 }]),
        &media,
    )
    .unwrap();
    assert!(g.ok, "{:?}", g.problems);
    let m = inspect(&added.bytes);
    let id = m["slides"][1]["shapes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["kind"] == "picture")
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let turned = run(
        &added.bytes,
        json!([{ "op": "set_shape_xfrm", "slide": 2, "shape_id": id, "x": 7, "y": 8, "cx": 900, "cy": 450, "rot": 2700000 }]),
    );
    let x = part_text(&turned.bytes, "ppt/slides/slide2.xml");
    assert!(
        x.contains(r#"<a:xfrm rot="2700000"><a:off x="7" y="8"/><a:ext cx="900" cy="450"/>"#),
        "{x}"
    );
    // A full turn is upright: the attribute is gone, size and place stay.
    let upright = run(
        &turned.bytes,
        json!([{ "op": "set_shape_xfrm", "slide": 2, "shape_id": id, "rot": 21600000 }]),
    );
    let x = part_text(&upright.bytes, "ppt/slides/slide2.xml");
    assert!(
        x.contains(r#"<a:xfrm><a:off x="7" y="8"/><a:ext cx="900" cy="450"/>"#),
        "{x}"
    );
}

#[test]
fn bad_frames_and_unknown_shapes_are_refused() {
    let input = fixture("deck_filled.pptx");
    for ops in [
        json!([{ "op": "set_shape_xfrm", "slide": 3, "shape_id": 3, "cx": -1 }]),
        json!([{ "op": "set_shape_xfrm", "slide": 3, "shape_id": 99, "x": 1 }]),
        json!([{ "op": "set_shape_xfrm", "slide": 3, "shape_id": 3, "x": 99999999999999_i64 }]),
    ] {
        assert!(try_run_with(&input, ops, &[]).is_err());
    }
}

#[test]
fn a_connector_gets_a_frame_in_its_sp_pr_and_keeps_its_flips() {
    let mut e = xml(
        r#"<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="4" name="Line"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr><a:xfrm flipV="1"><a:off x="1" y="2"/><a:ext cx="3" cy="4"/></a:xfrm><a:prstGeom prst="line"/></p:spPr></p:cxnSp>"#,
    );
    assert_eq!(own_frame(&e), Some(((1, 2, 3, 4), 0)));
    set_xfrm(&mut e, (10, 20, 30, 40), Some(5_400_000)).unwrap();
    assert!(out(&e).contains(r#"<a:xfrm flipV="1" rot="5400000"><a:off x="10" y="20"/><a:ext cx="30" cy="40"/></a:xfrm><a:prstGeom prst="line"/>"#), "{}", out(&e));

    let mut bare = xml(
        r#"<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="4" name="L"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr><a:prstGeom prst="line"/></p:spPr></p:cxnSp>"#,
    );
    set_xfrm(&mut bare, (1, 2, 3, 4), None).unwrap();
    assert!(
        out(&bare).contains(
            r#"<p:spPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="3" cy="4"/></a:xfrm><a:prstGeom"#
        ),
        "{}",
        out(&bare)
    );
}

#[test]
fn a_group_keeps_its_child_frame_so_the_children_scale() {
    let mut g = xml(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="9" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="100" cy="100"/><a:chOff x="0" y="0"/><a:chExt cx="100" cy="100"/></a:xfrm></p:grpSpPr></p:grpSp>"#,
    );
    set_xfrm(&mut g, (5, 6, 200, 300), None).unwrap();
    let s = out(&g);
    assert!(s.contains(r#"<a:off x="5" y="6"/><a:ext cx="200" cy="300"/><a:chOff x="0" y="0"/><a:chExt cx="100" cy="100"/>"#), "{s}");
}

#[test]
fn a_picture_without_sp_pr_gets_one_after_the_blip_fill() {
    let mut p = xml(
        r#"<p:pic><p:nvPicPr><p:cNvPr id="5" name="P"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip/></p:blipFill></p:pic>"#,
    );
    set_xfrm(&mut p, (1, 2, 3, 4), None).unwrap();
    assert!(out(&p).contains(r#"</p:blipFill><p:spPr><a:xfrm><a:off x="1" y="2"/><a:ext cx="3" cy="4"/></a:xfrm></p:spPr>"#), "{}", out(&p));
    let mut txt = xml(r#"<p:contentPart/>"#);
    assert!(set_xfrm(&mut txt, (1, 2, 3, 4), None).is_err());
}
