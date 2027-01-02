//! Recalculation of a workbook with many lookups in long ranges: ten sheets with 180,000 formulas at
//! full size. The shape is that of a ledger: every line finds an account and an article, and sums
//! its own account over the whole ledger. A summary sums codes that stand in several columns.
//!
//! The times at full size, to be read by a person:
//! `cargo test --release --lib large_ledger -- --ignored --nocapture`.

use std::time::{Duration, Instant};

use rust_xlsxwriter::{Formula, Workbook as Writer, Worksheet};

use super::recalc_package;
use crate::evaluator::{evaluate_workbook_until, CellEntry, SheetGrid};
use crate::xlsx::ops::parse_ops;
use crate::xlsx::test_support::part_text;

/// The value every formula is saved with: none of them has it.
const OLD: &str = "-987654";

/// How many formulas of each kind [`ledger`] wrote.
#[derive(Default, Debug)]
struct Counts {
    all: usize,
    vlookup: usize,
    sumif: usize,
    /// Lookups that find nothing.
    missed: usize,
}

/// A sheet of the file and of the evaluator, which counts the formulas written to it.
struct Sheet<'a> {
    ws: &'a mut Worksheet,
    grid: SheetGrid,
    n: &'a mut Counts,
}

impl Sheet<'_> {
    /// `row` from 1, as in the formulas.
    fn formula(&mut self, row: usize, col: u16, f: String) {
        self.n.all += 1;
        self.n.vlookup += usize::from(f.contains("VLOOKUP("));
        self.n.sumif += usize::from(f.contains("SUMIF"));
        self.grid
            .set_plain_formula(row, usize::from(col) + 1, format!("={f}"));
        let f = Formula::new(f).set_result(OLD);
        self.ws.write_formula(row as u32 - 1, col, f).unwrap();
    }

    fn number(&mut self, row: usize, col: u16, n: usize) {
        self.grid.set_number(row, usize::from(col) + 1, n as f64);
        self.ws.write(row as u32 - 1, col, n as f64).unwrap();
    }

    fn text(&mut self, row: usize, col: u16, t: String) {
        self.grid.set_text(row, usize::from(col) + 1, t.clone());
        self.ws.write(row as u32 - 1, col, t).unwrap();
    }
}

/// The code of an article: texts, and numbers for every fifth.
fn article(s: &mut Sheet, row: usize, col: u16, i: usize) {
    match i % 5 {
        0 => s.number(row, col, 700_000 + i),
        _ => s.text(row, col, format!("Vt{i:05}")),
    }
}

