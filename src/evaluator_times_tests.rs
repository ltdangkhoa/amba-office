//! Values with the name of a function are those of its published documentation.

use super::super::try_formula::{check, column};

const CELLS: &[(&str, &str)] = &[
    ("A1", "=DATE(2011,1,30)"),
    ("A2", "=DATE(2011,2,1)"),
    ("A3", "=DATE(2011,1,1)"),
    ("A4", "=DATE(2011,12,31)"),
    ("B1", "=DATE(2012,1,1)"),
    ("B2", "=DATE(2012,7,30)"),
    ("C1", "!#N/A"),
    ("C2", "word"),
    ("C3", "TRUE"),
    ("C4", "10:30"),
];

#[test]
fn times() {
    check(
        CELLS,
        &[
            // TIME
            ("=TIME(12,0,0)", "0.5"),
            ("=ROUND(TIME(16,48,10),7)", "0.7001157"),
            ("=TIME(27,0,0)", "0.125"),
            ("=ROUND(TIME(0,750,0),6)", "0.520833"),
            ("=ROUND(TIME(0,0,2000),6)", "0.023148"),
            ("=TIME(24,0,0)", "0"),
            ("=TIME(12.9,0,0)", "0.5"),
            ("=TIME(1,-60,0)", "0"),
            ("=TIME(0,-1,0)", "#NUM! ?"),
            ("=TIME(32768,0,0)", "#NUM! ?"),
            ("=TIME(\"x\",0,0)", "#VALUE! ?"),
            ("=TIME(C1,0,0)", "#N/A"),
            ("=TIME(12,,)", "-"),
            ("=TIME(12)", "-"),
            // HOUR
            ("=HOUR(0.75)", "18"),
            ("=HOUR(DATE(2011,7,18)+TIME(7,45,0))", "7"),
            ("=HOUR(DATE(2012,4,21))", "0"),
            // MINUTE, SECOND
            ("=MINUTE(TIME(12,45,0))", "45"),
            ("=SECOND(TIME(16,48,18))", "18"),
            ("=SECOND(TIME(16,48,0))", "0"),
            ("=HOUR(TIME(8,0,0))", "8"),
            ("=MINUTE(TIME(8,0,0))", "0"),
            ("=MINUTE(1/3)", "0"),
            ("=HOUR(1/3+1/3)", "16"),
            ("=HOUR(-1)", "#NUM! ?"),
            ("=HOUR(3000000)", "#NUM! ?"),
            ("=HOUR(D9)", "0"),
            ("=HOUR(C2)", "#VALUE! ?"),
            // A text that a spreadsheet reads as a time, and parts of a second.
            ("=HOUR(C4)", "#VALUE! ??"),
            ("=SECOND(0.00001)", "-"),
            ("=HOUR(0.9999999)", "-"),
            ("=MINUTE(0.5001)", "0"),
        ],
    );
    // Every second of a day comes back.
    let mut g = super::super::SheetGrid::new();
    for s in (0..86_400).step_by(7) {
        for (name, want) in [
            ("HOUR", s / 3600),
            ("MINUTE", s / 60 % 60),
            ("SECOND", s % 60),
        ] {
            let f = format!("={name}(45000+TIME(0,0,0)+{s}/86400)");
            let v = super::super::evaluate_formula(&f, &mut g);
            assert_eq!(v, Some(f64::from(want)), "{f}");
        }
    }
    assert_eq!(
        column(&[("A1", "0.25"), ("A2", "0.5")], "=HOUR(A1:A2)", 2),
        ["6", "12"]
    );
}

