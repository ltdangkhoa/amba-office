use std::collections::BTreeMap;

use super::test_writer::{png, sample, sample_with_metafile};
use super::*;
use crate::pptx_layout::{layout_pptx, SlideOptions};
use crate::text::FontLibrary;

fn parts(pptx: &[u8]) -> BTreeMap<String, Vec<u8>> {
    crate::verifier::package::read_all(pptx).unwrap()
}

fn part(p: &BTreeMap<String, Vec<u8>>, name: &str) -> String {
    String::from_utf8(p.get(name).unwrap_or_else(|| panic!("no {name}")).clone()).unwrap()
}

#[test]
fn the_sample_converts_to_three_slides_with_text_styles_and_notes() {
    let c = convert(&sample(false)).unwrap();
    assert_eq!(c.report.slides, 3);
    assert_eq!(
        (
            c.report.metafile_placeholders,
            c.report.missing_pictures,
            c.report.tables_as_groups
        ),
        (0, 0, 0)
    );
    assert!(c.report.skipped.is_empty(), "{:?}", c.report.skipped);
    let p = parts(&c.pptx);
    let pres = part(&p, "ppt/presentation.xml");
    assert!(
        pres.contains("<p:sldSz cx=\"9144000\" cy=\"6858000\"/>"),
        "{pres}"
    );
    let s1 = part(&p, "ppt/slides/slide1.xml");
    // The title comes from the outline text of SlideListWithText.
    assert!(
        s1.contains("<p:ph type=\"title\" idx=\"0\"/>") && s1.contains("Báo cáo quý"),
        "{s1}"
    );
    // Master title style: 44 pt bold in the scheme's title colour.
    assert!(
        s1.contains("sz=\"4400\" b=\"1\"") && s1.contains("993300"),
        "{s1}"
    );
    // Body: a bold run, bullets from the master, the third paragraph at level 2.
    assert!(
        s1.contains("b=\"1\"") && s1.contains("<a:t>Doanh thu</a:t>"),
        "{s1}"
    );
    assert!(
        s1.contains("<a:buChar char=\"•\"/>") && s1.contains("<a:pPr lvl=\"1\""),
        "{s1}"
    );
    assert!(
        s1.contains("<a:buChar char=\"–\"/>") && s1.contains("sz=\"2800\""),
        "{s1}"
    );
    assert!(s1.contains("<a:latin typeface=\"Arial\"/>"), "{s1}");
    let n1 = part(&p, "ppt/notesSlides/notesSlide1.xml");
    assert!(
        n1.contains("Ghi chú slide một") && n1.contains("type=\"body\""),
        "{n1}"
    );
    let master = part(&p, "ppt/slideMasters/slideMaster1.xml");
    assert!(
        master.contains("<p:titleStyle><a:lvl1pPr><a:buNone/><a:defRPr sz=\"4400\" b=\"1\">"),
        "{master}"
    );
    assert!(
        master.contains("<p:bg><p:bgPr><a:solidFill><a:srgbClr val=\"FFFFFF\"/>"),
        "{master}"
    );
    assert!(part(&p, "ppt/theme/theme1.xml").contains("<a:accent2><a:srgbClr val=\"3366CC\"/>"));
}

#[test]
fn shapes_pictures_links_and_tables_convert() {
    let c = convert(&sample(false)).unwrap();
    let p = parts(&c.pptx);
    let s2 = part(&p, "ppt/slides/slide2.xml");
    assert!(
        s2.contains("<a:solidFill><a:srgbClr val=\"3366CC\"/></a:solidFill>"),
        "{s2}"
    );
    assert!(
        s2.contains("<a:t>Blue box!</a:t>") && s2.contains("sz=\"2000\""),
        "{s2}"
    );
    assert!(s2.contains("<p:pic>") && s2.contains("r:embed="), "{s2}");
    assert_eq!(p.get("ppt/media/image1.png"), Some(&png()));
    assert!(s2.contains("<a:hlinkClick r:id="), "{s2}");
    // The link covers "Trang chủ" only.
    assert!(
        s2.contains("<a:t>Trang chủ</a:t>") && s2.contains("<a:t> ở đây</a:t>"),
        "{s2}"
    );
    let r2 = part(&p, "ppt/slides/_rels/slide2.xml.rels");
    assert!(
        r2.contains("Target=\"https://example.com/\" TargetMode=\"External\""),
        "{r2}"
    );
    assert!(
        r2.contains("../media/image1.png") && r2.contains("notesSlide2.xml"),
        "{r2}"
    );
    let s3 = part(&p, "ppt/slides/slide3.xml");
    assert!(
        s3.contains("<a:tbl>")
            && s3.matches("<a:gridCol").count() == 2
            && s3.matches("<a:tr ").count() == 2,
        "{s3}"
    );
    assert!(
        s3.contains("<a:t>Táo</a:t>") && s3.contains("<a:lnB"),
        "{s3}"
    );
    assert!(
        s3.contains("prst=\"ellipse\"") && s3.contains("<a:hlinkClick"),
        "{s3}"
    );
}

