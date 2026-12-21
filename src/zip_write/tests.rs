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

#[test]
fn parallel_deflate_inflates_back_to_the_data() {
    use std::io::Read;
    let mut data = Vec::new();
    for i in 0..400_000u32 {
        data.extend_from_slice(format!("<c r=\"A{i}\"><v>{}</v></c>", i * 7 % 1000).as_bytes());
    }
    assert!(data.len() > 2 * super::CHUNK);
    for d in [&data[..], &b""[..], &b"x"[..]] {
        let (raw, crc) = super::deflate_parallel(d).unwrap();
        let zip = super::one_entry_zip("xl/a.xml", &raw, crc, d.len() as u64, None).unwrap();
        let mut a = zip::ZipArchive::new(std::io::Cursor::new(zip)).unwrap();
        let mut back = Vec::new();
        a.by_index(0).unwrap().read_to_end(&mut back).unwrap();
        assert_eq!(back, d);
    }
}

/// The streaming deflater gives what the one-shot parallel deflate gives, for any split of
/// the input into writes, and inflates back to the input.
#[test]
fn stream_deflate_matches_the_parallel_deflate() {
    use std::io::Read;
    let data: Vec<u8> = (0..(3 * super::CHUNK + 12_345))
        .map(|i| (i % 251) as u8 ^ (i / 7919) as u8)
        .collect();
    let (whole, crc) = super::deflate_parallel(&data).unwrap();
    for piece in [1usize, 4_096, super::CHUNK, super::CHUNK + 1, data.len()] {
        let mut d = super::StreamDeflater::new();
        for p in data.chunks(piece) {
            d.write(p);
        }
        let (z, c, n) = d.finish().unwrap();
        let z = z.concat();
        assert_eq!((c, n), (crc, data.len() as u64), "piece {piece}");
        assert_eq!(z, whole, "piece {piece}");
    }
    let mut back = Vec::new();
    flate2::read::DeflateDecoder::new(&whole[..])
        .read_to_end(&mut back)
        .unwrap();
    assert_eq!(back, data);
    // Nothing written: an empty stream.
    let (z, _, n) = super::StreamDeflater::new().finish().unwrap();
    let z = z.concat();
    assert_eq!(n, 0);
    let mut back = Vec::new();
    flate2::read::DeflateDecoder::new(&z[..])
        .read_to_end(&mut back)
        .unwrap();
    assert!(back.is_empty());
}

/// A one-entry archive kept in pieces reads as the joined one.
#[test]
fn an_entry_in_pieces_reads_as_one() {
    use std::io::{Read, Seek, SeekFrom};
    let data: Vec<u8> = (0..(2 * super::CHUNK + 77))
        .map(|i| (i % 13) as u8)
        .collect();
    let mut d = super::StreamDeflater::new();
    d.write(&data);
    let (pieces, crc, n) = d.finish().unwrap();
    let joined = super::one_entry_zip("a.xml", &pieces.concat(), crc, n, None).unwrap();
    let seg = super::one_entry_zip_pieces("a.xml", pieces, crc, n, None).unwrap();
    assert_eq!(seg.len(), joined.len() as u64);
    let mut all = Vec::new();
    seg.reader().read_to_end(&mut all).unwrap();
    assert_eq!(all, joined);
    let mut r = seg.reader();
    r.seek(SeekFrom::End(-22)).unwrap();
    let mut eocd = [0u8; 4];
    r.read_exact(&mut eocd).unwrap();
    assert_eq!(eocd, [0x50, 0x4b, 0x05, 0x06]);
    let mut a = zip::ZipArchive::new(seg.reader()).unwrap();
    let mut back = Vec::new();
    a.by_index(0).unwrap().read_to_end(&mut back).unwrap();
    assert_eq!(back, data);
}
