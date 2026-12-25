use super::*;

const PW: &str = "Mật khẩu 1";

fn xls_plain() -> Vec<u8> {
    crate::xls::test_writer::sample_book()
}
fn doc_plain() -> Vec<u8> {
    crate::doc::test_writer::sample(crate::doc::test_writer::Pieces::Unicode)
}
fn ppt_plain() -> Vec<u8> {
    crate::ppt::test_writer::sample(false)
}

fn stream(bytes: &[u8], name: &str) -> Vec<u8> {
    crate::cfb::Compound::open(bytes, &crate::cfb::Limits::default())
        .unwrap()
        .stream(name)
        .unwrap()
}

fn round_trip(plain: &[u8], method: Method, password: &str, streams: &[&str]) -> Vec<u8> {
    let locked = lock_new(plain, method, password).unwrap();
    assert_eq!(lock_of(&locked).map(|l| l.method), Some(method));
    assert_eq!(lock_of(plain), None);
    for s in streams {
        assert_ne!(stream(&locked, s), stream(plain, s), "{s} still plain");
    }
    assert_eq!(
        unlock(&locked, "wrong").err(),
        Some(CryptoError::WrongPassword)
    );
    let u = unlock(&locked, password).unwrap();
    for s in streams {
        assert_eq!(stream(&u.plain, s), stream(plain, s), "{s} after unlock");
    }
    assert_eq!(
        relock(&u.plain, &u.key).unwrap(),
        locked,
        "relock is byte-identical"
    );
    assert_eq!(unlock_with(&locked, &u.key).unwrap(), u.plain);
    assert_eq!(header_id(&locked), Some(u.key.header_id()));
    locked
}

#[test]
fn xls_round_trips_every_method() {
    let plain = xls_plain();
    for m in [Method::Xor, Method::Rc4, Method::CryptoApi] {
        let locked = round_trip(&plain, m, PW, &[]);
        let (a, b) = (stream(&locked, "Workbook"), stream(&plain, "Workbook"));
        assert_eq!(a.len(), b.len() + 4 + super::xls::new_header(m, PW).0.len());
        let u = unlock(&locked, PW).unwrap();
        assert_eq!(stream(&u.plain, "Workbook"), b);
        assert!(crate::xls::convert(&u.plain).is_ok());
    }
}

#[test]
fn xls_relock_moves_sheet_offsets() {
    let plain = xls_plain();
    let locked = lock_new(&plain, Method::CryptoApi, PW).unwrap();
    let u = unlock(&locked, PW).unwrap();
    let names = |b: &[u8]| {
        let book =
            crate::xlsx::read::Workbook::from_bytes(crate::xls::to_xlsx(b).unwrap()).unwrap();
        book.sheet_names()
    };
    assert_eq!(names(&u.plain), names(&plain));
}

#[test]
fn default_password_opens_without_prompt() {
    let locked = lock_new(&xls_plain(), Method::Rc4, DEFAULT_XLS_PASSWORD).unwrap();
    let u = unlock_default(&locked).unwrap();
    assert!(u.key.is_default_password());
    let typed = unlock(&locked, DEFAULT_XLS_PASSWORD).unwrap();
    assert!(typed.key.is_default_password());
    assert!(unlock_default(&lock_new(&xls_plain(), Method::Rc4, PW).unwrap()).is_none());
    let doc = lock_new(&doc_plain(), Method::Rc4, DEFAULT_XLS_PASSWORD).unwrap();
    assert!(
        unlock_default(&doc).is_none(),
        "the default password is Excel's only"
    );
}

#[test]
fn doc_round_trips_every_method() {
    let plain = doc_plain();
    for m in [Method::Xor, Method::Rc4, Method::CryptoApi] {
        let locked = round_trip(&plain, m, PW, &[]);
        assert_eq!(
            crate::doc::convert(&locked).err(),
            Some(crate::doc::DocError::Encrypted)
        );
        let u = unlock(&locked, PW).unwrap();
        let a = crate::doc::convert(&u.plain).unwrap().docx;
        let b = crate::doc::convert(&plain).unwrap().docx;
        assert!(!a.is_empty() && !b.is_empty(), "{m:?}");
        assert_eq!(docx_text(&a), docx_text(&b), "{m:?}");
    }
}

fn docx_text(pkg: &[u8]) -> String {
    use std::io::Read;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(pkg)).unwrap();
    let mut s = String::new();
    zip.by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut s)
        .unwrap();
    s
}

