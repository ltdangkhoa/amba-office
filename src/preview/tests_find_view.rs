//! Find over an open [`ViewWorkbook`] ([`ViewFinder`]) against the document's find, the
//! formula look-in against a direct reading of each cell, and find for replace against
//! [`crate::xlsx::replace::scan`] itself: same cells, same order, every option.

use std::sync::Arc;

use super::grid_read::Need;
use super::tests_find::{option_sets, random_book, reference, QUERIES};
use super::*;
use crate::numfmt::Locale;
use crate::xlsx::replace::{self, Within};
use crate::xlsx::style_table::StyleTable;
use crate::xlsx::view::corpus::{styled_blanks_book, STYLED_BLANKS_VALUE_COLS};
use crate::xlsx::view::{ViewSheet, ViewWorkbook};

const BIG: usize = 1_000_000;

pub(super) fn book_of(bytes: &[u8]) -> (ViewWorkbook, Arc<StyleTable>) {
    let wb = ViewWorkbook::from_bytes(bytes.to_vec()).unwrap();
    let table = wb.style_table(Locale::default()).unwrap();
    (wb, table)
}

pub(super) fn visible_tabs(wb: &ViewWorkbook) -> Vec<usize> {
    wb.sheets()
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            s.state == crate::xlsx::view::SheetState::Visible
                && s.kind == crate::xlsx::view::SheetKind::Worksheet
        })
        .map(|(i, _)| i)
        .collect()
}

/// The formula look-in read cell by cell: `=formula` of a formula cell, the shown text of any
/// other (the painted reference).
pub(super) fn formula_reference(
    view: &ViewSheet,
    table: &StyleTable,
    query: &str,
    opts: FindOptions,
) -> Vec<(u32, u32)> {
    let shown = reference(view, table, query, opts);
    let fold = |s: &str| {
        if opts.case_sensitive {
            s.to_string()
        } else {
            s.to_lowercase()
        }
    };
    let q = fold(query);
    let mut out = Vec::new();
    if query.is_empty() {
        return out;
    }
    for cell in view.cells_in(0..u32::MAX, 0..u32::MAX) {
        let hit = match &cell.formula {
            Some(f) => {
                let t = fold(&format!("={f}"));
                if opts.whole_cell {
                    t == q
                } else {
                    t.contains(&q)
                }
            }
            None => shown.contains(&(cell.row, cell.col)),
        };
        if hit {
            out.push((cell.row, cell.col));
        }
    }
    out
}

pub(super) fn want_of(
    view: &ViewSheet,
    table: &StyleTable,
    q: &str,
    opts: FindOptions,
) -> Vec<(u32, u32)> {
    match opts.look_in {
        LookIn::Values => reference(view, table, q, opts),
        LookIn::Formulas => formula_reference(view, table, q, opts),
        LookIn::Both => {
            let mut all = reference(view, table, q, opts);
            all.extend(formula_reference(view, table, q, opts));
            all.sort_unstable();
            all.dedup();
            all
        }
    }
}

/// Every page of `limit` from the start, concatenated.
pub(super) fn all_pages(
    f: &mut ViewFinder,
    view: &Arc<ViewSheet>,
    table: &Arc<StyleTable>,
    q: &str,
    opts: FindOptions,
    limit: usize,
) -> Vec<(u32, u32)> {
    let mut from = (0, 0);
    let mut all = Vec::new();
    loop {
        let page = f
            .sheet_find_page(view, table, q, opts, from, limit, &Limits::default())
            .unwrap();
        assert!(page.cells.len() <= limit);
        all.extend(page.cells);
        match page.next {
            Some(n) => from = n,
            None => return all,
        }
    }
}

