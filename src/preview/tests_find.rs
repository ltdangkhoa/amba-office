//! Find (`find.rs`, `find_scan.rs`) against the search it replaced, kept here as the
//! reference: paint every cell, fold its shown text, test it. Random sheets cover number
//! formats, `General` numbers shortened to narrow columns, merges, hidden and rotated
//! columns, conditional formats (a changed format, a hidden value), table styles, booleans,
//! formula results and Unicode case rules; every option, one and several threads, small
//! result caps and pages. Also workbook-wide find and range stats.

use super::grid_read::Need;
use super::*;
use crate::xlsx::paint::paint_cell;
use crate::xlsx::style_table::StyleTable;
use crate::xlsx::view::{CellRange, CellValue, ViewSheet};

/// The search before X5 P3, unchanged (the result cap aside): the reference.
pub(super) fn reference(
    view: &ViewSheet,
    table: &StyleTable,
    query: &str,
    opts: FindOptions,
) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    if query.is_empty() {
        return out;
    }
    let fold = |s: &str| {
        if opts.case_sensitive {
            s.to_string()
        } else {
            s.to_lowercase()
        }
    };
    let query = fold(query);
    for cell in view.cells_in(0..u32::MAX, 0..u32::MAX) {
        if cell.value == CellValue::Empty {
            continue;
        }
        let painted = paint_cell(table, view, &cell);
        let Some(shown) = painted.formatted.as_ref().map(|f| fold(&f.text)) else {
            continue;
        };
        let hit = if opts.whole_cell {
            shown == query
        } else {
            shown.contains(&query)
        };
        if hit {
            out.push((cell.row, cell.col));
        }
    }
    out
}

fn reference_of(
    doc: &mut Document,
    sheet: usize,
    query: &str,
    opts: FindOptions,
) -> Vec<(u32, u32)> {
    doc.with_sheet(sheet, Need::Whole, |_, view, _, table| {
        let table = table()?;
        Ok(reference(view, &table, query, opts))
    })
    .unwrap()
}

pub(super) struct Rng(pub(super) u64);

