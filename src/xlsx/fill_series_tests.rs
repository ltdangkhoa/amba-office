use super::*;

fn num(x: f64) -> FillSource {
    FillSource::value(FillValue::Number(x))
}
fn text(t: &str) -> FillSource {
    FillSource::value(FillValue::Text(t.into()))
}
fn date(y: i32, m: u32, d: u32) -> FillSource {
    let s = serial_of(NaiveDate::from_ymd_opt(y, m, d).unwrap(), false);
    FillSource {
        value: FillValue::Number(s),
        formula: None,
        date: true,
    }
}
fn formula(f: &str) -> FillSource {
    FillSource {
        value: FillValue::Number(0.0),
        formula: Some(f.into()),
        date: false,
    }
}
fn rect(first_row: u32, last_row: u32, first_col: u32, last_col: u32) -> Rect {
    Rect {
        first_row,
        last_row,
        first_col,
        last_col,
    }
}

/// Fills a one-column source at A1.. down (positive `extra`) or a column placed at row 10 up.
fn down(src: Vec<FillSource>, extra: u32, toggle: bool) -> Vec<FillOut> {
    let n = src.len() as u32;
    let cells = plan_fill(
        rect(0, n - 1, 0, 0),
        rect(0, n - 1 + extra, 0, 0),
        |r, _| src[r as usize].clone(),
        toggle,
        false,
    )
    .unwrap();
    cells.into_iter().map(|c| c.out).collect()
}

fn nums(out: &[FillOut]) -> Vec<f64> {
    out.iter()
        .map(|o| match o {
            FillOut::Value(FillValue::Number(x)) => *x,
            other => panic!("not a number: {other:?}"),
        })
        .collect()
}

fn texts(out: &[FillOut]) -> Vec<String> {
    out.iter()
        .map(|o| match o {
            FillOut::Value(FillValue::Text(t)) => t.clone(),
            other => panic!("not text: {other:?}"),
        })
        .collect()
}

fn ymd(out: &[FillOut]) -> Vec<String> {
    nums(out)
        .into_iter()
        .map(|s| date_of(s, false).unwrap().format("%Y-%m-%d").to_string())
        .collect()
}

#[test]
fn numbers_extend_their_trend_and_a_single_number_is_copied() {
    assert_eq!(
        nums(&down(vec![num(1.0), num(2.0)], 2, false)),
        vec![3.0, 4.0]
    );
    assert_eq!(
        nums(&down(vec![num(10.0), num(7.5)], 2, false)),
        vec![5.0, 2.5]
    );
    assert_eq!(nums(&down(vec![num(5.0)], 3, false)), vec![5.0, 5.0, 5.0]);
    // Ctrl/⌥: a single number counts up; two numbers are copied.
    assert_eq!(nums(&down(vec![num(5.0)], 2, true)), vec![6.0, 7.0]);
    assert_eq!(
        nums(&down(vec![num(1.0), num(2.0)], 3, true)),
        vec![1.0, 2.0, 1.0]
    );
    // The same two rows, series or (toggled) copy.
    assert_eq!(
        nums(&down(vec![num(1.0), num(2.0)], 2, true)),
        vec![1.0, 2.0]
    );
    // No floating noise: 0.1 steps stay round.
    assert_eq!(
        nums(&down(vec![num(0.1), num(0.2)], 2, false)),
        vec![0.3, 0.4]
    );
}

#[test]
fn dates_step_by_days_or_by_months() {
    assert_eq!(
        ymd(&down(vec![date(2025, 12, 30)], 3, false)),
        ["2025-12-31", "2026-01-01", "2026-01-02"]
    );
    assert_eq!(
        ymd(&down(vec![date(2025, 1, 15), date(2025, 2, 15)], 3, false)),
        ["2025-03-15", "2025-04-15", "2025-05-15"]
    );
    assert_eq!(
        ymd(&down(
            vec![date(2025, 10, 31), date(2025, 12, 31)],
            2,
            false
        )),
        ["2026-02-28", "2026-04-30"]
    );
    // Weekly dates stay a day series.
    assert_eq!(
        ymd(&down(vec![date(2025, 1, 1), date(2025, 1, 8)], 1, false)),
        ["2025-01-15"]
    );
    // Ctrl/⌥ copies a single date.
    assert_eq!(
        ymd(&down(vec![date(2025, 3, 1)], 2, true)),
        ["2025-03-01", "2025-03-01"]
    );
}

