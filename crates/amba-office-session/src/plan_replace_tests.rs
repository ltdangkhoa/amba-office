//! The matches of a search and the replace that follows it visit the same cells; one write takes
//! them all, one undo brings them back; and what is refused.

use amba_office::xlsx::replace::LookIn;
use amba_office::xlsx::view::{CellValue, ViewWorkbook};
use rust_xlsxwriter::{Format, Formula, Workbook};

use super::*;
use crate::test_store::{refusal, Desk};
use crate::{Actor, OpsOptions, WriteMeta, WriteOutcome};

/// `Data`: A1:A3 text, B1 = 120, B2 = B1*2, B3 = 7. `Other`: A1 text. `Hidden`: A1 text.
fn book() -> Vec<u8> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    s.write_string(0, 0, "North").unwrap();
    s.write_string(1, 0, "north 2").unwrap();
    s.write_string(2, 0, "South").unwrap();
    s.write_number(0, 1, 120.0).unwrap();
    let double = Formula::new("=B1*2").set_result("240");
    s.write_formula(1, 1, double).unwrap();
    s.write_number(2, 1, 7.0).unwrap();
    for name in ["Other", "Hidden"] {
        let s = wb.add_worksheet().set_name(name).unwrap();
        s.write_string(0, 0, "north").unwrap();
        s.set_hidden(name == "Hidden");
    }
    wb.save_to_buffer().unwrap()
}

fn everywhere() -> Options {
    Options {
        within: Within::Workbook,
        ..Options::default()
    }
}

fn ask<'a>(find: &'a str, with: &'a str, options: &'a Options) -> ReplaceAsk<'a> {
    ReplaceAsk {
        sheet: "Data",
        find,
        with,
        options,
        cell: None,
    }
}

fn plan(wb: &ViewWorkbook, a: &ReplaceAsk<'_>) -> ReplacePlan {
    plan_replace(wb, a, Locale::EnUs).unwrap()
}

/// Replaces in one go with the plan, as a page does.
fn write(d: &Desk, a: &ReplaceAsk<'_>) -> WriteOutcome {
    let meta = WriteMeta::new(&Actor::Owner, "grid");
    let o = OpsOptions::default();
    let done = d
        .session
        .plan_and_apply(&d.target, &d.version(), o, &meta, |wb| {
            Ok(plan_replace(wb, a, Locale::EnUs)?.ops)
        });
    done.unwrap()
}

fn text(d: &Desk, sheet: &str, row: u32, col: u32) -> String {
    match d.view().sheet(sheet).unwrap().cell(row, col).unwrap().value {
        CellValue::Text(t) => t.to_string(),
        CellValue::Number(n) => n.to_string(),
        v => format!("{v:?}"),
    }
}

#[test]
fn the_list_holds_the_cells_that_a_replace_visits() {
    let wb = ViewWorkbook::from_bytes(book()).unwrap();
    for find in ["north", "2", "B1", "=", "nothing", "("] {
        for within in [Within::Sheet, Within::Workbook] {
            for look_in in [LookIn::Formulas, LookIn::Values] {
                for (match_case, entire_cell) in [(false, false), (true, false), (false, true)] {
                    let o = Options {
                        match_case,
                        entire_cell,
                        look_in,
                        within,
                    };
                    let m = replace_matches(&wb, "Data", find, &o, Locale::EnUs).unwrap();
                    let p = plan(&wb, &ask(find, "x", &o));
                    assert_eq!(m.total, p.replaced + p.skipped, "{find} {o:?}");
                }
            }
        }
    }
    // The shown sheet is listed; the others, a hidden one too, are counted.
    let m = replace_matches(&wb, "Data", "north", &everywhere(), Locale::EnUs).unwrap();
    assert_eq!(
        (m.cells, m.total, m.truncated),
        (vec![0, 0, 1, 0], 4, false)
    );
}

#[test]
fn a_replace_is_one_write_and_one_undo() {
    let d = Desk::new("a.xlsx", book());
    let before = d.bytes();
    let o = everywhere();
    let out = write(&d, &ask("north", "West", &o));
    d.check(1);
    let got = [("Data", 0), ("Data", 1), ("Data", 2), ("Other", 0)];
    let got = got.map(|(sheet, row)| text(&d, sheet, row, 0));
    assert_eq!(got, ["West", "West 2", "South", "West"]);
    let rev = out.recorded.revision().unwrap();
    let meta = WriteMeta::new(&Actor::Owner, "grid");
    let undone = d.session.undo(&d.target, rev, &d.version(), &meta);
    undone.unwrap();
    assert_eq!(d.bytes(), before);
}