impl Rng {
    pub(super) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub(super) fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

const WORDS: &[&str] = &[
    "apple",
    "APPLE",
    "Apple pie",
    "pineapple",
    "Ánh sáng",
    "ÁNH",
    "ΣΑΣ",
    "σας",
    "straße",
    "STRASSE",
    "İstanbul",
    "\u{212A}elvin",
    "kelvin",
    "12.5",
    "1E+05",
    "TRUE",
    "#N/A text",
    "Mục 0001 ổn",
    "",
    "  spaced  ",
];

pub(super) const QUERIES: &[&str] = &[
    "a",
    "apple",
    "APPLE",
    "Apple pie",
    "ánh",
    "ÁNH",
    "σ",
    "ς",
    "σας",
    "ß",
    "ss",
    "SS",
    "i̇",
    "İ",
    "k",
    "K",
    "\u{212A}",
    "1",
    "5",
    "12",
    "12.5",
    "0.0",
    ".",
    ",",
    "-",
    "E+",
    "e",
    "#",
    "##",
    "%",
    "/",
    "2024",
    "TRUE",
    "true",
    "FALSE",
    "#DIV/0!",
    "zero",
    "txt:",
    "Mã",
    "mục",
    "ổn",
    "  ",
    "zzz",
    "0",
    "1E+05",
    "E-",
    "1.2",
];

/// Formulas of the random sheets (their cached results are random, not computed).
const FORMULAS: &[&str] = &[
    "=1/0",
    "=SUM(A1:B2)",
    "=A1*2",
    "=\"apple\"&B1",
    "=_xlfn.XLOOKUP(1,A:A,B:B)",
    "=IF(A1>1,\"Σ\",\"k\")",
    "=12.5+1",
];

/// A workbook of `sheets` sheets of random cells; sheet 1 is hidden when there are three
/// or more.
pub(super) fn random_book(seed: u64, rows: u32, cols: u16, sheets: usize) -> Vec<u8> {
    use rust_xlsxwriter::{
        ConditionalFormatCell, ConditionalFormatCellRule, ConditionalFormatDataBar, Format,
        Formula, Table, Workbook,
    };
    let mut rng = Rng(seed | 1);
    let formats = [
        Format::new(),
        Format::new().set_num_format("0.00"),
        Format::new().set_num_format("#,##0"),
        Format::new().set_num_format("dd/mm/yyyy"),
        Format::new().set_num_format("0%"),
        Format::new().set_num_format("\"Mã \"@"),
        Format::new().set_num_format("0;[Red]-0;\"zero\";\"txt:\"@"),
        Format::new().set_num_format("@"),
        Format::new().set_rotation(45),
        Format::new().set_shrink(),
        Format::new().set_indent(2),
        Format::new().set_num_format("0.000E+00"),
        Format::new().set_bold().set_font_size(20),
    ];
    let mut wb = Workbook::new();
    for s in 0..sheets {
        let ws = wb.add_worksheet();
        for c in 0..cols {
            match rng.below(6) {
                0 => {
                    ws.set_column_width(c, 1.5 + rng.below(4) as f64).unwrap();
                }
                1 => {
                    ws.set_column_width(c, 30).unwrap();
                }
                2 if rng.below(3) == 0 => {
                    ws.set_column_hidden(c).unwrap();
                }
                _ => {}
            }
        }
        for r in 0..rows {
            if rng.below(40) == 0 {
                ws.set_row_hidden(r).unwrap();
            }
            for c in 0..cols {
                if rng.below(7) == 0 {
                    continue;
                }
                let f = &formats[rng.below(formats.len() as u64) as usize];
                let n = match rng.below(8) {
                    0 => rng.below(100) as f64,
                    1 => rng.below(100_000) as f64 / 100.0,
                    2 => -(rng.below(10_000) as f64) / 7.0,
                    3 => 1e11 + rng.below(1_000_000_000) as f64 * 1234.5,
                    4 => rng.below(1000) as f64 * 1e-7,
                    5 => 40_000.0 + rng.below(10_000) as f64,
                    6 => 0.0,
                    _ => rng.below(1_000_000) as f64 / 3.0,
                };
                match rng.below(10) {
                    0..=4 => {
                        ws.write_number_with_format(r, c, n, f).unwrap();
                    }
                    5..=7 => {
                        let w = WORDS[rng.below(WORDS.len() as u64) as usize];
                        ws.write_string_with_format(r, c, w, f).unwrap();
                    }
                    8 => {
                        ws.write_boolean_with_format(r, c, rng.below(2) == 0, f)
                            .unwrap();
                    }
                    _ => {
                        let result = match rng.below(3) {
                            0 => "#DIV/0!".to_string(),
                            1 => WORDS[rng.below(WORDS.len() as u64) as usize].to_string(),
                            _ => n.to_string(),
                        };
                        let text = FORMULAS[rng.below(FORMULAS.len() as u64) as usize];
                        ws.write_formula_with_format(
                            r,
                            c,
                            Formula::new(text).set_result(result),
                            f,
                        )
                        .unwrap();
                    }
                }
            }
        }
        for _ in 0..(rows / 20).max(1) {
            let r = rng.below(u64::from(rows)) as u32;
            let c = rng.below(u64::from(cols.saturating_sub(3).max(1))) as u16;
            let _ = ws.merge_range(r, c, r, c + 2, "merged 12.5", &formats[0]);
        }
        if s % 2 == 0 && rows > 10 && cols > 4 {
            let cf = ConditionalFormatCell::new()
                .set_rule(ConditionalFormatCellRule::GreaterThan(500))
                .set_format(Format::new().set_num_format("0.0"));
            ws.add_conditional_format(0, 0, rows / 3, cols - 1, &cf)
                .unwrap();
            let bar = ConditionalFormatDataBar::new().set_bar_only(true);
            ws.add_conditional_format(rows / 2, 1, rows / 2 + 5, 2, &bar)
                .unwrap();
            ws.add_table(rows - 6, 0, rows - 1, 3, &Table::new())
                .unwrap();
        }
        if sheets >= 3 && s == 1 {
            ws.set_hidden(true);
        }
    }
    wb.save_to_buffer().unwrap()
}

pub(super) fn option_sets() -> [FindOptions; 4] {
    let d = FindOptions::default();
    [
        d,
        d.with_case_sensitive(true),
        d.with_whole_cell(true),
        d.with_whole_cell(true).with_case_sensitive(true),
    ]
}

pub(super) fn open_with(bytes: &[u8], limits: &Limits) -> Document {
    Document::open(bytes, Some("f.xlsx"), limits).unwrap()
}

#[test]
fn find_matches_the_painted_search_on_random_sheets() {
    for seed in [3u64, 17, 99, 2024] {
        let bytes = random_book(seed, 60, 9, 1);
        let mut doc = open_with(&bytes, &Limits::default().with_max_find_results(100_000));
        for q in QUERIES {
            for opts in option_sets() {
                let want = reference_of(&mut doc, 0, q, opts);
                for threads in [1, 3] {
                    let got = doc.sheet_find(0, q, opts.with_threads(threads)).unwrap();
                    assert_eq!(got.cells, want, "seed {seed} query {q:?} {opts:?}");
                    assert!(!got.truncated);
                }
            }
        }
    }
}

#[test]
fn find_on_many_threads_matches_on_a_large_sheet() {
    // Past the size a single thread searches: blocks on worker threads.
    let bytes = random_book(7, 2_200, 18, 1);
    let mut doc = open_with(&bytes, &Limits::default().with_max_find_results(1_000_000));
    let cells = doc
        .with_sheet(0, Need::Whole, |_, v, _, _| Ok(v.cell_count()))
        .unwrap();
    assert!(cells > find_scan_parallel_floor(), "{cells} cells");
    for q in ["1", "apple", "ς", "5.", "E+1", "#", "zzz", "TRUE", "mục"] {
        for opts in option_sets() {
            let want = reference_of(&mut doc, 0, q, opts);
            for threads in [1, 4, 8] {
                let got = doc.sheet_find(0, q, opts.with_threads(threads)).unwrap();
                assert_eq!(got.cells, want, "query {q:?} {opts:?} threads {threads}");
            }
        }
    }
}

fn find_scan_parallel_floor() -> usize {
    32_768
}

#[test]
fn capped_results_and_pages_match_the_reference_order() {
    let bytes = random_book(11, 2_000, 18, 1);
    let mut full = open_with(&bytes, &Limits::default().with_max_find_results(1_000_000));
    for q in ["1", "a", "TRUE", "0.0"] {
        let want = reference_of(&mut full, 0, q, FindOptions::default());
        assert!(want.len() > 40, "{q}: {}", want.len());
        for max in [1, 7, want.len() - 1, want.len(), want.len() + 1] {
            let mut doc = open_with(&bytes, &Limits::default().with_max_find_results(max));
            for threads in [1, 5] {
                let got = doc
                    .sheet_find(0, q, FindOptions::default().with_threads(threads))
                    .unwrap();
                assert_eq!(got.cells, want[..max.min(want.len())], "{q} max {max}");
                assert_eq!(got.truncated, want.len() > max, "{q} max {max}");
            }
        }
        // Pages from each next match add up to the whole list.
        for limit in [0usize, 1, 13, 500] {
            let mut from = (0, 0);
            let mut all = Vec::new();
            for _ in 0..=want.len() + 1 {
                let page = full
                    .sheet_find_page(0, q, FindOptions::default(), from, limit)
                    .unwrap();
                assert!(page.cells.len() <= limit);
                if limit == 0 {
                    assert_eq!(page.next, want.first().copied());
                    break;
                }
                all.extend(page.cells);
                match page.next {
                    Some(n) => from = n,
                    None => break,
                }
            }
            if limit > 0 {
                assert_eq!(all, want, "{q} pages of {limit}");
            }
        }
    }
}

#[test]
fn a_repeated_find_answers_from_the_document_and_a_new_locale_searches_again() {
    let bytes = random_book(5, 80, 8, 1);
    let mut doc = open_with(&bytes, &Limits::default());
    let first = doc.sheet_find(0, "1", FindOptions::default()).unwrap();
    assert!(doc.grid.find.has_last());
    let again = doc.sheet_find(0, "1", FindOptions::default()).unwrap();
    assert_eq!(first, again);
    doc.set_locale(crate::numfmt::Locale::ViVn);
    let vi = doc.sheet_find(0, ",", FindOptions::default()).unwrap();
    let want = reference_of(&mut doc, 0, ",", FindOptions::default());
    assert_eq!(vi.cells, want);
    // The case-insensitive search lowercased the shared strings once.
    assert!(doc.grid.find.lower_bytes() > 0);
}

#[test]
fn find_honours_cancel_and_deadline_on_worker_threads() {
    let bytes = random_book(23, 2_000, 18, 1);
    let mut doc = open_with(&bytes, &Limits::default());
    doc.sheet_complete(0).unwrap();
    let token = Cancel::new();
    token.cancel();
    doc.set_cancel(Some(&token));
    let opts = FindOptions::default().with_threads(4);
    assert_eq!(doc.sheet_find(0, "zz", opts), Err(Error::Cancelled));
    assert_eq!(doc.workbook_find("zz", opts), Err(Error::Cancelled));
    doc.set_cancel(None);
    doc.set_deadline(Some(std::time::Instant::now()));
    assert_eq!(doc.sheet_find(0, "zz", opts), Err(Error::Timeout));
    doc.set_deadline(None);
    assert!(doc.sheet_find(0, "zz", opts).is_ok());
}

#[test]
fn workbook_find_goes_sheet_by_sheet_over_the_visible_sheets() {
    let bytes = random_book(31, 50, 7, 4);
    let mut doc = open_with(&bytes, &Limits::default().with_max_find_results(100_000));
    let sheets = doc.sheet_names().unwrap().len();
    assert_eq!(sheets, 3, "one sheet of four is hidden");
    for q in ["1", "apple", "ς", "TRUE", "zzz"] {
        for opts in option_sets() {
            let mut want = Vec::new();
            for s in 0..sheets {
                want.extend(
                    reference_of(&mut doc, s, q, opts)
                        .into_iter()
                        .map(|(r, c)| (s, r, c)),
                );
            }
            let got = doc.workbook_find(q, opts).unwrap();
            assert_eq!(got.cells, want, "{q:?} {opts:?}");
            assert!(!got.truncated);
            // Pages of 5 add up to the same list.
            let mut from = (0, 0, 0);
            let mut all = Vec::new();
            loop {
                let page = doc.workbook_find_page(q, opts, from, 5).unwrap();
                all.extend(page.cells);
                match page.next {
                    Some(n) => from = n,
                    None => break,
                }
            }
            assert_eq!(all, want, "{q:?} {opts:?} pages");
            if want.len() > 3 {
                let mut capped = open_with(
                    &bytes,
                    &Limits::default().with_max_find_results(want.len() - 1),
                );
                let cut = capped.workbook_find(q, opts).unwrap();
                assert_eq!(cut.cells, want[..want.len() - 1]);
                assert!(cut.truncated);
            }
        }
    }
    assert!(doc
        .workbook_find("", FindOptions::default())
        .unwrap()
        .cells
        .is_empty());
    let page = doc
        .workbook_find_page("1", FindOptions::default(), (sheets, 0, 0), 10)
        .unwrap();
    assert!(page.cells.is_empty() && page.next.is_none());
}

#[test]
fn workbook_find_keeps_the_sheet_in_use() {
    let bytes = random_book(41, 60, 7, 3);
    let mut doc = open_with(&bytes, &Limits::default());
    doc.sheet_complete(0).unwrap();
    let in_use = doc.grid.kept_tabs();
    assert_eq!(in_use, vec![0]);
    let cells = doc
        .with_sheet(0, Need::Whole, |_, v, _, _| Ok(v.cell_count()))
        .unwrap();
    // Room for the sheet in use only: the others are read for the find and not kept.
    doc.grid.set_max_cells(cells + 10);
    doc.workbook_find("1", FindOptions::default()).unwrap();
    assert_eq!(doc.grid.kept_tabs(), vec![0]);
    // With room, a sheet read for the find stays kept, behind the sheet in use.
    doc.grid.set_max_cells(1_000_000);
    doc.workbook_find("a", FindOptions::default()).unwrap();
    assert_eq!(doc.grid.kept_tabs().last(), Some(&0));
    assert_eq!(doc.grid.kept_tabs().len(), 2);
    assert_eq!(
        doc.workbook_find("1", FindOptions::default()).unwrap(),
        doc.workbook_find("1", FindOptions::default()).unwrap()
    );
}

#[test]
fn find_on_a_document_that_is_not_a_workbook_is_unsupported() {
    let docx = super::synth::docx(1, None);
    let mut doc = Document::open(&docx, Some("a.docx"), &Limits::default()).unwrap();
    assert!(matches!(
        doc.workbook_find("a", FindOptions::default()),
        Err(Error::Unsupported(_))
    ));
    assert!(matches!(
        doc.sheet_stats(0, CellRange::parse("A1").unwrap()),
        Err(Error::Unsupported(_))
    ));
}

/// render-ts `tileStats` over every cell of `range`, written as it is.
fn reference_stats(view: &ViewSheet, range: CellRange) -> serde_json::Value {
    let (mut count, mut numeric, mut sum) = (0u64, 0u64, 0.0f64);
    let (mut min, mut max): (Option<f64>, Option<f64>) = (None, None);
    for row in range.first_row..=range.last_row {
        if view.row_hidden(row) {
            continue;
        }
        for col in range.first_col..=range.last_col {
            if view.col_hidden(col) {
                continue;
            }
            let Some(cell) = view.cell(row, col) else {
                continue;
            };
            match cell.value {
                CellValue::Empty => continue,
                CellValue::Number(n) if n.is_finite() => {
                    count += 1;
                    numeric += 1;
                    sum += n;
                    min = Some(min.map_or(n, |m| m.min(n)));
                    max = Some(max.map_or(n, |m| m.max(n)));
                }
                _ => count += 1,
            }
        }
    }
    serde_json::json!({
        "sum": sum,
        "count": count,
        "numericCount": numeric,
        "average": (numeric > 0).then_some(sum / numeric as f64),
        "min": min,
        "max": max,
    })
}

#[test]
fn sheet_stats_follow_the_tile_stats_rules() {
    for seed in [2u64, 8, 64] {
        let bytes = random_book(seed, 120, 9, 1);
        let mut doc = open_with(&bytes, &Limits::default());
        for a1 in [
            "A1:I120",
            "B1:B1048576",
            "C5:F40",
            "A1",
            "J1:Z9",
            "A100:XFD200",
        ] {
            let range = CellRange::parse(a1).unwrap();
            let got: serde_json::Value =
                serde_json::from_str(&doc.sheet_stats(0, range).unwrap()).unwrap();
            let want = doc
                .with_sheet(0, Need::Whole, |_, v, _, _| {
                    let r = CellRange {
                        last_row: range.last_row.min(200),
                        last_col: range.last_col.min(40),
                        ..range
                    };
                    Ok(reference_stats(v, r))
                })
                .unwrap();
            assert_eq!(got, want, "seed {seed} {a1}");
        }
    }
}

#[test]
fn sheet_stats_count_text_booleans_and_errors_but_sum_numbers_only() {
    use rust_xlsxwriter::{Formula, Workbook};
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.write_number(0, 0, 4.0).unwrap();
    ws.write_string(1, 0, "12").unwrap();
    ws.write_boolean(2, 0, true).unwrap();
    ws.write_formula(3, 0, Formula::new("=A1*2").set_result("8"))
        .unwrap();
    ws.write_number(4, 0, -2.5).unwrap();
    ws.write_number(5, 0, 1000.0).unwrap();
    ws.set_row_hidden(5).unwrap();
    ws.write_number(0, 1, 99.0).unwrap();
    ws.set_column_hidden(1).unwrap();
    let bytes = wb.save_to_buffer().unwrap();
    let mut doc = open_with(&bytes, &Limits::default());
    let json = doc
        .sheet_stats(0, CellRange::parse("A1:B10").unwrap())
        .unwrap();
    assert_eq!(
        json,
        r#"{"sum":9.5,"count":5,"numericCount":3,"average":3.1666666666666665,"min":-2.5,"max":8.0}"#
    );
    let empty = doc
        .sheet_stats(0, CellRange::parse("D1:D9").unwrap())
        .unwrap();
    assert_eq!(
        empty,
        r#"{"sum":0.0,"count":0,"numericCount":0,"average":null,"min":null,"max":null}"#
    );
    assert_eq!(
        doc.sheet_stats(3, CellRange::parse("A1").unwrap()),
        Err(Error::OutOfRange)
    );
    let token = Cancel::new();
    token.cancel();
    doc.set_cancel(Some(&token));
    assert_eq!(
        doc.sheet_stats(0, CellRange::parse("A1:A9").unwrap()),
        Err(Error::Cancelled)
    );
}
