//! Encrypted packages through the session: they open with their password, every write keeps it,
//! and the decrypted content never reaches the disk, the store or a temporary file.

use amba_office::docx::para_edit::edit_paragraph_text;
use amba_office::docx::test_support::{mini, part_text};
use amba_office::encrypted::test_writer::lock_new;
use amba_office::encrypted::{Limits as Asked, DEFAULT_WORKBOOK_PASSWORD};
use amba_office::offcrypto::Method;
use amba_office::pptx::neutral::template_bytes;
use amba_office::preview::Cancel;
use amba_office::xlsx::ops::{parse_ops, Op};
use rust_xlsxwriter::Workbook;
use serde_json::json;

use crate::deck_slides::SlideEditOp;
use crate::test_store::{refusal, write_outside, Desk};
use crate::{
    unlock, Actor, CopyOptions, DocumentOptions, OpenError, OpsOptions, Precondition, Recorded,
    RevisionId, RevisionStore, SessionError, Target, WriteMeta, WriteOutcome,
};

const PASSWORD: &str = "khoá-gói-1";
/// In each plain package made here: nothing on the disk or in the store may hold it.
const PLAIN: [&[u8]; 3] = [b"[Content_Types].xml", b"PK\x03\x04", b"PK\x05\x06"];

fn owner() -> WriteMeta<'static> {
    WriteMeta::new(&Actor::Owner, "test")
}

/// The person agreed that the file has no password after the write.
fn agreed() -> WriteMeta<'static> {
    owner().with_unprotected(true)
}

fn book() -> Vec<u8> {
    let mut wb = Workbook::new();
    let sheet = wb.add_worksheet().set_name("Sheet1").unwrap();
    sheet.write_string(0, 0, "Doanh thu").unwrap();
    sheet.write_number(1, 0, 12.0).unwrap();
    sheet.write_formula(2, 0, "=A2*2").unwrap();
    wb.save_to_buffer().unwrap()
}

fn text(words: &str) -> Vec<u8> {
    mini(&format!("<w:p><w:r><w:t>{words}</w:t></w:r></w:p>"))
}

/// The text of a document, whatever runs it is in.
fn words(package: &[u8]) -> String {
    let xml = part_text(package, "word/document.xml");
    let after_tags = xml.split('<').filter_map(|t| t.split_once('>'));
    let text: String = after_tags.map(|(_, text)| text).collect();
    text.trim().to_string()
}

fn is_encrypted(bytes: &[u8]) -> bool {
    let holds = |plain: &[u8]| bytes.windows(plain.len()).any(|w| w == plain);
    unlock::is_protected(bytes) && !PLAIN.into_iter().any(holds)
}

fn is_locked<T>(answer: Result<T, SessionError>) -> bool {
    matches!(answer, Err(SessionError::Open(OpenError::LockedPackage)))
}

/// The file, what an undo would put back and the names in the folder show no plain package.
fn check(d: &Desk) {
    assert!(is_encrypted(&d.bytes()));
    let kept = d.host.kept.lock().unwrap().clone();
    for k in kept {
        let key = d.target.store_key.as_deref().unwrap();
        let before = d.host.snapshot(key, &k.id).unwrap();
        assert!(is_encrypted(&before), "{}", k.summary);
    }
    assert_eq!(d.names().len(), 1, "{:?}", d.names());
}

/// Looks for a plain package in the folder each time the session asks its host something, which it
/// does between its steps.
fn watch(d: &Desk) {
    let dir = d.dir.path().to_path_buf();
    let look = move || {
        for e in std::fs::read_dir(&dir).unwrap() {
            let bytes = std::fs::read(e.unwrap().path()).unwrap_or_default();
            assert!(is_encrypted(&bytes));
        }
    };
    let (a, b) = (look.clone(), look.clone());
    d.host.on_record(move |_| {
        a();
        Ok(())
    });
    d.host.on_amend(move || {
        b();
        Ok(())
    });
    d.host.on_event(move |_| look());
}

fn undo(d: &Desk, w: &WriteOutcome) {
    let rev: &RevisionId = w.recorded.revision().unwrap();
    d.session
        .undo(&d.target, rev, &d.version(), &owner())
        .unwrap();
}

