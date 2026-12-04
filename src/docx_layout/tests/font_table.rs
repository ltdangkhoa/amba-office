//! A family missing from the font library is drawn by the class `word/fontTable.xml` gives it.
#![cfg(feature = "bundled-fonts")]

use super::fixture::{r, Fx};
use super::{fonts, layout, runs};
use crate::docx_layout::{layout_docx, LayoutOptions};
use crate::text::FontLibrary;

fn run_in(font: &str, text: &str) -> String {
    let rpr = format!(r#"<w:rFonts w:ascii="{font}" w:hAnsi="{font}"/>"#);
    format!("<w:p>{}</w:p>", r(&rpr, text))
}

const TABLE: &str = r#"<w:font w:name="Quillon Book"><w:family w:val="roman"/><w:pitch w:val="variable"/></w:font><w:font w:name="Zarbo"><w:family w:val="swiss"/></w:font><w:font w:name="Kestrel"><w:family w:val="auto"/><w:pitch w:val="fixed"/></w:font><w:font w:name="Panor"><w:panose1 w:val="020B0604020202020204"/><w:family w:val="auto"/></w:font><w:font w:name="Oddity"><w:altName w:val="Courier New"/><w:family w:val="roman"/></w:font><w:font w:name="Bitstream Charter"><w:family w:val="roman"/></w:font>"#;

/// The family each glyph run of the first page is drawn in, by its text.
fn families(fonts: &FontLibrary, fx: &Fx) -> Vec<(String, String)> {
    let doc = layout_docx(&fx.build(), fonts, &LayoutOptions::default()).unwrap();
    let list = &doc.pages[0].list;
    runs(list)
        .iter()
        .map(|g| (g.text.clone(), list.fonts[g.font.0 as usize].family.clone()))
        .collect()
}

#[test]
fn missing_fonts_resolve_by_their_font_table_class() {
    let mut lib = FontLibrary::bundled();
    let caladea = lib.resolve("Caladea", false, false).unwrap().face;
    lib.add_fake_system_face(caladea, "Charter");
    let body: String = [
        ("Quillon Book", "serif"),
        ("Zarbo", "sans"),
        ("Kestrel", "fixed"),
        ("Panor", "panose"),
        ("Oddity", "alt"),
        ("Bitstream Charter", "partial"),
        ("Nofont", "unknown"),
    ]
    .iter()
    .map(|(f, t)| run_in(f, t))
    .collect();
    let fx = Fx {
        body,
        font_table: TABLE.into(),
        ..Fx::default()
    };
    let got = families(&lib, &fx);
    let family = |text: &str| {
        got.iter()
            .find(|(t, _)| t == text)
            .map(|(_, f)| f.as_str())
            .unwrap_or_else(|| panic!("no run {text:?} in {got:?}"))
    };
    assert_eq!(family("serif"), "Liberation Serif");
    assert_eq!(family("sans"), "Liberation Sans");
    assert_eq!(family("fixed"), "Liberation Mono");
    assert_eq!(family("panose"), "Liberation Sans");
    assert_eq!(family("alt"), "Liberation Mono");
    assert_eq!(family("partial"), "Charter");
    assert_eq!(family("unknown"), "Noto Sans");
}

#[test]
fn a_missing_serif_font_breaks_lines_like_its_serif_twin() {
    let text =
        "The quick brown fox jumps over the lazy dog and keeps running far away. ".repeat(12);
    let lines = |font: &str| {
        let fx = Fx {
            body: run_in(font, &text),
            font_table: TABLE.into(),
            ..Fx::default()
        };
        let doc = layout(&fx.build());
        let mut ys: Vec<f32> = runs(&doc.pages[0].list).iter().map(|g| g.y).collect();
        ys.dedup();
        ys
    };
    let ours = lines("Quillon Book");
    let twin = lines("Times New Roman");
    assert!(ours.len() > 3);
    assert_eq!(ours, twin);
    assert_eq!(
        fonts()
            .resolve("Quillon Book", false, false)
            .unwrap()
            .family,
        "Noto Sans",
        "the class comes from the font table, not the library"
    );
}
