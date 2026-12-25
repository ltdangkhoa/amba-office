use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

use amba_office::xlsx::tile_codec::{decode_tile, DecodedValue};

use super::*;
use crate::test_dir::{session, session_with, TestDir};
use crate::{EventSink, OpenError};

/// Hands each event to the test.
struct Heard(Mutex<Sender<SessionEvent>>);

impl EventSink for Heard {
    fn emit(&self, event: SessionEvent) {
        let _ = self.0.lock().unwrap().send(event);
    }
}

fn listening() -> (Session, Receiver<SessionEvent>) {
    let (tx, rx) = channel();
    let sink = Arc::new(Heard(Mutex::new(tx)));
    (session_with(Limits::default(), Some(sink)), rx)
}

/// No event comes for a moment.
fn silent(rx: &Receiver<SessionEvent>) -> bool {
    rx.recv_timeout(Duration::from_millis(200)).is_err()
}

fn target(dir: &TestDir, name: &str) -> Target {
    Target::without_revisions(dir.path().join(name))
}

fn area(row: u32, col: u32, rows: u32, cols: u32) -> TileArea {
    TileArea {
        row,
        col,
        rows,
        cols,
    }
}

/// A sheet of `rows` × 4 numbers (row × 10 + col): past the head's cap once rows > 2,500.
fn long_book(path: &Path, rows: u32) {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet().set_name("Dài").unwrap();
    for r in 0..rows {
        for c in 0..4u16 {
            ws.write_number(r, c, f64::from(r) * 10.0 + f64::from(c))
                .unwrap();
        }
    }
    wb.save(path).unwrap();
}

fn number_at(s: &Session, t: &Target, row: u32, col: u32) -> Option<f64> {
    let bytes = s
        .tile(
            t,
            SheetRef::First,
            area(row, col, 10, 1),
            Locale::EnUs,
            None,
        )
        .unwrap();
    match decode_tile(&bytes).unwrap().cells.first()?.value {
        DecodedValue::Number(n) => Some(n),
        _ => None,
    }
}

/// One small file per format: its two sheets (one for csv), its first cell, a find on `find.0`
/// in the sheet `find.1`, and the cells that gives.
#[allow(clippy::type_complexity)]
fn books() -> Vec<(
    &'static str,
    Vec<u8>,
    usize,
    &'static str,
    (&'static str, Option<&'static str>, Vec<u32>),
)> {
    let xlsx = {
        let mut wb = rust_xlsxwriter::Workbook::new();
        wb.add_worksheet()
            .set_name("Sổ")
            .unwrap()
            .write_string(0, 0, "Tổng")
            .unwrap();
        wb.add_worksheet()
            .set_name("Data")
            .unwrap()
            .write_number(0, 0, 7.0)
            .unwrap();
        wb.save_to_buffer().unwrap()
    };
    let xls = amba_office::xls::test_writer::sample_book();
    let ods = amba_office::ods::test_writer::sample_book();
    let xlsb = amba_office::xlsb::test_writer::sample();
    let on_data = || ("7", Some("Data"), vec![0, 0]);
    vec![
        ("a.xlsx", xlsx, 2, "Tổng", on_data()),
        ("b.xls", xls, 2, "Tổng", on_data()),
        ("c.ods", ods, 2, "xin chào", on_data()),
        (
            "d.xlsb",
            xlsb,
            2,
            "Doanh thu tháng 1",
            ("7", Some("Chi tiết"), vec![0, 0]),
        ),
        (
            "e.csv",
            "Tổng;x\n\nđơn giá;7\n".into(),
            1,
            "Tổng",
            ("ĐƠN", None, vec![2, 0]),
        ),
    ]
}

#[test]
fn every_format_opens_shows_and_finds_and_is_not_written() {
    let dir = TestDir::new();
    let (s, rx) = listening();
    for (name, bytes, sheets, first, (query, sheet, cells)) in books() {
        dir.file(name, &bytes);
        let t = target(&dir, name);
        let opened = s.open(&t).unwrap();
        assert_eq!(
            (opened.sheet_names.len(), &opened.version),
            (sheets, &Version::of_file(&t.path).unwrap()),
            "{name}"
        );
        assert!(
            matches!(rx.recv().unwrap(), SessionEvent::Opened { path, version } if path == t.path && version == opened.version)
        );

        let l = s.layout(&t, SheetRef::First).unwrap();
        assert_eq!(
            (l.sheet_names, l.file_version.as_str()),
            (opened.sheet_names, opened.version.as_str()),
            "{name}"
        );
        assert!(
            l.complete && l.rows_read.is_none(),
            "{name}: a small sheet is whole at once"
        );
        let tile = s
            .tile(
                &t,
                SheetRef::First,
                area(0, 0, 10, 5),
                Locale::EnUs,
                Some(&opened.version),
            )
            .unwrap();
        assert_eq!(
            decode_tile(&tile).unwrap().cells[0].value,
            DecodedValue::Text(first.into()),
            "{name}"
        );
        let found = s
            .find(&t, sheet.into(), &FindAsk::new(query, Locale::EnUs))
            .unwrap();
        assert_eq!(found.cells, cells, "{name}");
        assert!(s
            .charts(&t, SheetRef::First, Locale::EnUs)
            .unwrap()
            .charts
            .is_empty());
        assert_eq!(
            std::fs::read(&t.path).unwrap(),
            bytes,
            "{name} is never written"
        );
    }
    assert!(silent(&rx));
}