/// The workbook as a file and as sheets of the evaluator, its number of rows divided by `part`.
fn ledger(part: usize) -> (Vec<u8>, Vec<SheetGrid>, Counts) {
    let mut n = Counts::default();
    let mut grids = Vec::new();
    let mut wb = Writer::new();
    let (lines, articles) = (12_125 / part, 12_172 / part);
    let (last, last_article) = (lines + 1, articles + 1);
    let mut add = |name: &str, fill: &mut dyn FnMut(&mut Sheet)| {
        let ws = wb.add_worksheet().set_name(name).unwrap();
        let grid = SheetGrid::named(name);
        let mut sheet = Sheet {
            ws,
            grid,
            n: &mut n,
        };
        fill(&mut sheet);
        grids.push(sheet.grid);
    };
    // Sums over the sheet behind it, so that values travel over several sheets.
    add("Report", &mut |s| {
        s.formula(1, 0, "TODAY()".into());
        for r in 2..=1_251 / part {
            article(s, r, 0, r * 7);
            let f = format!("SUMIF(Ledger!$G$2:$G${last},A{r},Ledger!$J$2:$J${last})");
            s.formula(r, 1, f);
        }
        for r in 2..=626 / part {
            s.formula(r, 2, format!("SUMIF(Ledger!G:G,A{r},Ledger!H:H)"));
        }
        s.formula(2, 3, "SUM(B2:B2000)".into());
        // Over the lookups of a sheet, some of which find nothing.
        let last = 3_300 / part + 1;
        for r in 2..=10 {
            let f = format!("SUMIF(Part1!$D$2:$D${last},{r}-2,Part1!$B$2:$B${last})");
            s.formula(r, 4, f);
        }
    });
    add("Ledger", &mut |s| {
        for i in 0..lines {
            let r = i + 2;
            s.number(r, 0, 45_292 + i / 40);
            match i % 3 {
                0 => s.number(r, 1, 1_000 + i * 31 % 150),
                _ => s.text(r, 1, format!("a{}", 1_000 + i * 31 % 150)),
            }
            s.formula(r, 2, format!("VLOOKUP(B{r},Accounts!$A$2:$C$301,2,0)"));
            s.formula(r, 3, format!("VLOOKUP(B{r},Accounts!$A$2:$C$301,3,FALSE)"));
            s.formula(r, 4, format!("TEXT(A{r},\"mm/yyyy\")"));
            s.formula(r, 5, format!("CONCATENATE(B{r},\"-\",E{r})"));
            article(s, r, 6, i * 7 % articles);
            s.number(r, 7, 1 + i % 9);
            let f = format!("VLOOKUP(G{r},Articles!$A$2:$D${last_article},4,0)");
            s.formula(r, 8, f);
            s.formula(r, 9, format!("H{r}*I{r}"));
            s.formula(r, 10, format!("SUMIF($B$2:$B${last},B{r},$J$2:$J${last})"));
            s.formula(r, 11, format!("VLOOKUP(E{r},Months!$A$2:$B$25,2,0)"));
        }
    });
    add("Accounts", &mut |s| {
        for i in 0..300 {
            // Upper case here, lower case in the ledger; a number is another account than a text.
            match i % 2 {
                0 => s.number(i / 2 + 2, 0, 1_000 + i / 2),
                _ => s.text(i / 2 + 152, 0, format!("A{}", 1_000 + i / 2)),
            }
        }
        for r in 2..=301 {
            s.text(r, 1, format!("Account {r}"));
            s.number(r, 2, r % 9);
        }
    });
    add("Articles", &mut |s| {
        for i in 0..articles {
            article(s, i + 2, 0, i);
            s.text(i + 2, 1, format!("Article {i}"));
            s.text(i + 2, 2, "kg".into());
            s.number(i + 2, 3, 1_000 + i * 13 % 977);
        }
    });
    add("Months", &mut |s| {
        for m in 0..24 {
            s.text(m + 2, 0, format!("{:02}/{}", m % 12 + 1, 2024 + m / 12));
            s.number(m + 2, 1, m + 1);
        }
    });
    add("Stock", &mut |s| {
        for i in 0..7_275 / part {
            let r = i + 2;
            article(s, r, 0, i * 11 % articles);
            let f = format!("VLOOKUP(A{r},Articles!$A$2:$D${last_article},2,0)");
            s.formula(r, 1, f);
            s.formula(r, 2, format!("CONCATENATE(B{r},\" (\",A{r},\")\")"));
        }
    });
    for d in 1..=2 {
        add(&format!("Part{d}"), &mut |s| {
            for i in 0..3_300 / part {
                let r = i + 2;
                let from = r - i % 30;
                s.number(r, 0, 1_000 + i % 150);
                s.number(r, 1, i % 17);
                s.formula(
                    r,
                    2,
                    format!(
                        "SUMIF($A${from}:$A${},A{r},$B${from}:$B${})",
                        from + 29,
                        from + 29
                    ),
                );
                // Some lines have no such account.
                if i % 39 == 1 {
                    s.n.missed += 1;
                    s.formula(r, 3, format!("VLOOKUP(-A{r},Accounts!$A$2:$C$301,3,0)"));
                } else if i % 3 < 2 {
                    s.formula(r, 3, format!("VLOOKUP(A{r},Accounts!$A$2:$C$301,3,0)"));
                }
                s.formula(r, 4, format!("C{r}*2+B{r}"));
            }
        });
    }
    // Codes in several columns, and in as many behind them the amounts.
    let codes = 1_000 / part.min(4);
    add("Costs", &mut |s| {
        for i in 0..codes {
            for c in 0..5 {
                article(s, i + 2, c, i * 5 + usize::from(c));
                s.number(i + 2, 5 + c, 1 + (i * 7 + usize::from(c)) % 90);
            }
        }
    });
    add("Summary", &mut |s| {
        for i in 0..9_835 / part {
            let r = i + 2;
            // Every line asks for another code; half of them are found.
            article(s, r, 0, i);
            // The sums reach as far as the codes do: from the column given to the four behind it.
            for (col, to) in [(1, "F"), (2, "J"), (3, "F")]
                .into_iter()
                .take(if i < 9_448 / part { 3 } else { 2 })
            {
                let f = format!(
                    "SUMIF(Costs!$A$2:$E${},$A{r},Costs!$F$2:${to}${})",
                    codes + 1,
                    codes + 1
                );
                s.formula(r, col, f);
            }
            let f = match i % 2 {
                0 => format!("SUMIF(Ledger!$G$2:$G${last},A{r}&\"\",Ledger!$J$2:$J${last})"),
                _ => format!("SUMIFS(Ledger!$J$2:$J${last},Ledger!$G$2:$G${last},LEFT(A{r},7),Ledger!$B$2:$B${last},\">0\")"),
            };
            s.formula(r, 4, f);
        }
    });
    (wb.save_to_buffer().unwrap(), grids, n)
}

/// The number of cells in a sheet of the file that hold [`OLD`].
fn old_values(book: &[u8], sheet: usize) -> usize {
    let xml = part_text(book, &format!("xl/worksheets/sheet{sheet}.xml"));
    xml.matches(OLD).count()
}

/// The workbook with another number in one cell of the ledger.
fn edited(book: &[u8]) -> Vec<u8> {
    let ops = serde_json::json!([{ "op": "set_cells", "sheet": "Ledger",
        "cells": [{ "ref": "H5", "value": 77 }] }]);
    let ops = parse_ops(&ops).unwrap();
    crate::edit::edit_xlsx_bytes(book, &ops).unwrap().bytes
}

