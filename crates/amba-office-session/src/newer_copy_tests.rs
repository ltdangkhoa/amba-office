//! Copies of older documents and decks: nothing is replaced, and nothing is left after an error.

use amba_office::offcrypto::{lock_new, Method};
use amba_office::{doc, ppt};

use super::*;
use crate::atomic::fault;
use crate::test_store::{refusal, Desk};
use crate::{unlock, Actor, OpenError, Recorded, Stage};

type Copied = Result<WriteOutcome, SessionError>;

/// The older type, the newer one, and a file of the older one.
fn kinds() -> [(&'static str, &'static str, Vec<u8>); 2] {
    let word = doc::test_writer::sample(doc::test_writer::Pieces::Unicode);
    [
        ("doc", "docx", word),
        ("ppt", "pptx", ppt::test_writer::sample(false)),
    ]
}

/// Copies the file of `d`, of the older type of `made`, as `to`.
fn copy(d: &Desk, made: &str, to: &str, unprotected: bool) -> Copied {
    let meta = WriteMeta::new(&Actor::Owner, "copy");
    let o = CopyOptions::default().with_unprotected(unprotected);
    let to = Target::new(d.dir.path().join(to), to);
    match made {
        "docx" => d.session.copy_as_docx(&d.target, &to, o, &meta),
        _ => d.session.copy_as_pptx(&d.target, &to, o, &meta),
    }
}

fn converted(made: &str, bytes: &[u8]) -> Vec<u8> {
    match made {
        "docx" => doc::convert(bytes).unwrap().docx,
        _ => ppt::convert(bytes).unwrap().pptx,
    }
}

/// The original is as it was and nothing else is in the folder.
fn assert_alone(d: &Desk) {
    assert!(d.bytes() == d.original);
    assert_eq!(d.names(), [d.path.file_name().unwrap().to_str().unwrap()]);
    assert!(d.host.kept.lock().unwrap().is_empty());
}

#[test]
fn an_older_file_gets_a_copy_beside_it() {
    for (old, made, bytes) in kinds() {
        let (name, to) = (format!("a.{old}"), format!("b.{made}"));
        let d = Desk::new(&name, bytes);
        let out = copy(&d, made, &to, false).unwrap();
        assert_eq!(out.recorded, Recorded::NewFile);
        let copied = std::fs::read(d.dir.path().join(&to)).unwrap();
        assert!(copied == converted(made, &d.original), "{old}");
        assert!(d.bytes() == d.original);
        assert_eq!(d.names(), [name, to]);
        assert_eq!(d.host.told(), ["intent", "written"]);
    }
}

#[test]
fn a_file_that_is_there_is_never_replaced() {
    for (old, made, bytes) in kinds() {
        let (name, to) = (format!("a.{old}"), format!("b.{made}"));
        let d = Desk::new(&name, bytes);
        let there = d.dir.file(&to, b"mine");
        let refused = copy(&d, made, &to, false);
        assert!(matches!(refused, Err(SessionError::Conflict { .. })));
        assert_eq!(std::fs::read(&there).unwrap(), b"mine");
        assert_eq!(d.host.told(), [""; 0], "seen before the work");
        // The next name is free. The first copy stays.
        copy(&d, made, &format!("b (2).{made}"), false).unwrap();
        assert_eq!(std::fs::read(&there).unwrap(), b"mine");

        // Another program makes the file while the copy is worked out.
        std::fs::remove_file(&there).unwrap();
        let path = there.clone();
        fault::on_rename(move || std::fs::write(path, b"theirs").unwrap());
        let refused = copy(&d, made, &to, false);
        assert!(matches!(refused, Err(SessionError::Conflict { .. })));
        assert_eq!(std::fs::read(&there).unwrap(), b"theirs");
    }
}

#[test]
fn nothing_is_left_after_an_error() {
    for (old, made, bytes) in kinds() {
        let (name, to) = (format!("a.{old}"), format!("b.{made}"));
        let d = Desk::new(&name, bytes);
        fault::fill_disk();
        match copy(&d, made, &to, false) {
            Err(SessionError::Failed { stage, .. }) => assert_eq!(stage, Stage::Write),
            other => panic!("{other:?}"),
        }
        assert_alone(&d);
        let broken = Desk::new(&name, b"not a file of this type".into());
        let refused = copy(&broken, made, &to, false);
        assert!(matches!(refused, Err(SessionError::Open(_))), "{refused:?}");
        assert_alone(&broken);
    }
}

#[test]
fn other_kinds_of_files_are_refused() {
    for (old, made, bytes) in kinds() {
        for name in [format!("a.{made}"), "a.xls".into()] {
            let d = Desk::new(&name, bytes.clone());
            let (code, message) = refusal(copy(&d, made, &format!("b.{made}"), false));
            assert_eq!(code, "unsupported_type");
            assert!(message.contains(&format!("only .{old} files")), "{message}");
            assert_alone(&d);
        }
        let d = Desk::new(&format!("a.{old}"), bytes);
        for to in ["b.xlsx", "b"] {
            assert_eq!(refusal(copy(&d, made, to, false)).0, "unsupported_type");
        }
        assert_alone(&d);
    }
}

#[test]
fn a_password_is_lost_only_when_that_is_wanted() {
    for (old, made, bytes) in kinds() {
        // Each file its own: a key stays known in the whole process.
        let password = format!("copy-{old}-1");
        let locked = lock_new(&bytes, Method::CryptoApi, &password).unwrap();
        let to = format!("b.{made}");
        let d = Desk::new(&format!("a.{old}"), locked.clone());
        assert_eq!(
            refusal(copy(&d, made, &to, false)).0,
            "crypto_copy_unprotected"
        );
        let refused = copy(&d, made, &to, true);
        assert!(
            matches!(refused, Err(SessionError::Open(OpenError::Locked(_)))),
            "{refused:?}"
        );
        assert_alone(&d);
        unlock::try_password(&locked, &password).unwrap();
        copy(&d, made, &to, true).unwrap();
        let copied = std::fs::read(d.dir.path().join(&to)).unwrap();
        assert!(!unlock::is_protected(&copied) && copied.starts_with(b"PK"));
        assert!(d.bytes() == d.original, "the original keeps its password");
    }
}
