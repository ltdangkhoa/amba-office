//! Another program writes a file and leaves its time and size as they were.

use std::io::{Cursor, Write};

use amba_office::docx::test_support::mini;
use amba_office::pptx::neutral::template_bytes;
use amba_office::verifier::package::read_all;

use super::{sign, table};
use crate::race_tests::{book, number, owner_types};
use crate::test_store::Desk;
use crate::{
    Actor, DeckOptions, DocumentOptions, Hash, LayoutAsk, Precondition, SessionError, SheetRef,
    Version, WriteMeta,
};

fn owner() -> WriteMeta<'static> {
    WriteMeta::new(&Actor::Owner, "view")
}

/// The package with `old` replaced by `new`, as long, in the part `part`. Nothing is compressed,
/// so the size does not depend on the text.
fn stored(bytes: &[u8], part: &str, old: &str, new: &str) -> Vec<u8> {
    assert_eq!(old.len(), new.len());
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let plain =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, content) in read_all(bytes).unwrap() {
        zip.start_file(&*name, plain).unwrap();
        if name == part {
            let text = String::from_utf8(content).unwrap();
            assert!(text.contains(old), "{text}");
            zip.write_all(text.replace(old, new).as_bytes()).unwrap();
        } else {
            zip.write_all(&content).unwrap();
        }
    }
    zip.finish().unwrap().into_inner()
}

/// Writes `bytes`, of the size the file has, and sets the time back: the version stays.
fn write_unseen(d: &Desk, bytes: &[u8]) {
    let before = d.version();
    let time = std::fs::metadata(&d.path).unwrap().modified().unwrap();
    std::fs::write(&d.path, bytes).unwrap();
    let file = std::fs::File::options().write(true).open(&d.path).unwrap();
    file.set_modified(time).unwrap();
    drop(file);
    assert_eq!(d.version(), before, "nothing shows in the version");
}

fn is_conflict<T>(r: &Result<T, SessionError>) -> bool {
    matches!(r, Err(SessionError::Conflict { .. }))
}

/// The error of an edit that was let in to the content.
fn let_in<T>() -> Result<T, SessionError> {
    Err(SessionError::invalid("let_in", "the edit ran"))
}

fn was_let_in<T>(r: Result<T, SessionError>) -> bool {
    matches!(r, Err(SessionError::Invalid { code, .. }) if code == "let_in")
}

#[test]
fn a_document_changed_under_the_same_version_is_a_conflict() {
    let hello = mini("<w:p><w:r><w:t>Hello</w:t></w:r></w:p>");
    let of = |new| stored(&hello, "word/document.xml", "Hello", new);
    let d = Desk::new("a.docx", of("Hello"));
    let ask = LayoutAsk::new(false);
    let shown = d.session.document_layout(&d.target, &ask).unwrap();
    let base = Precondition::Version(Version::from(&*shown.file_version));
    let edit = || {
        let o = DocumentOptions::default();
        (d.session).edit_document(&d.target, &base, o, &owner(), |_| let_in())
    };
    assert!(was_let_in(edit()));
    write_unseen(&d, &of("Other"));
    assert!(is_conflict(&edit()));
    // The view is read again, and is then the one an edit is made on.
    let again = d.session.document_layout(&d.target, &ask).unwrap();
    assert_ne!(again.generation, shown.generation);
    assert!(was_let_in(edit()));
    assert!(d.bytes() == of("Other"));
}

#[test]
fn a_deck_changed_under_the_same_version_is_a_conflict() {
    let deck = template_bytes().unwrap();
    let theme = "ppt/theme/theme1.xml";
    let of = |new| stored(&deck, theme, "<a:theme ", new);
    let d = Desk::new("a.pptx", of("<a:theme "));
    d.session.deck_layout(&d.target, "en-US").unwrap();
    let base = Precondition::Version(d.version());
    let edit = || {
        let o = DeckOptions::default();
        (d.session).edit_deck(&d.target, &base, o, &owner(), |_| let_in())
    };
    assert!(was_let_in(edit()));
    write_unseen(&d, &of("<a:theme\n"));
    assert!(is_conflict(&edit()));
    d.session.deck_layout(&d.target, "en-US").unwrap();
    assert!(was_let_in(edit()));
}