#[test]
fn no_formula_of_a_ledger_keeps_its_old_value() {
    let (book, _, counts) = ledger(8);
    let (whole, stats) = recalc_package(book.clone()).unwrap();
    // `TODAY()`: no clock is set.
    let today = "Report!A1 (unsupported function TODAY)";
    let missed = |why: &String| why.ends_with(" (VLOOKUP: no match)");
    assert_eq!(stats.unresolved.first().map(String::as_str), Some(today));
    assert!(stats.unresolved[1..].iter().all(missed), "{stats:?}");
    // The error of a lookup that finds nothing is written, and named all the same.
    assert!(counts.missed > 20, "{counts:?}");
    assert_eq!(stats.unresolved_total, 1 + counts.missed);
    assert_eq!(stats.unresolved_errors, counts.missed);
    assert!(!stats.out_of_time);
    assert_eq!(stats.updated, counts.all - 1);
    assert_eq!((1..=10).map(|i| old_values(&whole, i)).sum::<usize>(), 1);
    // An edit calculates the sheet it changes and the one that reads it.
    let out = edited(&book);
    assert_eq!((old_values(&out, 1), old_values(&out, 2)), (1, 0));
}

/// By steps, not by the clock: a step reads a cell. A scan for every formula takes over 200 million.
#[test]
fn a_ledger_at_full_size_is_calculated_within_the_step_budget() {
    let (_, mut grids, counts) = ledger(1);
    let cells: usize = grids.iter().map(|g| g.cells.len()).sum();
    evaluate_workbook_until(&mut grids, Instant::now() + Duration::from_secs(3_600));
    for g in &grids {
        assert!(!g.out_of_time());
        for (&(r, c), cell) in &g.cells {
            let formula = matches!(cell, CellEntry::Formula { .. });
            let missed = g.sure_error(r, c) == Some("#N/A");
            let today = g.name.as_deref() == Some("Report") && (r, c) == (1, 1);
            assert!(
                !formula || today || missed || g.formula_value(r, c).is_some(),
                "{:?} {r} {c}: {:?}",
                g.name,
                g.issues.get(&(r, c))
            );
        }
    }
    let steps: usize = grids.iter().map(SheetGrid::all_steps).sum();
    println!("{steps} steps for {cells} cells, {counts:?}");
    assert!(steps < 10 * cells, "{steps} steps for {cells} cells");
}

#[test]
#[ignore = "measures times, in a release build"]
fn times_of_a_large_ledger() {
    let (book, mut grids, counts) = ledger(1);
    println!("{} KB, {counts:?}", book.len() / 1024);
    let t = Instant::now();
    crate::evaluator::evaluate_workbook(&mut grids);
    println!("evaluate_workbook {:?}", t.elapsed());
    let t = Instant::now();
    let (_, stats) = recalc_package(book.clone()).unwrap();
    println!(
        "recalc_package {:?}: {} formulas without a value",
        t.elapsed(),
        stats.unresolved_total
    );
    let t = Instant::now();
    let out = edited(&book);
    println!("edit_xlsx_bytes {:?}", t.elapsed());
    let old = old_values(&out, 1) + old_values(&out, 2);
    println!("{old} formulas of the two sheets calculated keep their old value");
}

/// Edits in a workbook with many formulas that find what they read while they are calculated.
#[test]
#[ignore = "measures times, in a release build"]
fn times_of_many_moving_formulas() {
    let plain = |r: u32| format!("A{r}*2");
    let offset = |r: u32| format!("OFFSET($A$1,{r}-1,0)*2");
    let indirect = |_: u32| "INDIRECT(\"A\"&ROW())*2".to_string();
    let sum = |r: u32| format!("SUM(OFFSET(A{r},0,0,5,1))");
    let chain = |r: u32| match r {
        1 => "A1".to_string(),
        r => format!("OFFSET(C{r},-1,0)+A{r}"),
    };
    let kinds: [(&str, &dyn Fn(u32) -> String); 5] = [
        ("plain", &plain),
        ("offset", &offset),
        ("indirect", &indirect),
        ("sum", &sum),
        ("chain", &chain),
    ];
    for rows in [5_000u32, 50_000] {
        for (name, formula) in &kinds {
            let mut wb = Writer::new();
            let ws = wb.add_worksheet().set_name("Data").unwrap();
            for r in 1..=rows {
                ws.write_number(r - 1, 0, f64::from(r)).unwrap();
                let f = Formula::new(formula(r)).set_result("1");
                ws.write_formula(r - 1, 2, f).unwrap();
            }
            let (book, _) = recalc_package(wb.save_to_buffer().unwrap()).unwrap();
            for cell in ["A3", "E1"] {
                let ops = serde_json::json!([{ "op": "set_cells", "sheet": "Data",
                    "cells": [{ "ref": cell, "value": 7 }] }]);
                let ops = parse_ops(&ops).unwrap();
                let t = Instant::now();
                let out = crate::edit::edit_xlsx_bytes(&book, &ops).unwrap();
                println!(
                    "{rows} {name} {cell}: {:?}, {} bytes",
                    t.elapsed(),
                    out.bytes.len()
                );
            }
        }
    }
}