fn set(cell: &str, value: f64) -> Vec<Op> {
    let op = json!([{ "op": "set_cells", "sheet": "Sheet1", "cells": [{ "ref": cell, "value": value }] }]);
    parse_ops(&op).unwrap()
}

fn number(d: &Desk, row: u32) -> String {
    let sheet = d.view().sheet("Sheet1").unwrap();
    let cell = sheet.cells_in(row..row + 1, 0..1).next().unwrap();
    format!("{:?}", cell.value)
}

#[test]
fn a_package_is_locked_until_its_password_is_given() {
    let plain = text("Hello");
    for agile in [true, false] {
        let locked = lock_new(&plain, PASSWORD, agile).unwrap();
        assert!(unlock::is_protected(&locked));
        let refused = unlock::plain(&locked).unwrap_err();
        assert_eq!(refused, OpenError::LockedPackage);
        assert_eq!(refused.code(), Some("package_encrypted"));
        // Asked again, it is not hashed again, and says the same.
        assert_eq!(unlock::plain(&locked), Err(OpenError::LockedPackage));
        let wrong = unlock::try_password(&locked, "sai").unwrap_err();
        assert_eq!(wrong.code(), Some("crypto_wrong_password"));
        assert!(!wrong.to_string().contains("sai"));

        unlock::try_password(&locked, PASSWORD).unwrap();
        assert!(unlock::plain(&locked).unwrap() == plain);
        unlock::forget(&unlock::header_id(&locked).unwrap());
        assert_eq!(unlock::plain(&locked), Err(OpenError::LockedPackage));
    }
    let locked = lock_new(&plain, PASSWORD, true).unwrap();
    let cancel = Cancel::new();
    cancel.cancel();
    let asked = Asked::default().with_cancel(cancel);
    let stopped = unlock::try_password_with(&locked, PASSWORD, &asked).unwrap_err();
    assert_eq!(stopped.code(), Some("crypto_cancelled"));
}

/// A workbook with the password nobody chose opens and saves without a question.
#[test]
fn the_default_password_is_tried() {
    let locked = lock_new(&book(), DEFAULT_WORKBOOK_PASSWORD, true).unwrap();
    let d = Desk::new("a.xlsx", locked);
    assert!(number(&d, 1).contains("12"));
    let base = Precondition::Version(d.version());
    let o = OpsOptions::default();
    d.session
        .apply_ops(&d.target, &set("A2", 5.0), &base, o, &owner())
        .unwrap();
    check(&d);
    assert!(number(&d, 2).contains("10"), "{}", number(&d, 2));
}

#[test]
fn a_workbook_keeps_its_password() {
    for agile in [true, false] {
        let d = Desk::new("sổ.xlsx", lock_new(&book(), PASSWORD, agile).unwrap());
        let edit = |ops: &[Op]| {
            let base = Precondition::Version(d.version());
            let o = OpsOptions::default();
            d.session.apply_ops(&d.target, ops, &base, o, &owner())
        };
        assert!(is_locked(d.session.views().get(&d.path)));
        assert!(is_locked(edit(&set("A2", 7.0))));
        assert!(d.bytes() == d.original && d.host.kept.lock().unwrap().is_empty());

        unlock::try_password(&d.bytes(), PASSWORD).unwrap();
        watch(&d);
        assert!(number(&d, 1).contains("12"));
        let one = edit(&set("A2", 7.0)).unwrap();
        assert_eq!(one.after_hash, crate::Hash::of(&d.bytes()));
        assert!(number(&d, 2).contains("14"));
        check(&d);
        let format = json!([{ "op": "set_format", "sheet": "Sheet1", "range": "A1:A2", "style": { "bold": true } }]);
        let two = edit(&parse_ops(&format).unwrap()).unwrap();
        check(&d);
        undo(&d, &two);
        undo(&d, &one);
        assert!(d.bytes() == d.original, "byte for byte");
        check(&d);

        // The file is cleaned and measured like a plain one.
        d.session.tidy_info(&d.path).unwrap();
        // A copy byte for byte has the password too.
        let to = Target::without_revisions(d.dir.path().join("b.xlsx"));
        d.session.save_as(&d.target, &to, &owner()).unwrap();
        assert!(std::fs::read(&to.path).unwrap() == d.original);
    }
}