#[test]
fn view_finder_matches_the_document_find_for_values_and_formulas() {
    for seed in [5u64, 77] {
        let bytes = random_book(seed, 60, 9, 3);
        let (wb, table) = book_of(&bytes);
        let tabs = visible_tabs(&wb);
        assert_eq!(tabs, vec![0, 2], "sheet 1 is hidden");
        let mut doc = open_with_max(&bytes);
        let mut finder = ViewFinder::new();
        for q in QUERIES
            .iter()
            .copied()
            .chain(["=", "=sum", "SUM(A1", "xlookup", "_xlfn"])
        {
            for base in option_sets() {
                for look_in in [LookIn::Values, LookIn::Formulas] {
                    let opts = base.with_look_in(look_in);
                    let mut whole_book = Vec::new();
                    for (s, &tab) in tabs.iter().enumerate() {
                        let view = wb.sheet_at(tab).unwrap();
                        let want = want_of(&view, &table, q, opts);
                        for threads in [1, 3] {
                            let o = opts.with_threads(threads);
                            let got = finder
                                .sheet_find_page(
                                    &view,
                                    &table,
                                    q,
                                    o,
                                    (0, 0),
                                    BIG,
                                    &Limits::default(),
                                )
                                .unwrap();
                            assert_eq!(got.cells, want, "seed {seed} {q:?} {o:?} tab {tab}");
                            assert_eq!(got.next, None);
                        }
                        // The document's find over its own copy agrees.
                        assert_eq!(
                            doc.sheet_find(s, q, opts).unwrap().cells,
                            want,
                            "document: seed {seed} {q:?} {opts:?}"
                        );
                        whole_book.extend(want.iter().map(|&(r, c)| (tab, r, c)));
                    }
                    let page = finder
                        .workbook_find_page(
                            &wb,
                            &table,
                            &tabs,
                            q,
                            opts,
                            (0, 0, 0),
                            BIG,
                            &Limits::default(),
                        )
                        .unwrap();
                    assert_eq!(page.cells, whole_book, "workbook: {q:?} {opts:?}");
                    let doc_book: Vec<_> = doc
                        .workbook_find(q, opts)
                        .unwrap()
                        .cells
                        .into_iter()
                        .map(|(s, r, c)| (tabs[s], r, c))
                        .collect();
                    assert_eq!(doc_book, whole_book, "document workbook: {q:?} {opts:?}");
                }
            }
        }
    }
}

pub(super) fn open_with_max(bytes: &[u8]) -> Document {
    Document::open(
        bytes,
        Some("f.xlsx"),
        &Limits::default().with_max_find_results(BIG),
    )
    .unwrap()
}

#[test]
fn view_finder_pages_add_up_on_threads_and_over_the_workbook() {
    let bytes = random_book(13, 2_100, 18, 3);
    let (wb, table) = book_of(&bytes);
    let tabs: Vec<usize> = (0..wb.sheets().len()).collect();
    let mut finder = ViewFinder::new();
    for q in ["1", "a", "=", "TRUE"] {
        for look_in in [LookIn::Values, LookIn::Formulas] {
            let opts = FindOptions::default().with_look_in(look_in);
            let view = wb.sheet_at(0).unwrap();
            let want = want_of(&view, &table, q, opts);
            if q != "=" || look_in == LookIn::Formulas {
                assert!(want.len() > 30, "{q}: {}", want.len());
            }
            for threads in [1, 4] {
                for limit in [1, 13, 500] {
                    let o = opts.with_threads(threads);
                    assert_eq!(all_pages(&mut finder, &view, &table, q, o, limit), want);
                }
            }
            // Limit 0: no cells, the first match as next.
            let zero = finder
                .sheet_find_page(&view, &table, q, opts, (0, 0), 0, &Limits::default())
                .unwrap();
            assert!(zero.cells.is_empty());
            assert_eq!(zero.next, want.first().copied());
            // Workbook pages of 97 over every tab (the hidden one too) add up.
            let mut whole = Vec::new();
            for &tab in &tabs {
                let v = wb.sheet_at(tab).unwrap();
                whole.extend(
                    want_of(&v, &table, q, opts)
                        .into_iter()
                        .map(|(r, c)| (tab, r, c)),
                );
            }
            let mut from = (0, 0, 0);
            let mut all = Vec::new();
            loop {
                let page = finder
                    .workbook_find_page(&wb, &table, &tabs, q, opts, from, 97, &Limits::default())
                    .unwrap();
                assert!(page.cells.len() <= 97);
                all.extend(page.cells);
                match page.next {
                    Some(n) => from = n,
                    None => break,
                }
            }
            assert_eq!(all, whole, "{q} {look_in:?}");
        }
    }
    // A `from` whose tab is not searched starts at the first tab; an empty query finds nothing.
    let first = finder
        .workbook_find_page(
            &wb,
            &table,
            &[2, 0],
            "1",
            FindOptions::default(),
            (9, 0, 0),
            3,
            &Limits::default(),
        )
        .unwrap();
    assert_eq!(first.cells.first().map(|c| c.0), Some(2));
    assert!(finder
        .workbook_find_page(
            &wb,
            &table,
            &tabs,
            "",
            FindOptions::default(),
            (0, 0, 0),
            3,
            &Limits::default()
        )
        .unwrap()
        .cells
        .is_empty());
}

