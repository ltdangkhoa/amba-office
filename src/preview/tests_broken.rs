//! No panic, no hang: the preview entry points over about 5,000 mutated seeds and a corpus of
//! broken files, all generated here (nothing large is committed): open, thumbnail, info,
//! render_page and to_pdf. The same entry points are the
//! `preview_thumbnail` and `preview_pdf` cargo-fuzz targets.

use std::io::{Cursor, Read, Write};
use std::time::{Duration, Instant};

use super::synth;
use super::*;

/// Per-input deadline; the run must end within it plus the cooperative checks' overshoot.
const DEADLINE: Duration = Duration::from_millis(1500);
const SLACK: Duration = Duration::from_secs(4);

/// What one input did.
#[derive(Debug)]
enum Outcome {
    Ok,
    Err(Error),
}

/// `Document::open` → `thumbnail(256)`, then on fresh documents `info` + `render_page(1, 128)`
/// and `to_pdf(Some(0..2))`, with a short deadline; checks the time.
fn run(bytes: &[u8], name: Option<&str>) -> Outcome {
    let limits = || Limits::default().with_timeout(DEADLINE);
    let start = Instant::now();
    let thumb = Document::open(bytes, name, &limits()).and_then(|mut d| d.thumbnail(256));
    if let Ok(t) = &thumb {
        assert!(t.width.max(t.height) <= 256 && t.width > 0 && t.height > 0);
        assert_eq!(t.rgba.len(), (t.width * t.height * 4) as usize);
    }
    // `info`, then page 1 drawn on a fresh document (a cold layout up to that page).
    if let Ok(mut d) = Document::open(bytes, name, &limits()) {
        let _ = d.info();
        if let Ok(t) = d.render_page(1, 128) {
            assert!(t.width.max(t.height) <= 128 && t.width > 0 && t.height > 0);
            assert_eq!(t.rgba.len(), (t.width * t.height * 4) as usize);
            assert_eq!(t.source, ThumbSource::Rendered);
        }
    }
    #[cfg(feature = "pdf")]
    {
        let pdf = Document::open(bytes, name, &limits()).and_then(|mut d| d.to_pdf(Some(0..2)));
        if let Ok(p) = &pdf {
            assert!(p.starts_with(b"%PDF-"));
        }
    }
    let took = start.elapsed();
    assert!(took < DEADLINE * 3 + SLACK, "took {took:?}");
    match thumb {
        Ok(_) => Outcome::Ok,
        Err(e) => Outcome::Err(e),
    }
}

/// The seeds: a small file of every format the build previews.
fn seeds() -> Vec<(&'static str, Vec<u8>)> {
    #[allow(unused_mut)]
    let mut out = vec![
        ("docx", synth::docx(1, None)),
        ("docx", synth::docx(1, Some(&synth::png(300, 200)))),
        ("pptx", synth::pptx(2)),
        ("xlsx", synth::xlsx_rows(40)),
    ];
    #[cfg(feature = "legacy")]
    {
        use crate::xls::test_writer::{number, ole, sheet, standard_globals, stream};
        let book = ole(
            &stream(
                &standard_globals(),
                &[sheet("S", vec![number(0, 0, 15, 1.0)])],
            ),
            "Workbook",
            &[],
        );
        out.push(("xls", book));
        out.push((
            "doc",
            crate::doc::test_writer::sample(crate::doc::test_writer::Pieces::Unicode),
        ));
        out.push(("ppt", crate::ppt::test_writer::sample(false)));
    }
    out
}

/// A small deterministic generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// The entries of a zip package.
fn entries(bytes: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut out = Vec::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).ok()?;
        let name = f.name().ok()?.to_string();
        let mut data = Vec::new();
        f.read_to_end(&mut data).ok()?;
        out.push((name, data));
    }
    Some(out)
}

/// One mutation of `seed`: byte flips, a truncation, two zip entries' contents swapped, or an
/// XML part with bytes flipped inside it (so the zip stays valid and the parsers see it).
fn mutate(seed: &[u8], rng: &mut Rng) -> Vec<u8> {
    let mut b = seed.to_vec();
    match rng.below(4) {
        0 => {
            for _ in 0..1 + rng.below(8) {
                let i = rng.below(b.len());
                b[i] ^= 1 << rng.below(8);
            }
            b
        }
        1 => {
            b.truncate(rng.below(b.len()));
            b
        }
        k => {
            let Some(mut parts) = entries(seed) else {
                let i = rng.below(b.len());
                b[i] = rng.next() as u8;
                return b;
            };
            let (i, j) = (rng.below(parts.len()), rng.below(parts.len()));
            if k == 2 {
                let (a, c) = (parts[i].1.clone(), parts[j].1.clone());
                parts[i].1 = c;
                parts[j].1 = a;
            } else {
                let data = &mut parts[i].1;
                for _ in 0..1 + rng.below(6) {
                    if !data.is_empty() {
                        let p = rng.below(data.len());
                        data[p] = b"<>/\"=&;x0 \x00\xff"[rng.below(12)];
                    }
                }
            }
            synth::package(&parts)
        }
    }
}