#[test]
fn a_workbook_changed_under_the_same_version_is_a_conflict() {
    let of = |new| stored(&book(), "xl/worksheets/sheet1.xml", "<v>4</v>", new);
    let d = Desk::new("a.xlsx", of("<v>4</v>"));
    d.session.layout(&d.target, SheetRef::First).unwrap();
    let base = d.version();
    write_unseen(&d, &of("<v>9</v>"));
    let types = || owner_types(&d.session, &d.target, (2, 1), "8", &base);
    assert!(is_conflict(&types()));
    assert!(d.host.kept.lock().unwrap().is_empty());
    d.session.layout(&d.target, SheetRef::First).unwrap();
    let out = types().unwrap();
    assert_eq!(number(&d.path, 4, 0), Some(9.0), "theirs");
    assert_eq!(number(&d.path, 2, 1), Some(8.0), "ours");

    // What the session wrote is known without a view.
    let mut theirs = d.bytes();
    let n = theirs.len();
    let list = super::parts_at(&mut Cursor::new(&theirs), n as u64);
    // The checksum of the first part.
    theirs[list.unwrap().unwrap() as usize + 16] ^= 1;
    write_unseen(&d, &theirs);
    let after = out.write.version.unwrap();
    let late = owner_types(&d.session, &d.target, (3, 1), "7", &after);
    assert!(is_conflict(&late));
    assert!(d.bytes() == theirs);
}

#[test]
fn an_old_workbook_and_a_text_file_are_compared_whole() {
    let old = amba_office::xls::test_writer::sample_book();
    let mut theirs = old.clone();
    // The number 2.5 becomes 2.25.
    let at = theirs.windows(8).position(|w| w == 2.5f64.to_le_bytes());
    theirs[at.unwrap()..][..8].copy_from_slice(&2.25f64.to_le_bytes());
    let csv = |n: &str| format!("a,b\n1,{n}\n").into_bytes();
    for (name, ours, theirs) in [("a.xls", old, theirs), ("a.csv", csv("2"), csv("3"))] {
        let d = Desk::new(name, ours);
        d.session.layout(&d.target, SheetRef::First).unwrap();
        let base = Precondition::Version(d.version());
        write_unseen(&d, &theirs);
        assert!(
            is_conflict(&d.session.begin(&d.target, &base, &owner()).map(drop)),
            "{name}"
        );
        assert!(
            d.session.begin(&d.target, &base, &owner()).is_ok(),
            "{name}"
        );
    }
}

#[test]
fn a_view_read_again_does_not_hide_the_change() {
    let of = |new| stored(&book(), "xl/worksheets/sheet1.xml", "<v>4</v>", new);
    let d = Desk::new("a.xlsx", of("<v>4</v>"));
    d.session.layout(&d.target, SheetRef::First).unwrap();
    let base = d.version();
    write_unseen(&d, &of("<v>9</v>"));
    d.session.views().invalidate(&d.path);
    d.session.layout(&d.target, SheetRef::First).unwrap();
    let old = owner_types(&d.session, &d.target, (2, 1), "8", &base);
    assert!(is_conflict(&old));
}

#[test]
fn a_package_is_known_by_its_list_of_parts_and_another_file_by_all_of_it() {
    let sign = |b: &[u8]| sign(&mut Cursor::new(b)).unwrap();
    let package = book();
    let n = package.len() as u64;
    let from = super::parts_at(&mut Cursor::new(&package), n).unwrap();
    assert_eq!(sign(&package), Hash::of(&package[from.unwrap() as usize..]));
    let with_tail = [&package[..], b" "].concat();
    assert_ne!(sign(&with_tail), sign(&package));
    // An end record that points nowhere, and files too short to have one.
    let mut lying = package.clone();
    lying[n as usize - 6] ^= 1;
    for whole in [&lying[..], b"", b"PK\x05\x06", b"text", &[0; 100_000]] {
        assert_eq!(sign(whole), Hash::of(whole));
    }
    assert!(table().len() <= super::MAX_NOTES);
}
