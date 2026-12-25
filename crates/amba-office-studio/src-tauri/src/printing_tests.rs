use std::path::Path;

use amba_office_session::print::PrintSheets;
use rust_xlsxwriter::Workbook;
use serde_json::json;

use crate::edits_tests::{check_writes, Change, Desk};
use crate::error::Kind;
use crate::printing::{bytes, export, layout, page, page_setup, Job};

/// 200 rows on `Data`: more than a page.
fn book() -> Vec<u8> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    for r in 0..200u32 {
        s.write_number(r, 0, f64::from(r)).unwrap();
    }
    wb.save_to_buffer().unwrap()
}

fn job(ask: serde_json::Value) -> Job {
    serde_json::from_value(ask).unwrap()
}

fn all() -> Job {
    job(json!({ "sheets": { "kind": "all" }, "overrides": null, "locale": "en" }))
}

fn read(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap()
}

#[test]
fn the_preview_has_the_pages_of_the_export() {
    let d = Desk::new();
    let (id, _) = d.show("Sales.xlsx", &book());
    let plan = layout(&d.studio, &id, &all()).unwrap();
    assert!(plan.total > 1);
    assert!(!page(&d.studio, &id, &all(), 0).unwrap().is_empty());
    let beyond = page(&d.studio, &id, &all(), plan.total).unwrap_err();
    assert_eq!(
        (beyond.kind, beyond.code.as_str()),
        (Kind::Invalid, "print")
    );
    let wide = job(json!({
        "sheets": { "kind": "named", "names": ["Data"] },
        "overrides": { "orientation": "landscape" },
        "locale": "vi",
    }));
    assert!(matches!(wide.sheets, PrintSheets::Named { .. }));
    let sheet = &layout(&d.studio, &id, &wide).unwrap().sheets[0];
    assert!(sheet.width > sheet.height);

    let to = d.dir.path().join("Sales.pdf");
    let done = export(&d.studio, &id, &all(), &to).unwrap();
    assert_eq!(
        (done.name.as_str(), done.missing_scripts.len()),
        ("Sales.pdf", 0)
    );
    assert!(read(&to).starts_with(b"%PDF-"));
}

#[test]
fn the_same_file_gives_the_same_pdf_and_stays_as_it_is() {
    let d = Desk::new();
    let before = book();
    let (id, base) = d.show("a.xlsx", &before);
    let to = |name: &str| d.dir.path().join(name);
    export(&d.studio, &id, &all(), &to("1.pdf")).unwrap();
    export(&d.studio, &id, &all(), &to("2.pdf")).unwrap();
    assert!(read(&to("1.pdf")) == read(&to("2.pdf")));
    assert!(read(&to("1.pdf")) == bytes(&d.studio, &id, &all()).unwrap().0);
    assert!(read(&to("a.xlsx")) == before);
    assert_eq!(d.version(&id), base);
    assert_eq!(d.reports(), []);
}

#[test]
fn only_the_file_the_person_chose_is_replaced() {
    let d = Desk::new();
    let (id, _) = d.show("a.xlsx", &book());
    // Chosen by its whole name: the system's dialog asked about it.
    let chosen = d.put("chosen.pdf", b"old");
    export(&d.studio, &id, &all(), &chosen).unwrap();
    assert!(read(&chosen).starts_with(b"%PDF-"));
    // The dialog asked about "report", not about "report.pdf".
    let other = d.put("report.pdf", b"mine");
    let e = export(&d.studio, &id, &all(), &d.dir.path().join("report")).unwrap_err();
    assert_eq!(e.code, "exists");
    assert_eq!(read(&other), b"mine");
    // Nor does the workbook itself become a PDF.
    let e = export(&d.studio, &id, &all(), &d.dir.path().join("a.xlsx")).unwrap();
    assert_eq!(e.name, "a.xlsx.pdf");
}

#[test]
fn a_failed_export_leaves_the_old_file_whole() {
    let d = Desk::new();
    let (id, _) = d.show("a.xlsx", &book());
    let old = d.put("a.pdf", b"old");
    let none = job(json!({
        "sheets": { "kind": "named", "names": ["Gone"] }, "overrides": null, "locale": "en",
    }));
    assert_eq!(
        export(&d.studio, &id, &none, &old).unwrap_err().code,
        "print"
    );
    assert_eq!(read(&old), b"old");
    let nowhere = d.dir.path().join("none/a.pdf");
    let e = export(&d.studio, &id, &all(), &nowhere).unwrap_err();
    assert_eq!(e.code, "write");
    assert!(!nowhere.parent().unwrap().exists());
}

#[cfg(unix)]
#[test]
fn a_folder_that_takes_no_file_leaves_the_old_one_whole() {
    use std::os::unix::fs::PermissionsExt;
    let d = Desk::new();
    let (id, _) = d.show("a.xlsx", &book());
    let folder = d.dir.path().join("locked");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("a.pdf"), b"old").unwrap();
    let mode = |m| std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o555);
    let e = export(&d.studio, &id, &all(), &folder.join("a.pdf"));
    mode(0o755);
    assert_eq!(e.unwrap_err().code, "write");
    assert_eq!(read(&folder.join("a.pdf")), b"old");
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
}

const SETUP: &[(&str, Change)] = &[("page setup", |d, id, base| {
    let choices = json!({ "orientation": "landscape", "paperSize": 8, "titleRows": "1:1" });
    let choices = serde_json::from_value(choices).unwrap();
    page_setup(&d.studio, id, &["Data".into()], &choices, base)
})];

#[test]
fn the_saved_page_setup_is_one_step_and_stops_at_a_changed_file() {
    check_writes(&book(), SETUP);
    let d = Desk::new();
    let (id, base) = d.show("a.xlsx", &book());
    SETUP[0].1(&d, &id, &base).unwrap();
    let sheet = &layout(&d.studio, &id, &all()).unwrap().sheets[0];
    assert!(sheet.width > sheet.height);
    assert_eq!(sheet.title_rows, "1:1");
}