/// Another program saves the same content with new salts, which it does each time: the change can
/// still be undone, and what comes back has the password the file has now.
#[test]
fn an_undo_compares_what_is_inside() {
    let d = Desk::new("a.xlsx", lock_new(&book(), PASSWORD, true).unwrap());
    unlock::try_password(&d.bytes(), PASSWORD).unwrap();
    let edit = |value| {
        let base = Precondition::Version(d.version());
        let o = OpsOptions::default();
        d.session
            .apply_ops(&d.target, &set("A2", value), &base, o, &owner())
            .unwrap()
    };
    let one = edit(7.0);
    // The bytes after it are in the store, as those before the next change.
    let two = edit(8.0);
    undo(&d, &two);
    let content = unlock::plain(&d.bytes()).unwrap().into_owned();
    let other = lock_new(&content, "khoá-gói-2", true).unwrap();
    write_outside(&d.path, &other);
    let again = || {
        let rev = one.recorded.revision().unwrap();
        d.session.undo(&d.target, rev, &d.version(), &owner())
    };
    assert!(is_locked(again()));
    unlock::try_password(&other, "khoá-gói-2").unwrap();
    again().unwrap();
    assert!(number(&d, 1).contains("12"));
    check(&d);
}

#[test]
fn a_document_keeps_its_password_through_a_burst() {
    for agile in [true, false] {
        let d = Desk::new("a.docx", lock_new(&text("Hello"), PASSWORD, agile).unwrap());
        let key = format!("burst-{agile}");
        let type_over =
            |old: &str, new: &str| {
                let base = Precondition::Version(d.version());
                let o = DocumentOptions::default().with_burst(&key);
                d.session
                    .edit_document(&d.target, &base, o, &owner(), |package| {
                        match edit_paragraph_text(package, 0, old, new) {
                            Ok(done) => Ok(done.edited),
                            Err(e) => panic!("{e:?}"),
                        }
                    })
                    .map(|out| out.write)
            };
        assert!(is_locked(type_over("Hello", "Hello!")));
        unlock::try_password(&d.bytes(), PASSWORD).unwrap();
        watch(&d);
        let one = type_over("Hello", "Hello!").unwrap();
        let two = type_over("Hello!", "Hello!!").unwrap();
        assert!(matches!(two.recorded, Recorded::Amended(_)), "one step");
        assert_eq!(one.recorded.revision(), two.recorded.revision());
        check(&d);
        let package = crate::document_cache::read_package(&d.path).unwrap();
        assert_eq!(words(&package), "Hello!!");
        undo(&d, &two);
        assert!(d.bytes() == d.original, "byte for byte");
    }
}

#[test]
fn a_deck_keeps_its_password() {
    let plain = template_bytes().unwrap();
    for agile in [true, false] {
        let d = Desk::new("a.pptx", lock_new(&plain, PASSWORD, agile).unwrap());
        let add = || {
            let ops = [SlideEditOp::Add { after: 0 }];
            let base = Precondition::Version(d.version());
            d.session
                .edit_slides(&d.target, &ops, &base, &owner())
                .map(|out| out.deck.write)
        };
        assert!(is_locked(add()));
        unlock::try_password(&d.bytes(), PASSWORD).unwrap();
        watch(&d);
        let out = add().unwrap();
        check(&d);
        assert!(d.session.decks().get(&d.path, &d.version(), "en").is_ok());
        undo(&d, &out);
        assert!(d.bytes() == d.original, "byte for byte");
    }
}