#[test]
fn a_tile_of_an_old_version_is_a_conflict() {
    let dir = TestDir::new();
    let s = session();
    let t = target(&dir, "a.csv");
    dir.file("a.csv", b"1,2\n");
    let old = s.open(&t).unwrap().version;
    let tile = |v| s.tile(&t, SheetRef::First, area(0, 0, 1, 1), Locale::EnUs, v);
    assert!(tile(Some(&old)).is_ok());
    dir.file("a.csv", b"100,200\n");
    let now = Version::of_file(&t.path).unwrap();
    assert!(
        matches!(tile(Some(&old)), Err(SessionError::Conflict { current: Some(v), .. }) if v == now)
    );
    assert!(tile(Some(&now)).is_ok() && tile(None).is_ok());
}

#[test]
fn close_drops_the_file_and_tells_once() {
    let dir = TestDir::new();
    let (s, rx) = listening();
    let (a, b) = (target(&dir, "a.xlsx"), target(&dir, "b.xlsx"));
    long_book(&a.path, 3);
    long_book(&b.path, 3);
    for t in [&a, &a, &b] {
        s.open(t).unwrap();
    }
    s.close(&a);
    s.close(&a);
    assert!(s.views().cached(&a.path).is_none() && s.views().cached(&b.path).is_some());
    let heard: Vec<(&str, PathBuf)> = rx
        .try_iter()
        .map(|e| match e {
            SessionEvent::Opened { path, .. } => ("opened", path),
            SessionEvent::Closed { path } => ("closed", path),
            e => panic!("{e:?}"),
        })
        .collect();
    assert_eq!(
        heard,
        [
            ("opened", a.path.clone()),
            ("opened", b.path.clone()),
            ("closed", a.path.clone())
        ]
    );
    // Opened again: told again.
    s.open(&a).unwrap();
    assert!(matches!(rx.try_recv(), Ok(SessionEvent::Opened { .. })));
}

#[test]
fn what_cannot_be_shown_is_refused_by_kind() {
    let dir = TestDir::new();
    let s = session();
    let layout = |t: &Target, sheet| s.layout(t, sheet).unwrap_err();
    dir.file("a.txt", b"x\n");
    dir.file("bad.xlsx", b"not a zip");
    dir.file("a.csv", b"x\n");
    long_book(&dir.path().join("a.xlsx"), 3);
    let code = |e| match e {
        SessionError::Invalid { code, .. } => code,
        e => panic!("{e:?}"),
    };
    assert_eq!(
        code(layout(&target(&dir, "a.txt"), SheetRef::First)),
        "unsupported_format"
    );
    assert_eq!(
        code(layout(&target(&dir, "a.xlsx"), SheetRef::Name("nope"))),
        "no_sheet"
    );
    assert_eq!(
        layout(&target(&dir, "none.xlsx"), SheetRef::First),
        SessionError::NotFound
    );
    assert!(matches!(
        layout(&target(&dir, "bad.xlsx"), SheetRef::First),
        SessionError::Open(OpenError::Unreadable(_))
    ));
    let big = s.tile(
        &target(&dir, "a.csv"),
        SheetRef::First,
        area(0, 0, 100_000, 100),
        Locale::EnUs,
        None,
    );
    assert_eq!(code(big.unwrap_err()), "too_large");
}

/// The first rows at once, one event with the rest, and no second read for a second question.
#[test]
fn a_large_sheet_answers_with_its_head_and_is_ready_once() {
    let dir = TestDir::new();
    let (s, rx) = listening();
    let t = target(&dir, "big.xlsx");
    long_book(&t.path, 6_000);
    let head = s.layout(&t, SheetRef::First).unwrap();
    assert!(!head.complete && head.rows_read.is_some());
    let _ = s.layout(&t, SheetRef::Name("Dài")).unwrap();
    match rx.recv_timeout(Duration::from_secs(60)).unwrap() {
        SessionEvent::SheetReady {
            path,
            version,
            sheet,
            layout,
        } => {
            let whole = layout.unwrap();
            assert_eq!(
                (path, sheet, version.as_str()),
                (t.path.clone(), 0, head.file_version.as_str())
            );
            assert_eq!(
                (whole.complete, whole.rows_read, whole.layout.last_row),
                (true, None, Some(5_999))
            );
            assert_eq!(whole.file_version, head.file_version);
        }
        e => panic!("{e:?}"),
    }
    assert!(s.layout(&t, SheetRef::First).unwrap().complete);
    assert!(silent(&rx), "one event for one read");
}

