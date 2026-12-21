//! Charts, pictures and shapes over a workbook grid (`drawings.rs`).

use std::time::Instant;

use super::drawings::base64;
use super::synth;
use super::*;
use crate::numfmt::Locale;

fn open(bytes: &[u8]) -> Document {
    Document::open(bytes, Some("drawings.xlsx"), &Limits::page()).expect("opens")
}

fn unbase64(s: &str) -> Vec<u8> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let clean: Vec<u8> = s.bytes().filter(|&c| c != b'=').collect();
    let mut out = Vec::new();
    for chunk in clean.chunks(4) {
        let mut n = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            n |= u32::from(val(c)) << (18 - 6 * i);
        }
        for i in 0..chunk.len().saturating_sub(1) {
            out.push((n >> (16 - 8 * i)) as u8);
        }
    }
    out
}

#[test]
fn base64_matches_the_standard_alphabet_and_padding() {
    assert_eq!(base64(b""), "");
    assert_eq!(base64(b"f"), "Zg==");
    assert_eq!(base64(b"fo"), "Zm8=");
    assert_eq!(base64(b"foo"), "Zm9v");
    assert_eq!(base64(&[0xfb, 0xff, 0xbf]), "+/+/");
    let bytes: Vec<u8> = (0..=255u8).collect();
    assert_eq!(unbase64(&base64(&bytes)), bytes);
}

#[test]
fn a_chart_a_picture_and_a_shape_come_with_their_anchors_and_decode() {
    let mut doc = open(&synth::xlsx_drawings(1));
    let got = doc.sheet_drawings(0).unwrap();
    let kinds: Vec<DrawingKind> = got.drawings.iter().map(|d| d.kind).collect();
    assert_eq!(kinds.len(), 3, "{kinds:?}");
    for k in [DrawingKind::Chart, DrawingKind::Picture, DrawingKind::Shape] {
        assert!(kinds.contains(&k), "{kinds:?}");
    }
    let of = |k| got.drawings.iter().find(|d| d.kind == k).unwrap();
    let chart = of(DrawingKind::Chart);
    assert_eq!((chart.from.row, chart.from.col), (30, 2));
    assert!(chart.native);
    // A two-cell anchor spans columns, whose widths come from the default font's digit
    // width: Calibri's metric twin gives 480 px; the Noto Sans fallback is wider.
    #[cfg(feature = "bundled-fonts")]
    assert!((chart.width - 480.0).abs() < 2.0, "{}", chart.width);
    #[cfg(not(feature = "bundled-fonts"))]
    assert!(chart.width >= 480.0 - 2.0, "{}", chart.width);
    assert!((chart.height - 288.0).abs() < 2.0, "{}", chart.height);
    let pic = of(DrawingKind::Picture);
    assert_eq!((pic.from.row, pic.from.col), (1, 1));
    assert!((pic.from.dx - 4.0).abs() < 0.5 && (pic.from.dy - 6.0).abs() < 0.5);
    assert!((pic.width - 40.0).abs() < 1.0 && (pic.height - 30.0).abs() < 1.0);
    let shape = of(DrawingKind::Shape);
    assert_eq!((shape.from.row, shape.from.col), (19, 9));
    for d in &got.drawings {
        let list = crate::display::decode(&d.ambd).expect("AMBD decodes");
        assert!((f64::from(list.width) - d.width * 0.75).abs() < 0.01);
        assert!((f64::from(list.height) - d.height * 0.75).abs() < 0.01);
        assert!(d.to.is_some(), "two-cell anchors");
    }
    let pic_list = crate::display::decode(&pic.ambd).unwrap();
    assert!(!pic_list.images.is_empty(), "the picture carries its image");
    for f in &got.fonts {
        assert!(doc.font_data(f).is_some(), "{f:?}");
    }
    #[cfg(feature = "fallback-fonts")]
    assert!(
        !got.fonts.is_empty(),
        "chart labels and the text box name fonts"
    );
}

