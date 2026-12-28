//! Runs the fuzz harnesses (`fuzz/src/lib.rs`) on stable Rust: the skeleton packages must
//! open, every committed seed must pass every harness without a panic, and the committed seeds
//! must match what the harness generates.
//!
//! Regenerate the seeds after changing a skeleton or `NUMFMT_SEEDS`:
//!
//! ```text
//! AMBA_FUZZ_WRITE_SEEDS=1 cargo test -p amba-office --test fuzz_seeds
//! ```

#[path = "../fuzz/src/lib.rs"]
mod harness;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use harness::{Kind, NUMFMT_SEEDS, XML_PARTS};

/// Committed seeds stay small (CONTRIBUTING: generated fixtures, no large binaries).
const MAX_SEED_BYTES: usize = 64 * 1024;

fn seeds_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fuzz/seeds")
}

/// Every seed, by `target/file name`.
fn generated() -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    for (kind, name) in [
        (Kind::Xlsx, "xlsx"),
        (Kind::Docx, "docx"),
        (Kind::Pptx, "pptx"),
    ] {
        out.insert(
            format!("package/skeleton.{name}"),
            harness::skeleton_zip(kind),
        );
    }
    for (i, (kind, part)) in XML_PARTS.iter().enumerate() {
        let xml = harness::skeleton(*kind)
            .iter()
            .find(|(n, _)| n == part)
            .map(|(_, x)| *x)
            .expect("part in skeleton");
        let mut bytes = vec![u8::try_from(i).expect("few parts")];
        bytes.extend_from_slice(xml.as_bytes());
        out.insert(format!("xml_parts/{i:02}"), bytes);
    }
    for (i, (value, flags, code)) in NUMFMT_SEEDS.iter().enumerate() {
        out.insert(
            format!("numfmt/{i:02}"),
            harness::numfmt_input(*value, *flags, code),
        );
    }
    for (i, bytes) in harness::delimited_seeds().into_iter().enumerate() {
        out.insert(format!("delimited/{i:02}"), bytes);
    }
    for (i, bytes) in harness::cfb_seeds().into_iter().enumerate() {
        out.insert(format!("cfb/{i:02}"), bytes);
    }
    for (i, bytes) in harness::ppt_seeds().into_iter().enumerate() {
        out.insert(format!("ppt_read/{i:02}"), bytes);
    }
    for (i, bytes) in harness::doc_seeds().into_iter().enumerate() {
        out.insert(format!("doc_read/{i:02}"), bytes);
    }
    for (i, bytes) in harness::encrypted_seeds().into_iter().enumerate() {
        out.insert(format!("encrypted/{i:02}"), bytes);
    }
    for (i, bytes) in harness::offcrypto_seeds().into_iter().enumerate() {
        out.insert(format!("offcrypto/{i:02}"), bytes);
    }
    for (i, bytes) in harness::metafile_seeds().into_iter().enumerate() {
        out.insert(format!("metafile/{i:02}"), bytes);
    }
    for (i, bytes) in harness::xlsb_seeds().into_iter().enumerate() {
        out.insert(format!("xlsb_convert/{i:02}"), bytes);
    }
    out
}

#[test]
fn skeletons_open() {
    let xlsx = harness::skeleton_zip(Kind::Xlsx);
    amba_office::xlsx::Workbook::open(xlsx.clone())
        .expect("xlsx")
        .inspect(None)
        .expect("xlsx inspect");
    let view = amba_office::xlsx::view::ViewWorkbook::from_bytes(xlsx).expect("xlsx view");
    assert_eq!(view.sheet_at(0).expect("sheet").cell_count(), 10);
    amba_office::docx::Document::open(harness::skeleton_zip(Kind::Docx))
        .expect("docx")
        .inspect(0, 64)
        .expect("docx inspect");
    amba_office::pptx::Deck::open(harness::skeleton_zip(Kind::Pptx))
        .expect("pptx")
        .inspect(None)
        .expect("pptx inspect");
}

