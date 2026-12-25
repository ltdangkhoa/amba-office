use std::cell::RefCell;
use std::sync::LazyLock;

use amba_office::verifier::package::Package;
use amba_office_session::tidy::TidyPhase;
use rust_xlsxwriter::{Format, FormatAlign, Workbook};
use serde_json::json;

use crate::changes::Saved;
use crate::cleaning::{clean, info, Cleaned};
use crate::edits::{edit_cells, save_copy, CellInput};
use crate::edits_tests::{check_writes, check_writes_of, Change, Desk};
use crate::looks::format;
use crate::printing::page_setup;
use crate::Result;

const MACROS: &str = "xl/vbaProject.bin";

/// Five numbers on `Data`, and far to the right of them ten empty cells with a format of their own.
fn heavy_book() -> Vec<u8> {
    static BOOK: LazyLock<Vec<u8>> = LazyLock::new(|| {
        let mut wb = Workbook::new();
        let s = wb.add_worksheet().set_name("Data").unwrap();
        let centered = Format::new().set_align(FormatAlign::Center);
        for r in 0..5u32 {
            s.write_number(r, 0, f64::from(r)).unwrap();
            s.write_blank(r, 200, &centered).unwrap();
            s.write_blank(r, 201, &centered).unwrap();
        }
        wb.save_to_buffer().unwrap()
    });
    BOOK.clone()
}

fn macro_part() -> Vec<u8> {
    (0..9_000u32).map(|i| (i * 7) as u8).collect()
}

/// [`heavy_book`] with a macro project.
fn macro_book() -> Vec<u8> {
    let mut p = Package::open(heavy_book()).unwrap();
    let mut change = |name: &str, from: &str, to: &str| {
        let old = p.read_str(name).unwrap();
        assert_eq!(old.matches(from).count(), 1, "{from}");
        p.write(name, old.replace(from, to).into_bytes());
    };
    let types = "[Content_Types].xml";
    change(
        types,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml",
        "application/vnd.ms-excel.sheet.macroEnabled.main+xml",
    );
    change(
        types,
        "</Types>",
        r#"<Default Extension="bin" ContentType="application/vnd.ms-office.vbaProject"/></Types>"#,
    );
    change(
        "xl/_rels/workbook.xml.rels",
        "</Relationships>",
        r#"<Relationship Id="rIdMacros" Type="http://schemas.microsoft.com/office/2006/relationships/vbaProject" Target="vbaProject.bin"/></Relationships>"#,
    );
    p.write(MACROS, macro_part());
    p.save().unwrap()
}

fn saved(c: Cleaned) -> Saved {
    Saved {
        file_version: c.file_version,
        revision_id: c.revision_id,
        recalculated: 0,
    }
}

const CLEAN: Change = |d, id, base| clean(&d.studio, id, true, base, &|_| {}).map(saved);

#[test]
fn a_cleaning_is_one_step_and_stops_at_a_changed_file() {
    check_writes(&heavy_book(), &[("clean", CLEAN)]);
}

#[test]
fn the_page_hears_what_goes_and_how_far_it_is() {
    let d = Desk::new();
    let (id, base) = d.show("a.xlsx", &heavy_book());
    let found = info(&d.studio, &id).unwrap();
    assert_eq!((found.removable_cells, found.own_format_cells), (10, 10));
    assert!(!found.bloated);
    let phases = RefCell::new(Vec::new());
    let done = clean(&d.studio, &id, true, &base, &|p| {
        phases.borrow_mut().push(p)
    });
    let done = done.unwrap();
    assert_eq!(done.removed_cells, 10);
    assert_eq!(done.bytes_before, heavy_book().len() as u64);
    let size = std::fs::metadata(d.dir.path().join("a.xlsx")).unwrap();
    assert_eq!(done.bytes_after, size.len());
    let all = [
        TidyPhase::Scanning,
        TidyPhase::Removing,
        TidyPhase::Verifying,
        TidyPhase::Writing,
    ];
    assert_eq!(*phases.borrow(), all);
    let json = serde_json::to_value(&done).unwrap();
    let mut names: Vec<_> = json.as_object().unwrap().keys().cloned().collect();
    names.sort();
    let read = [
        "bytesAfter",
        "bytesBefore",
        "fileVersion",
        "removedCells",
        "removedStyles",
        "revisionId",
    ];
    assert_eq!(names, read);
    // A clean file is left alone.
    let e = clean(&d.studio, &id, true, &done.file_version, &|_| {}).unwrap_err();
    assert_eq!(e.code, "nothing_to_clean");
}

const KINDS: &[(&str, Change)] = &[
    ("clean", CLEAN),
    ("type", |d, id, base| {
        let cell = CellInput {
            value: "new".into(),
            ..CellInput::default()
        };
        let locale = amba_office::numfmt::Locale::EnUs;
        let done = edit_cells(&d.studio, id, "Data", vec![cell], base, locale)?;
        Ok(Saved {
            file_version: done.file_version,
            revision_id: done.revision_id,
            recalculated: done.recalculated,
        })
    }),
    ("bold", |d, id, base| {
        let area = json!({ "firstRow": 0, "firstCol": 0, "lastRow": 1, "lastCol": 0 });
        let area = serde_json::from_value(area).unwrap();
        let action = json!({ "kind": "style", "style": { "bold": true } });
        let action = serde_json::from_value(action).unwrap();
        let done: Result<_> = format(&d.studio, id, "Data", &[area], &action, base);
        done.map(|f| f.saved)
    }),
    ("page setup", |d, id, base| {
        let landscape = serde_json::from_value(json!({ "orientation": "landscape" })).unwrap();
        page_setup(&d.studio, id, &["Data".into()], &landscape, base)
    }),
];

fn macros_of(path: &std::path::Path) -> Vec<u8> {
    let mut p = Package::open(std::fs::read(path).unwrap()).unwrap();
    p.read(MACROS).unwrap()
}

#[test]
fn a_macro_book_keeps_its_macros_byte_for_byte() {
    let book = macro_book();
    check_writes_of("a.xlsm", &book, KINDS);
    for (what, make) in KINDS {
        let d = Desk::new();
        let (id, base) = d.show("a.xlsm", &book);
        make(&d, &id, &base).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        let path = d.dir.path().join("a.xlsm");
        assert!(macros_of(&path) == macro_part(), "{what}");
        let copy = d.dir.path().join("b.xlsm");
        save_copy(&d.studio, &id, &copy).unwrap();
        assert!(macros_of(&copy) == macro_part(), "{what}, copied");
    }
}
