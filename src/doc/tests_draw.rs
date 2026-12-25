//! Pictures, floating shapes and text boxes (BIN8).

use super::test_draw::{jpeg, pictures_doc, png};
use super::test_writer::{cat, s8, sample, sprm, write, Pieces};
use super::*;
use crate::display::Item;

fn part(docx: &[u8], name: &str) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(docx)).unwrap();
    let mut v = Vec::new();
    std::io::Read::read_to_end(&mut z.by_name(name).unwrap(), &mut v).unwrap();
    v
}

fn text_of(docx: &[u8], name: &str) -> String {
    String::from_utf8(part(docx, name)).unwrap()
}

#[test]
fn pictures_shapes_and_text_boxes_become_drawings() {
    let c = convert(&write(&pictures_doc())).unwrap();
    assert!(c.report.left.is_empty(), "{:?}", c.report.left);
    assert_eq!(c.report.metafile_placeholders, 1);
    let xml = text_of(&c.docx, "word/document.xml");
    // The inline PNG: 1440 x 720 twips, alt text, left crop of 12.5 %.
    assert!(xml.contains("<wp:inline"), "{xml}");
    assert!(xml.contains("<wp:extent cx=\"914400\" cy=\"457200\"/>"));
    assert!(xml.contains("descr=\"Biểu đồ doanh thu\""));
    assert!(xml.contains("<a:srcRect l=\"12500\" t=\"0\" r=\"0\" b=\"0\"/>"));
    // The floating JPEG: from the margin and the paragraph, square wrap, in front.
    assert_eq!(xml.matches("<wp:anchor").count(), 3);
    assert!(xml.contains("<wp:positionH relativeFrom=\"margin\"><wp:posOffset>0</wp:posOffset>"));
    assert!(
        xml.contains("<wp:positionV relativeFrom=\"paragraph\"><wp:posOffset>63500</wp:posOffset>")
    );
    assert!(xml.contains("<wp:wrapSquare wrapText=\"bothSides\"/>"));
    assert!(xml.contains("behindDoc=\"0\""));
    // The text box: from the page, no wrap, behind the text, with its two paragraphs.
    assert!(
        xml.contains("<wp:positionH relativeFrom=\"page\"><wp:posOffset>1905000</wp:posOffset>")
    );
    assert!(xml.contains("<wp:wrapNone/>") && xml.contains("behindDoc=\"1\""));
    assert!(xml.contains("txBox=\"1\""));
    assert!(xml.contains("<w:t xml:space=\"preserve\">Hộp văn bản</w:t>"));
    assert!(xml.contains("<w:t xml:space=\"preserve\">dòng hai</w:t>"));
    // The WMF: top and bottom wrap, a labelled box.
    assert!(xml.contains("<wp:wrapTopAndBottom/>"));
    assert!(xml.contains("WMF picture"));
    // Media: the PNG and the JPEG, with relationships and content types.
    // Floating pictures are read first, inline ones when the writer reaches them.
    assert_eq!(part(&c.docx, "word/media/image1.jpeg"), jpeg());
    assert_eq!(part(&c.docx, "word/media/image2.png"), png());
    let rels = text_of(&c.docx, "word/_rels/document.xml.rels");
    assert!(rels.contains("Id=\"rIdP1\"") && rels.contains("Target=\"media/image1.jpeg\""));
    let types = text_of(&c.docx, "[Content_Types].xml");
    assert!(types.contains("Extension=\"png\"") && types.contains("Extension=\"jpeg\""));
}

#[test]
fn drawings_show_on_the_page_at_their_place_and_size() {
    let c = convert(&write(&pictures_doc())).unwrap();
    let fonts = crate::text::FontLibrary::bundled();
    let laid = crate::docx_layout::layout_docx(&c.docx, &fonts, &Default::default()).unwrap();
    let dests: Vec<_> = laid.pages[0]
        .list
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Image { dest, .. } => Some(*dest),
            _ => None,
        })
        .collect();
    // The inline PNG is 72 x 36 pt; the floating JPEG 144 x 72 pt at the margin.
    assert!(
        dests
            .iter()
            .any(|d| (d.w - 72.0).abs() < 0.1 && (d.h - 36.0).abs() < 0.1),
        "{dests:?}"
    );
    assert!(
        dests
            .iter()
            .any(|d| (d.w - 144.0).abs() < 0.1 && (d.h - 72.0).abs() < 0.1),
        "{dests:?}"
    );
}

