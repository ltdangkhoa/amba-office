//! [`LookIn::Both`]: one search answering the union of a values search and a formulas
//! search, each cell once, row-major; refused with [`FindOptions::for_replace`].

use super::tests_find::{option_sets, random_book, QUERIES};
use super::tests_find_view::{all_pages, book_of, open_with_max, visible_tabs, want_of};
use super::*;
use crate::xlsx::replace::{self, Within};

/// The union of the values and formulas answers, row-major, without repeats.
fn union_of(a: &[(u32, u32)], b: &[(u32, u32)]) -> Vec<(u32, u32)> {
    let mut all: Vec<(u32, u32)> = a.iter().chain(b).copied().collect();
    all.sort_unstable();
    all.dedup();
    all
}

#[test]
fn both_lists_the_union_of_values_and_formulas_once() {
    let mut overlap = 0usize;
    let mut formula_only = 0usize;
    for seed in [5u64, 41] {
        let bytes = random_book(seed, 60, 9, 3);
        let (wb, table) = book_of(&bytes);
        let tabs = visible_tabs(&wb);
        let mut doc = open_with_max(&bytes);
        let mut finder = ViewFinder::new();
        for q in QUERIES
            .iter()
            .copied()
            .chain(["=", "=sum", "SUM(A1", "xlookup", "1", "0"])
        {
            for base in option_sets() {
                let both = base.with_look_in(LookIn::Both);
                let mut whole_book = Vec::new();
                for (s, &tab) in tabs.iter().enumerate() {
                    let view = wb.sheet_at(tab).unwrap();
                    let values = all_pages(
                        &mut finder,
                        &view,
                        &table,
                        q,
                        base.with_look_in(LookIn::Values),
                        BIG_PAGE,
                    );
                    let formulas = all_pages(
                        &mut finder,
                        &view,
                        &table,
                        q,
                        base.with_look_in(LookIn::Formulas),
                        BIG_PAGE,
                    );
                    let want = union_of(&values, &formulas);
                    assert_eq!(want, want_of(&view, &table, q, both), "{q:?} {both:?}");
                    overlap += values.iter().filter(|p| formulas.contains(p)).count();
                    formula_only += formulas.iter().filter(|p| !values.contains(p)).count();
                    for threads in [1, 3] {
                        for limit in [1, 7, BIG_PAGE] {
                            let o = both.with_threads(threads);
                            assert_eq!(
                                all_pages(&mut finder, &view, &table, q, o, limit),
                                want,
                                "{q:?} {o:?} pages of {limit}"
                            );
                        }
                    }
                    assert_eq!(
                        doc.sheet_find(s, q, both).unwrap().cells,
                        want,
                        "document {q:?} {both:?}"
                    );
                    whole_book.extend(want.iter().map(|&(r, c)| (tab, r, c)));
                }
                let page = finder
                    .workbook_find_page(
                        &wb,
                        &table,
                        &tabs,
                        q,
                        both,
                        (tabs[0], 0, 0),
                        usize::MAX,
                        &Limits::default(),
                    )
                    .unwrap();
                assert_eq!(page.cells, whole_book, "workbook {q:?}");
                assert_eq!(page.next, None);
            }
        }
    }
    // The books exercise both sides: cells found both ways (counted once) and formula
    // cells found only by their formula.
    assert!(overlap > 0 && formula_only > 0, "{overlap} {formula_only}");
}

const BIG_PAGE: usize = 1_000_000;

#[test]
fn both_with_for_replace_is_refused_everywhere() {
    let bytes = random_book(9, 30, 6, 2);
    let (wb, table) = book_of(&bytes);
    let view = wb.sheet_at(0).unwrap();
    let mut finder = ViewFinder::new();
    let opts = FindOptions::default()
        .with_look_in(LookIn::Both)
        .with_for_replace(true);
    let refused = |r: Result<(), Error>| match r {
        Err(Error::InvalidOptions(m)) => assert!(m.contains("both"), "{m}"),
        other => panic!("not refused: {other:?}"),
    };
    // Also for an empty query, which otherwise answers nothing at once.
    for q in ["1", ""] {
        refused(
            finder
                .sheet_find_page(&view, &table, q, opts, (0, 0), 10, &Limits::default())
                .map(|_| ()),
        );
        refused(
            finder
                .workbook_find_page(
                    &wb,
                    &table,
                    &[0, 1],
                    q,
                    opts,
                    (0, 0, 0),
                    10,
                    &Limits::default(),
                )
                .map(|_| ()),
        );
        let mut doc = open_with_max(&bytes);
        refused(doc.sheet_find(0, q, opts).map(|_| ()));
        refused(doc.sheet_find_page(0, q, opts, (0, 0), 10).map(|_| ()));
        refused(doc.workbook_find(q, opts).map(|_| ()));
        refused(doc.workbook_find_page(q, opts, (0, 0, 0), 10).map(|_| ()));
    }
    // Replace itself refuses `both`, whatever it is asked to replace.
    let o = replace::Options {
        look_in: LookIn::Both,
        within: Within::Workbook,
        ..Default::default()
    };
    let first = wb.sheet_names()[0].clone();
    let err = replace::scan(&wb, &table, &first, "1", "2", &o, None, usize::MAX).unwrap_err();
    assert_eq!(err, replace::BOTH_NOT_FOR_REPLACE);
    // Both alone, and for_replace with the other look-ins, are answered.
    for (look_in, for_replace) in [
        (LookIn::Both, false),
        (LookIn::Values, true),
        (LookIn::Formulas, true),
    ] {
        let o = FindOptions::default()
            .with_look_in(look_in)
            .with_for_replace(for_replace);
        assert!(finder
            .sheet_find_page(&view, &table, "1", o, (0, 0), 10, &Limits::default())
            .is_ok());
    }
}

#[test]
fn both_reads_and_writes_as_json() {
    let o: FindOptions = serde_json::from_str(r#"{"lookIn":"both"}"#).unwrap();
    assert_eq!(o, FindOptions::default().with_look_in(LookIn::Both));
    assert_eq!(
        serde_json::to_string(&o).unwrap(),
        r#"{"caseSensitive":false,"wholeCell":false,"threads":0,"lookIn":"both","forReplace":false}"#
    );
    let r: replace::Options = serde_json::from_str(r#"{"lookIn":"both"}"#).unwrap();
    assert_eq!(r.look_in, LookIn::Both);
    assert_eq!(
        Error::InvalidOptions("x".into()).to_string(),
        "invalid options: x"
    );
}
