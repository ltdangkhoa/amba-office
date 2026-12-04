use super::formula::{decode, number_text, sheet_quote, Ctx};
use super::test_writer::*;
use super::*;
use crate::xlsx::read::{Formulas, Workbook};

const REL: u16 = 0xC000;

fn ref_(row: u16, col: u16) -> Vec<u8> {
    B::new().u8(0x24).u16(row).u16(col | REL).0
}

fn area(r1: u16, r2: u16, c1: u16, c2: u16) -> Vec<u8> {
    B::new()
        .u8(0x25)
        .u16(r1)
        .u16(r2)
        .u16(c1 | REL)
        .u16(c2 | REL)
        .0
}

/// Globals with a SUPBOOK for this workbook, two EXTERNSHEET entries and one name.
fn globals() -> Vec<Vec<u8>> {
    let mut g = standard_globals();
    g.push(rec(0x01AE, &B::new().u16(2).u16(0x0401).0));
    g.push(rec(
        0x0017,
        &B::new().u16(2).u16(0).u16(1).u16(1).u16(0).u16(0).u16(1).0,
    ));
    let rate = B::new().u8(0x1F).f64(0.1).0;
    g.push(rec(
        0x0018,
        &B::new()
            .u16(0)
            .u8(0)
            .u8(4)
            .u16(rate.len() as u16)
            .u16(0)
            .u16(0)
            .u32(0)
            .u8(0)
            .raw(b"Rate")
            .raw(&rate)
            .0,
    ));
    g
}

fn book_with(cells: Vec<Vec<u8>>) -> (Workbook, Report) {
    let c = convert(&xls(
        &globals(),
        &[
            sheet("Main", cells),
            sheet("Data sheet", vec![number(1, 1, 15, 5.0)]),
        ],
    ))
    .unwrap();
    (Workbook::from_bytes(c.xlsx).unwrap(), c.report)
}

fn formula_at(wb: &Workbook, row: u32, col: u32) -> (Option<String>, String) {
    let s = wb.sheet_at(0, Formulas::Cached).unwrap();
    let c = s.cell(row, col).unwrap();
    (c.formula.map(|f| f.into_owned()), format!("{:?}", c.value))
}

#[test]
fn operators_functions_and_references() {
    let add = [ref_(0, 0), ref_(0, 1), vec![0x1E, 2, 0, 0x05, 0x03]].concat();
    let sum = [area(0, 1, 0, 1), vec![0x19, 0x10, 0, 0]].concat();
    let iff = [
        ref_(0, 0),
        vec![0x1E, 1, 0, 0x0D, 0x19, 0x02, 4, 0],
        B::new().u8(0x17).u8(3).u8(0).raw(b"yes").0,
        vec![0x1D, 0, 0x42, 3, 1, 0],
    ]
    .concat();
    let d3 = B::new().u8(0x3A).u16(0).u16(1).u16(1).0;
    let name = [ref_(0, 0), B::new().u8(0x23).u32(1).0, vec![0x05]].concat();
    let col = [area(0, 65535, 0, 0), vec![0x42, 1, 4, 0]].concat();
    let unary = [ref_(0, 0), vec![0x13, 0x15, 0x1E, 50, 0, 0x14, 0x04]].concat();
    let (wb, report) = book_with(vec![
        number(0, 0, 15, 2.0),
        number(0, 1, 15, 3.0),
        formula(1, 0, 15, 8.0, &add),
        formula(1, 1, 15, 10.0, &sum),
        formula(1, 2, 15, 0.0, &iff),
        formula(1, 3, 15, 5.0, &d3),
        formula(1, 4, 15, 0.2, &name),
        formula(1, 5, 15, 2.0, &col),
        formula(1, 6, 15, -2.5, &unary),
    ]);
    assert!(report.unsupported.is_empty(), "{:?}", report.unsupported);
    assert_eq!(formula_at(&wb, 1, 0).0.as_deref(), Some("A1+B1*2"));
    assert_eq!(formula_at(&wb, 1, 1).0.as_deref(), Some("SUM(A1:B2)"));
    assert_eq!(
        formula_at(&wb, 1, 2).0.as_deref(),
        Some("IF(A1>1,\"yes\",FALSE)")
    );
    assert_eq!(
        formula_at(&wb, 1, 3).0.as_deref(),
        Some("'Data sheet'!$B$2")
    );
    assert_eq!(formula_at(&wb, 1, 4).0.as_deref(), Some("A1*Rate"));
    assert_eq!(formula_at(&wb, 1, 5).0.as_deref(), Some("SUM(A:A)"));
    assert_eq!(formula_at(&wb, 1, 6).0.as_deref(), Some("(-A1)-50%"));
    assert_eq!(formula_at(&wb, 1, 0).1, "Number(8.0)");
}

