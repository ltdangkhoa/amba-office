use super::*;
use crate::test_dir::{session, TestDir};
use crate::{Session, Target};

const MAX: usize = 20_000;

struct Fixture {
    dir: TestDir,
    session: Session,
}

/// `Sổ`: a header, 3,000 rows (A text code, B a formatted number, C a SUM formula every 7th
/// row), a formula whose text alone holds "doanh"; `Khác`: one cell. Plus a CSV.
fn fixture() -> Fixture {
    let dir = TestDir::new();
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet().set_name("Sổ").unwrap();
    let money = rust_xlsxwriter::Format::new().set_num_format("#,##0");
    ws.write_string(0, 0, "Doanh thu").unwrap();
    for r in 1..=3_000u32 {
        ws.write_string(r, 0, format!("KH-{:04}", r % 500)).unwrap();
        ws.write_number_with_format(r, 1, f64::from(r) * 1_000.0, &money)
            .unwrap();
        if r % 7 == 0 {
            ws.write_formula(r, 2, format!("=SUM(B{}:B{})", r, r + 1).as_str())
                .unwrap();
        }
    }
    ws.write_formula(2_500, 3, "=\"doanh\"&\"\"").unwrap();
    wb.add_worksheet()
        .set_name("Khác")
        .unwrap()
        .write_string(0, 0, "doanh thu")
        .unwrap();
    wb.save(dir.path().join("a.xlsx")).unwrap();
    dir.file("b.csv", "a,Doanh thu\n\nx,y,doanh\n".as_bytes());
    Fixture {
        dir,
        session: session(),
    }
}

type Ask<'a> = (SheetRef<'a>, FindAsk<'a>);

fn ask<'a>(
    sheet: Option<&'a str>,
    query: &'a str,
    from: (u32, u32),
    limit: usize,
    id: &'a str,
) -> Ask<'a> {
    (
        sheet.into(),
        FindAsk::new(query, Locale::EnUs)
            .page(from, limit)
            .in_search(id),
    )
}

impl Fixture {
    fn page(&self, file: &str, (sheet, ask): &Ask<'_>) -> Result<FindMatches, SessionError> {
        self.session.find(
            &Target::without_revisions(self.dir.path().join(file)),
            *sheet,
            ask,
        )
    }

    /// Every page of a search, joined.
    fn paged(&self, file: &str, sheet: Option<&str>, query: &str, limit: usize) -> Vec<u32> {
        let mut out = Vec::new();
        let mut from = (0, 0);
        loop {
            let p = self
                .page(file, &ask(sheet, query, from, limit, "paged"))
                .unwrap();
            assert!(
                p.cells.len() <= limit * 2,
                "at most {limit} cells (row, col pairs) a page"
            );
            out.extend(p.cells);
            match p.next {
                Some([r, c]) => from = (r, c),
                None => return out,
            }
        }
    }

    fn scan(&self, file: &str, sheet: Option<&str>, query: &str) -> Vec<u32> {
        let path = self.dir.path().join(file);
        flat(
            scan(
                self.session.views(),
                &path,
                Kind::Workbook,
                sheet.into(),
                query,
                Locale::EnUs,
                MAX,
            )
            .unwrap()
            .0,
        )
    }
}

#[test]
fn pages_add_up_to_the_full_scan_formulas_included() {
    let f = fixture();
    for query in [
        "kh-01", "  DOANH ", "=sum(b14", "sum(", "3,000", "1,000", "zzz",
    ] {
        let want = f.scan("a.xlsx", Some("Sổ"), query);
        for limit in [1, 3, 50, 20_000] {
            assert_eq!(
                f.paged("a.xlsx", Some("Sổ"), query, limit),
                want,
                "{query} by {limit}"
            );
        }
    }
    // A formula-only match (D2501's text holds "doanh", it shows "doanh" too) and a shown-text
    // one, in row-major order; the other sheet by name.
    assert_eq!(
        f.paged("a.xlsx", Some("Sổ"), "doanh", 1),
        vec![0, 0, 2_500, 3]
    );
    assert_eq!(f.paged("a.xlsx", Some("Khác"), "doanh", 5), vec![0, 0]);
    assert_eq!(f.paged("a.xlsx", None, "=SUM(B7:", 5), vec![7, 2]);
    // An empty query finds nothing; CSV answers the full scan as one page.
    assert!(f
        .page("a.xlsx", &ask(Some("Sổ"), "  ", (0, 0), 10, "e"))
        .unwrap()
        .cells
        .is_empty());
    let csv = f
        .page("b.csv", &ask(None, "doanh", (0, 0), 1, "c"))
        .unwrap();
    assert_eq!((csv.cells, csv.next), (vec![0, 1, 2, 2], None));
    assert!(f
        .page("a.xlsx", &ask(Some("nope"), "x", (0, 0), 10, "n"))
        .is_err());
}

