//! Print jobs, page setups saved into the file, and macros that survive both.

use amba_office::verifier::package::read_all;
use amba_office::xlsx::ops::parse_ops;
use amba_office::xlsx::print::{bundled_fonts, sheet_plan, workbook_pdf_with};
use rust_xlsxwriter::Workbook;
use serde_json::json;

use super::*;
use crate::race_tests::owner_types;
use crate::test_dir::TestDir;
use crate::test_store::{refusal, Desk};
use crate::{Actor, OpsOptions, Precondition, WriteMeta};

/// `Data`: 120 rows with a title row, a header and a footer. `Ghi chú`: one cell.
fn workbook() -> Workbook {
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet().set_name("Data").unwrap();
    ws.write_string(0, 0, "Họ và tên").unwrap();
    for r in 1..=120u32 {
        ws.write_string(r, 0, format!("Người {r}")).unwrap();
        ws.write_number(r, 1, f64::from(r)).unwrap();
    }
    ws.set_repeat_rows(0, 0).unwrap();
    ws.set_header("&L&F").set_footer("&CTrang &P/&N");
    let other = wb.add_worksheet().set_name("Ghi chú").unwrap();
    other.write_string(0, 0, "Một dòng").unwrap();
    wb
}

fn book() -> Vec<u8> {
    workbook().save_to_buffer().unwrap()
}

fn options(o: Option<&PrintOverrides>) -> PrintOptions {
    print_options(o, Locale::ViVn, "a.xlsx")
}

fn named(name: &str) -> PrintSheets {
    PrintSheets::Named {
        names: vec![name.into()],
    }
}

fn choices() -> PrintOverrides {
    PrintOverrides {
        orientation: Some("landscape".into()),
        paper_size: Some(8),
        fit_to_width: Some(1),
        margins: Some([0.25, 0.25, 0.75, 0.75, 0.3, 0.3]),
        print_area: Some("A1:B50".into()),
        title_rows: Some("1:2".into()),
        title_cols: Some("A:A".into()),
        ..Default::default()
    }
}

/// Saves `o` as the page setup of `sheets`.
fn save(
    d: &Desk,
    sheets: &[&str],
    o: &PrintOverrides,
) -> Result<crate::WriteOutcome, SessionError> {
    let sheets: Vec<String> = sheets.iter().map(|s| s.to_string()).collect();
    let meta = WriteMeta::new(&Actor::Owner, "print");
    let options = OpsOptions::default();
    d.session
        .plan_and_apply(&d.target, &d.version(), options, &meta, |wb| {
            plan_page_setup(wb, &sheets, o)
        })
}

#[test]
fn a_job_has_the_pages_its_layout_says() {
    let d = Desk::new("a.xlsx", book());
    let (s, t, o) = (&d.session, &d.target, options(None));
    let all = s.print_layout(t, &PrintSheets::All, &o).unwrap();
    assert_eq!(all.sheets.len(), 2);
    let data = &all.sheets[0];
    assert!(data.pages >= 2 && data.height > data.width, "{data:?}");
    assert_eq!((data.title_rows.as_str(), data.scale), ("1:1", 100));
    assert_eq!(all.total, data.pages + 1);

    for page in 0..all.total {
        let page = s.print_page(t, &PrintSheets::All, &o, page).unwrap();
        amba_office::display::decode(&page).unwrap();
    }
    let (code, message) = refusal(s.print_page(t, &PrintSheets::All, &o, all.total));
    assert_eq!(code, "print");
    assert!(message.starts_with("no page "), "{message}");

    // The engine's PDF, the same each time: it holds no date.
    let pdf = s.print_pdf(t, &PrintSheets::All, &o).unwrap();
    let direct = workbook_pdf_with(&d.view(), &SheetSelection::All, &o, bundled_fonts()).unwrap();
    assert!(pdf.starts_with(b"%PDF") && pdf == direct);
    assert!(pdf != s.print_pdf(t, &named("Data"), &o).unwrap());
    d.assert_untouched();
}

#[test]
fn choices_change_the_job_and_not_the_file() {
    let d = Desk::new("a.xlsx", book());
    let o = options(Some(&choices()));
    let job = d.session.print_layout(&d.target, &named("Data"), &o);
    let sheet = job.unwrap().sheets.remove(0);
    assert!(sheet.width > sheet.height);
    assert_eq!(sheet.print_area, "A1:B50");
    assert_eq!((&*sheet.title_rows, &*sheet.title_cols), ("1:2", "A:A"));
    assert!(sheet.setup.fit_to_page);
    d.assert_untouched();
}

#[test]
fn what_does_not_print_is_refused() {
    let d = Desk::new("a.xlsx", book());
    let (s, o) = (&d.session, options(None));
    let (code, message) = refusal(s.print_pdf(&d.target, &named("None"), &o));
    assert_eq!((&*code, &*message), ("print", "no sheet named 'None'"));
    let mut wb = Workbook::new();
    wb.add_worksheet();
    let e = Desk::new("a.xlsx", wb.save_to_buffer().unwrap());
    let (_, message) = refusal(e.session.print_pdf(&e.target, &PrintSheets::All, &o));
    assert!(message.starts_with("nothing to print"), "{message}");

    let csv = Target::without_revisions(d.dir.file("a.CSV", b"a,b\n"));
    let (code, message) = refusal(s.print_pdf(&csv, &PrintSheets::All, &o));
    assert_eq!(code, "unsupported_type");
    assert_eq!(
        message,
        "PDF export of the print layout reads xlsx files, not .csv"
    );
    let (_, message) = refusal(s.print_layout(&csv, &PrintSheets::All, &o));
    assert_eq!(message, "the print preview reads xlsx files, not .csv");
}