#[test]
fn formula_look_in_matches_the_formula_bar_text() {
    use crate::verifier::package::Package;
    let mut w = rust_xlsxwriter::Workbook::new();
    w.add_worksheet().set_name("S").unwrap();
    let mut p = Package::open(w.save_to_buffer().unwrap()).unwrap();
    // A1..A2 numbers; B1 a SUM; C1..C3 a shared group; D1 a future function; E1 text "=SUM".
    let body = r#"<sheetData><row r="1"><c r="A1"><v>1</v></c><c r="B1"><f>SUM(A1:A2)</f><v>3</v></c><c r="C1"><f t="shared" ref="C1:C3" si="0">A1*10</f><v>10</v></c><c r="D1"><f>_xlfn.XLOOKUP(1,A1:A2,A1:A2)</f><v>1</v></c><c r="E1" t="inlineStr"><is><t>=SUM text</t></is></c></row><row r="2"><c r="A2"><v>2</v></c><c r="C2"><f t="shared" si="0"/><v>20</v></c></row><row r="3"><c r="C3"><f t="shared" si="0"/><v>0</v></c></row></sheetData>"#;
    p.write(
        "xl/worksheets/sheet1.xml",
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{body}</worksheet>"#
        )
        .into_bytes(),
    );
    let bytes = p.save().unwrap();
    let (wb, table) = book_of(&bytes);
    let view = wb.sheet_at(0).unwrap();
    let mut f = ViewFinder::new();
    let mut find = |q: &str, opts: FindOptions| {
        f.sheet_find_page(&view, &table, q, opts, (0, 0), 100, &Limits::default())
            .unwrap()
            .cells
    };
    let formulas = FindOptions::default().with_look_in(LookIn::Formulas);
    let values = FindOptions::default();
    // The formula text with its `=`; text that looks like a formula matches as text.
    assert_eq!(find("=sum", formulas), vec![(0, 1), (0, 4)]);
    assert_eq!(find("=sum", values), vec![(0, 4)]);
    // Shared members translate; the future prefix is not shown.
    assert_eq!(find("a3*10", formulas), vec![(2, 2)]);
    assert_eq!(find("=a2*10", formulas.with_whole_cell(true)), vec![(1, 2)]);
    assert_eq!(find("xlookup(", formulas), vec![(0, 3)]);
    assert!(find("_xlfn", formulas).is_empty());
    // A formula's result matches with values only; a constant matches either way.
    assert_eq!(find("20", values), vec![(1, 2)]);
    assert!(find("20", formulas).is_empty());
    // A constant by its shown text, a formula by its own text.
    assert_eq!(find("2", formulas), vec![(0, 1), (0, 3), (1, 0), (1, 2)]);
    assert_eq!(
        find("SUM", formulas.with_case_sensitive(true)),
        vec![(0, 1), (0, 4)]
    );
    assert!(find("sum", formulas.with_case_sensitive(true)).is_empty());
}

/// [`replace::scan`]'s matches over the whole workbook as (tab, row, col).
pub(super) fn replace_hits(
    wb: &ViewWorkbook,
    table: &StyleTable,
    q: &str,
    opts: FindOptions,
) -> Vec<(usize, u32, u32)> {
    let o = replace::Options {
        match_case: opts.case_sensitive,
        entire_cell: opts.whole_cell,
        look_in: opts.look_in,
        within: Within::Workbook,
    };
    let first = wb.sheet_names()[0].clone();
    replace::scan(wb, table, &first, q, "", &o, None, usize::MAX)
        .unwrap()
        .hits
        .into_iter()
        .map(|h| (wb.sheet_index(&h.sheet).unwrap(), h.row, h.col))
        .collect()
}