#[test]
fn a_formula_is_replaced_in_its_text_and_a_number_stays_one() {
    let d = Desk::new("a.xlsx", book());
    let o = Options::default();
    write(&d, &ask("B1*2", "B3*2", &o));
    assert_eq!(text(&d, "Data", 1, 1), "14");
    write(&d, &ask("120", "130", &o));
    let wb = d.view();
    let s = wb.sheet("Data").unwrap();
    let b1 = s.cell(0, 1).unwrap().value;
    assert!(matches!(b1, CellValue::Number(n) if n == 130.0), "{b1:?}");
}

#[test]
fn a_formula_that_would_not_parse_is_counted_and_nothing_is_planned() {
    let wb = ViewWorkbook::from_bytes(book()).unwrap();
    let o = Options::default();
    let p = plan(&wb, &ask("*", "((", &o));
    assert_eq!((p.replaced, p.skipped, p.ops.len()), (0, 1, 0));
}

#[test]
fn one_cell_or_as_many_as_the_cap_in_operations_of_a_size() {
    let wb = ViewWorkbook::from_bytes(book()).unwrap();
    let o = everywhere();
    let one = ReplaceAsk {
        cell: Some((1, 0)),
        ..ask("north", "x", &o)
    };
    let p = plan(&wb, &one);
    assert_eq!((p.replaced, p.ops.len()), (1, 1));
    // A cell that does not match.
    let other = ReplaceAsk {
        cell: Some((2, 0)),
        ..one
    };
    assert_eq!(plan(&wb, &other).replaced, 0);
    let all = ask("north", "x", &o);
    let capped = plan_replace_within(&wb, &all, Locale::EnUs, 3, 1).unwrap();
    assert_eq!(
        (capped.replaced, capped.capped, capped.ops.len()),
        (3, true, 3)
    );
}

#[test]
fn what_is_refused() {
    let wb = ViewWorkbook::from_bytes(book()).unwrap();
    let o = Options::default();
    let refused = |a: ReplaceAsk<'_>| refusal(plan_replace(&wb, &a, Locale::EnUs));
    let empty = ("empty_query".to_string(), "nothing to find".to_string());
    assert_eq!(refused(ask("", "x", &o)), empty);
    let gone = ("no_sheet".to_string(), "no sheet named Gone".to_string());
    let on_gone = ReplaceAsk {
        sheet: "Gone",
        ..ask("a", "x", &o)
    };
    assert_eq!(refused(on_gone), gone);
    let listed = replace_matches(&wb, "Gone", "a", &o, Locale::EnUs);
    assert_eq!(refusal(listed), gone);
    assert!(check_replaceable(Path::new("a.XLSM")).is_ok());
    let (code, text) = refusal(check_replaceable(Path::new("a.xls")));
    assert_eq!(code, "file_type");
    assert_eq!(
        text,
        "only .xlsx and .xlsm files can be searched and replaced here, not .xls"
    );
}

/// A number as it is shown can be refused: the cells written and left alone are those listed.
#[test]
fn the_list_counts_the_shown_numbers_that_are_left_alone() {
    let mut book = Workbook::new();
    let s = book.add_worksheet().set_name("Data").unwrap();
    let codes = [
        "#,##0", "#,##0.00", "0.00%", "0.00E+00", "# ?/?", "#,##0,", "mm/yyyy",
    ];
    for (row, code) in codes.iter().enumerate() {
        let f = Format::new().set_num_format(*code);
        s.write_number_with_format(row as u32, 0, 41_234.567_8, &f)
            .unwrap();
    }
    let wb = ViewWorkbook::from_bytes(book.save_to_buffer().unwrap()).unwrap();
    let o = Options {
        look_in: LookIn::Values,
        ..Options::default()
    };
    let mut skipped = 0;
    for locale in [Locale::EnUs, Locale::ViVn] {
        for (find, with) in [("1", "2"), ("4", "40"), ("1", ""), ("1,2", "2"), ("%", "")] {
            let m = replace_matches(&wb, "Data", find, &o, locale).unwrap();
            let p = plan_replace(&wb, &ask(find, with, &o), locale).unwrap();
            assert_eq!(m.total, p.replaced + p.skipped, "{find} by {with}");
            skipped += p.skipped;
        }
    }
    assert!(skipped > 0);
}
