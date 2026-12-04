//! PDF output of scripts no bundled face covers (TASK-871): a fallback face inside a font
//! collection is subset and embedded on its own with a ToUnicode map that copies back the
//! source, the export's East Asian language picks the Han faces, characters no face covers
//! are reported by script, and (ignored, this machine's fonts) a Markdown page of Japanese,
//! Chinese and Korean shows no `.notdef` glyph.
//!
//! `cargo test -p amba-office cjk_markdown_on_this_machine -- --ignored --nocapture`

use super::pdf::{extract, load, page_ids};
use super::*;
use crate::display::pdf::audit::audit;
use crate::display::pdf::{collect_missing_scripts, render_pdf, PdfOptions};
use crate::markdown::{markdown_pdf, MarkdownOptions};
use crate::text::tests::synth_font::{collection, font};
use crate::text::{layout_paragraph, Paragraph, RunStyle};

fn page_of(lib: &FontLibrary, text: &str, style: RunStyle) -> DisplayList {
    let laid = layout_paragraph(lib, &Paragraph::plain(text, style), 400.0).unwrap();
    let mut b = DisplayListBuilder::new(440.0, laid.height + 40.0);
    b.paragraph(&laid, 20.0, 20.0);
    b.finish()
}

#[test]
fn a_fallback_face_in_a_collection_is_embedded_on_its_own_and_copies_back() {
    let mut lib = lib();
    let ttc = collection(&[
        font("Test Latin", "AB", 0),
        font("Noto Sans CJK SC", "汉字你好", 0),
    ]);
    assert_eq!(lib.add_test_system_font(ttc).len(), 2);
    let mut style = RunStyle::new("Noto Sans", 12.0);
    style.east_asian_lang = Some("zh-CN".into());
    let text = "AMBA 你好汉字";
    let page = page_of(&lib, text, style);
    let bytes = render_pdf(&[&page], &lib, &PdfOptions::default()).unwrap();
    let pages = audit(&bytes).unwrap();
    let cjk = pages[0]
        .fonts
        .iter()
        .find(|f| f.base_font.ends_with("+NotoSansCJKSC-Regular"))
        .unwrap_or_else(|| panic!("{:?}", pages[0].fonts));
    assert_eq!(cjk.subtype, "CIDFontType2");
    assert!(
        pages[0].notdef.is_empty(),
        "no .notdef: {:?}",
        pages[0].notdef
    );
    // The program is the collection's second face alone: a standalone TrueType subset.
    let doc = load(&bytes);
    let p = page_ids(&doc)[0];
    let program = doc
        .objects
        .values()
        .filter_map(|o| o.as_stream().ok())
        .filter(|s| s.dict.get(b"Length1").is_ok())
        .map(|s| s.decompressed_content().unwrap())
        .find(|d| {
            rustybuzz::ttf_parser::Face::parse(d, 0)
                .ok()
                .is_some_and(|f| f.glyph_index('你').is_some())
        })
        .expect("the CJK face's program");
    assert!(!program.starts_with(b"ttcf"));
    let parsed = rustybuzz::ttf_parser::Face::parse(&program, 0).unwrap();
    assert!(
        parsed.number_of_glyphs() <= 6,
        "a subset: {}",
        parsed.number_of_glyphs()
    );
    assert_eq!(
        extract(&doc, p, true).replace(' ', ""),
        text.replace(' ', "")
    );
}

#[test]
fn the_documents_east_asian_language_picks_the_han_faces() {
    let mut lib = lib();
    lib.add_test_system_font(font("Hiragino Sans", "漢字かな", 0));
    lib.add_test_system_font(font("PingFang SC", "漢字", 0));
    let fonts_of = |options: &MarkdownOptions, source: &str| -> Vec<String> {
        let bytes = markdown_pdf(source, &lib, options).unwrap();
        let pages = audit(&bytes).unwrap();
        assert!(pages[0].notdef.is_empty(), "{:?}", pages[0].notdef);
        pages[0].fonts.iter().map(|f| f.base_font.clone()).collect()
    };
    let zh = MarkdownOptions::default().with_east_asian_lang("zh-CN");
    let used = fonts_of(&zh, "漢字\n");
    assert!(used.iter().any(|f| f.contains("PingFangSC")), "{used:?}");
    // Kana in the paragraph: Japanese whatever the document says.
    let used = fonts_of(&zh, "漢字かな\n");
    assert!(used.iter().any(|f| f.contains("HiraginoSans")), "{used:?}");
    assert!(!used.iter().any(|f| f.contains("PingFangSC")), "{used:?}");
    // No language: Japanese first.
    let used = fonts_of(&MarkdownOptions::default(), "漢字\n");
    assert!(used.iter().any(|f| f.contains("HiraginoSans")), "{used:?}");
}

#[test]
fn characters_no_face_covers_are_reported_by_script() {
    let lib = lib();
    let page = page_of(
        &lib,
        "Xin chào 漢字 かな 한국 مرحبا",
        RunStyle::new("Noto Sans", 12.0),
    );
    let (bytes, missing) =
        collect_missing_scripts(|| render_pdf(&[&page], &lib, &PdfOptions::default()).unwrap());
    assert_eq!(missing, ["arabic", "cjk", "japanese", "korean"]);
    // Copy keeps the text even where the page shows boxes.
    let doc = load(&bytes);
    let p = page_ids(&doc)[0];
    assert!(extract(&doc, p, true).contains("漢字"));
    let pages = audit(&bytes).unwrap();
    assert!(
        pages[0].notdef.iter().any(|t| t.contains('漢')),
        "{:?}",
        pages[0].notdef
    );
    // Nothing missing: nothing reported.
    let page = page_of(&lib, "Xin chào", RunStyle::new("Noto Sans", 12.0));
    let (_, missing) =
        collect_missing_scripts(|| render_pdf(&[&page], &lib, &PdfOptions::default()).unwrap());
    assert!(missing.is_empty());
}

/// This machine's installed fonts: every CJK glyph of a Markdown page is a real glyph, from
/// an embedded CJK face, and the text copies back. Ignored: depends on the fonts installed.
#[test]
#[ignore]
fn cjk_markdown_on_this_machine() {
    let mut lib = FontLibrary::bundled();
    lib.load_system_fonts();
    let lines = [
        "日本語のテキスト：ひらがな、カタカナ、漢字。",
        "简体中文：你好，世界。",
        "한국어 텍스트: 안녕하세요.",
    ];
    let source = format!("# CJK\n\n{}\n", lines.join("\n\n"));
    let options = MarkdownOptions::default();
    let (bytes, missing) =
        collect_missing_scripts(|| markdown_pdf(&source, &lib, &options).unwrap());
    if let Ok(out) = std::env::var("AMBA_CJK_PDF_OUT") {
        std::fs::write(out, &bytes).unwrap();
    }
    let pages = audit(&bytes).unwrap();
    let used: Vec<&str> = pages[0]
        .fonts
        .iter()
        .map(|f| f.base_font.as_str())
        .collect();
    eprintln!(
        "fonts on page 1: {used:?}\nshown codes: {}, .notdef: {:?}\nmissing scripts: {missing:?}",
        pages[0].shown, pages[0].notdef
    );
    assert!(
        pages[0].notdef.is_empty(),
        ".notdef for {:?}",
        pages[0].notdef
    );
    assert!(missing.is_empty(), "{missing:?}");
    let doc = load(&bytes);
    let text = extract(&doc, page_ids(&doc)[0], true).replace(' ', "");
    for l in lines {
        assert!(text.contains(&l.replace(' ', "")), "{l:?} not in {text:?}");
    }
}
