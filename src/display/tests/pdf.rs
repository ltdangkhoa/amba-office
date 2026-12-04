//! PDF output: document structure (parsed back with `lopdf`), text extraction through the
//! ToUnicode maps, exact glyph positions, state operators, opacity, images, refusal of invalid
//! lists, determinism, and an ignored release bench. Synthetic content and bundled fonts only.
//!
//! `cargo test --release -p amba-office display_pdf_bench -- --ignored --nocapture`

use std::collections::BTreeMap;

use lopdf::content::Content;
use lopdf::{Document, Encoding, Object};
use unicode_normalization::UnicodeNormalization;

use super::*;
use crate::display::pdf::{render_pdf, PdfOptions};
use crate::text::{
    layout_paragraph, layout_paragraphs, Align, Paragraph, ParagraphProps, ResolvedFont, RunStyle,
};

pub(super) const VI: &str = "Người Việt ở Hà Nội ước mơ một mùa thu: ẩm ướt, ễnh ương kêu, Ặc ặc, \
    tiếng chuông ngân; những dòng chữ đầy đủ dấu như ỗ, ộ, ữ, ự, ẳ, ẵ, ặ, ề, ể, ễ, ệ, ỷ, ỹ.";

pub(super) fn pdf(pages: &[&DisplayList]) -> Vec<u8> {
    render_pdf(pages, &lib(), &PdfOptions::default()).unwrap()
}

pub(super) fn load(bytes: &[u8]) -> Document {
    Document::load_mem(bytes).expect("lopdf parses the output")
}

pub(super) fn page_ids(doc: &Document) -> Vec<lopdf::ObjectId> {
    doc.get_pages().values().copied().collect()
}

pub(super) fn content_of(doc: &Document, page: lopdf::ObjectId) -> String {
    String::from_utf8_lossy(&doc.get_page_content(page)).into_owned()
}

pub(super) fn paragraph_page(text: &str, props: ParagraphProps, width: f32) -> DisplayList {
    let para = Paragraph::plain(text, RunStyle::new("Noto Sans", 11.0)).with_props(props);
    let laid = layout_paragraph(&lib(), &para, width).unwrap();
    let mut b = DisplayListBuilder::new(width + 40.0, laid.height + 40.0);
    b.paragraph(&laid, 20.0, 20.0);
    b.finish()
}

fn run_texts(list: &DisplayList) -> String {
    list.items
        .iter()
        .filter_map(|i| {
            if let Item::Glyphs(r) = i {
                Some(r.text.as_str())
            } else {
                None
            }
        })
        .collect()
}

