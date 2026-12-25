use std::io::{Cursor, Read, Write};

use super::propset::{self, Summary};
use super::*;

fn bytes_of(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed))
        .collect()
}

fn open(b: &[u8]) -> Result<Compound<'_>, CfbError> {
    Compound::open(b, &Limits::default())
}

fn le32(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn get32(b: &[u8], at: usize) -> u32 {
    u32_at(b, at)
}

/// Byte offset of directory entry `i` (the directory fits the first directory sector chain
/// in these small files).
fn entry_at(b: &[u8], i: usize) -> usize {
    (get32(b, 0x30) as usize + 1) * 512 + 128 * i
}

fn fat_at(b: &[u8], sector: usize) -> usize {
    (get32(b, 0x4C) as usize + 1) * 512 + 4 * sector
}

/// Opens in the `cfb` crate (strict name ordering) and returns every stream's bytes.
fn strict_read(b: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut cf = cfb_ref::CompoundFile::open(Cursor::new(b.to_vec())).expect("cfb crate opens it");
    let paths: Vec<String> = cf
        .walk()
        .filter(|e| e.is_stream())
        .map(|e| e.path().to_string_lossy().into_owned())
        .collect();
    paths
        .into_iter()
        .map(|p| {
            let mut v = Vec::new();
            cf.open_stream(&p)
                .expect("stream")
                .read_to_end(&mut v)
                .expect("read");
            (p, v)
        })
        .collect()
}

#[test]
fn round_trip_stream_sizes() {
    for len in [0, 1, 63, 64, 65, 511, 512, 4095, 4096, 4097, 8192, 100_000] {
        let data = bytes_of(len, 7);
        let file = Writer::new()
            .stream("A", data.clone())
            .stream("Other", bytes_of(len / 2 + 1, 9))
            .finish()
            .unwrap();
        let c = open(&file).unwrap();
        assert_eq!(c.stream("A").unwrap(), data, "len {len}");
        assert_eq!(c.stream("/other").unwrap(), bytes_of(len / 2 + 1, 9));
        let report = validate(&file);
        assert!(report.is_clean(), "len {len}: {:?}", report.issues);
        let strict = strict_read(&file);
        assert_eq!(strict.len(), 2);
        assert!(strict.iter().any(|(p, v)| p == "/A" && *v == data));
    }
}

#[test]
fn empty_file_and_empty_stream() {
    let file = Writer::new().finish().unwrap();
    assert!(validate(&file).is_clean());
    assert_eq!(open(&file).unwrap().entries().count(), 1);
    let file = Writer::new().stream("E", Vec::new()).finish().unwrap();
    assert!(validate(&file).is_clean());
    assert_eq!(open(&file).unwrap().stream("E").unwrap(), b"");
}

#[test]
fn more_than_109_fat_sectors_uses_difat() {
    // 109 FAT sectors map 109 * 128 sectors of 512 bytes (7.1 MB).
    let big = bytes_of(8 * 1024 * 1024, 3);
    let file = Writer::new()
        .stream("Big", big.clone())
        .stream("Small", b"x".to_vec())
        .finish()
        .unwrap();
    assert!(get32(&file, 0x48) >= 1, "a DIFAT sector is used");
    assert_eq!(open(&file).unwrap().stream("Big").unwrap(), big);
    let report = validate(&file);
    assert!(report.is_clean(), "{:?}", report.issues);
    let strict = strict_read(&file);
    assert!(strict.iter().any(|(p, v)| p == "/Big" && *v == big));
}

#[test]
fn nested_storages_and_many_entries() {
    let mut w = Writer::new();
    w.storage("Deep/Er/Still");
    w.stream("Deep/Er/Still/leaf", b"leaf".to_vec());
    w.stream("Deep/mid", bytes_of(5000, 1));
    for i in 0..1000 {
        w.stream(&format!("many/s{i:04}"), format!("v{i}").into_bytes());
    }
    let file = w.finish().unwrap();
    let c = open(&file).unwrap();
    assert_eq!(c.stream("/Deep/Er/Still/leaf").unwrap(), b"leaf");
    assert_eq!(c.stream("deep/mid").unwrap(), bytes_of(5000, 1));
    assert_eq!(c.stream("many/s0999").unwrap(), b"v999");
    assert!(c.contains("Deep/Er"));
    assert!(c.stream("Deep/Er").is_err(), "a storage is not a stream");
    // root + Deep, Er, Still, leaf, mid + many + 1000
    assert_eq!(c.entries().count(), 1 + 5 + 1 + 1000);
    let report = validate(&file);
    assert!(report.is_clean(), "{:?}", report.issues);
    assert_eq!(strict_read(&file).len(), 1002);
}

#[test]
fn names_up_to_31_units_and_unicode() {
    let long: String = "ấ".repeat(31);
    let file = Writer::new()
        .stream(&long, b"1".to_vec())
        .stream("Sổ tính", b"2".to_vec())
        .stream("\u{5}SummaryInformation", b"3".to_vec())
        .finish()
        .unwrap();
    let c = open(&file).unwrap();
    assert_eq!(c.stream(&long).unwrap(), b"1");
    assert_eq!(c.stream("SỔ TÍNH").unwrap(), b"2");
    assert_eq!(c.stream("\u{5}SummaryInformation").unwrap(), b"3");
    assert!(validate(&file).is_clean());
    assert_eq!(strict_read(&file).len(), 3);
    let too_long = "x".repeat(32);
    assert!(matches!(
        Writer::new().stream(&too_long, vec![1]).finish(),
        Err(CfbError::Invalid(_))
    ));
    assert!(Writer::new().stream("a:b", vec![1]).finish().is_err());
    assert!(Writer::new()
        .stream("a", vec![1])
        .stream("A", vec![2])
        .finish()
        .is_err());
}

#[test]
fn reads_files_written_by_the_cfb_crate() {
    let mut cf = cfb_ref::CompoundFile::create(Cursor::new(Vec::new())).unwrap();
    cf.create_storage("/Sub").unwrap();
    cf.create_stream("/Workbook")
        .unwrap()
        .write_all(&bytes_of(9000, 2))
        .unwrap();
    cf.create_stream("/Sub/tiny")
        .unwrap()
        .write_all(b"tiny")
        .unwrap();
    cf.flush().unwrap();
    let file = cf.into_inner().into_inner();
    let c = open(&file).unwrap();
    assert_eq!(c.stream("Workbook").unwrap(), bytes_of(9000, 2));
    assert_eq!(c.stream("Sub/tiny").unwrap(), b"tiny");
    assert!(validate(&file).ok());
}

#[test]
fn copy_keeps_streams_clsids_and_state() {
    let clsid = [7u8; 16];
    let mut w = Writer::new();
    w.storage("Store");
    w.stream("Store/a", bytes_of(10, 1));
    w.stream("b", bytes_of(6000, 2));
    w.clsid("/", clsid);
    w.attributes("Store", [9; 16], 5, 111, 222);
    let original = w.finish().unwrap();
    let c = open(&original).unwrap();
    let copy = Writer::copy_of(&c).unwrap().finish().unwrap();
    let d = open(&copy).unwrap();
    let a: Vec<_> = c.entries().cloned().collect();
    let b: Vec<_> = d.entries().cloned().collect();
    assert_eq!(a[0].clsid, clsid);
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(&b) {
        assert_eq!(x.path, y.path);
        assert_eq!(
            (x.clsid, x.state_bits, x.created, x.modified),
            (y.clsid, y.state_bits, y.created, y.modified)
        );
        if x.kind == Kind::Stream {
            assert_eq!(c.stream(&x.path).unwrap(), d.stream(&y.path).unwrap());
        }
    }
    let store = d.entry("Store").unwrap();
    assert_eq!(
        (store.clsid, store.state_bits, store.created, store.modified),
        ([9; 16], 5, 111, 222)
    );
    assert!(validate(&copy).is_clean());
}

/// A file whose directory tree is out of name order, as Excel and Word write them.
#[test]
fn out_of_order_siblings_are_read() {
    let mut file = Writer::new()
        .stream("A", b"a".to_vec())
        .stream("B", b"b".to_vec())
        .stream("C", b"c".to_vec())
        .finish()
        .unwrap();
    // Entries: 0 root, 1 A, 2 B, 3 C. Hang them as A, then B to its left, then C to B's left,
    // so the in-order walk gives C, B, A: out of name order.
    let root = entry_at(&file, 0);
    le32(&mut file, root + 76, 1);
    for (i, left) in [(1usize, 2u32), (2, 3), (3, FREE)] {
        let e = entry_at(&file, i);
        le32(&mut file, e + 68, left);
        le32(&mut file, e + 72, FREE);
    }
    let c = open(&file).unwrap();
    for (n, v) in [("A", b"a"), ("B", b"b"), ("C", b"c")] {
        assert_eq!(c.stream(n).unwrap(), v);
    }
    let report = validate(&file);
    assert!(report.ok());
    assert!(report.has("dir_order"));
    assert!(cfb_ref::CompoundFile::open(Cursor::new(file)).is_err());
}

fn small_file() -> Vec<u8> {
    Writer::new()
        .stream("Big", bytes_of(9000, 4))
        .stream("Mini", bytes_of(200, 5))
        .finish()
        .unwrap()
}

/// Opens, reads every stream and validates; must never panic.
fn touch(b: &[u8]) -> Result<(), CfbError> {
    let report = validate(b);
    let _ = report.ok();
    let c = open(b)?;
    for e in c.entries() {
        if e.kind == Kind::Stream {
            c.stream(&e.path)?;
        }
    }
    Ok(())
}

#[test]
fn fat_cycle_is_repaired() {
    let mut f = small_file();
    // Entry 1 is "Big" (name order: Big, Mini). Find its chain and make the last sector loop.
    let start = (1..=2)
        .map(|i| entry_at(&f, i))
        .find(|&e| get32(&f, e + 120) == 9000)
        .map(|e| get32(&f, e + 116))
        .unwrap() as usize;
    let at = fat_at(&f, start);
    le32(&mut f, at, start as u32);
    assert!(touch(&f).is_ok());
    assert!(repairs(&f).unwrap().contains(&"sector chain loops"));
    assert!(validate(&f).has("cycle"));
    assert!(validate(&f).has("repaired"));
}

#[test]
fn chain_past_end_of_file_is_repaired() {
    let mut f = small_file();
    let e = (1..=2)
        .map(|i| entry_at(&f, i))
        .find(|&e| get32(&f, e + 120) == 9000)
        .unwrap();
    le32(&mut f, e + 116, 0x00FF_FFFF);
    assert!(touch(&f).is_ok());
    let found = repairs(&f).unwrap();
    assert!(found.contains(&"sector chain leaves the file"), "{found:?}");
    assert!(!validate(&f).ok());
}

#[test]
fn stream_size_beyond_file_is_clamped() {
    let mut f = small_file();
    let e = (1..=2)
        .map(|i| entry_at(&f, i))
        .find(|&e| get32(&f, e + 120) == 9000)
        .unwrap();
    le32(&mut f, e + 120, 0x7000_0000);
    assert!(touch(&f).is_ok());
    let c = open(&f).unwrap();
    let big = c.stream("Big").unwrap();
    assert_eq!(
        &big[..9000],
        &bytes_of(9000, 4)[..],
        "the data before the overrun is kept"
    );
    assert!(c.repairs().contains(&"stream is larger than the file"));
}

#[test]
fn mini_stream_past_the_root_is_repaired() {
    let mut f = small_file();
    let e = (1..=2)
        .map(|i| entry_at(&f, i))
        .find(|&e| get32(&f, e + 120) == 200)
        .unwrap();
    le32(&mut f, e + 116, 5000); // mini sector far outside the root's mini stream
    assert!(touch(&f).is_ok());
    assert!(repairs(&f)
        .unwrap()
        .contains(&"mini stream sector outside the mini stream"));
    let mut g = small_file();
    let e = (1..=2)
        .map(|i| entry_at(&g, i))
        .find(|&e| get32(&g, e + 120) == 200)
        .unwrap();
    le32(&mut g, e + 120, 4000); // size larger than the mini stream
    assert!(touch(&g).is_ok());
    assert!(!repairs(&g).unwrap().is_empty());
    assert!(!validate(&g).ok());
}

#[test]
fn directory_cycle_is_survived() {
    let mut f = small_file();
    let root = entry_at(&f, 0);
    le32(&mut f, root + 76, 1);
    let e1 = entry_at(&f, 1);
    le32(&mut f, e1 + 68, 1); // left points at itself
    le32(&mut f, e1 + 72, 0); // right points at the root
    let _ = touch(&f);
    assert!(validate(&f).has("dir_cycle"));
}

#[test]
fn absurd_sector_shift_is_an_error() {
    let mut f = small_file();
    f[0x1E] = 20;
    assert!(open(&f).is_err());
    let mut g = small_file();
    g[0x20] = 12; // mini shift not below the sector shift: read as 64 bytes
    assert_eq!(repairs(&g).unwrap(), ["mini sector size"]);
    assert_eq!(open(&g).unwrap().stream("Mini").unwrap(), bytes_of(200, 5));
}

#[test]
fn difat_loop_is_repaired() {
    let mut f = small_file();
    // A DIFAT chain that points at itself: sector 0 (the directory) as its own next link.
    le32(&mut f, 0x44, 0);
    le32(&mut f, 0x48, 1);
    assert!(touch(&f).is_ok());
    let found = repairs(&f).unwrap();
    assert!(!found.is_empty(), "{found:?}");
    assert!(!validate(&f).ok());
}

#[test]
fn directory_over_the_entry_limit_is_refused() {
    let mut w = Writer::new();
    for i in 0..40 {
        w.stream(&format!("s{i}"), vec![1]);
    }
    let f = w.finish().unwrap();
    let tight = Limits {
        max_entries: 8,
        ..Limits::default()
    };
    assert!(matches!(
        Compound::open(&f, &tight),
        Err(CfbError::Limit(_))
    ));
    let small_input = Limits {
        max_input_bytes: 1000,
        ..Limits::default()
    };
    assert!(matches!(
        Compound::open(&f, &small_input),
        Err(CfbError::Limit(_))
    ));
    // A directory chain that loops (its first sector points back at itself) is not endless.
    let mut g = f.clone();
    let fat = fat_at(&g, get32(&g, 0x30) as usize);
    let first = get32(&g, 0x30);
    le32(&mut g, fat, first);
    assert!(touch(&g).is_ok());
    assert!(repairs(&g).unwrap().contains(&"sector chain loops"));
}

#[test]
fn garbage_and_short_input() {
    assert_eq!(open(b"").err(), Some(CfbError::NotCfb));
    assert_eq!(open(&[0u8; 600]).err(), Some(CfbError::NotCfb));
    let f = small_file();
    for cut in [8, 100, 511, 512, 700, 1500, f.len() - 1] {
        let _ = touch(&f[..cut]);
    }
}

#[test]
fn cross_link_is_reported() {
    let mut f = small_file();
    let a = entry_at(&f, 1);
    let b = entry_at(&f, 2);
    // Both entries claim the same first sector.
    let start = get32(&f, a + 116);
    le32(&mut f, b + 116, start);
    let size = get32(&f, a + 120);
    le32(&mut f, b + 120, size);
    assert!(validate(&f).has("cross_link"));
}

#[test]
fn summary_round_trip() {
    let full = |cp| Summary {
        codepage: cp,
        title: Some("Báo cáo doanh thu".into()),
        subject: Some("Quý 3".into()),
        author: Some("Nguyễn Văn A".into()),
        keywords: Some("a, b".into()),
        comments: Some("ghi chú".into()),
        last_author: Some("Trần Thị B".into()),
    };
    let unicode = full(1200);
    assert_eq!(
        propset::read_summary(&propset::write_summary(&unicode).unwrap()).unwrap(),
        unicode
    );
    let utf8 = full(65001);
    assert_eq!(
        propset::read_summary(&propset::write_summary(&utf8).unwrap()).unwrap(),
        utf8
    );
    let latin = Summary {
        codepage: 1252,
        title: Some("Café – “résumé” €5".into()),
        author: Some("Zoë".into()),
        ..Summary::default()
    };
    let read = propset::read_summary(&propset::write_summary(&latin).unwrap()).unwrap();
    assert_eq!(read.title, latin.title);
    assert_eq!(read.author, latin.author);
    assert_eq!(read.subject, None);
    // Characters 1252 does not have become `?`.
    let lossy = Summary {
        codepage: 1252,
        title: Some("Việt".into()),
        ..Summary::default()
    };
    let read = propset::read_summary(&propset::write_summary(&lossy).unwrap()).unwrap();
    assert_eq!(read.title.as_deref(), Some("Vi?t"));
    assert!(propset::write_summary(&Summary {
        codepage: 932,
        ..Summary::default()
    })
    .is_err());
}

#[test]
fn summary_inside_a_file_and_garbage() {
    let s = Summary {
        title: Some("T".into()),
        ..Summary::default()
    };
    let file = Writer::new()
        .stream(propset::SUMMARY_STREAM, propset::write_summary(&s).unwrap())
        .finish()
        .unwrap();
    let c = open(&file).unwrap();
    let got = propset::read_summary(&c.stream(propset::SUMMARY_STREAM).unwrap()).unwrap();
    assert_eq!(got.title.as_deref(), Some("T"));
    assert!(strict_read(&file)
        .iter()
        .any(|(p, _)| p.ends_with("SummaryInformation")));
    assert!(propset::read_summary(b"").is_err());
    assert!(propset::read_summary(&[0xFF; 100]).is_err());
}

/// 10,000 mutated copies of valid files go through open, every stream and `validate` without
/// a panic. The cargo-fuzz targets (`fuzz/fuzz_targets/cfb_*.rs`) do the same with coverage
/// guidance; this keeps the property checked on stable Rust in every test run.
#[test]
fn mutated_files_never_panic() {
    let seeds = [
        small_file(),
        Writer::new().finish().unwrap(),
        Writer::new()
            .storage("S")
            .stream("S/x", bytes_of(70, 1))
            .stream("y", bytes_of(5000, 2))
            .finish()
            .unwrap(),
    ];
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for round in 0..10_000 {
        let mut b = seeds[round % seeds.len()].clone();
        for _ in 0..1 + next() % 8 {
            let at = (next() as usize) % b.len();
            // Favor the header, FAT and directory words the walkers trust.
            let at = if next() % 2 == 0 { at % 1024 } else { at };
            b[at] = next() as u8;
        }
        if next() % 8 == 0 {
            let cut = (next() as usize) % b.len();
            b.truncate(cut);
        }
        let _ = touch(&b);
    }
}

/// The first directory entry named `name` (how calamine looks streams up), as (kind, size).
fn first_named(b: &[u8], name: &str) -> (u8, u32) {
    let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    (0..)
        .map(|i| entry_at(b, i))
        .take_while(|&e| e + 128 <= b.len() && b[e + 66] != 0)
        .find(|&e| b[e..e + units.len()] == units[..] && b[e + units.len()] == 0)
        .map(|e| (b[e + 66], get32(b, e + 120)))
        .unwrap()
}

/// A copy keeps the directory order: calamine finds a VBA module stream by its bare name,
/// and a VBA project with a `UserForm1` storage beside its `VBA/UserForm1` module made it
/// read the storage (size 0) and panic when the storage came first (BIN24, 2 public files).
#[test]
fn a_copy_keeps_the_directory_order() {
    let mut w = Writer::new();
    w.stream("_VBA_PROJECT_CUR/VBA/UserForm1", bytes_of(300, 1));
    w.stream("_VBA_PROJECT_CUR/UserForm1/f", bytes_of(10, 2));
    let original = w.finish().unwrap();
    assert_eq!(first_named(&original, "UserForm1"), (2, 300));
    let copy = Writer::copy_of(&open(&original).unwrap())
        .unwrap()
        .finish()
        .unwrap();
    assert_eq!(
        first_named(&copy, "UserForm1"),
        (2, 300),
        "the stream comes first"
    );
    assert!(validate(&copy).is_clean());
}

#[test]
fn a_sound_file_needs_no_repair() {
    assert!(repairs(&small_file()).unwrap().is_empty());
    assert!(validate(&small_file()).ok());
}

#[test]
fn a_truncated_file_opens_with_what_is_left() {
    // Writer layout: header, directory, mini FAT, mini stream, "Big" (18 sectors), FAT.
    // Cutting the file inside "Big" also loses the FAT sector at the end.
    let f = small_file();
    let cut = &f[..512 * 10];
    let c = open(cut).unwrap();
    assert!(c.repairs().contains(&"FAT sector past the end of the file"));
    // With the FAT gone every chain ends at once; nothing panics and sizes are bounded.
    for e in c.entries().filter(|e| e.kind == Kind::Stream) {
        assert!(c.stream(&e.path).unwrap().len() as u64 <= e.size);
    }
    assert!(!validate(cut).ok());
}

/// A file with these directory entries after the root, and `body` as the sectors behind them. The
/// root's child is entry 1. `body` starts at the sector that `at` is given.
fn file_of_entries(
    entries: impl FnOnce(u32) -> Vec<dir::RawEntry>,
    count: usize,
    body: &[u8],
) -> Vec<u8> {
    let dir_sectors = (count + 1).div_ceil(4);
    let body_sectors = body.len().div_ceil(512);
    let mut fat_sectors = 1;
    while fat_sectors * 128 < dir_sectors + body_sectors + fat_sectors {
        fat_sectors += 1;
    }
    assert!(fat_sectors <= 109);
    let entries = entries(dir_sectors as u32);
    assert_eq!(entries.len(), count);
    let chain = |from: usize, n: usize| {
        (1..=n).map(move |k| {
            if k == n {
                END_OF_CHAIN
            } else {
                (from + k) as u32
            }
        })
    };
    let mut fat: Vec<u32> = chain(0, dir_sectors).collect();
    fat.extend(chain(dir_sectors, body_sectors));
    fat.extend(std::iter::repeat_n(FAT_SECTOR, fat_sectors));
    fat.resize(fat_sectors * 128, FREE);
    let first_fat = (dir_sectors + body_sectors) as u32;
    let mut out = write::header(
        fat_sectors,
        0,
        END_OF_CHAIN,
        0,
        END_OF_CHAIN,
        0,
        first_fat..first_fat + fat_sectors as u32,
    )
    .to_vec();
    let mut root = dir::RawEntry::unused();
    root.name = "Root Entry".encode_utf16().collect();
    root.kind = dir::TYPE_ROOT;
    root.start = END_OF_CHAIN;
    root.child = 1;
    for e in std::iter::once(&root).chain(&entries) {
        out.extend(e.encode());
    }
    out.resize(512 + dir_sectors * 512, 0);
    out.extend(body);
    out.resize(512 + (dir_sectors + body_sectors) * 512, 0);
    out.extend(fat.iter().flat_map(|n| n.to_le_bytes()));
    out
}

fn long_name(i: usize) -> Vec<u16> {
    format!("{i:031}").encode_utf16().collect()
}

/// `depth` storages, each in the one before, and `streams` empty streams in the last.
fn nested(depth: usize, streams: usize) -> Vec<u8> {
    let entries = |_| {
        let entry = |i: usize| {
            let mut e = dir::RawEntry::unused();
            e.name = long_name(i);
            if i <= depth {
                e.kind = dir::TYPE_STORAGE;
                e.child = if i < depth + streams {
                    i as u32 + 1
                } else {
                    FREE
                };
            } else {
                e.kind = dir::TYPE_STREAM;
                e.start = END_OF_CHAIN;
                e.right = if i < depth + streams {
                    i as u32 + 1
                } else {
                    FREE
                };
            }
            e
        };
        (1..=depth + streams).map(entry).collect()
    };
    file_of_entries(entries, depth + streams, &[])
}

fn is_over(b: &[u8]) -> bool {
    matches!(open(b), Err(CfbError::Limit(_)))
}

#[test]
fn storages_are_nested_as_deep_as_real_files_and_more() {
    let deep = nested(64, 0);
    assert_eq!(open(&deep).unwrap().entries().count(), 65);
    assert!(is_over(&nested(65, 0)));
    assert!(is_over(&nested(3000, 0)));
}

#[test]
fn the_paths_of_all_entries_have_a_limit_in_all() {
    let file = nested(60, 1000);
    let file = open(&file).unwrap();
    let paths: usize = file.entries().map(|e| e.path.len()).sum();
    assert!(paths < 4 << 20, "{paths}");
    assert!(is_over(&nested(60, 20_000)));
    // Flat, as many entries as the directory may have fit.
    assert_eq!(open(&nested(1, 50_000)).unwrap().entries().count(), 50_002);
}

/// Streams that all begin at the same sector.
fn sharing(streams: usize, len: usize) -> Vec<u8> {
    let entries = |start: u32| {
        let entry = |i: usize| {
            let mut e = dir::RawEntry::unused();
            e.name = long_name(i);
            e.kind = dir::TYPE_STREAM;
            e.start = start;
            e.size = len as u64;
            e.right = if i < streams { i as u32 + 1 } else { FREE };
            e
        };
        (1..=streams).map(entry).collect()
    };
    file_of_entries(entries, streams, &bytes_of(len, 3))
}

#[test]
fn streams_are_not_larger_in_all_than_a_damaged_file_explains() {
    let two = sharing(2, 100_000);
    let file = open(&two).unwrap();
    for i in 1..=2 {
        let name = String::from_utf16(&long_name(i)).unwrap();
        assert_eq!(file.stream(&name).unwrap(), bytes_of(100_000, 3));
    }
    assert!(is_over(&sharing(500, 100_000)));
}

/// Works through what grows with the square of its size when it is done by searching lists.
#[test]
fn large_tables_are_read_in_time() {
    let quick = |what: &str, work: &dyn Fn()| {
        let started = std::time::Instant::now();
        work();
        let took = started.elapsed();
        assert!(took < std::time::Duration::from_secs(3), "{what}: {took:?}");
    };
    // A DIFAT chain through every sector, of 128 bytes each, that names no FAT sector.
    let sectors = 400_000;
    let mut difat = vec![0xFF; (sectors + 4) * 128];
    difat[..512].copy_from_slice(&write::header(
        1,
        0,
        END_OF_CHAIN,
        0,
        0,
        0,
        std::iter::empty(),
    ));
    difat[0x1E] = 7;
    le32(&mut difat, 0x44, 3);
    for s in 3..sectors {
        le32(&mut difat, (s + 1) * 128 + 124, s as u32 + 1);
    }
    quick("DIFAT", &|| assert!(open(&difat).is_err()));
    let many = nested(1, 40_000);
    quick("copy", &|| {
        let copy = Writer::copy_of(&open(&many).unwrap()).unwrap();
        assert_eq!(
            open(&copy.finish().unwrap()).unwrap().entries().count(),
            40_002
        );
    });
}

/// [MS-CFB] 2.6.1: what each kind of directory entry has in the fields that are not its own.
#[test]
fn directory_entries_have_the_fields_the_format_asks_for() {
    let mut w = Writer::new();
    w.storage("\u{6}Spaces/Info/Empty");
    w.stream("\u{6}Spaces/Info/a", bytes_of(10, 1));
    w.stream("\u{6}Spaces/none", Vec::new());
    w.stream("big", bytes_of(9000, 2));
    // A storage keeps all it has; a stream has no class and no times, the root no creation.
    w.attributes("\u{6}Spaces", [9; 16], 5, 111, 222);
    w.attributes("big", [8; 16], 6, 333, 444);
    w.attributes("/", [7; 16], 7, 555, 666);
    let first = w.finish().unwrap();
    let copy = Writer::copy_of(&open(&first).unwrap()).unwrap();
    for file in [&first, &copy.finish().unwrap()] {
        let c = open(file).unwrap();
        let mut seen = 0;
        for (i, e) in &c.listing {
            let raw = &c.dir[*i];
            let times = (raw.created, raw.modified);
            // The first of the children, and the root, are black ones of their tree.
            let black = |i: u32| c.dir[i as usize].color == dir::BLACK;
            assert!(raw.child == FREE || black(raw.child), "{}", e.path);
            assert!(*i != 0 || black(0));
            match raw.kind {
                dir::TYPE_STORAGE => {
                    assert_eq!((raw.start, raw.size), (0, 0), "{}", e.path);
                    let kept = e.path == "/\u{6}Spaces";
                    assert_eq!(times, if kept { (111, 222) } else { (0, 0) });
                    assert_eq!(raw.clsid, if kept { [9; 16] } else { [0; 16] });
                    assert_eq!(raw.state_bits, if kept { 5 } else { 0 });
                }
                dir::TYPE_STREAM => {
                    assert_eq!((raw.clsid, raw.child, times), ([0; 16], FREE, (0, 0)));
                    assert_eq!(raw.start == END_OF_CHAIN, raw.size == 0, "{}", e.path);
                }
                _ => {
                    assert_eq!((raw.clsid, raw.state_bits), ([7; 16], 7));
                    assert_eq!(times, (0, 666));
                }
            }
            seen += 1;
        }
        assert_eq!(seen, 7);
        assert!(validate(file).is_clean());
    }
    // Without a mini stream the root has none to name.
    let c = Writer::new().finish().unwrap();
    let c = open(&c).unwrap();
    assert_eq!((c.dir[0].start, c.dir[0].size), (END_OF_CHAIN, 0));
}