#[test]
fn the_converted_deck_opens_and_lays_out() {
    let c = convert(&sample(false)).unwrap();
    crate::pptx::Deck::open(c.pptx.clone()).unwrap();
    let deck = layout_pptx(&c.pptx, &FontLibrary::bundled(), &SlideOptions::default()).unwrap();
    assert_eq!(deck.slides.len(), 3);
    assert_eq!(deck.slides[0].title, "Báo cáo quý");
    assert_eq!(deck.slides[1].notes, "Ghi chú slide hai");
    assert!(deck.slides[0]
        .texts
        .iter()
        .any(|t| t.text.contains("Chi tiết")));
    assert!(deck.fallbacks.is_empty(), "{:?}", deck.fallbacks);
}

#[test]
fn an_incremental_save_reads_as_its_newest_edit() {
    let c = convert(&sample(true)).unwrap();
    let s2 = part(&parts(&c.pptx), "ppt/slides/slide2.xml");
    assert!(
        s2.contains("New box!!") && !s2.contains("Blue box!"),
        "{s2}"
    );
}

#[test]
fn refusals_have_stable_codes() {
    assert_eq!(
        convert(b"not a compound file").err().map(|e| e.code()),
        Some("ppt_not_ppt97")
    );
    let no_stream = crate::cfb::Writer::new()
        .stream("Workbook", vec![0; 64])
        .finish()
        .unwrap();
    assert_eq!(convert(&no_stream).err(), Some(PptError::NotPpt));
    // PowerPoint 4 and 95: a PP40 stream, or a Current User of a size and that many bytes.
    let pp40 = crate::cfb::Writer::new()
        .stream("PP40", vec![0; 64])
        .finish()
        .unwrap();
    assert_eq!(convert(&pp40).err().map(|e| e.code()), Some("ppt_pp95"));
    let mut cu = 8u32.to_le_bytes().to_vec();
    cu.extend(b"Nguyen A");
    let pp95 = crate::cfb::Writer::new()
        .stream("Current User", cu)
        .stream("PowerPoint Document", vec![0; 64])
        .finish()
        .unwrap();
    assert_eq!(convert(&pp95).err(), Some(PptError::Old));
    // A compound file whose header is damaged is corrupt, not another format.
    let mut broken = sample(false);
    broken[0x30..0x34].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
    assert_eq!(
        convert(&broken).err().map(|e| e.code()),
        Some("ppt_corrupt")
    );
    // An encrypted Current User token.
    let bytes = sample(false);
    let file = crate::cfb::Compound::open(&bytes, &crate::cfb::Limits::default()).unwrap();
    let mut user = file.stream("Current User").unwrap();
    user[12..16].copy_from_slice(&0xF3D1_C4DFu32.to_le_bytes());
    let enc = crate::cfb::Writer::new()
        .stream("Current User", user)
        .stream(
            "PowerPoint Document",
            file.stream("PowerPoint Document").unwrap(),
        )
        .finish()
        .unwrap();
    assert_eq!(convert(&enc).err().map(|e| e.code()), Some("ppt_encrypted"));
}

#[test]
fn a_lost_current_user_falls_back_to_the_last_edit_and_cycles_end() {
    let bytes = sample(false);
    let file = crate::cfb::Compound::open(&bytes, &crate::cfb::Limits::default()).unwrap();
    let doc = file.stream("PowerPoint Document").unwrap();
    let pics = file.stream("Pictures").unwrap();
    assert_eq!(
        convert::convert(&doc, &[], Some(&pics))
            .unwrap()
            .report
            .slides,
        3
    );
    // A user edit whose offsetLastEdit points at itself.
    let edit = doc.len() - 36;
    let mut cyc = doc.clone();
    cyc[edit + 16..edit + 20].copy_from_slice(&(edit as u32).to_le_bytes());
    assert_eq!(convert::convert(&cyc, &[], None).unwrap().report.slides, 3);
}