/// A file made from an encrypted one gets its password. One replaced as a whole gets the bytes it
/// was given, also when nobody has unlocked it.
#[test]
fn the_password_goes_with_the_content() {
    let from = lock_new(&text("Hello"), PASSWORD, true).unwrap();
    let d = Desk::new("a.docx", text("Other"));
    let write = || {
        let o = DocumentOptions::default();
        d.session
            .write_document_from(&d.target, &from, &Precondition::Any, o, &owner(), |p| {
                match edit_paragraph_text(p, 0, "Hello", "Hello!") {
                    Ok(done) => Ok(done.edited),
                    Err(e) => panic!("{e:?}"),
                }
            })
    };
    assert!(is_locked(write()));
    unlock::try_password(&from, PASSWORD).unwrap();
    write().unwrap();
    assert!(is_encrypted(&d.bytes()));
    let package = unlock::plain(&d.bytes()).unwrap().into_owned();
    assert_eq!(words(&package), "Hello!");

    unlock::forget(&unlock::header_id(&from).unwrap());
    let (base, plain) = (Precondition::Any, text("New"));
    let out = d
        .session
        .replace(&d.target, plain.clone(), &base, &agreed())
        .unwrap();
    assert!(d.bytes() == plain);
    // Taking that back needs no password either.
    undo(&d, &out);
    assert!(is_encrypted(&d.bytes()));

    let d = Desk::new("a.xlsx", book());
    let from = lock_new(&book(), PASSWORD, false).unwrap();
    unlock::try_password(&from, PASSWORD).unwrap();
    let (base, o) = (Precondition::Any, OpsOptions::default());
    d.session
        .write_from(&d.target, from, &set("A2", 3.0), &base, o, &owner())
        .unwrap();
    assert!(is_encrypted(&d.bytes()));
    assert!(number(&d, 2).contains('6'));
}

/// A package that was changed on its way is damaged. It is not taken for a wrong password, and
/// nothing is written over it.
#[test]
fn a_changed_file_is_refused() {
    let mut bytes = lock_new(&text(&"Hello ".repeat(900)), PASSWORD, true).unwrap();
    let at = bytes.len() / 2;
    bytes[at] ^= 1;
    let refused = unlock::try_password(&bytes, PASSWORD).unwrap_err();
    assert_eq!(refused.code(), Some("crypto_corrupt"), "{refused}");
}

/// The copy of an encrypted `.xlsb` has no password, so the person is asked.
#[test]
fn a_copy_without_a_password_is_agreed_to() {
    let plain = amba_office::xlsb::test_writer::sample();
    let locked = lock_new(&plain, PASSWORD, true).unwrap();
    let d = Desk::new("a.xlsb", locked);
    let to = Target::without_revisions(d.dir.path().join("a.xlsx"));
    let copy = |o| d.session.copy_as_xlsx(&d.target, &to, o, &owner());
    let o = CopyOptions::default();
    assert_eq!(refusal(copy(o)).0, "crypto_copy_unprotected");
    let o = o.with_unprotected(true);
    assert!(is_locked(copy(o)));
    unlock::try_password(&d.bytes(), PASSWORD).unwrap();
    copy(o).unwrap();
    assert!(std::fs::read(&to.path).unwrap().starts_with(b"PK"));
}

/// A workbook edited twice, the second edit undone: the store has the content of the file.
fn edited(name: &str, bytes: Vec<u8>) -> (Desk, WriteOutcome, Vec<u8>) {
    let d = Desk::new(name, bytes);
    unlock::try_password(&d.bytes(), PASSWORD).unwrap();
    let edit = |value| {
        let base = Precondition::Version(d.version());
        let o = OpsOptions::default();
        d.session
            .apply_ops(&d.target, &set("A2", value), &base, o, &owner())
            .unwrap()
    };
    let (one, two) = (edit(7.0), edit(8.0));
    undo(&d, &two);
    let content = unlock::plain(&d.bytes()).unwrap().into_owned();
    (d, one, content)
}