#[test]
fn the_json_carries_base64_ambd_and_a_sheet_without_drawings_has_none() {
    let mut doc = open(&synth::xlsx_drawings(1));
    let json: serde_json::Value =
        serde_json::from_str(&doc.sheet_drawings_json(0).unwrap()).unwrap();
    assert_eq!(json["sheetIndex"], 0);
    let list = json["drawings"].as_array().unwrap();
    assert_eq!(list.len(), 3);
    let structs = doc.sheet_drawings(0).unwrap();
    for (j, d) in list.iter().zip(&structs.drawings) {
        assert_eq!(j["kind"], d.kind.as_str());
        assert_eq!(j["from"]["row"], d.from.row);
        assert_eq!(j["from"]["dx"], d.from.dx);
        assert_eq!(unbase64(j["ambd"].as_str().unwrap()), d.ambd);
        assert!(j.get("to").is_some() && j["native"].is_boolean());
    }
    assert_eq!(json["fonts"].as_array().unwrap().len(), structs.fonts.len());

    let plain = doc.sheet_drawings(1).unwrap();
    assert!(plain.drawings.is_empty() && plain.fonts.is_empty());
    assert_eq!(
        doc.sheet_drawings_json(1).unwrap(),
        r#"{"sheetIndex":1,"drawings":[],"fonts":[]}"#
    );
    assert_eq!(doc.sheet_drawings(2), Err(Error::OutOfRange));
    let words = amba_office_docx();
    let mut words = Document::open(&words, Some("a.docx"), &Limits::page()).unwrap();
    assert_eq!(
        words.sheet_drawings(0),
        Err(Error::Unsupported(Format::Docx))
    );
}

#[test]
fn a_json_font_entry_is_a_handle_for_font_data() {
    let mut doc = open(&synth::xlsx_drawings(1));
    let structs = doc.sheet_drawings(0).unwrap();
    let json: serde_json::Value =
        serde_json::from_str(&doc.sheet_drawings_json(0).unwrap()).unwrap();
    let entries = json["fonts"].as_array().unwrap();
    assert_eq!(entries.len(), structs.fonts.len());
    for (entry, font) in entries.iter().zip(&structs.fonts) {
        assert!(entry["face"].is_u64(), "{entry}");
        let back: FontUse = serde_json::from_value(entry.clone()).expect("entry deserialises");
        assert_eq!(&back, font);
        assert_eq!(doc.font_data(&back), doc.font_data(font));
        // Without `face` the entry still resolves by name.
        let mut bare = entry.clone();
        bare.as_object_mut().unwrap().remove("face");
        let bare: FontUse = serde_json::from_value(bare).expect("entry without face");
        assert!(doc.font_data(&bare).is_some() || doc.font_data(font).is_none());
    }
    #[cfg(feature = "fallback-fonts")]
    assert!(!entries.is_empty());
}

fn amba_office_docx() -> Vec<u8> {
    crate::docx::neutral::template_bytes().unwrap()
}

#[test]
fn drawings_are_kept_per_sheet_until_the_locale_changes() {
    let mut doc = open(&synth::xlsx_drawings(2));
    doc.sheet_layout(0).unwrap();
    let first = doc.sheet_drawings_json(0).unwrap();
    assert!(
        doc.grid.layout(0).is_some(),
        "the whole sheet was read and kept"
    );
    assert!(doc.grid.drawings(0, Locale::EnUs).is_some());
    let t = Instant::now();
    assert_eq!(doc.sheet_drawings_json(0).unwrap(), first);
    assert!(t.elapsed().as_millis() < 50);
    doc.set_locale(Locale::EnUs);
    assert!(
        doc.grid.drawings(0, Locale::EnUs).is_some(),
        "same locale keeps them"
    );
    doc.set_locale(Locale::ViVn);
    assert!(doc.grid.drawings(0, Locale::ViVn).is_none());
    assert!(
        doc.grid.drawings(0, Locale::EnUs).is_none(),
        "a new locale drops them"
    );
    doc.sheet_drawings(0).unwrap();
    assert!(doc.grid.drawings(0, Locale::ViVn).is_some());
}