/// Tiles of the head come from it, and the whole read gives the exact layout and drops the head.
#[test]
fn a_large_sheet_answers_with_its_head_then_the_whole_layout() {
    let dir = TestDir::new();
    let t = target(&dir, "big.xlsx");
    long_book(&t.path, 6_000);
    let s = session();

    let (head, pending) = s.layout_head(&t, SheetRef::First).unwrap();
    let read = head.rows_read.expect("a partial head");
    assert!(
        !head.complete && (Limits::default().head_rows..6_000).contains(&read),
        "rows read: {read}"
    );
    assert!(
        head.layout.last_row.unwrap() < 6_000 - 1,
        "last row is a lower bound"
    );
    let pending = pending.expect("the first request starts the whole read");

    // The same head again, and no second whole read.
    let (again, second) = s.layout_head(&t, SheetRef::Name("Dài")).unwrap();
    assert!(second.is_none() && again.rows_read == Some(read));

    // A tile inside the head, before the whole read.
    assert_eq!(number_at(&s, &t, 100, 1), Some(1001.0));
    let wb = s.views().get(&t.path).unwrap();
    assert!(s.views().head(&wb, 0).is_some());

    let full = s.complete(&pending).unwrap();
    assert!(full.complete && full.rows_read.is_none());
    assert_eq!(
        (
            full.layout.last_row,
            full.layout.last_col,
            full.file_version.as_str()
        ),
        (Some(5_999), Some(3), head.file_version.as_str())
    );
    assert!(
        s.views().head(&wb, 0).is_none(),
        "the head is dropped once the sheet is whole"
    );

    // Past the head now, and the layout is whole on the next request.
    assert_eq!(number_at(&s, &t, 5_990, 2), Some(59_902.0));
    let (whole, none) = s.layout_head(&t, SheetRef::First).unwrap();
    assert!(whole.complete && none.is_none() && whole.layout.last_row == Some(5_999));
}

/// A tile past the head before the whole read finishes reads the whole sheet (the same read as
/// the background one), and a changed file leaves no stale head behind.
#[test]
fn a_tile_past_the_head_reads_the_whole_sheet_and_a_changed_file_drops_the_head() {
    let dir = TestDir::new();
    let t = target(&dir, "big.xlsx");
    long_book(&t.path, 5_000);
    let s = session();
    let (head, pending) = s.layout_head(&t, SheetRef::First).unwrap();
    assert!(!head.complete && pending.is_some());
    assert_eq!(number_at(&s, &t, 4_500, 0), Some(45_000.0));
    let old = s.views().get(&t.path).unwrap();
    assert!(
        s.views().head(&old, 0).is_some(),
        "kept until the background read drops it"
    );

    // The file changes (more rows): a new workbook and a new head; the old one is gone.
    std::thread::sleep(Duration::from_millis(20));
    long_book(&t.path, 5_500);
    let (next, again) = s.layout_head(&t, SheetRef::First).unwrap();
    assert!(!next.complete && again.is_some() && next.file_version != head.file_version);
    assert!(
        s.views().head(&old, 0).is_none(),
        "the old workbook's head left with it"
    );
    let done = s.complete(&again.unwrap()).unwrap();
    assert_eq!(done.layout.last_row, Some(5_499));
    // The stale read still finishes, for the old version, without touching the new state.
    let stale = s.complete(&pending.unwrap()).unwrap();
    assert_eq!(
        (stale.layout.last_row, stale.file_version),
        (Some(4_999), head.file_version)
    );
}

/// Without events a caller gets the whole sheet at once, whether the head was just read or an
/// earlier request left one kept.
#[test]
fn the_whole_layout_reads_past_the_head() {
    let dir = TestDir::new();
    let (big, kept) = (target(&dir, "big.xlsx"), target(&dir, "kept.xlsx"));
    long_book(&big.path, 5_000);
    long_book(&kept.path, 5_000);
    let s = session();
    let l = s.whole_layout(&big, SheetRef::First).unwrap();
    assert!(l.complete && l.layout.last_row == Some(4_999));
    let (head, _pending) = s.layout_head(&kept, SheetRef::First).unwrap();
    assert!(!head.complete);
    let l = s.whole_layout(&kept, SheetRef::First).unwrap();
    assert!(l.complete && l.layout.last_row == Some(4_999) && l.file_version == head.file_version);
}

