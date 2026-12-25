use rust_xlsxwriter::{DocProperties, Workbook};

use super::{set_new_file_properties, stamp_author};
use crate::xlsx::test_support::{changed_parts, part_text, small_book};

fn book_by(author: &str) -> Vec<u8> {
    let mut wb = Workbook::new();
    wb.set_properties(&DocProperties::new().set_author(author));
    wb.add_worksheet().write_string(0, 0, "x").unwrap();
    wb.save_to_buffer().unwrap()
}

#[test]
fn sets_last_modified_by_and_keeps_the_creator() {
    let input = book_by("Lan");
    let out = stamp_author(&input, "Nguyễn Văn An")
        .unwrap()
        .expect("changed");
    let core = part_text(&out, "docProps/core.xml");
    assert!(
        core.contains("<cp:lastModifiedBy>Nguyễn Văn An</cp:lastModifiedBy>"),
        "{core}"
    );
    assert!(core.contains("<dc:creator>Lan</dc:creator>"), "{core}");
    assert_eq!(
        changed_parts(&input, &out),
        vec!["docProps/core.xml".to_string()]
    );
}

#[test]
fn fills_a_missing_creator() {
    let out = stamp_author(&small_book(), "An & Bình")
        .unwrap()
        .expect("changed");
    let core = part_text(&out, "docProps/core.xml");
    assert!(core.contains("lastModifiedBy>An &amp; Bình</"), "{core}");
    assert!(core.contains("creator>An &amp; Bình</"), "{core}");
}

#[test]
fn leaves_the_bytes_alone_when_nothing_changes() {
    let once = stamp_author(&book_by("Lan"), "An")
        .unwrap()
        .expect("changed");
    assert!(stamp_author(&once, "An").unwrap().is_none());
    assert!(stamp_author(&once, "  ").unwrap().is_none());
    assert!(stamp_author(b"\xD0\xCF\x11\xE0 not a zip", "An")
        .unwrap()
        .is_none());
}

#[test]
fn a_new_file_gets_its_own_title_author_and_program() {
    let template = crate::pptx::neutral::template_bytes().unwrap();
    let core = |package: &[u8]| part_text(package, "docProps/core.xml");
    let app = |package: &[u8]| part_text(package, "docProps/app.xml");
    let text = |xml: &str, tag: &str| {
        let doc = crate::verifier::xml::parse(xml.as_bytes()).unwrap();
        doc.root.child(tag).map(|e| e.text())
    };
    let named = set_new_file_properties(&template, " Quý 1 & 2 ", "Lan", "Maker").unwrap();
    let mut changed = changed_parts(&template, &named);
    changed.sort();
    assert_eq!(changed, ["docProps/app.xml", "docProps/core.xml"]);
    assert_eq!(text(&app(&named), "Application").unwrap(), "Maker");
    assert_eq!(text(&core(&named), "title").unwrap(), "Quý 1 & 2");
    assert_eq!(text(&core(&named), "creator").unwrap(), "Lan");
    let empty = set_new_file_properties(&template, "", "", "").unwrap();
    assert_eq!(text(&core(&empty), "title").unwrap(), "");
    assert_eq!(text(&core(&empty), "creator").unwrap(), "");
    assert_eq!(text(&app(&empty), "Application").unwrap(), "");
    assert!(set_new_file_properties(&empty, "", " ", "").unwrap() == empty);
    assert!(set_new_file_properties(b"not a zip", "", "", "").is_err());
}