#[test]
fn ten_thousand_mutated_streams_never_panic() {
    let bytes = sample(true);
    let file = crate::cfb::Compound::open(&bytes, &crate::cfb::Limits::default()).unwrap();
    let doc = file.stream("PowerPoint Document").unwrap();
    let user = file.stream("Current User").unwrap();
    let pics = file.stream("Pictures").unwrap();
    let mut state = 0x9E37_79B9u32;
    let (mut ok, mut err) = (0, 0);
    for i in 0..10_000 {
        let mut d = doc.clone();
        for _ in 0..1 + i % 6 {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let at = state as usize % d.len();
            d[at] = (state >> 11) as u8;
        }
        if i % 97 == 0 {
            d.truncate(state as usize % d.len());
        }
        match convert::convert(&d, &user, Some(&pics)) {
            Ok(_) => ok += 1,
            Err(_) => err += 1,
        }
    }
    assert_eq!(ok + err, 10_000);
    assert!(ok > 0 && err > 0, "ok {ok}, err {err}");
}

/// Writes the synthetic files and our conversions for the x2t cross-check
/// (`PPT_SAMPLE_DIR=... cargo test -p amba-office ppt::tests::write_samples -- --ignored`).
#[test]
#[ignore]
fn write_samples() {
    let dir = std::path::PathBuf::from(std::env::var("PPT_SAMPLE_DIR").expect("PPT_SAMPLE_DIR"));
    for (name, inc) in [("full", false), ("incremental", true)] {
        let bytes = sample(inc);
        std::fs::write(dir.join(format!("{name}.ppt")), &bytes).unwrap();
        std::fs::write(
            dir.join(format!("{name}.ours.pptx")),
            convert(&bytes).unwrap().pptx,
        )
        .unwrap();
    }
}

/// Whether a slide's display list fills something with `rgb` (a chart's red bar).
fn fills(list: &crate::display::DisplayList, rgb: (u8, u8, u8)) -> bool {
    list.items.iter().any(|i| {
        matches!(i, crate::display::Item::FillPath { color, .. }
            if *color == crate::color::Rgba::rgb(rgb.0, rgb.1, rgb.2))
    })
}

#[test]
fn an_emf_picture_is_kept_and_drawn_on_the_slide() {
    let emf = crate::metafile::writer::chart_emf();
    let c = convert(&sample_with_metafile(true, &emf)).unwrap();
    assert_eq!(c.report.metafile_placeholders, 0);
    let p = parts(&c.pptx);
    assert_eq!(p.get("ppt/media/image1.emf"), Some(&emf));
    assert!(
        part(&p, "[Content_Types].xml").contains("Extension=\"emf\" ContentType=\"image/x-emf\"")
    );
    let deck = layout_pptx(&c.pptx, &FontLibrary::bundled(), &SlideOptions::default()).unwrap();
    assert!(
        deck.slides.iter().any(|s| fills(&s.list, (0xFF, 0, 0))),
        "the red bar of the chart is drawn"
    );
}

#[test]
fn a_metafile_that_cannot_be_drawn_is_a_labelled_box_that_says_why() {
    let c = convert(&sample_with_metafile(false, &[1, 2, 3, 4])).unwrap();
    assert_eq!(c.report.metafile_placeholders, 1);
    let p = parts(&c.pptx);
    let slides: String = p
        .iter()
        .filter(|(n, _)| n.starts_with("ppt/slides/slide"))
        .map(|(_, v)| String::from_utf8_lossy(v).into_owned())
        .collect();
    assert!(slides.contains("WMF picture (not a metafile)"), "{slides}");
    assert!(!p.keys().any(|n| n.ends_with(".wmf")));
}

/// A picture over the bound is a box that says so, never left out without a word.
#[test]
fn a_picture_over_the_bound_is_a_labelled_box() {
    let mut emf = crate::metafile::writer::chart_emf();
    emf.resize(5_000_000, 0);
    let package = convert(&sample_with_metafile(true, &emf)).unwrap().pptx;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(package)).unwrap();
    let mut boxes = 0;
    for i in 0..zip.len() {
        let mut part = zip.by_index(i).unwrap();
        let name = part.name().unwrap().to_string();
        assert!(!name.ends_with(".emf"), "{name}");
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut part, &mut bytes).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        boxes += text
            .matches("the pictures of this file are too large")
            .count();
    }
    assert!(boxes >= 1);
}