#[test]
fn a_file_without_art_has_none() {
    let c = convert(&sample(Pieces::Unicode)).unwrap();
    assert!(c.report.left.is_empty());
    let xml = text_of(&c.docx, "word/document.xml");
    assert!(!xml.contains("w:drawing"));
}

#[test]
fn a_broken_picture_location_is_skipped_and_reported() {
    let mut doc = pictures_doc();
    // Point the inline picture past the end of the Data stream.
    let pic = cat(&[s8(0x0855, 1), sprm(0x6A03, &0x00FF_0000u32.to_le_bytes())]);
    doc.paras[1].runs[0].chpx = pic;
    let c = convert(&write(&doc)).unwrap();
    assert!(!text_of(&c.docx, "word/document.xml").contains("<wp:inline"));
    assert!(c
        .report
        .left
        .iter()
        .any(|l| l.contains("unreadable pictures")));
}

#[test]
fn hostile_art_never_panics() {
    let doc = pictures_doc();
    let bytes = write(&doc);
    let file = crate::cfb::Compound::open(&bytes, &crate::cfb::Limits::default()).unwrap();
    let wd = file.stream("WordDocument").unwrap();
    let table = file.stream("1Table").unwrap();
    let data = file.stream("Data").unwrap();
    let mut seed = 0x9E37_79B9u32;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    let mut ok = 0;
    for _ in 0..1500 {
        let (mut w, mut t, mut d) = (wd.clone(), table.clone(), data.clone());
        for _ in 0..8 {
            let r = next() as usize;
            match r % 3 {
                0 => {
                    let i = (r >> 4) % t.len();
                    t[i] = (r >> 12) as u8;
                }
                1 => {
                    let i = (r >> 4) % d.len();
                    d[i] = (r >> 12) as u8;
                }
                _ => {
                    let i = (r >> 4) % w.len();
                    w[i] = (r >> 12) as u8;
                }
            }
        }
        ok += convert_with_data(&w, &t, &d, None).is_ok() as usize;
    }
    assert!(ok > 0);
}

#[test]
fn an_inline_wmf_is_kept_as_a_picture_and_drawn_on_the_page() {
    use crate::docx_layout::{layout_docx, LayoutOptions};
    let wmf = crate::metafile::writer::logo_wmf();
    let c = convert(&write(&super::test_draw::metafile_doc(&wmf))).unwrap();
    assert_eq!(c.report.metafile_placeholders, 0);
    assert_eq!(part(&c.docx, "word/media/image1.wmf"), wmf);
    let types = String::from_utf8(part(&c.docx, "[Content_Types].xml")).unwrap();
    assert!(types.contains("Extension=\"wmf\""), "{types}");
    let fonts = crate::text::FontLibrary::bundled();
    let doc = layout_docx(&c.docx, &fonts, &LayoutOptions::default()).unwrap();
    let orange = crate::color::Rgba::rgb(0xFF, 0x80, 0);
    let drawn = doc.lists().iter().any(|l| {
        l.items
            .iter()
            .any(|i| matches!(i, Item::FillPath { color, .. } if *color == orange))
    });
    assert!(drawn, "the logo's orange panel is on the page");
}

#[test]
fn an_inline_picture_whose_pib_counts_in_the_document_store_keeps_its_own_blip() {
    use super::test_draw::Img;
    use super::test_writer::{para, run, sample_doc};
    let mut doc = sample_doc(Pieces::Unicode);
    let loc = doc.extra.art.inline(Img::Png, &png(), (1440, 720), "", 0);
    // Word numbers `pib` in the document's drawing store (here the 3rd picture), while the
    // inline container holds only this picture's BSE.
    let data = &mut doc.extra.art.data;
    let at = loc as usize
        + data[loc as usize..]
            .windows(6)
            .position(|w| w == [0x04, 0x41, 1, 0, 0, 0])
            .unwrap();
    data[at + 2] = 3;
    let pic = cat(&[s8(0x0855, 1), sprm(0x6A03, &loc.to_le_bytes())]);
    doc.paras
        .insert(1, para(0, vec![], vec![run("\u{1}", pic)], 0x0D));
    let c = convert(&write(&doc)).unwrap();
    assert!(c.report.left.is_empty(), "{:?}", c.report.left);
    assert_eq!(part(&c.docx, "word/media/image1.png"), png());
    assert!(text_of(&c.docx, "word/document.xml").contains("<wp:inline"));
}

