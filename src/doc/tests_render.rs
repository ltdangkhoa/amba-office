//! BIN41: cell padding and header stories reach the twin and the page.

use super::fib::Fib;
use super::test_render::{padded_doc, FIRST_LEFT, FOOTER, PADDING};
use super::test_writer::{streams, write};
use super::*;
use crate::display::{GlyphRun, Item};

fn part(docx: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(docx)).unwrap();
    let mut s = String::new();
    std::io::Read::read_to_string(&mut z.by_name(name).unwrap(), &mut s).unwrap();
    s
}

/// The glyph runs of the first page of a docx, and the page height.
fn page_runs(docx: &[u8]) -> (Vec<GlyphRun>, f32) {
    let fonts = crate::text::FontLibrary::bundled();
    let laid = crate::docx_layout::layout_docx(docx, &fonts, &Default::default()).unwrap();
    let list = &laid.pages[0].list;
    let runs = list
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Glyphs(g) => Some(g.clone()),
            _ => None,
        })
        .collect();
    (runs, list.height)
}

fn y_of(runs: &[GlyphRun], text: &str) -> f32 {
    runs.iter()
        .find(|r| r.text.starts_with(text))
        .unwrap_or_else(|| panic!("no run {text}"))
        .y
}

#[test]
fn cell_padding_reaches_the_twin() {
    let doc = part(
        &convert(&write(&padded_doc())).unwrap().docx,
        "word/document.xml",
    );
    let table = format!(
        "<w:tblCellMar><w:top w:w=\"{PADDING}\" w:type=\"dxa\"/><w:left w:w=\"0\" w:type=\"dxa\"/>\
         <w:bottom w:w=\"{PADDING}\" w:type=\"dxa\"/><w:right w:w=\"0\" w:type=\"dxa\"/></w:tblCellMar>"
    );
    assert!(doc.contains(&table), "{doc}");
    let cell = format!("<w:tcMar><w:left w:w=\"{FIRST_LEFT}\" w:type=\"dxa\"/></w:tcMar>");
    assert_eq!(doc.matches(&cell).count(), 2, "{doc}");
    // The indent reaches the text of the first cell, past its own left padding.
    assert!(
        doc.contains(&format!("<w:tblInd w:w=\"{FIRST_LEFT}\"")),
        "{doc}"
    );
}

#[test]
fn padded_rows_are_taller_on_the_page() {
    let padded = convert(&write(&padded_doc())).unwrap().docx;
    let (runs, _) = page_runs(&padded);
    let pitch = y_of(&runs, "Row two") - y_of(&runs, "Row one");
    let mut plain = padded_doc();
    for p in &mut plain.paras {
        // Drop both padding sprms (0xD634 and 0xD632, 9 bytes each) from the row ends.
        if p.end == 0x07 && p.runs.is_empty() {
            let n = p.papx.len();
            p.papx.truncate(n - 18);
        }
    }
    let (runs, _) = page_runs(&convert(&write(&plain)).unwrap().docx);
    let plain_pitch = y_of(&runs, "Row two") - y_of(&runs, "Row one");
    let extra = 2.0 * PADDING as f32 / 20.0;
    assert!(
        (pitch - plain_pitch - extra).abs() < 1.0,
        "row pitch {pitch} against {plain_pitch} without padding"
    );
}

#[test]
fn the_hidden_closing_mark_of_a_header_story_is_dropped() {
    let (wd, table) = streams(&padded_doc());
    let fib = Fib::parse(&wd).unwrap();
    let m = model::read(&fib, &wd, &table, &[]).unwrap();
    let footer: Vec<String> = m.headers[9].iter().map(story::text_of).collect();
    assert_eq!(footer, [FOOTER]);
    let c = convert(&write(&padded_doc())).unwrap();
    let ftr = (1..=6)
        .map(|i| format!("word/footer{i}.xml"))
        .find_map(|n| {
            let mut z = zip::ZipArchive::new(std::io::Cursor::new(&c.docx)).ok()?;
            let mut s = String::new();
            std::io::Read::read_to_string(&mut z.by_name(&n).ok()?, &mut s).ok()?;
            s.contains(FOOTER).then_some(s)
        })
        .expect("the footer part");
    assert_eq!(
        ftr.matches("<w:p>").count() + ftr.matches("<w:p/>").count(),
        1,
        "{ftr}"
    );
}

#[test]
fn the_footer_line_sits_at_the_footer_distance() {
    let (runs, height) = page_runs(&convert(&write(&padded_doc())).unwrap().docx);
    // The sample's section puts the footer 720 twips (36 pt) above the bottom edge; the one
    // line ends there, so its baseline is within a line of it.
    let bottom = height - 36.0;
    let y = y_of(&runs, FOOTER);
    assert!(
        y > bottom - 12.0 && y <= bottom,
        "footer baseline {y}, bottom {bottom}"
    );
}

#[test]
fn a_list_override_that_redefines_a_level_reaches_the_numbering() {
    let c = convert(&write(&super::test_render::legacy_bullet_doc())).unwrap();
    let numbering = part(&c.docx, "word/numbering.xml");
    let num = &numbering[numbering.find("<w:num w:numId=\"1\">").unwrap()..];
    let num = &num[..num.find("</w:num>").unwrap()];
    assert!(
        num.contains(
            "<w:lvlOverride w:ilvl=\"0\"><w:lvl w:ilvl=\"0\"><w:start w:val=\"1\"/>\
             <w:numFmt w:val=\"bullet\"/><w:lvlText w:val=\"•\"/>"
        ),
        "{num}"
    );
    assert!(
        num.contains("<w:ind w:left=\"720\" w:hanging=\"360\"/>"),
        "{num}"
    );
    assert!(num.contains("w:ascii=\"Symbol\""), "{num}");
    // The second list keeps its plain definition.
    let other = &numbering[numbering.find("<w:num w:numId=\"2\">").unwrap()..];
    assert!(other.starts_with("<w:num w:numId=\"2\"><w:abstractNumId w:val=\"1\"/></w:num>"));
}
