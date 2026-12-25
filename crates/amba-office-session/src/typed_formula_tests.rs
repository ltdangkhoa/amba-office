//! A formula typed with `;` between its arguments: what the file has afterwards, and the value it shows.

use amba_office::numfmt::{Locale, NumberLocale};
use amba_office::verifier::package::Package;
use amba_office::xlsx::replace::{LookIn, Options};
use amba_office::xlsx::view::{CellValue, ViewWorkbook};
use rust_xlsxwriter::{Formula, Workbook};

use crate::plan_paste::{plan_paste, Paste, PasteCell};
use crate::plan_replace::{plan_replace, ReplaceAsk};
use crate::test_store::Desk;
use crate::{Actor, CellBatch, CellEdit, OpsOptions, Precondition, WriteMeta};

const EN: Locale = Locale::EnUs;
const VI: Locale = Locale::ViVn;

/// 5 in A1, 1.25 in A2, and in D1 a formula as it was written before: with its `;`.
fn desk() -> Desk {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    s.write_number(0, 0, 5.0).unwrap();
    s.write_number(1, 0, 1.25).unwrap();
    let old = Formula::new("IF(A1>1;2;3)").set_result("2");
    s.write_formula(0, 3, old).unwrap();
    Desk::new("a.xlsx", wb.save_to_buffer().unwrap())
}

/// The text of the formula in the file, and its value.
fn stored(d: &Desk, at: &str, row: u32, col: u32) -> (String, Option<f64>) {
    let bytes = d.bytes();
    let mut package = Package::open(bytes.clone()).unwrap();
    let sheet = package.read_str("xl/worksheets/sheet1.xml").unwrap();
    let (_, cell) = sheet.split_once(&format!(r#"<c r="{at}""#)).unwrap();
    let (_, f) = cell.split_once("<f").unwrap();
    let f = f.split_once('>').unwrap().1.split_once("</f>").unwrap().0;
    let wb = ViewWorkbook::from_bytes(bytes).unwrap();
    let value = match wb.sheet("Data").unwrap().cell(row, col).unwrap().value {
        CellValue::Number(n) => Some(n),
        _ => None,
    };
    (f.replace("&gt;", ">"), value)
}

fn type_in(d: &Desk, row: u32, col: u32, text: &str, locale: Locale) {
    write_edit(d, CellEdit::new(row, col, text), locale);
}

fn write_edit(d: &Desk, edit: CellEdit, locale: Locale) {
    let batch = CellBatch::new("Data", std::slice::from_ref(&edit), locale);
    let meta = WriteMeta::new(&Actor::Owner, "grid");
    let done = d.session.edit_cells(&d.target, batch, &d.version(), &meta);
    done.unwrap();
}

#[test]
fn typed_arguments_apart_by_semicolons_are_stored_apart_by_commas() {
    let mut wrong = Vec::new();
    for (typed, locale, formula, value) in [
        ("=IF(A1>1;2;3)", EN, "IF(A1>1,2,3)", 2.0),
        ("=IF(A1>1;2;3)", VI, "IF(A1>1,2,3)", 2.0),
        ("=IF(A1;1,5;2)", VI, "IF(A1,1.5,2)", 1.5),
        ("=A1*1,5", VI, "A1*1.5", 7.5),
        ("=MROUND(1,3;0,5)", VI, "MROUND(1.3,0.5)", 1.5),
        (
            "=IFS(A1>5,5;2;TRUE;0,5)",
            VI,
            "_xlfn.IFS(A1>5.5,2,TRUE,0.5)",
            0.5,
        ),
        ("=ROUND(1,5)", VI, "ROUND(1,5)", 1.0),
        ("=ROUND(1,5)", EN, "ROUND(1,5)", 1.0),
    ] {
        let d = desk();
        type_in(&d, 0, 1, typed, locale);
        let got = stored(&d, "B1", 0, 1);
        if got != (formula.to_string(), Some(value)) {
            wrong.push(format!("{typed} in {}: {got:?}", locale.tag()));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Pasted as an edit, and typed before the person changed the signs.
#[test]
fn an_edit_with_its_own_signs_is_read_by_them() {
    let mut pasted = CellEdit::new(0, 1, "=ROUND(A2*1,1;1)");
    let mut before = pasted.clone();
    pasted.pasted = true;
    before.numbers = Some(NumberLocale::VI_VN);
    for (edit, locale) in [(pasted, VI), (before, EN)] {
        let d = desk();
        write_edit(&d, edit, locale);
        let want = ("ROUND(A2*1.1,1)".to_string(), Some(1.4));
        assert_eq!(stored(&d, "B1", 0, 1), want);
    }
}

#[test]
fn a_pasted_formula_is_stored_like_a_typed_one() {
    for (from, value, formula) in [
        (None, "=ROUND(A2*1,1;1)", "ROUND(A2*1.1,1)"),
        (Some([0, 1]), "=ROUND(A1*1,1;1)", "ROUND(A2*1.1,1)"),
        (Some([0, 1]), "=ROUND(A1,1)", "ROUND(A2,1)"),
    ] {
        let d = desk();
        let mut cell = PasteCell::new(1, 1, value);
        cell.from = from;
        let cells = [cell];
        let ops = plan_paste(&d.view(), &Paste::new("Data", &cells, VI))
            .unwrap()
            .ops;
        write(&d, &ops);
        assert_eq!(stored(&d, "B2", 1, 1).0, formula, "{value}");
    }
}

fn write(d: &Desk, ops: &[amba_office::xlsx::ops::Op]) {
    let meta = WriteMeta::new(&Actor::Owner, "grid");
    let base = Precondition::Version(d.version());
    let o = OpsOptions::default();
    d.session
        .apply_ops(&d.target, ops, &base, o, &meta)
        .unwrap();
}

/// A file that has such a formula already: a write into another cell leaves it as it is, and one of
/// its own cell stores it right.
#[test]
fn a_formula_stored_with_semicolons_is_repaired_when_its_cell_is_written() {
    let d = desk();
    type_in(&d, 0, 0, "0", EN);
    let kept = ("IF(A1>1;2;3)".to_string(), Some(3.0));
    assert_eq!(stored(&d, "D1", 0, 3), kept);

    type_in(&d, 0, 3, "=IF(A1>1;2;4)", EN);
    let typed = ("IF(A1>1,2,4)".to_string(), Some(4.0));
    assert_eq!(stored(&d, "D1", 0, 3), typed);

    let d = desk();
    let options = Options {
        look_in: LookIn::Formulas,
        ..Options::default()
    };
    let ask = ReplaceAsk {
        sheet: "Data",
        find: "2;3",
        with: "7;3",
        options: &options,
        cell: None,
    };
    let plan = plan_replace(&d.view(), &ask, VI).unwrap();
    assert_eq!(plan.replaced, 1);
    write(&d, &plan.ops);
    let replaced = ("IF(A1>1,7,3)".to_string(), Some(7.0));
    assert_eq!(stored(&d, "D1", 0, 3), replaced);
}