#[test]
fn drawings_honour_cancel_and_deadline_cold_and_kept() {
    let bytes = synth::xlsx_drawings(1);
    let mut doc = open(&bytes);
    let token = Cancel::new();
    token.cancel();
    doc.set_cancel(Some(&token));
    assert_eq!(doc.sheet_drawings(0), Err(Error::Cancelled));
    doc.set_cancel(None);
    doc.set_deadline(Some(Instant::now()));
    assert_eq!(doc.sheet_drawings_json(0), Err(Error::Timeout));
    doc.set_deadline(None);
    assert_eq!(doc.sheet_drawings(0).unwrap().drawings.len(), 3);
    // A kept answer still answers a stopped call with its error.
    doc.set_cancel(Some(&token));
    assert_eq!(doc.sheet_drawings(0), Err(Error::Cancelled));
}

#[test]
fn a_chart_carries_its_anchor_and_summary_and_others_have_none() {
    let mut doc = open(&synth::xlsx_drawings(1));
    let structs = doc.sheet_drawings(0).unwrap();
    let json: serde_json::Value =
        serde_json::from_str(&doc.sheet_drawings_json(0).unwrap()).unwrap();
    for (j, d) in json["drawings"]
        .as_array()
        .unwrap()
        .iter()
        .zip(&structs.drawings)
    {
        assert_eq!(j["anchor"], d.anchor);
        if d.kind == DrawingKind::Chart {
            let summary = d.chart.as_ref().expect("a chart has its summary");
            assert_eq!(j["chart"], serde_json::to_value(summary).unwrap());
            assert!(j["chart"]["series"].is_array() && j["chart"]["axisTitles"].is_object());
            assert!(j["chart"].get("type").is_some() && j["chart"].get("legend").is_some());
        } else {
            assert!(d.chart.is_none() && j.get("chart").is_none(), "{j}");
        }
    }
    let anchors: std::collections::HashSet<u32> =
        structs.drawings.iter().map(|d| d.anchor).collect();
    assert_eq!(
        anchors.len(),
        structs.drawings.len(),
        "anchors are distinct"
    );
}

#[test]
fn a_linked_shape_carries_its_link_in_the_model_and_the_json() {
    let mut doc = open(&crate::xlsx::view::tests_shape_links::shape_link_book());
    let got = doc.sheet_drawings(0).unwrap();
    let button = got.drawings.iter().find(|d| d.anchor == 1).expect("button");
    let link = button.link.as_ref().expect("link");
    assert_eq!(link.location.as_deref(), Some("'TOTAL SUMMARY'!A1"));
    let place = link.place.as_ref().expect("place");
    assert_eq!(
        (place.sheet.as_str(), place.cell.as_str()),
        ("TOTAL SUMMARY", "A1")
    );
    assert!(
        got.drawings.iter().any(|d| d.link.is_none()),
        "plain ones have none"
    );
    let json: serde_json::Value =
        serde_json::from_str(&doc.sheet_drawings_json(0).unwrap()).unwrap();
    let drawings = json["drawings"].as_array().unwrap();
    let by_anchor = |a: u64| drawings.iter().find(|d| d["anchor"] == a).unwrap();
    assert_eq!(
        by_anchor(1)["link"],
        serde_json::json!({
            "location": "'TOTAL SUMMARY'!A1",
            "place": { "sheet": "TOTAL SUMMARY", "cell": "A1" }
        })
    );
    assert_eq!(
        by_anchor(2)["link"],
        serde_json::json!({ "url": "https://example.com/report", "tooltip": "Open the report site" })
    );
    assert!(by_anchor(0).get("link").is_none(), "no key without a link");
}
