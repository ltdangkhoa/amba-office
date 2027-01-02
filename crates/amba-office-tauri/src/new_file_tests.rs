use amba_office_session::Hash;

use super::*;
use crate::edits_tests::Desk;
use crate::views;

#[test]
fn a_new_file_opens_and_replaces_nothing() {
    for format in ["xlsx", "docx", "pptx"] {
        let d = Desk::new();
        let to = d.dir.path().join("New 1.2");
        let info = new_file(&d.office, &to, format).unwrap();
        assert_eq!(info.name, format!("New 1.2.{format}"));
        assert_eq!((&*info.format, info.read_only), (format, None));
        let path = d.dir.path().join(&info.name);
        let made = Hash::of(&std::fs::read(&path).unwrap());
        let again = new_file(&d.office, &to, format).unwrap_err();
        assert_eq!(again.code, "exists");
        assert!(Hash::of(&std::fs::read(&path).unwrap()) == made);
        let nowhere = new_file(&d.office, &d.dir.path().join("none/a"), format);
        assert_eq!(nowhere.unwrap_err().code, "write");
        if format == "xlsx" {
            let tabs = views::tabs(&d.office, &info.id).unwrap();
            assert_eq!(tabs.sheets[0].name, "Sheet1");
        }
    }
}

#[test]
fn another_type_is_refused() {
    let d = Desk::new();
    let there = || std::fs::read_dir(d.dir.path()).unwrap().count();
    let before = there();
    for format in ["xls", "XLSX", "", "../a"] {
        let e = new_file(&d.office, &d.dir.path().join("a"), format).unwrap_err();
        assert_eq!(e.code, "unsupported_type");
    }
    assert_eq!(there(), before);
}
