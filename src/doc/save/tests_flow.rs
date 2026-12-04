//! The whole `.doc` edit flow with real docx ops: twin, docx gate, writer, binary gate, and
//! the password-protected path.

use serde_json::json;

use super::super::test_writer::{sample, Pieces};
use crate::docx::ops::parse_ops;
use crate::edit_docx::{edit_doc_with, edit_docx_bytes, edit_locked_doc_with};
use crate::offcrypto::{lock_new, unlock, Method};

fn ops(
    v: serde_json::Value,
) -> impl FnOnce(&[u8]) -> crate::opc::EResult<crate::edit_docx::DocEdited> {
    move |twin: &[u8]| edit_docx_bytes(twin, &parse_ops(&v)?, false, None, false)
}

fn text(doc: &[u8]) -> String {
    let docx = crate::doc::convert(doc).unwrap().docx;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(docx)).unwrap();
    let mut s = String::new();
    std::io::Read::read_to_string(&mut z.by_name("word/document.xml").unwrap(), &mut s).unwrap();
    s
}

#[test]
fn docx_ops_save_into_the_doc_and_refusals_carry_codes() {
    let doc = sample(Pieces::Unicode);
    let out = edit_doc_with(
        &doc,
        ops(json!([{"op": "set_text", "block": 3, "text": "Tóm tắt năm"}])),
        |_| {},
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!(text(&out.bytes).contains("Tóm tắt năm"));
    assert_eq!(out.report.paragraphs_replaced, 1);
    // The gate catches a damaged binary.
    let e = edit_doc_with(
        &doc,
        ops(json!([{"op": "set_text", "block": 3, "text": "Tóm tắt năm"}])),
        |b| {
            let n = b.len();
            b.truncate(n - 512);
        },
    )
    .err()
    .unwrap();
    assert_eq!(e.code, "gate_bin_rejected");
}

#[test]
fn a_locked_doc_saves_locked_with_the_same_password() {
    let plain = sample(Pieces::Unicode);
    for method in [Method::Rc4, Method::CryptoApi, Method::Xor] {
        let locked = lock_new(&plain, method, "mật khẩu").unwrap();
        let key = unlock(&locked, "mật khẩu").unwrap().key;
        let out = edit_locked_doc_with(
            &locked,
            &key,
            ops(json!([{"op": "set_text", "block": 3, "text": "Đã khoá"}])),
        )
        .unwrap_or_else(|e| panic!("{method:?}: {e}"));
        assert!(crate::doc::convert(&out.bytes).is_err(), "still locked");
        let again = unlock(&out.bytes, "mật khẩu").unwrap().plain;
        assert!(text(&again).contains("Đã khoá"));
    }
}

/// Corpus check, run by hand: `AMBA_DOC_CORPUS` lists `path|password` entries (`;`-separated,
/// password empty for plain files); each file gets its first plain paragraph retyped, and the
/// saved copies go to `AMBA_DOC_DUMP` for the x2t cross-check. Never commits or keeps a file.
#[test]
#[ignore]
fn corpus_retype_first_paragraph() {
    let (Ok(list), Ok(dump)) = (
        std::env::var("AMBA_DOC_CORPUS"),
        std::env::var("AMBA_DOC_DUMP"),
    ) else {
        return;
    };
    for (n, entry) in list.split(';').filter(|e| !e.is_empty()).enumerate() {
        let (path, password) = entry.split_once('|').unwrap_or((entry, ""));
        // `sample:complex` and `sample:stories` stand for the synthetic fixtures.
        let bytes = match path {
            "sample:complex" => sample(Pieces::Complex),
            "sample:stories" => {
                super::super::test_writer::write(&super::super::test_writer::stories_doc())
            }
            _ => std::fs::read(path).unwrap(),
        };
        let (plain, key) = if password.is_empty() {
            (bytes.clone(), None)
        } else {
            let u = unlock(&bytes, password).unwrap();
            (u.plain, Some(u.key))
        };
        let blocks = crate::docx::Document::open(crate::doc::convert(&plain).unwrap().docx)
            .unwrap()
            .content_blocks()
            .unwrap();
        let mut result = Err(crate::doc::SaveError::new("none", "no block"));
        for block in 1..=blocks.min(8) {
            let o = ops(json!([{"op": "set_text", "block": block, "text": "Đã sửa bởi AMBA"}]));
            result = match &key {
                Some(k) => edit_locked_doc_with(&bytes, k, o),
                None => edit_doc_with(&bytes, o, |_| {}),
            };
            if result.is_ok() {
                break;
            }
        }
        match result {
            Ok(out) => {
                let file = format!("{dump}/out-{n}.doc");
                std::fs::write(&file, &out.bytes).unwrap();
                if let Some(k) = &key {
                    let plain = crate::offcrypto::unlock_with(&out.bytes, k).unwrap();
                    std::fs::write(format!("{dump}/out-{n}-plain.doc"), plain).unwrap();
                }
                println!("OK {path} -> {file} {:?}", out.report);
            }
            Err(e) => println!("REFUSED {path}: {e}"),
        }
    }
}