#[test]
fn mutated_seeds_never_panic_or_hang() {
    let seeds = seeds();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let total = 5_000usize;
    let (mut ok, mut errs) = (0usize, std::collections::BTreeMap::<String, usize>::new());
    let start = Instant::now();
    for n in 0..total {
        let (ext, seed) = &seeds[n % seeds.len()];
        let input = mutate(seed, &mut rng);
        let name = format!("file.{ext}");
        match run(&input, Some(&name)) {
            Outcome::Ok => ok += 1,
            Outcome::Err(e) => {
                let key = format!("{e:?}");
                let key = key.split('(').next().unwrap_or("").to_string();
                *errs.entry(key).or_default() += 1;
            }
        }
    }
    eprintln!(
        "preview fuzz: {total} inputs in {:?}: {ok} ok, errors {errs:?}",
        start.elapsed()
    );
    assert!(ok > 0, "some mutations still preview");
}

fn zip_with(entries: &[(&str, &[u8])], method: zip::CompressionMethod) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(method)
        .large_file(false);
    for (name, data) in entries {
        zip.start_file(*name, opts).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

/// A Word package whose `document.xml` is `xml`.
fn docx_with(xml: &str) -> Vec<u8> {
    let mut parts = entries(&synth::docx(1, None)).unwrap();
    for (n, d) in &mut parts {
        if n == "word/document.xml" {
            *d = xml.as_bytes().to_vec();
        }
    }
    synth::package(&parts)
}

#[test]
fn the_broken_corpus_gives_typed_errors_in_time() {
    let docx = synth::docx(2, None);
    let w = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    let mut cases: Vec<(&str, Vec<u8>, Option<&str>)> = Vec::new();
    for cut in [
        10,
        30,
        docx.len() / 3,
        docx.len() / 2,
        docx.len() - 22,
        docx.len() - 1,
    ] {
        cases.push(("truncated zip", docx[..cut].to_vec(), Some("a.docx")));
    }
    // Zip bombs: one entry far above the ratio cap, and too many entries.
    let zeros = vec![0u8; 16 << 20];
    let mut bomb = entries(&docx).unwrap();
    bomb.push(("word/media/zeros.bin".into(), zeros));
    cases.push(("ratio bomb", synth::package(&bomb), Some("a.docx")));
    let mut many = entries(&docx).unwrap();
    many.extend((0..12_000).map(|i| (format!("x/{i}.xml"), Vec::new())));
    let refs: Vec<(&str, &[u8])> = many
        .iter()
        .map(|(n, d)| (n.as_str(), d.as_slice()))
        .collect();
    cases.push((
        "many entries",
        zip_with(&refs, zip::CompressionMethod::Stored),
        None,
    ));
    // 100,000 nested elements. Each carries a varying attribute so the part compresses at a
    // modest ratio with any deflate backend and the depth cap, not the ratio cap, trips.
    let mut deep = format!(r#"<w:document xmlns:w="{w}"><w:body>"#);
    for i in 0..100_000u64 {
        let id = i.wrapping_mul(2_654_435_761) % 1_000_003;
        deep.push_str(&format!(r#"<w:sdt w:id="{id}">"#));
    }
    deep.push_str(&"</w:sdt>".repeat(100_000));
    deep.push_str("</w:body></w:document>");
    cases.push(("deep xml", docx_with(&deep), Some("a.docx")));
    // A 20,000 × 20,000 point page.
    let huge = format!(
        r#"<w:document xmlns:w="{w}"><w:body><w:p><w:r><w:t>big</w:t></w:r></w:p><w:sectPr><w:pgSz w:w="400000" w:h="400000"/></w:sectPr></w:body></w:document>"#
    );
    cases.push(("huge page", docx_with(&huge), Some("a.docx")));
    let mut enc = crate::cfb::Writer::new();
    enc.stream("EncryptionInfo", vec![4, 0, 4, 0]);
    enc.stream("EncryptedPackage", vec![1; 4096]);
    cases.push(("encrypted cfb", enc.finish().unwrap(), Some("a.pptx")));
    cases.push(("wrong extension", synth::pptx(1), Some("a.xlsx")));
    cases.push(("empty", Vec::new(), Some("a.docx")));
    let mut rng = Rng(7);
    let random: Vec<u8> = (0..100_000).map(|_| rng.next() as u8).collect();
    cases.push(("random", random, Some("a.pptx")));
    let mut cfb_random = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    cfb_random.extend((0..8_000).map(|_| rng.next() as u8));
    cases.push(("random cfb", cfb_random, Some("a.doc")));
    let mut zip_random = b"PK\x03\x04".to_vec();
    zip_random.extend((0..8_000).map(|_| rng.next() as u8));
    cases.push(("random zip", zip_random, Some("a.xlsx")));

    let mut report = Vec::new();
    for (what, bytes, name) in &cases {
        let start = Instant::now();
        let outcome = run(bytes, *name);
        report.push(format!("{what}: {outcome:?} in {:?}", start.elapsed()));
        match (*what, &outcome) {
            ("ratio bomb" | "many entries", o) => {
                assert!(
                    matches!(o, Outcome::Err(Error::TooLarge(Limit::Package))),
                    "{what}: {o:?}"
                )
            }
            ("deep xml", o) => {
                assert!(
                    matches!(o, Outcome::Err(Error::TooLarge(Limit::XmlDepth))),
                    "{what}: {o:?}"
                )
            }
            ("huge page" | "wrong extension", o) => {
                assert!(matches!(o, Outcome::Ok), "{what}: {o:?}")
            }
            ("encrypted cfb", o) => assert!(matches!(o, Outcome::Err(Error::Encrypted)), "{o:?}"),
            (_, Outcome::Ok) => panic!("{what} previewed"),
            _ => {}
        }
    }
    eprintln!("broken corpus:\n{}", report.join("\n"));
}