#[test]
fn a_saved_page_setup_prints_as_chosen_and_is_one_step_to_undo() {
    let d = Desk::new("a.xlsx", book());
    let chosen = |sheet: &str| {
        let wb = d.view();
        let i = wb.sheet_index(sheet).unwrap();
        sheet_plan(&wb, i, &options(Some(&choices()))).unwrap()
    };
    let want = [chosen("Data"), chosen("Ghi chú")];
    let out = save(&d, &["Data", "Ghi chú"], &choices()).unwrap();
    d.check(1);
    // The file alone now prints as the dialog did.
    let wb = d.view();
    for (i, want) in want.iter().enumerate() {
        let now = sheet_plan(&wb, i, &options(None)).unwrap();
        assert_eq!((&now.areas, &now.pages), (&want.areas, &want.pages));
        assert_eq!(
            (now.title_rows, now.title_cols),
            (want.title_rows, want.title_cols)
        );
        assert_eq!(now.setup.orientation, Orientation::Landscape);
        // One page wide, as tall as it gets.
        assert_eq!((now.setup.fit_to_width, now.setup.fit_to_height), (1, 0));
    }
    let meta = WriteMeta::new(&Actor::Owner, "print");
    let rev = out.recorded.revision().unwrap();
    d.session.undo(&d.target, rev, &d.version(), &meta).unwrap();
    assert!(d.bytes() == d.original, "byte for byte");
}

#[test]
fn a_page_setup_that_cannot_be_saved_writes_nothing() {
    let d = Desk::new("a.xlsx", book());
    let refused = |sheets: &[&str], o: &PrintOverrides| refusal(save(&d, sheets, o));
    assert_eq!(refused(&[], &choices()).0, "page_setup");
    let nothing = PrintOverrides::default();
    assert_eq!(refused(&["Data"], &nothing).1, "nothing to write");
    let (code, message) = refused(&["Data", "None"], &choices());
    assert_eq!((&*code, &*message), ("no_sheet", "no sheet named None"));
    let bad = PrintOverrides {
        print_area: Some("not a range".into()),
        ..Default::default()
    };
    assert_eq!(refused(&["Data"], &bad).0, "edit");
    d.assert_untouched();
}

/// Every way a workbook is written keeps the macros, their signature, and what makes the file one
/// with macros.
#[test]
fn macros_stay_the_same_byte_for_byte() {
    // Not text, not compressible, and no real project: nobody may look inside.
    let part = |seed: u32, len: u32| -> Vec<u8> {
        let mix = |i: u32| (i ^ seed).wrapping_mul(0x9E37_79B1).rotate_left(i % 31);
        (0..len).map(|i| mix(i) as u8).collect()
    };
    let (project, signature) = (part(7, 9_000), part(11, 700));
    let dir = TestDir::new();
    let files = [
        dir.file("project.bin", &project),
        dir.file("signature.bin", &signature),
    ];
    let mut wb = workbook();
    wb.add_vba_project_with_signature(&files[0], &files[1])
        .unwrap();
    let d = Desk::new("a.xlsm", wb.save_to_buffer().unwrap());

    let check = |what: &str| {
        let parts = read_all(&d.bytes()).unwrap();
        let text = |name: &str| String::from_utf8(parts[name].clone()).unwrap();
        assert!(parts["xl/vbaProject.bin"] == project, "{what}");
        assert!(
            parts["xl/vbaProjectSignature.bin"] == signature,
            "{what}: signature"
        );
        let types = text("[Content_Types].xml");
        assert!(types.contains("sheet.macroEnabled.main+xml"), "{what}");
        assert!(types.contains("vbaProject"), "{what}");
        assert!(
            text("xl/_rels/workbook.xml.rels").contains("vbaProject.bin"),
            "{what}"
        );
        assert!(
            text("xl/workbook.xml").contains("codeName=\"ThisWorkbook\""),
            "{what}"
        );
    };
    check("as made");
    owner_types(&d.session, &d.target, (3, 1), "42", &d.version()).unwrap();
    check("a typed cell");
    for op in [
        json!({ "op": "merge_cells", "sheet": "Data", "range": "D1:E2" }),
        json!({ "op": "insert_rows", "sheet": "Data", "before": 3 }),
    ] {
        let ops = parse_ops(&json!([op])).unwrap();
        let meta = WriteMeta::new(&Actor::Owner, "grid").with_stamp("Lan");
        let options = OpsOptions::default();
        d.session
            .apply_ops(&d.target, &ops, &Precondition::Any, options, &meta)
            .unwrap();
        check(&op.to_string());
    }
    save(&d, &["Data", "Ghi chú"], &choices()).unwrap();
    check("a page setup");
    d.check(4);
}

#[test]
fn choices_are_read_from_json_and_the_layout_is_written_as_json() {
    let sheets: PrintSheets =
        serde_json::from_value(json!({ "kind": "named", "names": ["A"] })).unwrap();
    assert_eq!(sheets, named("A"));
    let o: PrintOverrides =
        serde_json::from_value(json!({ "fitToWidth": 1, "titleRows": "1:3" })).unwrap();
    let p = options(Some(&o));
    assert_eq!(
        (p.fit_to_width, p.title_rows.as_deref()),
        (Some(1), Some("1:3"))
    );
    assert_eq!(p.title.as_deref(), Some("a"));
    assert!(p.creation_date.is_none());

    let d = Desk::new("a.xlsx", book());
    let layout = d.session.print_layout(&d.target, &named("Data"), &p);
    let v = serde_json::to_value(layout.unwrap()).unwrap();
    assert_eq!(v["sheets"][0]["titleRows"], "1:3");
    assert_eq!(v["sheets"][0]["setup"]["fitToPage"], true);
}