#[test]
fn days_of_a_year_of_360() {
    check(
        CELLS,
        &[
            // DAYS360
            ("=DAYS360(A1,A2)", "1"),
            ("=DAYS360(A3,A4)", "360"),
            ("=DAYS360(A3,A2)", "30"),
            ("=DAYS360(DATE(2011,1,31),DATE(2011,3,31))", "60"),
            ("=DAYS360(DATE(2011,1,30),DATE(2011,3,31))", "60"),
            ("=DAYS360(DATE(2011,1,15),DATE(2011,3,31))", "76"),
            ("=DAYS360(DATE(2011,1,15),DATE(2011,3,31),TRUE)", "75"),
            ("=DAYS360(DATE(2011,1,15),DATE(2011,2,28),TRUE)", "43"),
            ("=DAYS360(DATE(2011,3,15),DATE(2011,1,15))", "-60"),
            ("=DAYS360(DATE(2011,3,31),DATE(2011,1,15),TRUE)", "-75"),
            // Ends of months that are not certain.
            ("=DAYS360(DATE(2011,2,28),DATE(2011,3,31))", "-"),
            ("=DAYS360(DATE(2011,1,15),DATE(2011,2,28))", "-"),
            ("=DAYS360(DATE(2011,1,15),DATE(2011,4,30))", "-"),
            ("=DAYS360(DATE(2011,1,30),DATE(2011,4,30))", "90"),
            ("=DAYS360(DATE(2011,3,31),DATE(2011,1,15))", "-"),
            ("=DAYS360(DATE(1900,1,1),DATE(2011,1,15))", "-"),
            ("=DAYS360(C1,A2)", "#N/A"),
            ("=DAYS360(C2,A2)", "#VALUE! ?"),
            ("=DAYS360(A1)", "-"),
        ],
    );
}

#[test]
fn part_of_a_year() {
    check(
        CELLS,
        &[
            // YEARFRAC
            ("=ROUND(YEARFRAC(B1,B2),8)", "0.58055556"),
            ("=ROUND(YEARFRAC(B1,B2,1),8)", "0.57650273"),
            ("=ROUND(YEARFRAC(B1,B2,3),8)", "0.57808219"),
            ("=ROUND(YEARFRAC(B2,B1,3),8)", "0.57808219"),
            ("=ROUND(YEARFRAC(B1,B2,2),8)", "0.58611111"),
            ("=ROUND(YEARFRAC(B1,B2,4),8)", "0.58055556"),
            ("=YEARFRAC(B1,B1,1)", "0"),
            ("=YEARFRAC(DATE(2011,1,1),DATE(2012,1,1),1)", "1"),
            ("=YEARFRAC(DATE(2011,6,1),DATE(2012,6,1),1)=366/366", "TRUE"),
            ("=YEARFRAC(DATE(2012,6,1),DATE(2013,6,1),1)", "1"),
            (
                "=ROUND(YEARFRAC(DATE(2011,1,1),DATE(2013,1,1),1)-731/(1096/3),10)",
                "0",
            ),
            ("=YEARFRAC(B1,B2,5)", "#NUM!"),
            ("=YEARFRAC(B1,B2,-1)", "#NUM!"),
            ("=YEARFRAC(B1,B2,TRUE)", "-"),
            ("=YEARFRAC(DATE(2011,2,28),B2)", "-"),
            ("=YEARFRAC(DATE(1900,4,1),B2,1)", "-"),
            ("=YEARFRAC(D9,B2)", "-"),
            ("=YEARFRAC(C3,B2)", "#VALUE! ??"),
            ("=YEARFRAC(B1:B2,B2)", "#VALUE! ??"),
            ("=YEARFRAC(C1,B2)", "#N/A"),
            // ISOWEEKNUM
            ("=ISOWEEKNUM(DATE(2012,3,9))", "10"),
            ("=ISOWEEKNUM(DATE(2021,1,3))", "53"),
            ("=ISOWEEKNUM(DATE(2024,12,30))", "1"),
            ("=ISOWEEKNUM(5)", "-"),
            ("=ISOWEEKNUM(-1)", "#VALUE! ?"),
            ("=ISOWEEKNUM()", "-"),
        ],
    );
}