#[test]
fn ppt_round_trips_cryptoapi() {
    let plain = ppt_plain();
    let locked = round_trip(&plain, Method::CryptoApi, PW, &["Pictures"]);
    assert_eq!(
        crate::ppt::convert(&locked).err(),
        Some(crate::ppt::PptError::Encrypted)
    );
    let u = unlock(&locked, PW).unwrap();
    let a = crate::ppt::convert(&u.plain).unwrap();
    let b = crate::ppt::convert(&plain).unwrap();
    assert_eq!(a.report.slides, b.report.slides);
    assert_eq!(a.report.missing_pictures, b.report.missing_pictures);
}

#[test]
fn tampered_verifier_is_refused() {
    for (plain, m) in [
        (xls_plain(), Method::Rc4),
        (xls_plain(), Method::CryptoApi),
        (doc_plain(), Method::CryptoApi),
        (ppt_plain(), Method::CryptoApi),
    ] {
        let locked = lock_new(&plain, m, PW).unwrap();
        let header = unlock(&locked, PW).unwrap().key.header.clone();
        let at = locked
            .windows(header.len())
            .position(|w| w == header)
            .unwrap();
        let mut bad = locked.clone();
        bad[at + header.len() - 1] ^= 0x01;
        assert_eq!(
            unlock(&bad, PW).err(),
            Some(CryptoError::WrongPassword),
            "{m:?}"
        );
    }
}

#[test]
fn key_of_another_file_is_refused() {
    let a = lock_new(&xls_plain(), Method::Rc4, PW).unwrap();
    let b = lock_new(&xls_plain(), Method::Rc4, "other").unwrap();
    let ka = unlock(&a, PW).unwrap().key;
    assert_eq!(unlock_with(&b, &ka).err(), Some(CryptoError::KeyMismatch));
    assert!(format!("{ka:?}").find("secret").is_none());
}

#[test]
fn mutated_inputs_never_panic() {
    let files = [
        lock_new(&xls_plain(), Method::CryptoApi, PW).unwrap(),
        lock_new(&xls_plain(), Method::Xor, PW).unwrap(),
        lock_new(&doc_plain(), Method::Rc4, PW).unwrap(),
        lock_new(&ppt_plain(), Method::CryptoApi, PW).unwrap(),
    ];
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for i in 0..4000 {
        let mut f = files[i % files.len()].clone();
        for _ in 0..1 + next() % 8 {
            let at = (next() as usize) % f.len();
            f[at] = next() as u8;
        }
        if i % 7 == 0 {
            f.truncate((next() as usize) % f.len());
        }
        let _ = lock_of(&f);
        if let Ok(u) = unlock(&f, PW) {
            let _ = relock(&u.plain, &u.key);
        }
    }
}

/// Apache POI encrypted samples in the uncommitted local cache (D6): run with
/// `cargo test -p amba-office offcrypto::tests::poi_corpus -- --ignored --nocapture`.
#[test]
#[ignore]
fn poi_corpus() {
    let dir = std::path::Path::new(&std::env::var("HOME").unwrap())
        .join(".cache/amba-corpora/poi-encrypted");
    let cases: &[(&str, &[&str])] = &[
        ("xor-encryption-abc.xls", &["abc"]),
        ("password.xls", &["password"]),
        ("35897-type4.xls", &["freedom"]),
        ("password_tika_binaryrc4.doc", &["tika"]),
        ("password_password_cryptoapi.doc", &["password"]),
        ("Password_Protected-hello.ppt", &["hello"]),
        ("Password_Protected-56-hello.ppt", &["hello"]),
        (
            "Password_Protected-np-hello.ppt",
            &["hello", "/01Hannes Ruescher/01"],
        ),
        ("cryptoapi-proc2356.ppt", &["crypto"]),
    ];
    for (name, passwords) in cases {
        let Ok(bytes) = std::fs::read(dir.join(name)) else {
            continue;
        };
        let lock = lock_of(&bytes);
        let mut result = format!("{name}: {lock:?} ");
        for pw in *passwords {
            match unlock(&bytes, pw) {
                Ok(u) => {
                    let opened = match lock.map(|l| l.format) {
                        Some(Format::Xls) => crate::xls::convert(&u.plain)
                            .map(|c| format!("{} unsupported", c.report.unsupported.len()))
                            .map_err(|e| e.to_string()),
                        Some(Format::Doc) => crate::doc::convert(&u.plain)
                            .map(|c| {
                                let t = docx_text(&c.docx);
                                let i = t.find("<w:t").unwrap_or(0);
                                t[i..].chars().take(160).collect::<String>()
                            })
                            .map_err(|e| e.to_string()),
                        _ => crate::ppt::convert(&u.plain)
                            .map(|c| {
                                format!(
                                    "{} slides, {} missing pictures",
                                    c.report.slides, c.report.missing_pictures
                                )
                            })
                            .map_err(|e| e.to_string()),
                    };
                    let again = relock(&u.plain, &u.key)
                        .ok()
                        .and_then(|r| unlock(&r, pw).ok())
                        .map(|v| v.plain == u.plain);
                    result +=
                        &format!("unlocked with {pw:?} -> {opened:?}, relock round trip {again:?}");
                    break;
                }
                Err(e) => result += &format!("{pw:?}: {e}; "),
            }
        }
        println!("{result}");
    }
}

