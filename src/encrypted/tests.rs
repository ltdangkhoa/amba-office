//! Files that other software encrypted, damaged ones, and headers that ask for too much.
//!
//! The published examples ([MS-OFFCRYPTO] 3.8 and 3.11) name no password, so they prove that the
//! header is read, and no more.

use std::sync::atomic::{AtomicU32, Ordering};

use super::info::{decode_base64, parse, Info};
use super::test_support::*;
use super::*;
use crate::cfb::Writer;

const DOCUMENT: &str = "c1d4e9e32ca75af142fc5650bad9f21a5ce9a1e74931118fecc61acfe9d41a51";
const WORKBOOK: &str = "5c70b8ad2f5b2ee86ab0477b64f34fa2f0bab61be51820824381ceb0b8dabf7b";

/// The vector with `old` in its header replaced.
fn header(vector: &[u8], old: &str, new: &str) -> Vec<u8> {
    let (info, package) = streams(vector);
    let xml = std::str::from_utf8(&info[8..]).unwrap();
    assert!(xml.contains(old), "{old}");
    let xml = xml.replacen(old, new, 1);
    file_of(&[&info[..8], xml.as_bytes()].concat(), &package)
}

fn open_with(bytes: &[u8], password: &str) -> Result<Unlocked, Error> {
    unlock(bytes, password, &Limits::default())
}