#[test]
fn a_cancelled_search_stops_and_a_new_one_runs() {
    let f = fixture();
    let first = f
        .page("a.xlsx", &ask(Some("Sổ"), "kh-", (0, 0), 100, "s1"))
        .unwrap();
    assert_eq!(first.cells.len(), 200);
    let [r, c] = first.next.unwrap();
    f.session.cancel_find("s1", false);
    assert_eq!(
        f.page("a.xlsx", &ask(Some("Sổ"), "kh-", (r, c), 100, "s1"))
            .unwrap_err(),
        SessionError::Cancelled
    );
    // Cancelled before its first page (the cancel came first).
    f.session.cancel_find("s2", false);
    assert_eq!(
        f.page("a.xlsx", &ask(Some("Sổ"), "kh-", (0, 0), 100, "s2"))
            .unwrap_err(),
        SessionError::Cancelled
    );
    let next = f
        .page("a.xlsx", &ask(Some("Sổ"), "kh-", (r, c), 100, "s3"))
        .unwrap();
    assert_eq!(next.cells[..2], [r, c]);
    // Release drops what the finder keeps; the next search starts over.
    f.session.cancel_find("s3", true);
    assert_eq!(
        f.paged("a.xlsx", Some("Sổ"), "kh-0499", 1000),
        f.scan("a.xlsx", Some("Sổ"), "kh-0499")
    );
}

#[test]
fn a_changed_file_is_searched_again() {
    let f = fixture();
    assert_eq!(f.paged("a.xlsx", Some("Khác"), "doanh", 5), vec![0, 0]);
    std::thread::sleep(std::time::Duration::from_millis(20));
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet().set_name("Khác").unwrap();
    ws.write_string(4, 1, "doanh số mới hơn").unwrap();
    wb.save(f.dir.path().join("a.xlsx")).unwrap();
    assert_eq!(f.paged("a.xlsx", Some("Khác"), "doanh", 5), vec![4, 1]);
}

/// The fast find over the view cache answers what the old full scan (shown text or formula
/// text) answers, page by page, on a random book: numbers in
/// several formats, text, booleans, formulas whose text and result differ, blanks.
#[test]
fn the_view_finder_matches_the_full_scan_on_a_random_book() {
    let f = fixture();
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet().set_name("R").unwrap();
    let formats = [
        rust_xlsxwriter::Format::new(),
        rust_xlsxwriter::Format::new().set_num_format("#,##0.00"),
        rust_xlsxwriter::Format::new().set_num_format("0%"),
    ];
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut rnd = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    for r in 0..600u32 {
        for c in 0..6u16 {
            match rnd(6) {
                0 => ws
                    .write_string(r, c, format!("Mã {} sum", rnd(50)))
                    .map(|_| ())
                    .unwrap(),
                1 => ws
                    .write_number_with_format(
                        r,
                        c,
                        rnd(100_000) as f64 / 7.0,
                        &formats[rnd(3) as usize],
                    )
                    .map(|_| ())
                    .unwrap(),
                2 => ws.write_boolean(r, c, rnd(2) == 0).map(|_| ()).unwrap(),
                3 => ws
                    .write_formula(
                        r,
                        c,
                        rust_xlsxwriter::Formula::new(format!("=SUM(A{}:B{})", r + 1, rnd(9) + 1))
                            .set_result("12"),
                    )
                    .map(|_| ())
                    .unwrap(),
                _ => {}
            }
        }
    }
    wb.save(f.dir.path().join("r.xlsx")).unwrap();
    for query in [
        "sum", "=sum(a1", "12", "1", "true", "mã 4", "%", ".00", "a", "zz",
    ] {
        let want = f.scan("r.xlsx", Some("R"), query);
        for limit in [1, 7, 20_000] {
            assert_eq!(
                f.paged("r.xlsx", Some("R"), query, limit),
                want,
                "{query} by {limit}"
            );
        }
    }
}

