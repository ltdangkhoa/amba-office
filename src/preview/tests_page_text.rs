//! Tests of `page_text` run separation (cells of a printed row, words split by a font change)
//! and of the `####` fit check with a metric twin when the cell's font is missing.

use std::sync::Arc;

use super::synth;
use super::*;

fn open(bytes: &[u8], name: &str) -> Document {
    Document::open(bytes, Some(name), &Limits::default()).expect("opens")
}

/// One row: an ID right-aligned in General, a date in a column too narrow for it (`####`)
/// and a date that fits; Calibri 11 unless `font` names another family.
fn id_and_dates(font: Option<&str>, date_col_width: f64) -> Vec<u8> {
    use rust_xlsxwriter::{Format, Workbook};
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    let mut date = Format::new().set_num_format("dd/mm/yyyy");
    let mut id = Format::new();
    if let Some(f) = font {
        date = date.set_font_name(f);
        id = id.set_font_name(f);
    }
    ws.set_column_width(0, 8.0).unwrap();
    ws.set_column_width(1, 4.0).unwrap();
    ws.set_column_width(2, date_col_width).unwrap();
    ws.write_number_with_format(0, 0, 100000.0, &id).unwrap();
    // 15/03/2024.
    ws.write_number_with_format(0, 1, 45366.0, &date).unwrap();
    ws.write_number_with_format(0, 2, 45366.0, &date).unwrap();
    wb.save_to_buffer().unwrap()
}

/// The words of the line of `text` that holds `needle`.
fn words_of_line(text: &str, needle: &str) -> Vec<String> {
    let line = text
        .lines()
        .find(|l| l.contains(needle))
        .unwrap_or_else(|| panic!("{needle} in {text:?}"));
    line.split_whitespace().map(str::to_string).collect()
}

#[test]
fn cells_of_a_printed_row_stay_apart() {
    let mut doc = open(&id_and_dates(None, 14.0), "ids.xlsx");
    let text = doc.sheet_page_text(0, 0).unwrap();
    let words = words_of_line(&text, "100000");
    assert_eq!(words.len(), 3, "{text:?}");
    assert_eq!(words[0], "100000");
    assert!(words[1].chars().all(|c| c == '#'), "{text:?}");
    assert_eq!(words[2], "15/03/2024");
    // The same through page_text (the first visible sheet).
    assert_eq!(doc.page_text(0).unwrap(), text);
}

/// A one-page document whose only paragraph is `runs` (`w:r` elements).
fn docx_with_runs(runs: &str) -> Vec<u8> {
    use std::io::Read;
    let bytes = synth::docx(1, None);
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut entries = Vec::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).unwrap();
        let mut data = Vec::new();
        f.read_to_end(&mut data).unwrap();
        let name = f.name().unwrap().to_string();
        if name == "word/document.xml" {
            let xml = String::from_utf8(data).unwrap();
            let (head, rest) = xml.split_once("<w:body>").unwrap();
            let tail = &rest[rest.find("<w:sectPr>").unwrap()..];
            data = format!("{head}<w:body><w:p>{runs}</w:p>{tail}").into_bytes();
        }
        entries.push((name, data));
    }
    synth::package(&entries)
}

#[test]
fn a_word_split_by_a_font_change_gains_no_space() {
    let r = |props: &str, t: &str| {
        format!(r#"<w:r><w:rPr>{props}</w:rPr><w:t xml:space="preserve">{t}</w:t></w:r>"#)
    };
    let runs = [
        r("", "Plain "),
        r("<w:b/>", "Bol"),
        r("", "dly "),
        r(r#"<w:rFonts w:ascii="Cambria" w:hAnsi="Cambria"/>"#, "Mix"),
        r(
            r#"<w:rFonts w:ascii="Courier New" w:hAnsi="Courier New"/>"#,
            "ed",
        ),
        r("", " W"),
        r(r#"<w:sz w:val="32"/>"#, "ide"),
        r("", " H"),
        r(r#"<w:vertAlign w:val="subscript"/>"#, "2"),
        r("", "O end"),
    ]
    .concat();
    let mut doc = open(&docx_with_runs(&runs), "w.docx");
    let text = doc.page_text(0).unwrap();
    assert!(
        text.lines()
            .any(|l| l.trim() == "Plain Boldly Mixed Wide H2O end"),
        "{text:?}"
    );
}

#[test]
fn a_missing_font_fits_numbers_with_its_metric_twin() {
    // Liberation Mono only: Calibri falls back to it, a much wider face (0.6 em digits
    // against Carlito's 0.507 em), and so does a family without a twin.
    let mono = crate::fonts::LIBERATION_MONO_REGULAR_TTF;
    let mut lib = FontLibrary::new();
    lib.add_static_font(mono);
    for family in ["Calibri", "Acme Grotesk"] {
        let face = lib.resolve(family, false, false).unwrap().face;
        assert_eq!(lib.face_info(face).unwrap().family, "Liberation Mono");
    }
    let lib = Arc::new(lib);
    let page = |font: Option<&str>| {
        let bytes = id_and_dates(font, 11.0);
        let mut doc =
            Document::open_with_fonts(&bytes, Some("t.xlsx"), &Limits::default(), lib.clone())
                .unwrap();
        doc.sheet_page_text(0, 0).unwrap()
    };
    // Calibri: the date fits in Carlito's widths, as in Excel, though it is drawn wider.
    let calibri = page(None);
    let words = words_of_line(&calibri, "100000");
    assert_eq!(
        words.last().map(String::as_str),
        Some("15/03/2024"),
        "{calibri:?}"
    );
    // A family without a twin keeps measuring with the face that draws it.
    let other = page(Some("Acme Grotesk"));
    let words = words_of_line(&other, "100000");
    assert!(words.last().unwrap().chars().all(|c| c == '#'), "{other:?}");
    // With the bundled fonts the twin draws it, and it fits too.
    let mut bundled = open(&id_and_dates(None, 11.0), "b.xlsx");
    let text = bundled.sheet_page_text(0, 0).unwrap();
    assert_eq!(words_of_line(&text, "100000").last().unwrap(), "15/03/2024");
}