/// Text of a page as an extractor sees it: `Tj`/`TJ` strings decoded through each font's
/// ToUnicode map by `lopdf` (no separators added). With `actual_text`, a marked-content span
/// with `/ActualText` replaces the text shown inside it.
pub(super) fn extract(doc: &Document, page: lopdf::ObjectId, actual_text: bool) -> String {
    let encodings: BTreeMap<Vec<u8>, Encoding> = doc
        .get_page_fonts(page)
        .unwrap()
        .into_iter()
        .map(|(name, font)| (name, font.get_font_encoding(doc).unwrap()))
        .collect();
    let content = Content::decode(&doc.get_page_content(page)).unwrap();
    let mut out = String::new();
    let mut enc = None;
    let mut in_actual = 0usize;
    for op in &content.operations {
        match op.operator.as_str() {
            "Tf" => enc = encodings.get(op.operands[0].as_name().unwrap()),
            "BDC" if actual_text => {
                if let Ok(d) = op.operands[1].as_dict() {
                    if let Ok(Object::String(s, _)) = d.get(b"ActualText") {
                        let units: Vec<u16> = s[2..]
                            .chunks(2)
                            .map(|c| u16::from_be_bytes([c[0], c[1]]))
                            .collect();
                        out.push_str(&String::from_utf16(&units).unwrap());
                        in_actual += 1;
                    }
                }
            }
            "EMC" if in_actual > 0 => in_actual -= 1,
            "Tj" | "TJ" if in_actual == 0 => {
                let enc = enc.expect("a font is set");
                let items: Vec<&Object> = match &op.operands[0] {
                    Object::Array(a) => a.iter().collect(),
                    o => vec![o],
                };
                for it in items {
                    if let Object::String(bytes, _) = it {
                        out.push_str(&Document::decode_text(enc, bytes).unwrap());
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Glyph positions on the page as a viewer computes them: text matrix origin, then each
/// code's `/W` width times the font size, minus the `TJ` adjustments.
fn shown_positions(doc: &Document, page: lopdf::ObjectId) -> Vec<(f32, f32)> {
    let fonts = doc.get_page_fonts(page).unwrap();
    let widths: BTreeMap<Vec<u8>, BTreeMap<u16, f32>> = fonts
        .iter()
        .map(|(name, font)| {
            let desc = font.get(b"DescendantFonts").unwrap().as_array().unwrap()[0]
                .as_reference()
                .unwrap();
            let desc = doc.get_dictionary(desc).unwrap();
            let w = desc.get(b"W").unwrap().as_array().unwrap();
            let mut map = BTreeMap::new();
            for pair in w.chunks(2) {
                let start = pair[0].as_i64().unwrap() as u16;
                for (i, v) in pair[1].as_array().unwrap().iter().enumerate() {
                    map.insert(start + i as u16, v.as_float().unwrap());
                }
            }
            (name.clone(), map)
        })
        .collect();
    let content = Content::decode(&doc.get_page_content(page)).unwrap();
    let (mut font, mut size, mut x, mut y) = (Vec::new(), 0.0f32, 0.0f32, 0.0f32);
    let mut out = Vec::new();
    for op in &content.operations {
        match op.operator.as_str() {
            "Tf" => {
                font = op.operands[0].as_name().unwrap().to_vec();
                size = op.operands[1].as_float().unwrap();
            }
            "Tm" => {
                x = op.operands[4].as_float().unwrap();
                y = op.operands[5].as_float().unwrap();
            }
            "TJ" => {
                for it in op.operands[0].as_array().unwrap() {
                    match it {
                        Object::String(bytes, _) => {
                            for c in bytes.chunks(2) {
                                let cid = u16::from_be_bytes([c[0], c[1]]);
                                out.push((x, y));
                                x += widths[&font][&cid] * size / 1000.0;
                            }
                        }
                        n => x -= n.as_float().unwrap() * size / 1000.0,
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Every `q` has its `Q`, never more `Q` than `q` so far.
pub(super) fn balanced(content: &str) -> bool {
    let mut depth = 0i64;
    for tok in content.split_whitespace() {
        match tok {
            "q" => depth += 1,
            "Q" => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0
}

#[test]
fn structure_pages_media_boxes_fonts_and_xref() {
    let a = paragraph_page(VI, ParagraphProps::default(), 300.0);
    let mut b = DisplayListBuilder::new(595.0, 842.0);
    b.fill_rect(Rect::new(10.0, 10.0, 100.0, 50.0), Rgba::rgb(200, 30, 30));
    let b = b.finish();
    let bytes = pdf(&[&a, &b, &a]);
    assert!(bytes.starts_with(b"%PDF-1.7"));
    let doc = load(&bytes);
    let pages = page_ids(&doc);
    assert_eq!(pages.len(), 3);
    let media = |p| {
        let d = doc.get_dictionary(p).unwrap();
        d.get(b"MediaBox")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_float().unwrap())
            .collect::<Vec<f32>>()
    };
    assert_eq!(media(pages[0]), vec![0.0, 0.0, a.width, a.height]);
    assert_eq!(media(pages[1]), vec![0.0, 0.0, 595.0, 842.0]);

    // One embedded font (Noto Sans regular): Type 0 → CIDFontType2 → FontFile2 subset.
    let fonts = doc.get_page_fonts(pages[0]).unwrap();
    assert_eq!(fonts.len(), 1);
    let font = fonts.values().next().unwrap();
    assert_eq!(font.get(b"Subtype").unwrap().as_name().unwrap(), b"Type0");
    assert_eq!(
        font.get(b"Encoding").unwrap().as_name().unwrap(),
        b"Identity-H"
    );
    assert!(font.get(b"ToUnicode").is_ok());
    let base = font
        .get(b"BaseFont")
        .unwrap()
        .as_name()
        .map(|n| std::str::from_utf8(n).unwrap())
        .unwrap();
    assert!(
        base.len() > 7 && base.as_bytes()[6] == b'+' && base.ends_with("NotoSans-Regular"),
        "{base}"
    );
    let desc = doc
        .get_dictionary(
            font.get(b"DescendantFonts").unwrap().as_array().unwrap()[0]
                .as_reference()
                .unwrap(),
        )
        .unwrap();
    assert_eq!(
        desc.get(b"Subtype").unwrap().as_name().unwrap(),
        b"CIDFontType2"
    );
    let fd = doc
        .get_dictionary(desc.get(b"FontDescriptor").unwrap().as_reference().unwrap())
        .unwrap();
    let file = doc
        .get_object(fd.get(b"FontFile2").unwrap().as_reference().unwrap())
        .unwrap()
        .as_stream()
        .unwrap();
    let program = file.get_plain_content().unwrap();
    // A subset: far smaller than the 2 MB variable face, and still a parseable TrueType font.
    assert!(program.len() < 120_000, "subset is {} bytes", program.len());
    let face = ttf_parser::Face::parse(&program, 0).unwrap();
    assert!(face.number_of_glyphs() < 200);
    assert_eq!(
        file.dict.get(b"Length1").unwrap().as_i64().unwrap() as usize,
        program.len()
    );

    // The cross-reference table points at every object.
    let text = String::from_utf8_lossy(&bytes);
    let start: usize = text
        .rsplit("startxref")
        .next()
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(bytes[start..].starts_with(b"xref"));
    for (id, entry) in doc.reference_table.entries.iter() {
        if let lopdf::xref::XrefEntry::Normal { offset, generation } = entry {
            let head = format!("{id} {generation} obj");
            assert!(
                bytes[*offset as usize..].starts_with(head.as_bytes()),
                "object {id} not at its offset"
            );
        }
    }
    // lopdf 0.47 keeps the free head entry (object 0) in the table it loads.
    let in_use = doc
        .reference_table
        .entries
        .values()
        .filter(|e| matches!(e, lopdf::xref::XrefEntry::Normal { .. }))
        .count();
    assert_eq!(doc.objects.len(), in_use);
}

#[test]
fn vietnamese_paragraph_copies_out_as_its_source() {
    let list = paragraph_page(VI, ParagraphProps::default(), 220.0);
    let lines = list
        .items
        .iter()
        .filter(|i| matches!(i, Item::Glyphs(_)))
        .count();
    assert!(lines >= 4, "wraps over several lines ({lines} runs)");
    let doc = load(&pdf(&[&list]));
    let page = page_ids(&doc)[0];
    // Through the ToUnicode map alone, every run copies exactly (composed letters even where
    // a mark is its own glyph, as the dot below of `ị` in Noto Sans), so no run needs an
    // ActualText span.
    let got = extract(&doc, page, false);
    assert_eq!(got, run_texts(&list));
    assert!(!content_of(&doc, page).contains("/ActualText"));
    // The runs hold the whole source; wrapping only drops the spaces a line ends on.
    let squash = |s: &str| s.nfc().filter(|c| !c.is_whitespace()).collect::<String>();
    assert_eq!(squash(&got), squash(VI));
}

#[test]
fn a_mark_glyph_copies_as_nothing_and_its_base_as_the_composed_letter() {
    // Noto Sans draws `ị` as `i` plus a separate dot below: the `i` glyph gets a second CID
    // that copies as `ị` (plain `i` keeps its own), and the dot is drawn as an outline, so
    // no extractor sees a separate mark (or a gap before it).
    let list = paragraph_page("thị tin", ParagraphProps::default(), 300.0);
    let run = list
        .items
        .iter()
        .find_map(|i| {
            if let Item::Glyphs(r) = i {
                Some(r)
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(run.glyphs.len(), 8, "i + dot below drawn as two glyphs");
    let doc = load(&pdf(&[&list]));
    let page = page_ids(&doc)[0];
    assert_eq!(extract(&doc, page, false), "thị tin");
    let font = doc
        .get_page_fonts(page)
        .unwrap()
        .into_values()
        .next()
        .unwrap();
    let cmap = doc
        .get_object(font.get(b"ToUnicode").unwrap().as_reference().unwrap())
        .unwrap()
        .as_stream()
        .unwrap();
    let cmap = String::from_utf8(cmap.get_plain_content().unwrap()).unwrap();
    assert!(
        cmap.contains("<1ECB>") && cmap.contains("<0069>") && !cmap.contains("<0323>"),
        "{cmap}"
    );
    let content = content_of(&doc, page);
    assert!(
        content.contains("ET\nq\n") && content.contains("f\nQ\n"),
        "{content}"
    );
    // Seven glyphs are text, the mark is not.
    assert_eq!(shown_positions(&doc, page).len(), 7);
}

#[test]
fn ascii_runs_need_no_actual_text() {
    let list = paragraph_page(
        "Plain ASCII text, justified: the quick brown fox jumps over the lazy dog.",
        ParagraphProps::default(),
        200.0,
    );
    let doc = load(&pdf(&[&list]));
    let page = page_ids(&doc)[0];
    assert!(!content_of(&doc, page).contains("ActualText"));
    assert_eq!(extract(&doc, page, false), run_texts(&list));
}

#[test]
fn decomposed_source_and_stacked_marks_copy_out_in_nfc() {
    // The same words typed decomposed (NFD): the engine normalises, the copy is still NFC-equal.
    let src: String = "Tiếng Việt: Ầ ẩ Ẫ ậ Ở ợ ữ".nfd().collect();
    let list = paragraph_page(&src, ParagraphProps::default(), 400.0);
    let doc = load(&pdf(&[&list]));
    let page = page_ids(&doc)[0];
    let got = extract(&doc, page, true);
    assert_eq!(got.nfc().collect::<String>(), src.nfc().collect::<String>());
}

#[test]
fn justified_line_glyphs_sit_at_exact_positions_and_copy_out() {
    let props = ParagraphProps {
        align: Align::Justify,
        ..ParagraphProps::default()
    };
    let list = paragraph_page(VI, props, 260.0);
    let runs: Vec<&GlyphRun> = list
        .items
        .iter()
        .filter_map(|i| {
            if let Item::Glyphs(r) = i {
                Some(r)
            } else {
                None
            }
        })
        .collect();
    // Justification splits a line into one span per word.
    assert!(runs.len() > 10);
    let doc = load(&pdf(&[&list]));
    let page = page_ids(&doc)[0];
    assert_eq!(
        extract(&doc, page, true).nfc().collect::<String>(),
        run_texts(&list).nfc().collect::<String>()
    );
    let shown = shown_positions(&doc, page);
    let expected: Vec<(f32, f32)> = runs
        .iter()
        .flat_map(|r| r.glyphs.iter().map(|g| (r.x + g.x, r.y + g.y)))
        .collect();
    assert_eq!(shown.len(), expected.len());
    for (i, (s, e)) in shown.iter().zip(&expected).enumerate() {
        assert!(
            (s.0 - e.0).abs() < 0.002 && (s.1 - e.1).abs() < 0.002,
            "glyph {i}: shown {s:?}, run {e:?}"
        );
    }
}

#[test]
fn letter_spacing_is_in_the_positions() {
    let style = RunStyle {
        letter_spacing: 3.0,
        ..RunStyle::new("Noto Sans", 12.0)
    };
    let laid = layout_paragraph(&lib(), &Paragraph::plain("Giãn cách chữ", style), 400.0).unwrap();
    let mut b = DisplayListBuilder::new(450.0, 60.0);
    b.paragraph(&laid, 10.0, 10.0);
    let list = b.finish();
    let doc = load(&pdf(&[&list]));
    let page = page_ids(&doc)[0];
    let run = list
        .items
        .iter()
        .find_map(|i| {
            if let Item::Glyphs(r) = i {
                Some(r)
            } else {
                None
            }
        })
        .unwrap();
    assert!(run.letter_spacing > 0.0);
    let shown = shown_positions(&doc, page);
    for (s, g) in shown.iter().zip(&run.glyphs) {
        assert!((s.0 - (run.x + g.x)).abs() < 0.002);
    }
    assert_eq!(extract(&doc, page, true), run.text);
}

#[test]
fn synthetic_and_variable_bold_and_italic_follow_the_raster() {
    let lib = lib();
    let laid = layout_paragraphs(
        &lib,
        &[
            Paragraph::plain("Đậm thật", RunStyle::new("Noto Sans", 12.0).bold()),
            Paragraph::plain("Nghiêng", RunStyle::new("Noto Sans", 12.0).italic()),
            Paragraph::plain("Mono bold", RunStyle::new("Fira Mono", 12.0).bold()),
        ],
        400.0,
    )
    .unwrap();
    let fonts: Vec<&ResolvedFont> = laid.iter().map(|p| &p.lines[0].spans[0].font).collect();
    assert!(fonts[0].wght.is_some() && !fonts[0].synthetic_bold);
    assert!(fonts[1].synthetic_italic);
    assert!(fonts[2].synthetic_bold);
    let mut b = DisplayListBuilder::new(450.0, 120.0);
    b.paragraphs(&laid, 10.0, 10.0);
    let list = b.finish();
    let doc = load(&pdf(&[&list]));
    let page = page_ids(&doc)[0];
    let content = content_of(&doc, page);
    // Synthetic bold: fill + stroke text with the raster's 0.03 em stroke.
    assert!(content.contains("2 Tr"));
    assert!(content.contains("0.36 w"), "{content}");
    // Synthetic italic: the raster's 12° slant in the text matrix.
    assert!(content.contains(" 0.213 -1 "), "{content}");
    // Variable bold: a separate font, instanced at wght 700.
    let names: Vec<String> = doc
        .get_page_fonts(page)
        .unwrap()
        .values()
        .map(|f| {
            f.get(b"BaseFont")
                .unwrap()
                .as_name()
                .map(|n| std::str::from_utf8(n).unwrap())
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(names.len(), 3, "{names:?}");
    assert!(names.iter().any(|n| n.ends_with("-wght700")), "{names:?}");
    assert!(names.iter().any(|n| n.contains("FiraMono")), "{names:?}");
    let got = extract(&doc, page, true);
    assert_eq!(got, "Đậm thậtNghiêngMono bold");
}