#[test]
fn numbered_texts_and_names_extend() {
    assert_eq!(
        texts(&down(vec![text("Item 1")], 2, false)),
        ["Item 2", "Item 3"]
    );
    assert_eq!(texts(&down(vec![text("A009")], 2, false)), ["A010", "A011"]);
    assert_eq!(
        texts(&down(vec![text("Q1"), text("Q3")], 2, false)),
        ["Q5", "Q7"]
    );
    assert_eq!(
        texts(&down(vec![text("Item 1")], 2, true)),
        ["Item 1", "Item 1"]
    );
    assert_eq!(
        texts(&down(vec![text("Saturday")], 3, false)),
        ["Sunday", "Monday", "Tuesday"]
    );
    assert_eq!(texts(&down(vec![text("JAN")], 2, false)), ["FEB", "MAR"]);
    assert_eq!(
        texts(&down(vec![text("Thứ Bảy")], 2, false)),
        ["Chủ Nhật", "Thứ Hai"]
    );
    // A Vietnamese month name wraps at 12, it is no numbered text.
    assert_eq!(
        texts(&down(vec![text("Tháng 11")], 3, false)),
        ["Tháng 12", "Tháng 1", "Tháng 2"]
    );
    assert_eq!(
        texts(&down(vec![text("Mon"), text("Wed")], 2, false)),
        ["Fri", "Sun"]
    );
    // Plain text is copied.
    assert_eq!(texts(&down(vec![text("abc")], 2, false)), ["abc", "abc"]);
    // Mixed: the numbered text advances once per period, the rest is copied.
    assert_eq!(
        texts(&down(vec![text("Item 1"), text("x")], 4, false)),
        ["Item 2", "x", "Item 3", "x"]
    );
}

#[test]
fn formulas_move_their_relative_references() {
    let out = down(vec![formula("A1*$B$1+B$2")], 2, false);
    assert_eq!(
        out,
        vec![
            FillOut::Formula("A2*$B$1+B$2".into()),
            FillOut::Formula("A3*$B$1+B$2".into())
        ]
    );
    // Right: columns move.
    let cells = plan_fill(
        rect(0, 0, 2, 2),
        rect(0, 0, 2, 4),
        |_, _| formula("A1+$A1"),
        false,
        false,
    )
    .unwrap();
    let f: Vec<_> = cells.iter().map(|c| (c.col, c.out.clone())).collect();
    assert_eq!(
        f,
        vec![
            (3, FillOut::Formula("B1+$A1".into())),
            (4, FillOut::Formula("C1+$A1".into()))
        ]
    );
}

#[test]
fn up_and_left_extend_backwards() {
    // B5:B6 = 3, 4 filled up to B2.
    let src = [num(3.0), num(4.0)];
    let cells = plan_fill(
        rect(4, 5, 1, 1),
        rect(1, 5, 1, 1),
        |r, _| src[(r - 4) as usize].clone(),
        false,
        false,
    )
    .unwrap();
    let got: Vec<(u32, FillOut)> = cells.into_iter().map(|c| (c.row, c.out)).collect();
    assert_eq!(
        got,
        vec![
            (1, FillOut::Value(FillValue::Number(0.0))),
            (2, FillOut::Value(FillValue::Number(1.0))),
            (3, FillOut::Value(FillValue::Number(2.0))),
        ]
    );
    // A formula filled left moves its columns back; the copied pattern is tiled backwards.
    let cells = plan_fill(
        rect(0, 0, 3, 4),
        rect(0, 0, 1, 4),
        |_, c| if c == 3 { text("a") } else { formula("C1") },
        false,
        false,
    )
    .unwrap();
    let got: Vec<(u32, u32, u32, FillOut)> = cells
        .into_iter()
        .map(|c| (c.col, c.src_row, c.src_col, c.out))
        .collect();
    assert_eq!(
        got,
        vec![
            (1, 0, 3, FillOut::Value(FillValue::Text("a".into()))),
            (2, 0, 4, FillOut::Formula("A1".into())),
        ]
    );
}

#[test]
fn every_row_of_a_block_is_its_own_line() {
    let src = |r: u32, c: u32| {
        if c == 0 {
            num(r as f64 + 1.0)
        } else {
            text(&format!("x{}", r + 1))
        }
    };
    let cells = plan_fill(rect(0, 1, 0, 1), rect(0, 1, 0, 3), src, false, false).unwrap();
    let got: Vec<(u32, u32, u32)> = cells.iter().map(|c| (c.row, c.col, c.src_col)).collect();
    assert_eq!(got, vec![(0, 2, 0), (0, 3, 1), (1, 2, 0), (1, 3, 1)]);
}

#[test]
fn bad_ranges_are_refused() {
    let get = |_: u32, _: u32| num(1.0);
    assert!(plan_fill(rect(0, 0, 0, 0), rect(0, 0, 0, 0), get, false, false).is_err());
    assert!(plan_fill(rect(0, 0, 0, 0), rect(0, 3, 0, 3), get, false, false).is_err());
    assert!(plan_fill(rect(2, 2, 0, 0), rect(3, 5, 0, 0), get, false, false).is_err());
    assert!(plan_fill(rect(0, 0, 0, 0), rect(0, 60_000, 0, 0), get, false, false).is_err());
}

#[test]
fn a_series_keeps_the_digits_of_its_steps() {
    assert_eq!(super::step(1e-10, 1e-10, 2), 3e-10);
    assert_eq!(super::step(0.12345678901, 1.0, 1), 1.12345678901);
    assert_eq!(super::step(0.1, 0.1, 2), 0.3);
    assert_eq!(super::step(-0.3, 0.1, 3), 0.0);
}
