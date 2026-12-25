//! Values with the name of a function are those of its published documentation.

use crate::evaluator::try_formula::{check, eval};

const CELLS: &[(&str, &str)] = &[
    ("A2", "=DATE(2008,10,1)"),
    ("A3", "151"),
    ("A4", "=DATE(2008,11,26)"),
    ("A5", "=DATE(2008,12,4)"),
    ("A6", "=DATE(2009,1,21)"),
    ("B1", "=DATE(2006,1,2)"),
    ("B2", "=DATE(2006,1,16)"),
    ("C1", "!#N/A"),
    ("C2", "word"),
    ("C3", "TRUE"),
];

#[test]
fn workdays_from_a_date() {
    check(
        CELLS,
        &[
            // WORKDAY
            ("=WORKDAY(A2,A3)", "39933"),
            ("=WORKDAY(A2,A3,A4:A6)", "39938"),
            // WORKDAY.INTL
            ("=WORKDAY.INTL(DATE(2012,1,1),30,0)", "#NUM!"),
            ("=WORKDAY.INTL(DATE(2012,1,1),90,11)", "41013"),
            ("=WORKDAY.INTL(DATE(2012,1,1),30,17)", "40944"),
            ("=WORKDAY.INTL(A2,A3,1,A4:A6)", "39938"),
            ("=WORKDAY.INTL(A2,A3,,A4:A6)", "39938"),
            ("=WORKDAY.INTL(A2,A3,\"0000011\",A4:A6)", "39938"),
            ("=WORKDAY.INTL(A2,1,\"1111111\")", "#VALUE! ?"),
            ("=WORKDAY.INTL(A2,1,\"000011\")", "#VALUE! ?"),
            ("=WORKDAY.INTL(A2,1,\"0000012\")", "#VALUE! ?"),
            // A Friday and a Monday, back over the weekend and from a Sunday.
            ("=WORKDAY(DATE(2026,12,25),1)-DATE(2026,12,28)", "0"),
            ("=WORKDAY(DATE(2026,12,28),-1)-DATE(2026,12,25)", "0"),
            ("=WORKDAY(DATE(2026,12,27),5)-DATE(2027,1,1)", "0"),
            ("=WORKDAY(DATE(2026,12,27),-5)-DATE(2026,12,21)", "0"),
            ("=WORKDAY(DATE(2026,12,25),1.9)-DATE(2026,12,28)", "0"),
            // Holidays one after the other, one twice, and one on a weekend.
            ("=WORKDAY(A5-1,1,A5)-A5", "1"),
            ("=WORKDAY(A5,0)-A5", "0"),
            ("=WORKDAY(DATE(2026,12,27),0)", "-"),
            ("=WORKDAY(D9,5)", "-"),
            ("=WORKDAY(10,-30)", "#NUM! ?"),
            ("=WORKDAY(A2,1E+9)", "#NUM! ?"),
            ("=WORKDAY(-1,1)", "#NUM! ?"),
            ("=WORKDAY(\"2026-12-25\",1)-DATE(2026,12,28)", "0"),
            ("=WORKDAY(C1,1)", "#N/A"),
            ("=WORKDAY(C2,1)", "#VALUE! ?"),
            ("=WORKDAY(C3,1)", "-"),
            ("=WORKDAY(A2,C3)", "-"),
            // A word among the holidays.
            ("=WORKDAY(A2,1,C2)", "#VALUE! ?"),
            ("=WORKDAY(A2,1,C3)", "-"),
            ("=WORKDAY(A2)", "-"),
            ("=WORKDAY(A2,)", "-"),
        ],
    );
}

#[test]
fn workdays_between_dates() {
    check(
        CELLS,
        &[
            // NETWORKDAYS.INTL
            ("=NETWORKDAYS.INTL(DATE(2006,1,1),DATE(2006,1,31))", "22"),
            ("=NETWORKDAYS.INTL(DATE(2006,2,28),DATE(2006,1,31))", "-21"),
            (
                "=NETWORKDAYS.INTL(DATE(2006,1,1),DATE(2006,2,1),7,B1:B2)",
                "22",
            ),
            (
                "=NETWORKDAYS.INTL(DATE(2006,1,1),DATE(2006,2,1),\"0010001\",B1:B2)",
                "20",
            ),
            (
                "=NETWORKDAYS.INTL(DATE(2006,1,1),DATE(2006,2,1),\"1111111\")",
                "0",
            ),
            (
                "=NETWORKDAYS.INTL(DATE(2006,1,1),DATE(2006,2,1),8)",
                "#NUM!",
            ),
            (
                "=NETWORKDAYS.INTL(A2,A6,1,A4:A5)-NETWORKDAYS(A2,A6,A4:A5)",
                "0",
            ),
            ("=NETWORKDAYS.INTL(A2,A2)", "1"),
            ("=NETWORKDAYS.INTL(A2,C1)", "#N/A ?"),
            ("=NETWORKDAYS.INTL(A2)", "-"),
        ],
    );
}

/// Every weekend number, against counting day by day.
#[test]
fn the_same_as_day_by_day() {
    use crate::evaluator::{evaluate_formula, SheetGrid};
    let mut g = SheetGrid::new();
    let off = |code: i64, day: i64| {
        let from_sunday = (day + 6).rem_euclid(7);
        match code {
            1..=7 => [(code + 5) % 7, (code + 6) % 7].contains(&from_sunday),
            _ => from_sunday == code - 11,
        }
    };
    for code in (1..=7).chain(11..=17) {
        for start in 40_000..40_008 {
            for days in [-17i64, -5, -1, 1, 2, 6, 13] {
                let (mut at, mut left) = (start, days.abs());
                while left > 0 {
                    at += days.signum();
                    left -= i64::from(!off(code, at));
                }
                let f = format!("=WORKDAY.INTL({start},{days},{code})");
                assert_eq!(evaluate_formula(&f, &mut g), Some(at as f64), "{f}");
                let (lo, hi) = (start.min(at), start.max(at));
                let count = (lo..=hi).filter(|d| !off(code, *d)).count() as i64;
                let f = format!("=NETWORKDAYS.INTL({start},{at},{code})");
                let want = (count * days.signum()) as f64;
                assert_eq!(evaluate_formula(&f, &mut g), Some(want), "{f}");
            }
        }
    }
    assert_eq!(eval(&[], "=WORKDAY(1,2000000)>2700000"), "TRUE");
}

#[test]
fn holidays_are_read_the_same_with_and_without_a_weekend_of_ones_own() {
    let cells = &[
        ("A1", "46022"),
        ("A2", "soon"),
        ("B1", "46022"),
        ("B2", "2026-01-02"),
        ("C1", "46022"),
        ("C3", "46024"),
        ("D1", "!#N/A"),
        ("E1", "46024"),
        ("E2", "46024"),
    ];
    let mut wrong = Vec::new();
    for list in [
        "A1:A2", "B1:B2", "C1:C5", "D1:D2", "E1:E2", "F1:F3", "A2", "B2", "D:D",
    ] {
        let own = eval(cells, &format!("=NETWORKDAYS.INTL(46020,46030,1,{list})"));
        let got = eval(cells, &format!("=NETWORKDAYS(46020,46030,{list})"));
        if own != got {
            wrong.push(format!("{list}: {got}, not {own}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
    // A text that is no date, and a date as a text.
    assert_eq!(eval(cells, "=NETWORKDAYS(46020,46030,B1:B2)"), "7");
    assert_eq!(eval(cells, "=NETWORKDAYS(46020,46030)"), "9");
}