#[test]
fn defined_names_reach_workbook_xml() {
    let bytes = xls(&globals(), &[sheet("Main", vec![])]);
    let c = convert(&bytes).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(c.xlsx)).unwrap();
    let mut s = String::new();
    std::io::Read::read_to_string(&mut zip.by_name("xl/workbook.xml").unwrap(), &mut s).unwrap();
    assert!(
        s.contains(r#"<definedName name="Rate">0.1</definedName>"#),
        "{s}"
    );
}

#[test]
fn shared_formulas_expand_per_cell() {
    let exp = B::new().u8(0x01).u16(0).u16(1).0;
    // RefN: same row, one column to the left; times 2.
    let shared = [
        B::new().u8(0x2C).u16(0).u16(0xFF | REL).0,
        vec![0x1E, 2, 0, 0x05],
    ]
    .concat();
    let shrfmla = rec(
        0x04BC,
        &B::new()
            .u16(0)
            .u16(2)
            .u8(1)
            .u8(1)
            .u8(0)
            .u8(3)
            .u16(shared.len() as u16)
            .raw(&shared)
            .0,
    );
    let (wb, report) = book_with(vec![
        number(0, 0, 15, 1.0),
        formula(0, 1, 15, 2.0, &exp),
        shrfmla,
        formula(1, 1, 15, 0.0, &exp),
        formula(2, 1, 15, 0.0, &exp),
    ]);
    assert!(report.unsupported.is_empty());
    for r in 0..3 {
        assert_eq!(formula_at(&wb, r, 1).0, Some(format!("A{}*2", r + 1)));
    }
}

#[test]
fn array_formulas_anchor_on_the_first_cell() {
    let exp = B::new().u8(0x01).u16(0).u16(2).0;
    let body = [
        area(0, 1, 0, 0),
        area(0, 1, 1, 1),
        vec![0x05, 0x42, 1, 4, 0],
    ]
    .concat();
    let array = rec(
        0x0221,
        &B::new()
            .u16(0)
            .u16(1)
            .u8(2)
            .u8(2)
            .u16(0)
            .u32(0)
            .u16(body.len() as u16)
            .raw(&body)
            .0,
    );
    let (wb, _) = book_with(vec![
        formula(0, 2, 15, 9.0, &exp),
        array,
        formula(1, 2, 15, 9.0, &exp),
    ]);
    assert_eq!(formula_at(&wb, 0, 2).0.as_deref(), Some("SUM(A1:A2*B1:B2)"));
    assert_eq!(formula_at(&wb, 1, 2), (None, "Number(9.0)".to_string()));
}

#[test]
fn cached_string_and_bool_results() {
    let s = B::new().u8(0x17).u8(2).u8(0).raw(b"hi").0;
    let (wb, _) = book_with(vec![
        formula_raw(0, 0, 15, &[0, 0, 0, 0, 0, 0, 0xFF, 0xFF], 0, &s),
        rec(0x0207, &B::new().str16("hi").0),
        formula_raw(0, 1, 15, &[1, 0, 1, 0, 0, 0, 0xFF, 0xFF], 0, &[0x1D, 1]),
        formula_raw(
            0,
            2,
            15,
            &[2, 0, 0x2A, 0, 0, 0, 0xFF, 0xFF],
            0,
            &[0x1C, 0x2A],
        ),
    ]);
    assert_eq!(
        formula_at(&wb, 0, 0),
        (Some("\"hi\"".into()), "Text(\"hi\")".into())
    );
    assert_eq!(
        formula_at(&wb, 0, 1),
        (Some("TRUE".into()), "Bool(true)".into())
    );
    assert_eq!(
        formula_at(&wb, 0, 2),
        (Some("#N/A".into()), "Error(\"#N/A\")".into())
    );
}