#[test]
fn seeds_pass_every_harness() {
    let seeds = generated();
    let total: usize = seeds.values().map(Vec::len).sum();
    assert!(
        total <= MAX_SEED_BYTES,
        "seed corpus is {total} bytes, over {MAX_SEED_BYTES}"
    );
    for bytes in seeds.values() {
        harness::package(bytes);
        harness::xml_part(bytes);
        harness::numfmt(bytes);
        harness::delimited(bytes);
        harness::cfb_read(bytes);
        harness::cfb_roundtrip(bytes);
        harness::odraw_read(bytes);
        harness::ppt_read(bytes);
        harness::doc_read(bytes);
        harness::offcrypto(bytes);
        harness::encrypted(bytes);
        harness::metafile(bytes);
        harness::xlsb_convert(bytes);
        harness::preview_thumbnail(bytes);
        harness::preview_pdf(bytes);
    }
    // Truncated and bit-flipped metafiles.
    for seed in harness::metafile_seeds() {
        for cut in (0..seed.len()).step_by(11) {
            harness::metafile(&seed[..cut]);
        }
        for at in (0..seed.len()).step_by(13) {
            let mut bad = seed.clone();
            bad[at] ^= 0xA5;
            harness::metafile(&bad);
        }
    }
    // Protected packages with each part of the header and the content written over.
    for at in (0..1_600u16).step_by(37) {
        for new in [&[0][..], b"9", b"\"", b"\xFF\xFF\xFF\xFF"] {
            harness::encrypted(&[&at.to_le_bytes(), new].concat());
        }
    }
    // Truncated and bit-flipped protected files.
    for seed in harness::offcrypto_seeds() {
        for cut in [0, 512, 1536, seed.len() / 2, seed.len() - 1] {
            harness::offcrypto(&seed[..cut]);
        }
        for at in (0..seed.len()).step_by(97) {
            let mut bad = seed.clone();
            bad[at] ^= 0x5A;
            harness::offcrypto(&bad);
        }
    }
    // Truncated workbooks.
    for seed in harness::xlsb_seeds() {
        for cut in [0, 30, seed.len() / 2, seed.len() - 1] {
            harness::xlsb_convert(&seed[..cut]);
        }
    }
    // Truncated presentations.
    for seed in harness::ppt_seeds() {
        for cut in [0, 512, 1536, seed.len() / 2, seed.len() - 1] {
            harness::ppt_read(&seed[..cut]);
        }
    }
    // Truncated and empty inputs.
    let xlsx = harness::skeleton_zip(Kind::Xlsx);
    for cut in [0, 1, 4, 30, xlsx.len() / 2, xlsx.len() - 1] {
        harness::package(&xlsx[..cut]);
        harness::xml_part(&xlsx[..cut]);
        harness::numfmt(&xlsx[..cut]);
        harness::cfb_read(&xlsx[..cut]);
    }
    // Truncated documents.
    for seed in harness::doc_seeds() {
        for cut in [0, 512, 1536, seed.len() / 2, seed.len() - 1] {
            harness::doc_read(&seed[..cut]);
        }
    }
    // Truncated compound files.
    for seed in harness::cfb_seeds() {
        for cut in [
            0,
            1,
            511,
            512,
            700,
            seed.len() / 2,
            seed.len().saturating_sub(1),
        ] {
            harness::cfb_read(&seed[..cut.min(seed.len())]);
            harness::cfb_roundtrip(&seed[..cut.min(seed.len())]);
        }
    }
}

/// The damaged compound file seeds open, each with what the lenient reader repaired.
#[test]
fn damaged_cfb_seeds_open_repaired() {
    let seeds = harness::cfb_seeds();
    let damaged = &seeds[seeds.len() - 2..];
    let expected = [
        "sector chain leaves the file",
        "FAT sector past the end of the file",
    ];
    for (bytes, what) in damaged.iter().zip(expected) {
        let found = amba_office::cfb::repairs(bytes).expect("opens");
        assert!(found.contains(&what), "{what}: {found:?}");
    }
}

#[test]
fn committed_seeds_are_current() {
    let dir = seeds_dir();
    let seeds = generated();
    if std::env::var_os("AMBA_FUZZ_WRITE_SEEDS").is_some() {
        for (name, bytes) in &seeds {
            let path = dir.join(name);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(&path, bytes).expect("write seed");
        }
        return;
    }
    for (name, bytes) in &seeds {
        let on_disk = std::fs::read(dir.join(name)).unwrap_or_default();
        assert!(
            &on_disk == bytes || same_zip_entries(&on_disk, bytes),
            "fuzz/seeds/{name} is missing or stale: run AMBA_FUZZ_WRITE_SEEDS=1 cargo test -p amba-office --test fuzz_seeds"
        );
    }
}

/// Two zip packages with the same entries (names and uncompressed bytes, in order). A seed
/// written by `rust_xlsxwriter` deflates differently with C zlib (the host workspace turns it
/// on) and without (the crate alone), so zip seeds compare by content.
fn same_zip_entries(a: &[u8], b: &[u8]) -> bool {
    use std::io::Read;
    fn entries(bytes: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
        (0..zip.len())
            .map(|i| {
                let mut f = zip.by_index(i).ok()?;
                let name = f.name().ok()?.to_string();
                let mut data = Vec::new();
                f.read_to_end(&mut data).ok()?;
                Some((name, data))
            })
            .collect()
    }
    matches!((entries(a), entries(b)), (Some(x), Some(y)) if x == y)
}

/// The seeds with bytes changed, taken out and doubled: the harness compares cells, so this finds
/// more than a crash. `AMBA_FUZZ_ROUNDS` runs it longer.
#[test]
fn a_changed_delimited_file_keeps_its_cells() {
    let rounds = std::env::var("AMBA_FUZZ_ROUNDS").map_or(4_000, |n| n.parse().expect("a number"));
    let seeds = harness::delimited_seeds();
    let mut random = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = |below: usize| {
        random ^= random << 13;
        random ^= random >> 7;
        random ^= random << 17;
        (random >> 16) as usize % below
    };
    const SIGNS: &[u8] = b"\",;\t|\r\n= a1\xEF\xBB\xBF\x81\xDE\0";
    for _ in 0..rounds {
        let mut bytes = seeds[next(seeds.len())].clone();
        for _ in 0..=next(8) {
            let at = next(bytes.len());
            match next(4) {
                0 => bytes[at] = SIGNS[next(SIGNS.len())],
                1 => bytes.insert(at, SIGNS[next(SIGNS.len())]),
                2 if bytes.len() > 3 => drop(bytes.remove(at)),
                _ => bytes[at] ^= 1 << next(8),
            }
        }
        if let Err(e) = std::panic::catch_unwind(|| harness::delimited(&bytes)) {
            eprintln!("the file: b\"{}\"", bytes.escape_ascii());
            std::panic::resume_unwind(e);
        }
    }
}