/// Another program set another password, removed the one the file had, or set the first one. An
/// undo of the edit before that leaves the file with the password it has now.
#[test]
fn an_undo_keeps_the_password_set_outside() {
    let (d, one, content) = edited("a.xlsx", lock_new(&book(), PASSWORD, true).unwrap());
    let old = unlock::header_id(&d.original).unwrap();
    let outside = lock_new(&content, "khoá-gói-3", false).unwrap();
    write_outside(&d.path, &outside);
    unlock::try_password(&outside, "khoá-gói-3").unwrap();
    undo(&d, &one);
    unlock::forget(&old);
    assert_eq!(unlock::header_id(&d.bytes()), unlock::header_id(&outside));
    assert!(number(&d, 1).contains("12"));

    let (d, one, content) = edited("a.xlsx", lock_new(&book(), PASSWORD, true).unwrap());
    write_outside(&d.path, &content);
    undo(&d, &one);
    unlock::forget(&unlock::header_id(&d.original).unwrap());
    assert!(!unlock::is_protected(&d.bytes()) && number(&d, 1).contains("12"));

    let (d, one, content) = edited("a.xlsx", book());
    let outside = lock_new(&content, "khoá-gói-4", true).unwrap();
    write_outside(&d.path, &outside);
    unlock::try_password(&outside, "khoá-gói-4").unwrap();
    undo(&d, &one);
    assert_eq!(unlock::header_id(&d.bytes()), unlock::header_id(&outside));
    assert!(is_encrypted(&d.bytes()) && number(&d, 1).contains("12"));
}

/// A host written for `.xls` asks for the key to save with, and `None` means a plain file to it.
#[test]
fn a_package_has_no_key_of_an_older_file() {
    let locked = lock_new(&text("Hello"), PASSWORD, true).unwrap();
    for _ in 0..2 {
        let refused = unlock::key_for(&locked).expect_err("no plain file");
        assert_eq!(refused.code(), Some("package_key"));
        unlock::try_password(&locked, PASSWORD).unwrap();
    }
}

fn old_book(password: &str) -> Vec<u8> {
    let plain = amba_office::xls::test_writer::sample_book();
    let locked = amba_office::offcrypto::lock_new(&plain, Method::CryptoApi, password).unwrap();
    unlock::try_password(&locked, password).unwrap();
    locked
}

/// Each way to write plain content where a password was: refused, and nothing is touched.
#[test]
fn no_write_takes_a_password_off_unasked() {
    let refused = |d: &Desk, r: Result<WriteOutcome, SessionError>| {
        let refusal = refusal(r);
        assert_eq!(refusal.0, "crypto_copy_unprotected", "{}", refusal.1);
        assert!(d.bytes() == d.original && d.host.kept.lock().unwrap().is_empty());
        assert_eq!(d.names().len(), 1);
    };
    let (any, o) = (Precondition::Any, OpsOptions::default());

    // An older workbook under the name of a newer one, which is saved as what its name says.
    let d = Desk::new("a.xlsx", old_book("khoá-cũ-1"));
    let cells = json!([{ "ref": "A2", "value": 3 }]);
    let edit = json!([{ "op": "set_cells", "sheet": "Data", "cells": cells }]);
    let edit = parse_ops(&edit).unwrap();
    let write = |m: &WriteMeta<'_>| d.session.apply_ops(&d.target, &edit, &any, o, m);
    refused(&d, write(&owner()));
    write(&agreed()).unwrap();
    assert!(d.bytes().starts_with(b"PK"));

    // One as the start of a new one.
    let from = old_book("khoá-cũ-2");
    let d = Desk::new("b.xlsx", book());
    let write = |d: &Desk, from: Vec<u8>, ops: &[Op], m: &WriteMeta<'_>| {
        d.session.write_from(&d.target, from, ops, &any, o, m)
    };
    refused(&d, write(&d, from.clone(), &[], &owner()));
    write(&d, from, &[], &agreed()).unwrap();

    // Over a file with a password, unlocked or not.
    let d = Desk::new("c.xlsx", lock_new(&book(), PASSWORD, true).unwrap());
    refused(&d, write(&d, book(), &set("A2", 3.0), &owner()));
    refused(&d, d.session.replace(&d.target, book(), &any, &owner()));
    let d = Desk::new("d.xls", old_book("khoá-cũ-3"));
    let plain = amba_office::xls::test_writer::sample_book();
    let write = |m: &WriteMeta<'_>| d.session.replace(&d.target, plain.clone(), &any, m);
    refused(&d, write(&owner()));
    write(&agreed()).unwrap();
    assert!(d.bytes() == plain);
    let d = Desk::new("e.pdf", lock_new(&book(), PASSWORD, true).unwrap());
    refused(
        &d,
        d.session.replace(&d.target, b"x".to_vec(), &any, &owner()),
    );

    // A document from an older one.
    let plain =
        amba_office::doc::test_writer::sample(amba_office::doc::test_writer::Pieces::Unicode);
    let from = amba_office::offcrypto::lock_new(&plain, Method::CryptoApi, "khoá-cũ-4").unwrap();
    unlock::try_password(&from, "khoá-cũ-4").unwrap();
    let d = Desk::new("f.docx", text("Other"));
    let o = DocumentOptions::default();
    let out = d
        .session
        .write_document_from(
            &d.target,
            &from,
            &any,
            o,
            &owner(),
            |p| match edit_paragraph_text(p, 0, "Báo cáo quý", "Báo cáo năm") {
                Ok(done) => Ok(done.edited),
                Err(e) => Err(SessionError::invalid("edit", format!("{e:?}"))),
            },
        )
        .map(|out| out.write);
    refused(&d, out);
}