#[test]
fn charts_are_drawn_once_with_the_fonts_of_the_app() {
    let dir = TestDir::new();
    let t = target(&dir, "a.xlsx");
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet().set_name("Data").unwrap();
    for r in 0..3u32 {
        ws.write_number(r, 0, f64::from(r + 1)).unwrap();
    }
    let mut chart = rust_xlsxwriter::Chart::new(rust_xlsxwriter::ChartType::Bar);
    chart.add_series().set_values(("Data", 0, 0, 2, 0));
    ws.insert_chart(5, 2, &chart).unwrap();
    wb.save(&t.path).unwrap();

    let s = session();
    let drawn = s.charts(&t, SheetRef::First, Locale::EnUs).unwrap();
    assert_eq!(
        (
            drawn.charts.len(),
            drawn.charts[0].kind,
            drawn.charts[0].from.row
        ),
        (1, "chart", 5)
    );
    assert!(drawn.charts[0].list.len() > 100);
    assert!(Arc::ptr_eq(
        &drawn,
        &s.charts(&t, SheetRef::First, Locale::EnUs).unwrap()
    ));
    assert!(!Arc::ptr_eq(
        &drawn,
        &s.charts(&t, SheetRef::First, Locale::ViVn).unwrap()
    ));
}

/// Sheet `Input` with a list rule on B2 over the first `codes` rows of sheet `Codes`.
fn list_book(path: &Path, codes: u32) {
    use rust_xlsxwriter::{DataValidation, Formula};
    let mut wb = rust_xlsxwriter::Workbook::new();
    let source = Formula::new(format!("=Codes!$A$1:$A${codes}"));
    let rule = DataValidation::new().allow_list_formula(source);
    let input = wb.add_worksheet().set_name("Input").unwrap();
    input.add_data_validation(1, 1, 1, 1, &rule).unwrap();
    let list = wb.add_worksheet().set_name("Codes").unwrap();
    for r in 0..codes {
        list.write_string(r, 0, format!("Mã {}", r + 1)).unwrap();
    }
    wb.save(path).unwrap();
}

#[test]
fn a_list_rule_offers_its_values_and_checks_the_whole_source() {
    let dir = TestDir::new();
    let t = target(&dir, "a.xlsx");
    list_book(&t.path, 10_200);
    let s = session();
    let vi = Locale::ViVn;
    let list = s.validation_list(&t, "Input", 1, 1, vi).unwrap().unwrap();
    assert!(list.truncated && list.items[0] == "Mã 1");
    let accepts = |v: &str| s.validation_accepts(&t, "Input", 1, 1, v, vi).unwrap();
    assert_eq!(accepts("mã 10200"), Some(true), "past the offered values");
    assert_eq!(accepts("Mã 10201"), Some(false));
    assert!(s.validation_list(&t, "Input", 0, 0, vi).unwrap().is_none());
    let none = s.validation_accepts(&t, "Input", 0, 0, "x", vi);
    assert_eq!(none.unwrap(), None);
    assert!(s.validation_list(&t, "Nope", 1, 1, vi).is_err());

    // Another program shortened the list: the answer is the file's as it is now.
    list_book(&t.path, 3);
    let list = s.validation_list(&t, "Input", 1, 1, vi).unwrap().unwrap();
    assert_eq!(list.items, ["Mã 1", "Mã 2", "Mã 3"]);
    let gone = s.validation_accepts(&t, "Input", 1, 1, "Mã 4", vi);
    assert_eq!(gone.unwrap(), Some(false));
}

#[test]
fn spills_are_the_ranges_of_dynamic_formulas() {
    let dir = TestDir::new();
    let t = target(&dir, "a.xlsx");
    let mut wb = rust_xlsxwriter::Workbook::new();
    let ws = wb.add_worksheet().set_name("S").unwrap();
    ws.write_dynamic_array_formula(1, 2, 4, 2, "=SEQUENCE(4)")
        .unwrap();
    wb.save(&t.path).unwrap();
    let s = session();
    let spills = s.spill_ranges(&t, "S").unwrap();
    let at = |r: &SpillRange| (r.first_row, r.first_col, r.last_row, r.last_col);
    assert_eq!(spills.iter().map(at).collect::<Vec<_>>(), [(1, 2, 4, 2)]);
    assert_eq!(spills[0].formula, "SEQUENCE(4)");
    assert!(s.spill_ranges(&t, "Nope").is_err());
}

#[test]
fn other_formats_have_no_list_rules_and_no_spills() {
    let dir = TestDir::new();
    let path = dir.file("a.csv", b"x,y\n");
    let (s, t) = (session(), Target::without_revisions(path));
    let en = Locale::EnUs;
    assert!(s.validation_list(&t, "S", 0, 0, en).unwrap().is_none());
    assert_eq!(s.validation_accepts(&t, "S", 0, 0, "x", en).unwrap(), None);
    assert!(s.spill_ranges(&t, "S").unwrap().is_empty());
}