#[test]
fn unknown_tokens_keep_the_cached_value_and_are_reported() {
    let (wb, report) = book_with(vec![
        formula(0, 0, 15, 42.0, &B::new().u8(0x02).u16(0).u16(0).0),
        formula(0, 1, 15, 7.0, &[0x1E, 1, 0, 0x21, 200, 0]),
    ]);
    assert_eq!(formula_at(&wb, 0, 0), (None, "Number(42.0)".into()));
    assert_eq!(formula_at(&wb, 0, 1), (None, "Number(7.0)".into()));
    let tokens: Vec<String> = report
        .unsupported
        .iter()
        .map(|u| format!("{}!{} {}", u.sheet, u.cell, u.token))
        .collect();
    assert_eq!(tokens, vec!["Main!A1 ptgTbl", "Main!B1 func#200"]);
}

#[test]
fn array_constants_decode_every_item_kind() {
    let book = globals::read(&stream(&globals(), &[])).unwrap();
    let ctx = Ctx {
        book: &book,
        sheet_names: &[],
        base: (0, 0),
    };
    let extra = B::new()
        .u8(1)
        .u16(1)
        .u8(1)
        .f64(1.0)
        .u8(2)
        .str16("a")
        .u8(4)
        .u8(1)
        .raw(&[0; 7])
        .u8(0x10)
        .u8(0x2A)
        .raw(&[0; 7])
        .0;
    assert_eq!(
        decode(&[0x60, 0, 0, 0, 0, 0, 0, 0], &extra, &ctx).unwrap(),
        "{1,\"a\";TRUE,#N/A}"
    );
    assert_eq!(decode(&[0x03], &[], &ctx), Err("stackUnderflow".into()));
}

#[test]
fn number_and_sheet_name_text() {
    assert_eq!(number_text(0.1), "0.1");
    assert_eq!(number_text(1e20), "1E+20");
    assert_eq!(number_text(-3.0), "-3");
    assert_eq!(sheet_quote("Sổ_1"), "Sổ_1");
    assert_eq!(sheet_quote("A1"), "'A1'");
    assert_eq!(sheet_quote("it's"), "'it''s'");
    assert_eq!(sheet_quote("2023"), "'2023'");
}

/// A 3-D reference through an EXTERNSHEET entry whose sheet was deleted (itab -1) stays
/// `#REF!`, as Excel caches it (BIN24). x2t prints such a reference as a plain `A6` on the
/// formula's own sheet, which points it at the wrong cells; the five public files where our
/// formulas differ from x2t's by `#REF!` are all this case.
#[test]
fn a_reference_to_a_deleted_sheet_stays_ref_error() {
    let mut g = standard_globals();
    g.push(rec(0x01AE, &B::new().u16(2).u16(0x0401).0));
    let xti = |b: B, first: i16| b.u16(0).u16(first as u16).u16(first as u16);
    g.push(rec(0x0017, &xti(xti(B::new().u16(2), 1), -1).0));
    let d3 = |ixti: u16| B::new().u8(0x5A).u16(ixti).u16(5).u16(0xC000).0;
    let c = convert(&xls(
        &g,
        &[
            sheet(
                "Main",
                vec![
                    formula(0, 0, 15, 5.0, &d3(0)),
                    formula(0, 1, 15, 0.0, &d3(1)),
                ],
            ),
            sheet("Data", vec![number(5, 0, 15, 5.0)]),
        ],
    ))
    .unwrap();
    assert!(
        c.report.unsupported.is_empty(),
        "{:?}",
        c.report.unsupported
    );
    let wb = Workbook::from_bytes(c.xlsx).unwrap();
    assert_eq!(formula_at(&wb, 0, 0).0.as_deref(), Some("Data!A6"));
    assert_eq!(formula_at(&wb, 0, 1).0.as_deref(), Some("#REF!"));
}

/// Every error text is written back with its own BIFF code: `#N/A` was saved as 0x01, which
/// our reader shows as `#N/A` but Excel and calamine reject (BIN20, public .xls corpus).
#[test]
fn error_texts_get_their_own_biff_codes() {
    for code in [0x00, 0x07, 0x0F, 0x17, 0x1D, 0x24, 0x2A, 0x2B] {
        assert_eq!(
            super::formula::error_code(super::formula::error_text(code)),
            code
        );
    }
    assert_eq!(super::formula::error_code("#SPILL!"), 0x2A);
}