/// The store writes its records to the disk, so it gets no text of the file.
#[test]
fn the_store_gets_no_text_of_a_file_with_a_password() {
    let d = Desk::new("a.xlsx", lock_new(&book(), PASSWORD, true).unwrap());
    unlock::try_password(&d.bytes(), PASSWORD).unwrap();
    let edit = |value| {
        let (base, o) = (Precondition::Any, OpsOptions::default());
        d.session
            .apply_ops(&d.target, &set("A2", value), &base, o, &owner())
            .unwrap()
    };
    let last = || {
        let kept = d.host.kept.lock().unwrap().last().unwrap().clone();
        assert!(kept.protected);
        (kept.cells, kept.summary)
    };
    let wrote = edit(7.0);
    assert_eq!(last(), (0, "changed a file with a password".to_string()));
    undo(&d, &wrote);
    assert_eq!(last(), (0, "changed a file with a password".to_string()));
    // One that keeps them in memory says so and gets both.
    let takes = &d.host.takes_protected;
    takes.store(true, std::sync::atomic::Ordering::Relaxed);
    edit(8.0);
    assert_eq!(last(), (1, "Sheet1: set 1 cell(s)".to_string()));
}

/// The same package in other bytes, as a later change that was typed back leaves it.
fn packed_again(package: &[u8]) -> Vec<u8> {
    use std::io::{Cursor, Read, Write};
    let mut zip = zip::ZipArchive::new(Cursor::new(package)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for i in 0..zip.len() {
        let mut part = zip.by_index(i).unwrap();
        let mut bytes = Vec::new();
        part.read_to_end(&mut bytes).unwrap();
        out.start_file(part.name().unwrap(), stored).unwrap();
        out.write_all(&bytes).unwrap();
    }
    out.finish().unwrap().into_inner()
}

/// The write that is undone took the password off, set one or set another one. The file gets back
/// what it had before, also when later changes left the same content in other bytes.
#[test]
fn an_undo_brings_back_the_password_its_write_changed() {
    // One value: a workbook has the time it was made in it.
    let book = book();
    let put = |d: &Desk, bytes: &[u8]| {
        let base = Precondition::Version(d.version());
        let bytes = bytes.to_vec();
        d.session
            .replace(&d.target, bytes, &base, &agreed())
            .unwrap()
    };
    let (locked, other) = (
        lock_new(&book, PASSWORD, true).unwrap(),
        lock_new(&book, "khoá-gói-5", true).unwrap(),
    );
    unlock::try_password(&locked, PASSWORD).unwrap();
    unlock::try_password(&other, "khoá-gói-5").unwrap();
    let relocked = unlock::relock(&packed_again(&book), &other).unwrap();
    let plain = packed_again(&book);
    for (before, written, later) in [
        (&locked, &book, &plain),
        (&locked, &other, &relocked),
        (&book, &other, &relocked),
    ] {
        let d = Desk::new("a.xlsx", before.clone());
        let one = put(&d, written);
        put(&d, later);
        assert!(d.bytes() != *written);
        undo(&d, &one);
        assert!(d.bytes() == *before);
    }
}

/// An older file with an encryption that is not read, or one that is damaged behind the place that
/// says that it is encrypted.
fn unreadable() -> Vec<(&'static str, Vec<u8>)> {
    use amba_office::offcrypto::{lock_new, Format};
    let change = |file: &[u8], name: &str, change: &dyn Fn(&mut Vec<u8>)| {
        let file = amba_office::cfb::Compound::open(file, &Default::default()).unwrap();
        let mut stream = file.stream(name).unwrap();
        change(&mut stream);
        let mut out = amba_office::cfb::Writer::copy_of(&file).unwrap();
        out.replace(name, stream);
        out.finish().unwrap()
    };
    let xls = amba_office::xls::test_writer::sample_book();
    let xls = lock_new(&xls, Method::CryptoApi, PASSWORD).unwrap();
    let at = |s: &[u8]| s.windows(2).position(|w| w == [0x2F, 0]).unwrap();
    let doc = amba_office::doc::test_writer::sample(amba_office::doc::test_writer::Pieces::Unicode);
    let doc = lock_new(&doc, Method::CryptoApi, PASSWORD).unwrap();
    let ppt = amba_office::ppt::test_writer::sample(false);
    let ppt = lock_new(&ppt, Method::CryptoApi, PASSWORD).unwrap();
    assert_eq!(
        amba_office::offcrypto::lock_of(&ppt).map(|l| l.format),
        Some(Format::Ppt)
    );
    vec![
        // Another kind of encryption.
        (
            "a.xls",
            change(&xls, "Workbook", &|s| {
                let i = at(s);
                s[i + 4] = 9;
            }),
        ),
        // Cut in the middle of a record behind it.
        (
            "b.xls",
            change(&xls, "Workbook", &|s| {
                let half = s.len() - 5;
                s.truncate(half);
            }),
        ),
        // The length of the encryption header.
        (
            "c.doc",
            change(&doc, "WordDocument", &|s| s[0x0E..0x12].fill(0xFF)),
        ),
        // No user edit where the file names one. The mark of encryption is still there.
        (
            "d.ppt",
            change(&ppt, "Current User", &|s| s[16..20].fill(0xFF)),
        ),
    ]
}

/// Whether the encryption can be read or not, the file has a password.
#[test]
fn a_password_that_cannot_be_tried_is_one() {
    for (name, bytes) in unreadable() {
        assert!(unlock::is_protected(&bytes), "{name}");
        let d = Desk::new(name, bytes);
        let write = |m: &WriteMeta<'_>| {
            let base = Precondition::Any;
            d.session.replace(&d.target, b"plain".to_vec(), &base, m)
        };
        assert_eq!(
            refusal(write(&owner())).0,
            "crypto_copy_unprotected",
            "{name}"
        );
        assert!(d.bytes() == d.original);
        write(&agreed()).unwrap();
        let kept = d.host.kept.lock().unwrap().last().unwrap().clone();
        assert!(kept.protected, "{name}");
    }
}