#[test]
fn shape_position_properties_count_from_zero() {
    use super::test_draw::What;
    // posrelh 2 (column) and posrelv 2 (paragraph) on a shape the FSPA places by the page;
    // then posrelh 1 (page) and posrelv 0 (margin).
    for ((h, v), want) in [
        ((2, 2), ("column", "paragraph")),
        ((1, 0), ("page", "margin")),
    ] {
        let mut doc = pictures_doc();
        doc.extra.art.floats[1].what = What::PlacedRect(0xFF0000, h, v);
        let xml = text_of(&convert(&write(&doc)).unwrap().docx, "word/document.xml");
        let pos = format!(
            "<wp:positionH relativeFrom=\"{}\"><wp:posOffset>1905000</wp:posOffset></wp:positionH>\
             <wp:positionV relativeFrom=\"{}\">",
            want.0, want.1
        );
        assert!(xml.contains(&pos), "{want:?}");
    }
}

#[test]
fn a_group_draws_each_member_at_its_place_in_the_group() {
    use super::test_draw::What;
    let mut doc = pictures_doc();
    // The text box float (3000, 0)-(6000, 900) twips becomes a group: the box fills the left
    // half of its space, a red rectangle the bottom-right quarter.
    let art = &mut doc.extra.art;
    art.floats[1].what = What::Group(1, [0, 0, 50, 100], 0xFF0000, [50, 50, 100, 100]);
    let c = convert(&write(&doc)).unwrap();
    let xml = text_of(&c.docx, "word/document.xml");
    assert_eq!(xml.matches("<wp:anchor").count(), 4, "{xml}");
    // 3000 twips = 1905000 EMU; half of 3000 twips = 952500 EMU, half of 900 = 285750 EMU.
    assert!(xml.contains(
        "<wp:positionH relativeFrom=\"page\"><wp:posOffset>1905000</wp:posOffset></wp:positionH>\
         <wp:positionV relativeFrom=\"page\"><wp:posOffset>0</wp:posOffset></wp:positionV>\
         <wp:extent cx=\"952500\" cy=\"571500\"/>"
    ));
    assert!(xml.contains(
        "<wp:positionH relativeFrom=\"page\"><wp:posOffset>2857500</wp:posOffset></wp:positionH>\
         <wp:positionV relativeFrom=\"page\"><wp:posOffset>285750</wp:posOffset></wp:positionV>\
         <wp:extent cx=\"952500\" cy=\"285750\"/>"
    ));
    assert!(xml.contains("<w:t xml:space=\"preserve\">Hộp văn bản</w:t>"));
    assert!(xml.contains("FF0000"));
}

#[test]
fn a_wmf_that_cannot_be_drawn_stays_a_labelled_box_with_its_reason() {
    let c = convert(&write(&super::test_draw::metafile_doc(&[1, 2, 3, 4]))).unwrap();
    assert_eq!(c.report.metafile_placeholders, 1);
    let xml = text_of(&c.docx, "word/document.xml");
    assert!(xml.contains("[WMF picture (not a metafile)]"), "{xml}");
}

/// A picture over the bound is a box that says so, never left out without a word.
#[test]
fn a_picture_over_the_bound_is_a_labelled_box() {
    let mut emf = crate::metafile::writer::chart_emf();
    emf.resize(5_000_000, 0);
    let package = convert(&write(&super::test_draw::metafile_doc(&emf)))
        .unwrap()
        .docx;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    let mut boxes = 0;
    for i in 0..zip.len() {
        let mut part = zip.by_index(i).unwrap();
        let name = part.name().unwrap().to_string();
        assert!(!name.ends_with(".wmf"), "{name}");
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut part, &mut bytes).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        boxes += text
            .matches("the pictures of this file are too large")
            .count();
    }
    assert!(boxes >= 1);
}