#[test]
fn find_for_replace_lists_exactly_what_replace_scans() {
    for seed in [9u64, 41, 2025] {
        let bytes = random_book(seed, 70, 9, 3);
        let (wb, table) = book_of(&bytes);
        let tabs: Vec<usize> = (0..wb.sheets().len()).collect();
        let mut finder = ViewFinder::new();
        let queries = QUERIES
            .iter()
            .copied()
            .chain(["=", "=sum", "a1", "%", "Σ", "true", "#DIV", "Mã", "merged"]);
        for q in queries {
            for base in option_sets() {
                for look_in in [LookIn::Values, LookIn::Formulas] {
                    let opts = base.with_look_in(look_in).with_for_replace(true);
                    let want = replace_hits(&wb, &table, q, opts);
                    for threads in [1, 3] {
                        let page = finder
                            .workbook_find_page(
                                &wb,
                                &table,
                                &tabs,
                                q,
                                opts.with_threads(threads),
                                (0, 0, 0),
                                BIG,
                                &Limits::default(),
                            )
                            .unwrap();
                        assert_eq!(page.cells, want, "seed {seed} {q:?} {opts:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn find_for_replace_on_a_large_sheet_and_through_the_document() {
    // Over the parallel floor: blocks on worker threads, shared-string bits folded per char.
    let bytes = random_book(3, 2_000, 18, 1);
    let (wb, table) = book_of(&bytes);
    let mut doc = open_with_max(&bytes);
    let mut finder = ViewFinder::new();
    for q in ["1", "apple", "İ", "\u{212A}", "ss", "=", "%", "TRUE"] {
        for look_in in [LookIn::Values, LookIn::Formulas] {
            let opts = FindOptions::default()
                .with_look_in(look_in)
                .with_for_replace(true);
            let want: Vec<(u32, u32)> = replace_hits(&wb, &table, q, opts)
                .into_iter()
                .map(|(_, r, c)| (r, c))
                .collect();
            let view = wb.sheet_at(0).unwrap();
            for threads in [1, 8] {
                let o = opts.with_threads(threads);
                assert_eq!(
                    all_pages(&mut finder, &view, &table, q, o, 211),
                    want,
                    "{q} {o:?}"
                );
            }
            assert_eq!(
                doc.sheet_find(0, q, opts).unwrap().cells,
                want,
                "document {q}"
            );
        }
    }
}

#[test]
fn styled_blank_runs_never_match() {
    let bytes = styled_blanks_book(40, 90);
    let (wb, table) = book_of(&bytes);
    let view = wb.sheet_at(0).unwrap();
    // Most cells are styled blanks in runs.
    assert!(view.cells_in(0..u32::MAX, 0..u32::MAX).count() > 40 * 60);
    let mut finder = ViewFinder::new();
    let mut doc = open_with_max(&bytes);
    for q in ["1", "a", "=", " ", "0", "e", "TRUE", "/"] {
        for look_in in [LookIn::Values, LookIn::Formulas] {
            for for_replace in [false, true] {
                let opts = FindOptions::default()
                    .with_look_in(look_in)
                    .with_for_replace(for_replace);
                let want: Vec<(u32, u32)> = if for_replace {
                    replace_hits(&wb, &table, q, opts)
                        .into_iter()
                        .map(|(_, r, c)| (r, c))
                        .collect()
                } else {
                    want_of(&view, &table, q, opts)
                };
                let got = all_pages(&mut finder, &view, &table, q, opts, 50);
                assert_eq!(got, want, "{q:?} {opts:?}");
                assert!(
                    got.iter().all(|&(_, c)| c < STYLED_BLANKS_VALUE_COLS),
                    "{q:?}: a blank matched"
                );
                assert_eq!(doc.sheet_find(0, q, opts).unwrap().cells, want);
            }
        }
    }
}

#[test]
fn view_finder_honours_cancel_and_deadline_and_never_keeps_a_cut_sheet() {
    let bytes = random_book(23, 2_000, 18, 2);
    let (wb, table) = book_of(&bytes);
    let view = wb.sheet_at(0).unwrap();
    let mut finder = ViewFinder::new();
    let token = Cancel::new();
    token.cancel();
    let cancelled = Limits::default().with_cancel(&token);
    let opts = FindOptions::default().with_threads(4);
    assert_eq!(
        finder.sheet_find_page(&view, &table, "zz", opts, (0, 0), 10, &cancelled),
        Err(Error::Cancelled)
    );
    // The second sheet is not read under a cancelled token.
    assert_eq!(
        finder.workbook_find_page(&wb, &table, &[0, 1], "zz", opts, (0, 0, 0), 10, &cancelled),
        Err(Error::Cancelled)
    );
    let late = Limits::default().with_deadline(Some(std::time::Instant::now()));
    assert_eq!(
        finder.sheet_find_page(&view, &table, "zz", opts, (0, 0), 10, &late),
        Err(Error::Timeout)
    );
    // Sheets the workbook read for a find are whole.
    let fresh = ViewWorkbook::from_bytes(bytes.clone()).unwrap();
    assert_eq!(
        wb.sheet_at(1).unwrap().cell_count(),
        fresh.sheet_at(1).unwrap().cell_count()
    );
    assert!(finder
        .sheet_find_page(&view, &table, "zz", opts, (0, 0), 10, &Limits::default())
        .is_ok());
}

#[test]
fn view_finder_answers_again_only_for_the_same_sheet_table_and_question() {
    let bytes = random_book(5, 80, 8, 1);
    let (wb, table) = book_of(&bytes);
    let view = wb.sheet_at(0).unwrap();
    let mut finder = ViewFinder::new();
    let lim = Limits::default();
    let d = FindOptions::default();
    let a = finder
        .sheet_find_page(&view, &table, ",", d, (0, 0), 1000, &lim)
        .unwrap();
    assert!(finder.memo.has_last());
    assert_eq!(
        finder
            .sheet_find_page(&view, &table, ",", d, (0, 0), 1000, &lim)
            .unwrap(),
        a
    );
    // Another locale's table: decimal commas.
    let vi = wb.style_table(Locale::ViVn).unwrap();
    let got = finder
        .sheet_find_page(&view, &vi, ",", d, (0, 0), 1000, &lim)
        .unwrap();
    assert_eq!(got.cells, reference(&view, &vi, ",", d));
    assert_ne!(got.cells, a.cells);
    // Look-in and replace semantics are part of the question.
    let f = finder
        .sheet_find_page(
            &view,
            &table,
            ",",
            d.with_look_in(LookIn::Formulas),
            (0, 0),
            1000,
            &lim,
        )
        .unwrap();
    assert_eq!(f.cells, formula_reference(&view, &table, ",", d));
    finder.clear();
    assert!(!finder.memo.has_last());
}

#[test]
fn find_options_read_and_write_camel_case_json() {
    let d: FindOptions = serde_json::from_str("{}").unwrap();
    assert_eq!(d, FindOptions::default());
    assert_eq!(d.look_in, LookIn::Values);
    let o: FindOptions = serde_json::from_str(
        r#"{"caseSensitive":true,"wholeCell":true,"lookIn":"formulas","forReplace":true,"threads":2}"#,
    )
    .unwrap();
    assert_eq!(
        o,
        FindOptions::default()
            .with_case_sensitive(true)
            .with_whole_cell(true)
            .with_look_in(LookIn::Formulas)
            .with_for_replace(true)
            .with_threads(2)
    );
    assert_eq!(
        serde_json::to_string(&FindOptions::default()).unwrap(),
        r#"{"caseSensitive":false,"wholeCell":false,"threads":0,"lookIn":"values","forReplace":false}"#
    );
}

/// The document's find reads the formulas of a sheet it read whole.
#[test]
fn the_document_reads_formulas_for_the_formula_look_in() {
    let bytes = random_book(17, 40, 6, 1);
    let mut doc = open_with_max(&bytes);
    let want = doc
        .with_sheet(0, Need::Whole, |_, v, _, t| {
            let t = t()?;
            Ok(formula_reference(v, &t, "=", FindOptions::default()))
        })
        .unwrap();
    assert!(!want.is_empty());
    let got = doc
        .sheet_find(
            0,
            "=",
            FindOptions::default().with_look_in(LookIn::Formulas),
        )
        .unwrap();
    assert_eq!(got.cells, want);
}