/// Nobody chose the password that opens a workbook without a question, so nobody is asked before
/// it goes. It does not stand for one that somebody chose.
#[test]
fn the_default_password_is_nobodys() {
    let book = book();
    let (any, o) = (Precondition::Any, OpsOptions::default());
    let default = lock_new(&book, DEFAULT_WORKBOOK_PASSWORD, true).unwrap();
    let d = Desk::new("a.xlsx", default.clone());
    d.session
        .replace(&d.target, book.clone(), &any, &owner())
        .unwrap();
    assert!(d.bytes() == book);

    let old = amba_office::xls::test_writer::sample_book();
    let old = amba_office::offcrypto::lock_new(&old, Method::Rc4, DEFAULT_WORKBOOK_PASSWORD);
    let d = Desk::new("b.xls", old.unwrap());
    let to = Target::without_revisions(d.dir.path().join("b.xlsx"));
    let copy = CopyOptions::default();
    d.session
        .copy_as_xlsx(&d.target, &to, copy, &owner())
        .unwrap();
    let new = Desk::new("c.xlsx", book.clone());
    let from = d.bytes();
    new.session
        .write_from(&new.target, from, &[], &any, o, &owner())
        .unwrap();

    let d = Desk::new("d.xlsx", lock_new(&book, PASSWORD, true).unwrap());
    let r = d.session.replace(&d.target, default, &any, &owner());
    assert_eq!(refusal(r).0, "crypto_copy_unprotected");
}
