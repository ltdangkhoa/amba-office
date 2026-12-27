//! What a build without `pdf`, `legacy` or `encryption` refuses, and that nothing is lost by it. Each test
//! is there only without its feature, so with the default features only the first one is.
#![allow(unused_imports, dead_code)]

use std::path::PathBuf;
use std::sync::Arc;

use amba_office::docx::test_support::mini;
use amba_office::text::FontLibrary;
use amba_office::xlsx::ops::{parse_ops, Op};
use amba_office_session::print::{print_options, PrintSheets};
use amba_office_session::{
    atomic_write, left_out, legacy_sheet, pdf, unlock, Actor, CopyOptions, Limits, NoRevisions,
    OpenError, OpsOptions, Ports, Precondition, Session, SessionError, Target, Version, WriteMeta,
};
use serde_json::json;

/// A folder for one test, removed at its end, and a session that keeps no undo copies.
struct Desk {
    folder: PathBuf,
    session: Session,
}

impl Desk {
    fn new() -> Desk {
        let folder = std::env::temp_dir().join(format!("amba-less-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let ports = Ports::new(FontLibrary::bundled()).with_revisions(Arc::new(NoRevisions));
        Desk {
            folder,
            session: Session::new(ports, Limits::default()),
        }
    }

    fn file(&self, name: &str, bytes: &[u8]) -> Target {
        let path = self.folder.join(name);
        std::fs::write(&path, bytes).unwrap();
        Target::without_revisions(path)
    }

    fn none(&self, name: &str) -> Target {
        Target::without_revisions(self.folder.join(name))
    }

    /// Every way to write `t`, with the person's word that the password may go. None changes it.
    fn is_never_written(&self, t: &Target, code: &str) {
        let before = std::fs::read(&t.path).unwrap();
        let (s, any) = (&self.session, &Precondition::Any);
        let m = WriteMeta::new(&Actor::Owner, "test");
        let edited = s.apply_ops(t, &one_cell(), any, OpsOptions::default(), &m);
        assert_eq!(code_of(edited), code, "{:?}", t.path);
        for copy in [
            s.copy_as_xlsx(t, &self.none("copy.xlsx"), agreed(), &m)
                .map(drop),
            s.copy_as_docx(t, &self.none("copy.docx"), agreed(), &m)
                .map(drop),
            s.copy_as_pptx(t, &self.none("copy.pptx"), agreed(), &m)
                .map(drop),
        ] {
            let copied = code_of(copy);
            assert!([code, "unsupported_type"].contains(&&*copied), "{copied}");
        }
        assert!(std::fs::read(&t.path).unwrap() == before);
        assert_eq!(std::fs::read_dir(&self.folder).unwrap().count(), 1);
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn agreed() -> CopyOptions {
    CopyOptions::default().with_unprotected(true)
}

fn one_cell() -> Vec<Op> {
    parse_ops(
        &json!([{ "op": "set_cells", "sheet": "Sheet1", "cells": [{ "cell": "A1", "value": 1 }] }]),
    )
    .unwrap()
}

fn code_of<T>(answer: Result<T, SessionError>) -> String {
    match answer.err().expect("it is refused") {
        SessionError::Invalid { code, .. } => code,
        SessionError::Open(e) => e.code().unwrap_or_default().into(),
        e => panic!("{e:?}"),
    }
}

fn book() -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    wb.add_worksheet().write_number(0, 0, 12.0).unwrap();
    wb.save_to_buffer().unwrap()
}

#[test]
fn a_build_says_what_it_is_without() {
    let expected: Vec<&str> = [
        ("pdf", cfg!(not(feature = "pdf"))),
        ("legacy", cfg!(not(feature = "legacy"))),
        ("encryption", cfg!(not(feature = "encryption"))),
    ]
    .into_iter()
    .filter_map(|(name, out)| out.then_some(name))
    .collect();
    assert_eq!(left_out(), expected);
    // What needs none of the three works in every build.
    let d = Desk::new();
    let t = d.file("a.xlsx", &book());
    let m = WriteMeta::new(&Actor::Owner, "test");
    let any = &Precondition::Any;
    d.session
        .apply_ops(&t, &one_cell(), any, OpsOptions::default(), &m)
        .unwrap();
    assert!(!unlock::is_protected(&std::fs::read(&t.path).unwrap()));
}

#[cfg(not(feature = "pdf"))]
#[test]
fn a_pdf_is_refused_and_the_preview_is_not() {
    let d = Desk::new();
    let t = d.file("a.xlsx", &book());
    let options = print_options(None, amba_office::numfmt::Locale::EnUs, "a.xlsx");
    let sheets = PrintSheets::All;
    let made = d.session.print_pdf(&t, &sheets, &options);
    assert_eq!(code_of(made), "pdf_not_in_build");
    assert_eq!(
        d.session.print_layout(&t, &sheets, &options).unwrap().total,
        1
    );
    let deck = d.file(
        "a.pptx",
        &amba_office::pptx::neutral::template_bytes().unwrap(),
    );
    let made = d.session.deck_pdf(&deck, &pdf::DeckPdfOptions::default());
    assert_eq!(code_of(made), "pdf_not_in_build");
}

#[cfg(not(feature = "legacy"))]
mod legacy {
    use super::*;
    use amba_office::doc::test_writer::{sample, Pieces};
    use amba_office::offcrypto::{lock_new, Method};
    use amba_office::{ppt, xls, xlsb};

    const CODE: &str = "legacy_not_in_build";

    #[test]
    fn an_older_file_is_neither_opened_nor_changed() {
        let xls = xls::test_writer::sample_book();
        for (name, bytes) in [
            ("a.xls", xls.clone()),
            ("b.xlsb", xlsb::test_writer::sample()),
            (
                "locked.xls",
                lock_new(&xls, Method::CryptoApi, "k").unwrap(),
            ),
        ] {
            let d = Desk::new();
            let t = d.file(name, &bytes);
            assert_eq!(code_of(d.session.open(&t)), CODE, "{name}");
            d.is_never_written(&t, CODE);
        }
        for (name, bytes) in [
            ("a.doc", sample(Pieces::Unicode)),
            ("a.ppt", ppt::test_writer::sample(false)),
        ] {
            let d = Desk::new();
            let t = d.file(name, &bytes);
            let m = WriteMeta::new(&Actor::Owner, "test");
            let copy = match name {
                "a.doc" => d.session.copy_as_docx(&t, &d.none("a.docx"), agreed(), &m),
                _ => d.session.copy_as_pptx(&t, &d.none("a.pptx"), agreed(), &m),
            };
            assert_eq!(code_of(copy), CODE, "{name}");
            assert!(std::fs::read(&t.path).unwrap() == bytes);
        }
    }

    /// Whether it has a password cannot be told, so nothing replaces it, whatever its name says.
    #[test]
    fn an_older_file_is_not_replaced() {
        let xls = xls::test_writer::sample_book();
        let locked = lock_new(&xls, Method::CryptoApi, "k").unwrap();
        for (name, bytes) in [("a.xls", &xls), ("a.xls", &locked), ("a.xlsx", &locked)] {
            assert!(unlock::is_protected(bytes) && unlock::has_chosen_password(bytes));
            let d = Desk::new();
            let t = d.file(name, bytes);
            for agreed in [false, true] {
                let m = WriteMeta::new(&Actor::Owner, "test").with_unprotected(agreed);
                let done = d.session.replace(&t, book(), &Precondition::Any, &m);
                assert_eq!(code_of(done), CODE, "{name}");
            }
            assert!(std::fs::read(&t.path).unwrap() == **bytes);
        }
        let tried = unlock::try_password(&locked, "k").unwrap_err();
        assert_eq!(tried.code(), Some(CODE));
        assert_eq!(unlock::plain(&xls).unwrap_err().code(), Some(CODE));
    }

    /// Byte for byte, so it keeps what it has.
    #[test]
    fn a_copy_of_the_same_type_is_still_made() {
        let d = Desk::new();
        let xls = xls::test_writer::sample_book();
        let (from, to) = (d.file("a.xls", &xls), d.none("b.xls"));
        let m = WriteMeta::new(&Actor::Owner, "test");
        d.session.save_as(&from, &to, &m).unwrap();
        assert!(std::fs::read(&to.path).unwrap() == xls);
    }
}

#[cfg(not(feature = "encryption"))]
mod encryption {
    use super::*;
    use amba_office::encrypted::test_writer::lock_new;

    const CODE: &str = "encryption_not_in_build";

    #[test]
    fn a_file_with_a_password_is_recognised_and_not_opened() {
        let d = Desk::new();
        for (agile, name) in [(true, "a.xlsx"), (false, "a.xlsx")] {
            let locked = lock_new(&book(), "k", agile).unwrap();
            assert!(unlock::is_protected(&locked) && unlock::has_chosen_password(&locked));
            assert_eq!(unlock::plain(&locked).unwrap_err().code(), Some(CODE));
            let tried = unlock::try_password(&locked, "k").unwrap_err();
            assert_eq!(tried.code(), Some(CODE));
            let t = d.file(name, &locked);
            assert_eq!(code_of(d.session.open(&t)), CODE);
            d.is_never_written(&t, CODE);
        }
        let docx = mini("<w:p><w:r><w:t>a</w:t></w:r></w:p>");
        let t = d.file("a.docx", &lock_new(&docx, "k", true).unwrap());
        let ask = amba_office_session::LayoutAsk::default();
        assert_eq!(code_of(d.session.document_layout(&t, &ask)), CODE);
    }

    #[test]
    fn its_password_does_not_go_unasked() {
        let d = Desk::new();
        let locked = lock_new(&book(), "k", true).unwrap();
        let t = d.file("a.xlsx", &locked);
        let m = WriteMeta::new(&Actor::Owner, "test");
        let done = d.session.replace(&t, book(), &Precondition::Any, &m);
        assert_eq!(code_of(done), "crypto_copy_unprotected");
        // From it no file is made, not even one that would be locked.
        let new = d.none("b.xlsx");
        let o = OpsOptions::default();
        let made = d.session.create(&new, locked.clone(), &one_cell(), o, &m);
        assert_eq!(code_of(made), CODE);
        assert_eq!(
            code_of(unlock::relock(&book(), &locked)),
            CODE,
            "it cannot be locked again"
        );
        assert!(std::fs::read(&t.path).unwrap() == locked && !new.path.exists());
        // A copy byte for byte keeps the password.
        d.session.save_as(&t, &new, &m).unwrap();
        assert!(std::fs::read(&new.path).unwrap() == locked);
    }
}
