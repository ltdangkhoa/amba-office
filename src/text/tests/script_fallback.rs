//! Per-script fallback to installed faces (TASK-871): CJK characters no bundled face covers
//! take the first loaded face of their script's list, Han picks its variant from the
//! paragraph and the run's East Asian language, faces whose licence forbids embedding are
//! skipped, and a library without such faces lays out exactly as before. The "installed"
//! faces are tiny fonts built in memory ([`super::synth_font`]).

use super::synth_font::font;
use super::*;

const HAN: &str = "漢字";
const KANA: &str = "かな";

/// `(text, family, glyph ids)` of every text span.
fn spans(lib: &FontLibrary, para: &Paragraph) -> Vec<(String, String, Vec<u16>)> {
    let laid = layout_paragraph(lib, para, 400.0).unwrap();
    laid.lines
        .iter()
        .flat_map(|l| l.spans.iter())
        .filter(|s| s.kind == SpanKind::Text)
        .map(|s| {
            (
                s.text.clone(),
                s.font.family.clone(),
                s.glyphs.iter().map(|g| g.id).collect(),
            )
        })
        .collect()
}

fn family_of(spans: &[(String, String, Vec<u16>)], text: &str) -> String {
    spans
        .iter()
        .find(|(t, _, _)| t.contains(text))
        .unwrap_or_else(|| panic!("{text:?} not in {spans:?}"))
        .1
        .clone()
}

fn with_faces(faces: &[(&str, &str, u16)]) -> FontLibrary {
    let mut lib = lib();
    for (family, chars, fs_type) in faces {
        assert_eq!(
            lib.add_test_system_font(font(family, chars, *fs_type))
                .len(),
            1
        );
    }
    lib
}

#[test]
fn a_cjk_character_takes_the_listed_installed_face_not_notdef() {
    let lib = with_faces(&[("Noto Sans CJK JP", "漢字かな", 0)]);
    let para = Paragraph::plain(format!("AMBA {HAN}{KANA}"), noto(11.0));
    let s = spans(&lib, &para);
    assert_eq!(family_of(&s, HAN), "Noto Sans CJK JP", "{s:?}");
    assert_eq!(family_of(&s, "AMBA"), "Noto Sans");
    for (_, _, ids) in &s {
        assert!(ids.iter().all(|g| *g != 0), "no .notdef: {s:?}");
    }
    // The span carries the fallback family, so a canvas finds the same installed face.
    let laid = layout_paragraph(&lib, &para, 400.0).unwrap();
    let span = laid.lines[0]
        .spans
        .iter()
        .find(|sp| sp.text.contains(HAN))
        .unwrap();
    assert!(
        span.css_font().ends_with("\"Noto Sans CJK JP\""),
        "{}",
        span.css_font()
    );
}

#[test]
fn han_follows_kana_then_the_east_asian_language_then_japanese() {
    let lib = with_faces(&[
        ("PingFang SC", "漢字", 0),
        ("Hiragino Sans", "漢字かな", 0),
        ("Apple SD Gothic Neo", "漢字한국", 0),
    ]);
    // Kana in the paragraph: Japanese, even with a Chinese run language.
    let mut style = noto(11.0);
    style.east_asian_lang = Some("zh-CN".into());
    let s = spans(
        &lib,
        &Paragraph::plain(format!("{HAN}{KANA}"), style.clone()),
    );
    assert_eq!(family_of(&s, HAN), "Hiragino Sans");
    // `w:eastAsia="zh-CN"` and no kana: the Simplified Chinese list.
    let s = spans(&lib, &Paragraph::plain(HAN, style));
    assert_eq!(family_of(&s, HAN), "PingFang SC");
    // Hangul in the paragraph: Korean.
    let s = spans(&lib, &Paragraph::plain(format!("한국 {HAN}"), noto(11.0)));
    assert_eq!(family_of(&s, HAN), "Apple SD Gothic Neo");
    assert_eq!(family_of(&s, "한국"), "Apple SD Gothic Neo");
    // Nothing to tell: Japanese first.
    let s = spans(&lib, &Paragraph::plain(HAN, noto(11.0)));
    assert_eq!(family_of(&s, HAN), "Hiragino Sans");
}

#[test]
fn a_face_whose_licence_restricts_embedding_is_skipped() {
    let lib = with_faces(&[
        ("Hiragino Sans", "漢字", 0x0002),
        ("Yu Gothic", "漢字", 0x0008),
    ]);
    let s = spans(&lib, &Paragraph::plain(HAN, noto(11.0)));
    assert_eq!(family_of(&s, HAN), "Yu Gothic");
    assert!(!lib.embeddable(FaceId(lib.len() as u32 - 2)));
    assert!(lib.embeddable(FaceId(lib.len() as u32 - 1)));
    // Asked for by name, the restricted face is not used either.
    let s = spans(
        &lib,
        &Paragraph::plain(HAN, RunStyle::new("Hiragino Sans", 11.0)),
    );
    assert_eq!(family_of(&s, HAN), "Yu Gothic");
}

#[test]
fn unlisted_or_absent_faces_change_nothing() {
    let para = Paragraph::plain(format!("Báo cáo {HAN}{KANA}"), noto(11.0));
    let before = layout_paragraph(&lib(), &para, 400.0).unwrap();
    // A face of a family no list names, and a listed face of another script.
    let lib = with_faces(&[
        ("Some Installed Font", "漢字かな", 0),
        ("Thonburi", "ไทย", 0),
    ]);
    let after = layout_paragraph(&lib, &para, 400.0).unwrap();
    assert_eq!(before, after);
    let s = spans(&lib, &para);
    assert!(
        s.iter()
            .any(|(t, _, ids)| t.contains(HAN) && ids.contains(&0)),
        "{s:?}"
    );
}

#[test]
fn thai_takes_its_list() {
    let lib = with_faces(&[("Thonburi", "สวัสดี", 0)]);
    let s = spans(&lib, &Paragraph::plain("Xin chào สวัสดี", noto(11.0)));
    assert_eq!(family_of(&s, "สวัสดี"), "Thonburi");
}