fn set_d1(text: &str) -> Vec<crate::xlsx::ops::Op> {
    serde_json::from_value(serde_json::json!([
        { "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "D1", "value": text }] }
    ]))
    .unwrap()
}

fn d1(xls: &[u8]) -> String {
    use crate::xlsx::read::{Formulas, Value, Workbook};
    let wb = Workbook::from_bytes(crate::xls::to_xlsx(xls).unwrap()).unwrap();
    let s = wb.sheet("Data", Formulas::Cached).unwrap();
    match s.cell(0, 3).map(|c| c.value) {
        Some(Value::Text(t)) => t.to_string(),
        other => format!("{other:?}"),
    }
}

#[test]
fn locked_xls_edit_keeps_the_password() {
    for m in [Method::Xor, Method::Rc4, Method::CryptoApi] {
        let locked = lock_new(&xls_plain(), m, PW).unwrap();
        let key = unlock(&locked, PW).unwrap().key;
        let out =
            crate::edit::edit_locked_xls_with(&locked, &key, &set_d1("đã sửa"), |_| Ok(()))
                .unwrap();
        assert_eq!(lock_of(&out.bytes).map(|l| l.method), Some(m));
        assert_eq!(header_id(&out.bytes), header_id(&locked));
        assert!(
            crate::xls::convert(&out.bytes).is_err(),
            "still asks for the password"
        );
        let back = unlock(&out.bytes, PW).unwrap();
        assert_eq!(d1(&back.plain), "đã sửa");
    }
}

#[test]
fn default_password_workbook_edits_without_prompt() {
    let locked = lock_new(&xls_plain(), Method::CryptoApi, DEFAULT_XLS_PASSWORD).unwrap();
    assert!(crate::xls::convert(&locked).is_ok(), "opens with no prompt");
    let out = crate::edit::edit_xls_bytes(&locked, &set_d1("ok")).unwrap();
    assert!(
        unlock_default(&out.bytes).is_some(),
        "keeps the default password"
    );
    assert_eq!(d1(&out.bytes), "ok");
}

#[test]
fn relock_gate_refuses_a_different_workbook() {
    let locked = lock_new(&xls_plain(), Method::Rc4, PW).unwrap();
    let u = unlock(&locked, PW).unwrap();
    assert!(crate::gate_bin::verify_relock(&u.plain, &locked, &u.key).ok);
    let other = crate::edit::edit_xls_bytes(&u.plain, &set_d1("x"))
        .unwrap()
        .bytes;
    let r = crate::gate_bin::verify_relock(&other, &locked, &u.key);
    assert!(
        !r.ok && r.problems[0].contains("different workbook"),
        "{:?}",
        r.problems
    );
    let r = crate::gate_bin::verify_relock(&u.plain, &u.plain, &u.key);
    assert!(!r.ok && r.problems[0].contains("lost its password"));
}

fn ppt_edit(
    ops: serde_json::Value,
) -> impl FnOnce(&[u8]) -> crate::opc::EResult<(Vec<u8>, crate::pptx::ops::DeckScope)> {
    move |twin| {
        let ops = crate::pptx::ops::parse_ops(&ops)?;
        let inputs = crate::pptx::apply::Inputs::default();
        let e = crate::edit_pptx::edit_with(twin, &ops, &inputs, false, |_| Ok(()))?;
        Ok((e.bytes, e.scope))
    }
}

/// The twin of `ppt` and the id of slide 1's first shape (the title).
fn ppt_title(ppt: &[u8]) -> (Vec<u8>, u32) {
    let twin = crate::ppt::convert(ppt).unwrap().pptx;
    let mut d = crate::pptx::Deck::open(twin.clone()).unwrap();
    let part = d.slide(1).unwrap().part;
    let root = &d.doc(&part).unwrap().root;
    let sp = crate::pptx::shapes::sp_tree(root)
        .unwrap()
        .els()
        .find(|e| e.local() == "sp")
        .unwrap();
    (twin, crate::pptx::shapes::shape_id(sp).unwrap())
}

#[test]
fn locked_ppt_edit_keeps_the_password() {
    let plain = ppt_plain();
    let (_, id) = ppt_title(&plain);
    for method in [Method::CryptoApi, Method::Rc4] {
        let Ok(locked) = lock_new(&plain, method, PW) else {
            continue;
        };
        let key = unlock(&locked, PW).unwrap().key;
        let ops = serde_json::json!([{ "op": "set_text", "slide": 1, "shape_id": id, "text": "Đã khoá" }]);
        let out = crate::edit_pptx::edit_locked_ppt_with(&locked, &key, ppt_edit(ops)).unwrap();
        assert_eq!(lock_of(&out.bytes), Some(key.lock()), "{}", method.name());
        assert_eq!(header_id(&out.bytes), Some(key.header_id()));
        assert_eq!(
            crate::ppt::convert(&out.bytes).err(),
            Some(crate::ppt::PptError::Encrypted)
        );
        let (twin, _) = ppt_title(&unlock(&out.bytes, PW).unwrap().plain);
        let text = crate::pptx::para_edit::paragraph_text(&twin, 1, id, 0).unwrap();
        assert_eq!(text, "Đã khoá");
    }
}

#[test]
fn locked_ppt_edit_with_another_files_key_writes_nothing() {
    let a = lock_new(&ppt_plain(), Method::CryptoApi, PW).unwrap();
    let b = lock_new(&ppt_plain(), Method::CryptoApi, "khác").unwrap();
    let key = unlock(&b, "khác").unwrap().key;
    let ops = serde_json::json!([{ "op": "set_notes", "slide": 1, "text": "x" }]);
    let err = crate::edit_pptx::edit_locked_ppt_with(&a, &key, ppt_edit(ops)).err();
    assert_eq!(err.map(|e| e.code), Some("crypto_key_mismatch"));
}

/// The file says that it is encrypted before it says how.
#[test]
fn a_protection_that_cannot_be_read_is_one() {
    let change = |file: &[u8], name: &str, change: &dyn Fn(&mut Vec<u8>)| {
        let compound = crate::cfb::Compound::open(file, &crate::cfb::Limits::default()).unwrap();
        let mut bytes = compound.stream(name).unwrap();
        change(&mut bytes);
        let mut out = crate::cfb::Writer::copy_of(&compound).unwrap();
        out.replace(name, bytes);
        out.finish().unwrap()
    };
    for plain in [xls_plain(), doc_plain(), ppt_plain()] {
        assert!(!is_protected(&plain));
        assert!(is_protected(
            &lock_new(&plain, Method::CryptoApi, PW).unwrap()
        ));
        assert!(!is_protected(&plain[..plain.len() / 2]));
    }
    let xls = lock_new(&xls_plain(), Method::CryptoApi, PW).unwrap();
    let at = |s: &[u8]| s.windows(2).position(|w| w == [0x2F, 0]).unwrap();
    let kind = change(&xls, "Workbook", &|s| {
        let at = at(s);
        s[at + 4] = 9;
    });
    let cut = change(&xls, "Workbook", &|s| s.truncate(s.len() - 5));
    // The stream of an older version.
    let mut book = crate::cfb::Writer::new();
    book.stream("Book", stream(&xls, "Workbook"));
    let book = book.finish().unwrap();
    let doc = lock_new(&doc_plain(), Method::CryptoApi, PW).unwrap();
    let doc = change(&doc, "WordDocument", &|s| s[0x0E..0x12].fill(0xFF));
    let ppt = lock_new(&ppt_plain(), Method::CryptoApi, PW).unwrap();
    let ppt = change(&ppt, "Current User", &|s| s[16..20].fill(0xFF));
    for file in [kind, cut, book, doc, ppt] {
        assert_eq!(lock_of(&file), None);
        assert!(is_protected(&file));
    }
}