#[test]
fn finds_shown_text_and_formulas_in_sheet_coordinates() {
    let dir = TestDir::new();
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet().set_name("Sổ").unwrap();
    ws.write_string(0, 0, "Doanh thu").unwrap();
    ws.write_number_with_format(
        4,
        2,
        1234567.0,
        &rust_xlsxwriter::Format::new().set_num_format("#,##0"),
    )
    .unwrap();
    ws.write_formula(7, 1, "=SUM(C1:C5)").unwrap();
    ws.write_string(30_000, 3, "doanh THU cuối").unwrap();
    wb.add_worksheet()
        .set_name("Khác")
        .unwrap()
        .write_string(0, 0, "doanh thu")
        .unwrap();
    wb.save(dir.path().join("a.xlsx")).unwrap();
    dir.file("b.csv", "a,Doanh thu\n\nx,y,doanh\n".as_bytes());
    dir.file("a.txt", b"doanh\n");
    let session = session();
    // The full scan, then the find over it: both give the same cells.
    let find_cells = |file: &str, sheet: Option<&str>, query: &str, locale: Locale| {
        let path = dir.path().join(file);
        let kind = kind_of(&path, "Find is")?;
        let (cells, truncated) = scan(
            session.views(),
            &path,
            kind,
            sheet.into(),
            query,
            locale,
            MAX,
        )?;
        let found = session.find(
            &Target::without_revisions(path),
            sheet.into(),
            &FindAsk::new(query, locale),
        )?;
        assert_eq!(
            found,
            FindMatches {
                cells: flat(cells),
                next: None,
                truncated
            }
        );
        Ok::<_, SessionError>(found)
    };

    let r = find_cells("a.xlsx", Some("Sổ"), "  DOANH thu ", Locale::ViVn).unwrap();
    assert_eq!(
        r,
        FindMatches {
            cells: vec![0, 0, 30_000, 3],
            next: None,
            truncated: false
        }
    );
    // The shown text in the viewer's locale, not the stored number.
    assert_eq!(
        find_cells("a.xlsx", Some("Sổ"), "1.234.567", Locale::ViVn)
            .unwrap()
            .cells,
        vec![4, 2]
    );
    assert_eq!(
        find_cells("a.xlsx", Some("Sổ"), "1,234,567", Locale::EnUs)
            .unwrap()
            .cells,
        vec![4, 2]
    );
    assert_eq!(
        find_cells("a.xlsx", Some("Sổ"), "=sum(", Locale::EnUs)
            .unwrap()
            .cells,
        vec![7, 1]
    );
    assert_eq!(
        find_cells("a.xlsx", None, "khác", Locale::EnUs)
            .unwrap()
            .cells,
        Vec::<u32>::new()
    );
    assert_eq!(
        find_cells("a.xlsx", Some("Khác"), "doanh", Locale::EnUs)
            .unwrap()
            .cells,
        vec![0, 0]
    );
    assert!(find_cells("a.xlsx", Some("Sổ"), "   ", Locale::EnUs)
        .unwrap()
        .cells
        .is_empty());
    // CSV: records as the grid shows them, blank lines counted.
    assert_eq!(
        find_cells("b.csv", None, "doanh", Locale::EnUs)
            .unwrap()
            .cells,
        vec![0, 1, 2, 2]
    );

    assert!(find_cells("a.xlsx", Some("nope"), "x", Locale::EnUs).is_err());
    assert!(find_cells("a.txt", None, "x", Locale::EnUs).is_err());
}

#[test]
fn stops_at_the_match_cap() {
    let mut m = Matches::new("a", MAX);
    for i in 0..(MAX as u32 + 5) {
        if !m.test(i, 0, ["a"]) {
            break;
        }
    }
    assert_eq!(m.cells.len(), MAX);
    assert!(m.truncated);
}

/// Without a page limit the answer stops at the session's cap and says so; a page goes on.
#[test]
fn a_whole_sheet_answer_says_when_it_is_cut() {
    let f = fixture();
    let limits = crate::Limits::default().with_find_matches(5);
    let session = crate::test_dir::session_with(limits, None);
    let t = Target::without_revisions(f.dir.path().join("a.xlsx"));
    let whole = FindAsk::new("kh-", Locale::EnUs);
    let r = session.find(&t, SheetRef::First, &whole).unwrap();
    assert_eq!((r.cells.len(), r.next, r.truncated), (10, None, true));
    let r = session
        .find(&t, SheetRef::First, &whole.page((0, 0), 3))
        .unwrap();
    assert_eq!(
        (r.cells.len(), r.next, r.truncated),
        (6, Some([4, 0]), false)
    );
}
