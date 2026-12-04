use crate::markdown::{markdown_docx, MarkdownOptions};
use crate::verifier::package::Package;

/// The high byte of `version made by` of every central-directory entry.
fn made_by_systems(zip: &[u8]) -> Vec<u8> {
    let u16_at = |i: usize| u16::from_le_bytes([zip[i], zip[i + 1]]) as usize;
    let u32_at =
        |i: usize| u32::from_le_bytes([zip[i], zip[i + 1], zip[i + 2], zip[i + 3]]) as usize;
    let eocd = (0..=zip.len() - 22)
        .rev()
        .find(|&i| zip[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])
        .expect("end of central directory");
    let (count, mut at) = (u16_at(eocd + 10), u32_at(eocd + 16));
    let mut systems = Vec::with_capacity(count);
    for _ in 0..count {
        assert_eq!(zip[at..at + 4], [0x50, 0x4b, 0x01, 0x02], "central header");
        systems.push(zip[at + 5]);
        at += 46 + u16_at(at + 28) + u16_at(at + 30) + u16_at(at + 32);
    }
    systems
}

/// Opens `bytes`, rewrites `part` and adds a new part, so both write paths of a save run.
fn edited(bytes: Vec<u8>, part: &str) -> Vec<u8> {
    let mut pkg = Package::open(bytes).unwrap();
    let mut xml = pkg.read(part).unwrap();
    xml.extend_from_slice(b"<!-- edited -->");
    pkg.write(part, xml);
    pkg.write("customXml/item1.xml", b"<a/>".to_vec());
    pkg.save().unwrap()
}

fn assert_unix(label: &str, zip: &[u8]) {
    let systems = made_by_systems(zip);
    assert!(!systems.is_empty(), "{label}: no entries");
    assert!(
        systems.iter().all(|&s| s == 3),
        "{label}: creating systems {systems:?}, want all 3 (Unix)"
    );
}

#[test]
fn saved_packages_record_unix_as_creating_system() {
    let docx = crate::docx::neutral::template_bytes().unwrap();
    assert_unix("docx template", &docx);
    assert_unix("docx save", &edited(docx, "word/document.xml"));

    let pptx = crate::pptx::neutral::template_bytes().unwrap();
    assert_unix("pptx template", &pptx);
    assert_unix("pptx save", &edited(pptx, "ppt/presentation.xml"));

    let sheet = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/></worksheet>"#;
    let xlsx = crate::xlsx_pack::package("<workbook/>", "<styleSheet/>", "<sst/>", &[sheet.into()])
        .unwrap();
    assert_unix("xlsx pack", &xlsx);
    assert_unix("xlsx save", &edited(xlsx, "xl/worksheets/sheet1.xml"));

    let md = markdown_docx("# Title\n\nBody text.", &MarkdownOptions::default()).unwrap();
    assert_unix("markdown docx", &md);
}