fn error(bytes: &[u8]) -> Error {
    open_with(bytes, PASSWORD).err().expect("an error")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn files_of_other_software_open_with_their_password_and_with_the_key() {
    for (vector, content) in [
        (SHA512, DOCUMENT),
        (SHA1, WORKBOOK),
        (MIXED, WORKBOOK),
        (STANDARD, WORKBOOK),
        (STANDARD_256, WORKBOOK),
    ] {
        let bytes = file(vector);
        assert!(is_encrypted(&bytes));
        let open = open_with(&bytes, PASSWORD).unwrap();
        assert_eq!(hex(&Sha256::digest(&open.package)), content);
        let limits = Limits::default();
        assert_eq!(open.key.header_id(), header_id(&bytes, &limits).unwrap());
        assert!(unlock_with(&bytes, &open.key, &limits).unwrap() == open.package);
        for wrong in ["", "Mật khẩu 13", "mật khẩu 12", &"x".repeat(256)] {
            assert_eq!(open_with(&bytes, wrong).err(), Some(Error::WrongPassword));
        }
        let shown = format!("{:?}", open.key);
        assert_eq!(shown, "Key { .. }");
    }
    let key = open_with(&file(SHA1), PASSWORD).unwrap().key;
    let other = unlock_with(&file(MIXED), &key, &Limits::default());
    assert_eq!(other, Err(Error::KeyMismatch));
}

/// An edited package goes back under its password: our own reading is proved above on files of
/// other software, so it can be the judge here.
#[test]
fn an_edited_package_is_encrypted_as_before() {
    let limits = Limits::default();
    for vector in [SHA512, SHA1, MIXED, STANDARD, STANDARD_256] {
        // With a stream this module does not know.
        let mut w = Writer::copy_of(&Compound::open(&file(vector), &Default::default()).unwrap());
        w.as_mut().unwrap().stream("Other", b"kept".to_vec());
        let original = w.unwrap().finish().unwrap();
        let open = open_with(&original, PASSWORD).unwrap();
        for len in [open.package.len(), 0, 1, 14, 15, 4094, 4095, 8190] {
            // Whole blocks, whole segments, and one byte more or less.
            let package = [b"PK", &vec![7; len][..]].concat();
            let locked = relock(&package, &original, &open.key, &limits).unwrap();
            let again = open_with(&locked, PASSWORD).unwrap();
            assert!(again.package == package, "{len}");
            assert_eq!(again.key.header_id(), open.key.header_id());
            assert!(unlock_with(&locked, &open.key, &limits).unwrap() == package);
            assert_eq!(open_with(&locked, "x").err(), Some(Error::WrongPassword));
            assert_eq!(header_id(&locked, &limits), header_id(&original, &limits));
            let new = Compound::open(&locked, &Default::default()).unwrap();
            assert_eq!(new.stream("Other").unwrap(), b"kept");
        }
    }
    let key = open_with(&file(SHA1), PASSWORD).unwrap().key;
    let other = relock(b"PK", &file(MIXED), &key, &limits);
    assert_eq!(other, Err(Error::KeyMismatch));
    let plain = relock(b"PK", b"PK", &key, &limits);
    assert_eq!(plain, Err(Error::NotEncrypted));
}

/// No key, salt or checksum of the content is used twice; what belongs to the password and what
/// this module does not know stays.
#[test]
fn an_agile_file_gets_new_random_values_with_each_save() {
    let limits = Limits::default();
    let original = file(SHA1);
    let open = open_with(&original, PASSWORD).unwrap();
    let agile = |bytes: &[u8]| {
        let file = Compound::open(bytes, &Default::default()).unwrap();
        let info = file.stream(INFO).unwrap();
        let Info::Agile(a) = parse(&info).unwrap() else {
            panic!("agile");
        };
        (a, String::from_utf8(info[8..].to_vec()).unwrap())
    };
    let save = || relock(&open.package, &original, &open.key, &limits).unwrap();
    let ((a, a_xml), (b, _), (old, old_xml)) = (agile(&save()), agile(&save()), agile(&original));
    for (x, y) in [(&a, &b), (&a, &old), (&b, &old)] {
        assert_ne!(x.content.salt, y.content.salt);
        assert_ne!(x.password.content_key, y.password.content_key);
        assert_ne!(x.hmac_key, y.hmac_key);
        assert_ne!(x.hmac_value, y.hmac_value);
        let key = |a: &Agile| a.content_key(&open.key.secret).unwrap().bytes().to_vec();
        assert_ne!(key(x), key(y));
        assert_eq!(x.password.salt, y.password.salt);
        assert_eq!(x.password.verifier, y.password.verifier);
    }
    assert_eq!(a_xml.len(), old_xml.len(), "only values are replaced");

    // The key stays where a certificate holds it too, and so does the element of that.
    let certificate =
        "<keyEncryptor uri=\"c\"><c:encryptedKey encryptedKeyValue='kept' /></keyEncryptor>";
    let two = header(
        SHA1,
        "<keyEncryptors>",
        &format!("<keyEncryptors>{certificate}"),
    );
    let saved = relock(&open.package, &two, &open.key, &limits).unwrap();
    let (saved, xml) = agile(&saved);
    assert_eq!(saved.password.content_key, old.password.content_key);
    assert_ne!(saved.content.salt, old.content.salt);
    assert!(xml.contains(certificate));

    // The same for a way to open the file that this module does not know.
    let unknown = "<keyEncryptor uri=\"u\"><u:sealedKey value='kept' /></keyEncryptor>";
    for at in ["<keyEncryptors>", "</keyEncryptors>"] {
        let with = match at.starts_with("</") {
            true => format!("{unknown}{at}"),
            false => format!("{at}{unknown}"),
        };
        let two = header(SHA1, at, &with);
        let saved = relock(&open.package, &two, &open.key, &limits).unwrap();
        let (saved, xml) = agile(&saved);
        assert_eq!(saved.password.content_key, old.password.content_key);
        assert_ne!(saved.content.salt, old.content.salt);
        assert!(xml.contains(unknown));
    }

    // A byte order mark before the header stays.
    let mark = header(SHA1, "<?xml", "\u{feff}<?xml");
    let opened = open_with(&mark, PASSWORD).unwrap();
    let saved = relock(&opened.package, &mark, &opened.key, &limits).unwrap();
    assert!(agile(&saved).1.starts_with("\u{feff}<?xml"));
    assert!(open_with(&saved, PASSWORD).unwrap().package == open.package);

    // The name of a value inside another one: refused, not saved as a file that does not open.
    let odd = header(SHA1, "<keyData ", "<keyData note=' saltValue=\"\" ' ");
    let refused = relock(&open.package, &odd, &open.key, &limits);
    assert!(matches!(refused, Err(Error::Damaged(_))), "{refused:?}");
}

#[test]
fn a_new_password_opens_its_file_only() {
    for agile in [true, false] {
        let one = test_writer::lock_new(b"PK one", "khoá 1", agile).unwrap();
        let two = test_writer::lock_new(b"PK two", "khoá 1", agile).unwrap();
        let open = open_with(&one, "khoá 1").unwrap();
        assert_eq!(open.package, b"PK one");
        assert_eq!(open_with(&one, "khoá 2").err(), Some(Error::WrongPassword));
        let other = unlock_with(&two, &open.key, &Limits::default());
        assert_eq!(other, Err(Error::KeyMismatch));
    }
}

#[test]
fn a_file_without_a_password_is_told_apart() {
    let mut w = Writer::new();
    w.stream("Workbook", vec![0; 64]);
    for bytes in [&w.finish().unwrap()[..], b"PK\x03\x04", b""] {
        assert!(!is_encrypted(bytes));
        assert_eq!(error(bytes), Error::NotEncrypted);
    }
}

/// Any changed bit of an agile file is found, and is not called a wrong password.
#[test]
fn changed_content_is_damaged_not_a_wrong_password() {
    let (info, package) = streams(SHA1);
    for at in [0, 7, 8, 500, package.len() - 1] {
        let mut changed = package.clone();
        changed[at] ^= 1;
        let e = error(&file_of(&info, &changed));
        assert!(matches!(e, Error::Damaged(_)), "{at}: {e:?}");
    }
    for cut in [0, 7, 8, 24, package.len() - 1] {
        let e = error(&file_of(&info, &package[..cut]));
        assert!(matches!(e, Error::Damaged(_)), "{cut}: {e:?}");
    }
}

/// Without a checksum a changed file opens when its start is whole. Its size is checked.
#[test]
fn a_changed_standard_file_is_damaged_or_a_broken_package() {
    let (info, package) = streams(STANDARD);
    let with = |change: &dyn Fn(&mut Vec<u8>)| {
        let mut changed = package.clone();
        change(&mut changed);
        open_with(&file_of(&info, &changed), PASSWORD).map(|o| o.package)
    };
    let damaged = |r| matches!(r, Err(Error::Damaged(_)));
    assert!(damaged(with(&|p| p[9] ^= 1)), "the first block");
    assert!(damaged(with(&|p| p.truncate(7))));
    assert!(damaged(with(&|p| p.truncate(40))), "shorter than it says");
    assert!(damaged(with(&|p| p[7] = 0xFF)), "2^63 bytes");
    assert!(damaged(with(&|p| p[..8].fill(0))), "nothing in it");
    let late = with(&|p| p[8 + 700] ^= 1).unwrap();
    let limits = crate::zip_limits::Limits::default();
    let e = crate::zip_limits::read_all_limited(&late, &limits);
    assert!(e.is_err(), "whoever reads the package finds it");
}

#[test]
fn what_a_header_may_ask_for_is_bounded() {
    let rounds = "spinCount=\"1000\"";
    let many = header(SHA1, rounds, "spinCount=\"10000001\"");
    assert!(matches!(error(&many), Error::Limit(_)));
    let few = Limits::default().with_max_spin_count(999);
    let e = unlock(&file(SHA1), PASSWORD, &few).err();
    assert!(matches!(e, Some(Error::Limit(_))));
    let small = Limits::default().with_max_input_bytes(100);
    let e = unlock(&file(SHA1), PASSWORD, &small).err();
    assert!(matches!(e, Some(Error::Limit(_))));

    let salt = header(SHA1, "saltSize=\"16\"", "saltSize=\"65536\"");
    assert!(matches!(error(&salt), Error::Limit(_)));
    let (info, package) = streams(SHA1);
    let long = [&info[..], &vec![b' '; info::MAX_BYTES as usize]].concat();
    assert!(matches!(error(&file_of(&long, &package)), Error::Limit(_)));

    for (old, new) in [
        ("saltSize=\"16\"", "saltSize=\"15\""),
        ("saltSize=\"16\"", "saltSize=\"-1\""),
        ("blockSize=\"16\"", "blockSize=\"0\""),
        ("hashSize=\"20\"", "hashSize=\"64\""),
        (rounds, "spinCount=\"4294967296\""),
        ("saltValue=\"", "saltValue=\"*"),
        ("encryptedHmacKey=\"", "encryptedHmacKey=\"\" x=\""),
        ("encryptedKeyValue=\"", "encryptedKeyValue=\"AAAA\" x=\""),
        ("encryptedVerifierHashInput=", "other="),
        ("<keyData", "<other"),
        ("p:encryptedKey", "p:other"),
        ("<keyData ", "<keyData a= "),
    ] {
        let e = error(&header(SHA1, old, new));
        assert!(matches!(e, Error::Damaged(_)), "{new}: {e:?}");
    }
}

#[test]
fn other_encryption_is_refused_by_name() {
    let name = |e: Error| match e {
        Error::Unsupported(name) => name,
        e => panic!("{e:?}"),
    };
    for (old, new, named) in [
        ("\"AES\"", "\"DES\"", "cipher DES with ChainingModeCBC"),
        ("ModeCBC", "ModeCFB", "cipher AES with ChainingModeCFB"),
        ("\"SHA1\"", "\"WHIRLPOOL\"", "hash WHIRLPOOL"),
        ("keyBits=\"128\"", "keyBits=\"40\"", "a key of 40 bits"),
        ("spinCount", "other", "opens with a certificate only"),
        ("dataIntegrity", "other", "no checksum of the content"),
    ] {
        assert_eq!(name(error(&header(SHA1, old, new))), named);
    }
    let (info, package) = streams(STANDARD);
    let with = |at: usize, new: u8| {
        let mut info = info.clone();
        info[at] = new;
        name(error(&file_of(&info, &package)))
    };
    assert_eq!(with(2, 3), "extensible encryption");
    assert_eq!(with(2, 9), "version 4.9");
    assert_eq!(with(12, 0x04), "RC4");
    assert_eq!(with(12, 0x34), "a cipher from elsewhere");
    assert_eq!(with(20, 0x01), "cipher 0x6601 with 128 bits");
    assert_eq!(with(24, 0x0C), "hash 0x800c");
}

#[test]
fn every_cut_of_a_header_is_an_error() {
    for vector in [SHA1, STANDARD] {
        let (info, _) = streams(vector);
        // After the last field of the agile header come closing tags alone.
        let last = info.windows(16).position(|w| w == b"</keyEncryptor><");
        for n in 0..info.len() {
            assert!(
                parse(&info[..n]).is_err() || Some(n) >= last && last.is_some(),
                "{n}"
            );
        }
    }
}

/// The hashing stops soon after the token is cancelled.
#[test]
fn hashing_a_password_can_be_cancelled() {
    let looks = AtomicU32::new(0);
    let stop = || looks.fetch_add(1, Ordering::Relaxed) == 2;
    let r = HashAlg::Sha512.spin(b"salt", b"password", u32::MAX, &stop);
    assert_eq!(r.err(), Some(Error::Cancelled));
    let cancel = Cancel::new();
    cancel.cancel();
    let limits = Limits::default().with_cancel(cancel);
    for vector in [SHA1, STANDARD] {
        let r = unlock(&file(vector), PASSWORD, &limits);
        assert_eq!(r.err(), Some(Error::Cancelled));
    }
}

/// [MS-OFFCRYPTO] 3.11 (agile) and 3.8 (standard).
#[test]
fn the_published_headers_read() {
    let xml = concat!(
        r#"<encryption xmlns="http://schemas.microsoft.com/office/2006/encryption">"#,
        r#"<keyData saltSize="16" blockSize="16" keyBits="128" hashSize="20" "#,
        r#"cipherAlgorithm="AES" cipherChaining="ChainingModeCBC" hashAlgorithm="SHA1" "#,
        r#"saltValue="/a4iWqPyIvE2cUolJMKrIw=="/>"#,
        r#"<dataIntegrity encryptedHmacKey="AAAAAAAAAAAAAAAAAAAAAA==" "#,
        r#"encryptedHmacValue="AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="/>"#,
        r#"<keyEncryptors><keyEncryptor><p:encryptedKey spinCount="100000" saltSize="16" "#,
        r#"blockSize="16" keyBits="128" hashSize="20" cipherAlgorithm="AES" "#,
        r#"cipherChaining="ChainingModeCBC" hashAlgorithm="SHA1" "#,
        r#"saltValue="pps6B1bmqCFXgopsm1rWnQ==" "#,
        r#"encryptedVerifierHashInput="JYU4Q0u2BhqzQA5D4J/voA==" "#,
        r#"encryptedVerifierHashValue="eB2jX5mvhBJ+9O7ffC+6X2Mydz2glHOXx0T9Pn6nK+w=" "#,
        r#"encryptedKeyValue="2F86HG+xV3nGa27DElgqgw=="/></keyEncryptor></keyEncryptors>"#,
        r#"</encryption>"#
    );
    let info = [&[4, 0, 4, 0, 0x40, 0, 0, 0], xml.as_bytes()].concat();
    let Info::Agile(a) = parse(&info).unwrap() else {
        panic!("agile");
    };
    assert_eq!((a.password.spin_count, a.password.key_bytes), (100_000, 16));
    assert_eq!(hex(&a.password.salt), "a69b3a0756e6a82157828a6c9b5ad69d");

    let words = |w: &[u32]| w.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<_>>();
    let salt = [
        0x92, 0x25, 0x50, 0xF6, 0xB6, 0x4F, 0xFE, 0x5B, 0xD3, 0x96, 0xDF, 0x5E, 0xE9, 0x17, 0xDA,
        0x3A,
    ];
    let info = [
        &[3, 0, 2, 0][..],
        &words(&[0x24, 34, 0x24, 0, 0x660E, 0x8004, 128, 0x18, 0, 0]),
        &[0, 0],
        &words(&[16]),
        &salt,
        &[1; 16],
        &words(&[20]),
        &[2; 32],
    ]
    .concat();
    let Info::Standard(s) = parse(&info).unwrap() else {
        panic!("standard");
    };
    assert_eq!((s.salt, s.key_bytes), (salt, 16));
    assert_eq!((s.verifier, s.verifier_hash), ([1; 16], [2; 32]));
}

#[test]
fn base64_reads_as_written_and_nothing_else() {
    for (text, bytes) in [
        ("", ""),
        ("Zg==", "f"),
        ("Zm8=", "fo"),
        ("Zm 9v\nYg==", "foob"),
    ] {
        assert_eq!(decode_base64(text).as_deref(), Some(bytes.as_bytes()));
    }
    assert_eq!(decode_base64("+/+/"), Some(vec![0xFB, 0xFF, 0xBF]));
    for bad in ["Z", "Zg", "Zg=", "Zg=a", "====", "Zm9*", "Zg==Zg=="] {
        assert_eq!(decode_base64(bad), None, "{bad}");
    }
}

/// Public files that Office and others encrypted, when the corpus is there.
#[test]
#[ignore = "needs AMBA_ENCRYPTED_CORPUS, the folder spreadsheet of the public test files"]
fn public_files_open() {
    let dir = std::path::PathBuf::from(std::env::var_os("AMBA_ENCRYPTED_CORPUS").unwrap());
    for (name, password, size, starts) in [
        ("protected_passtika.xlsb", "tika", 7_678, "abed0581098be94d"),
        ("protected_passtika.xlsx", "tika", 8_230, "2bf260af678ac1b9"),
        (
            "58616.xlsx",
            DEFAULT_WORKBOOK_PASSWORD,
            120_332,
            "2f5bc342ad84b8c4",
        ),
    ] {
        let bytes = std::fs::read(dir.join(name)).unwrap();
        let open = open_with(&bytes, password).unwrap();
        assert_eq!(open.package.len(), size, "{name}");
        let is = hex(&Sha256::digest(&open.package));
        assert!(is.starts_with(starts), "{name}: {is}");
        assert_eq!(open_with(&bytes, "x").err(), Some(Error::WrongPassword));
        let saved = relock(b"PK saved", &bytes, &open.key, &Limits::default()).unwrap();
        assert_eq!(open_with(&saved, password).unwrap().package, b"PK saved");
    }
}

/// How long the most rounds take: `cargo test --release -- --ignored --nocapture the_most_rounds`.
#[test]
#[ignore = "a measurement"]
fn the_most_rounds() {
    let n = Limits::default().max_spin_count;
    for alg in [
        HashAlg::Sha1,
        HashAlg::Sha256,
        HashAlg::Sha384,
        HashAlg::Sha512,
    ] {
        let started = std::time::Instant::now();
        alg.spin(&[1; 16], &[2; 24], n, &|| false).unwrap();
        println!("{alg:?} {n} rounds {:?}", started.elapsed());
    }
}

/// A whole file with the storages Office writes beside the content, made by `vectors/make.py`.
const OFFICE: &[u8] = include_bytes!("vectors/office.bin");

/// Saving keeps them, and writes their directory entries as [MS-CFB] 2.6.1 asks.
#[test]
fn the_storages_of_office_stay_whole() {
    let limits = Limits::default();
    let open = open_with(OFFICE, PASSWORD).unwrap();
    assert_eq!(hex(&Sha256::digest(&open.package)), WORKBOOK);
    let saved = relock(&open.package, OFFICE, &open.key, &limits).unwrap();
    let (old, new) = (
        Compound::open(OFFICE, &Default::default()).unwrap(),
        Compound::open(&saved, &Default::default()).unwrap(),
    );
    let paths = |c: &Compound| c.entries().map(|e| e.path.clone()).collect::<Vec<_>>();
    assert_eq!(paths(&old), paths(&new));
    for path in paths(&old).iter().filter(|p| p.contains("DataSpaces")) {
        assert_eq!(old.stream(path).ok(), new.stream(path).ok(), "{path}");
    }
    // The directory is the first chain of what the writer makes.
    let mut storages = 0;
    for e in saved[512..].chunks(128).take(paths(&new).len()) {
        if e[66] == 1 {
            storages += 1;
            assert_eq!(e[116..128], [0; 12]);
        }
    }
    assert_eq!(storages, 4);
    if let Some(path) = std::env::var_os("AMBA_RELOCKED") {
        // For `make.py FILE`.
        std::fs::write(path, saved).unwrap();
    }
}
