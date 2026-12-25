//! Values with the name of a function are those of its published documentation.

use super::super::try_formula::{check, eval};

const STRENGTH: &[(&str, &str)] = &[
    ("A2", "1345"),
    ("A3", "1301"),
    ("A4", "1368"),
    ("A5", "1322"),
    ("A6", "1310"),
    ("A7", "1370"),
    ("A8", "1318"),
    ("A9", "1350"),
    ("A10", "1303"),
    ("A11", "1299"),
];

#[test]
fn deviations_and_variances() {
    check(
        STRENGTH,
        &[
            // STDEV, STDEV.S, STDEV.P
            ("=ROUND(STDEV(A2:A11),5)", "27.46392"),
            ("=ROUND(STDEV.S(A2:A11),8)", "27.46391572"),
            ("=ROUND(STDEV.P(A2:A11),8)", "26.05455814"),
            // VAR, VAR.S, VAR.P
            ("=ROUND(VAR(A2:A11),4)", "754.2667"),
            ("=ROUND(VAR.S(A2:A11),2)", "754.27"),
            ("=VAR.P(A2:A11)", "678.84"),
            ("=ROUND(VAR(A2:A11)/VAR.P(A2:A11),10)", "1.1111111111"),
            ("=STDEV(A2)", "#DIV/0!"),
            ("=STDEV.P(A2)", "0"),
            ("=STDEV.P(B2:B9)", "#DIV/0!"),
            ("=IFERROR(VAR(A2),0)", "0"),
            ("=VAR.S(5,5,5)", "0"),
            ("=STDEV(0.1,0.1,0.1)", "0"),
            ("=VAR()", "-"),
        ],
    );
}

#[test]
fn what_counts_as_a_number() {
    let cells = &[
        ("A2", "1"),
        ("A3", "2"),
        ("A4", "3"),
        ("A5", "4"),
        ("A6", "5"),
        ("A7", "6"),
        ("B1", "TRUE"),
        ("B2", "word"),
        ("B3", "'7"),
        ("B4", "10"),
        ("C1", "!#N/A"),
        ("C2", "!#DIV/0!"),
        ("D1", "=SEQUENCE(4)"),
    ];
    check(
        cells,
        &[
            // MEDIAN
            ("=MEDIAN(A2:A6)", "3"),
            ("=MEDIAN(A2:A7)", "3.5"),
            // SUMSQ
            ("=SUMSQ(3,4)", "25"),
            // Of a range only the numbers; typed, a logical and a number in a text count.
            ("=MEDIAN(B1:B4)", "10"),
            ("=MEDIAN(B1,B4)", "10"),
            ("=SUMSQ(TRUE,\"3\")", "10"),
            ("=SUMSQ(B1,B3)", "0"),
            ("=MEDIAN(\"word\",1)", "#VALUE! ?"),
            ("=MEDIAN(\"word\",C1)", "#VALUE! ?"),
            ("=MEDIAN(\"1/2/2025\",1)", "#VALUE! ??"),
            ("=MEDIAN(B2)", "#NUM!"),
            ("=MEDIAN(E1:E9)", "#NUM!"),
            ("=SUMSQ(E1:E9)", "0"),
            ("=MEDIAN(A2:A6,C1)", "#N/A"),
            ("=MEDIAN(C1:C2)", "#N/A"),
            ("=MEDIAN(D1#)", "2.5"),
            ("=VAR.S(D1#)=5/3", "TRUE"),
            ("=MEDIAN({1,2,9})", "2"),
            ("=MEDIAN(A2:A6*2)", "6"),
            ("=SUM(MEDIAN(A2:A6),1)", "4"),
            ("=SUMPRODUCT(A2:A6-MEDIAN(A2:A6))", "0"),
            // Whether a cell or a value is given is not known.
            ("=MEDIAN(IF(A2>0,B1),10)", "-"),
            ("=MEDIAN(IF(A2>0,A3),10)", "6"),
            ("=MEDIAN((B1),10)", "-"),
            ("=MEDIAN(A2>0,10)", "5.5"),
            ("=MEDIAN(1,)", "-"),
        ],
    );
}

#[test]
fn over_an_array_that_is_calculated() {
    use super::super::{evaluate_formula_value, Val};
    let mut g = super::super::try_formula::grid(&[("A1", "1"), ("A2", "5"), ("A3", "9")]);
    let mut value = |f: &str| match evaluate_formula_value(f, &mut g) {
        Some(Val::Num(n)) => n,
        other => panic!("{f}: {other:?}"),
    };
    assert_eq!(value("=MEDIAN(A1:A3*2)"), 10.0);
    assert_eq!(value("=MEDIAN(IF(A1:A3>1,A1:A3))"), 7.0);
    assert_eq!(value("=LARGE(IF(A1:A3<9,A1:A3),1)"), 5.0);
}

#[test]
fn a_long_column_is_fast() {
    let mut g = super::super::SheetGrid::new();
    for r in 1..=200_000 {
        g.set_number(r, 1, f64::from((r * 7919 % 200_000) as u32));
    }
    g.set_formula(1, 3, "=MEDIAN(A:A)".into(), None);
    g.set_formula(2, 3, "=STDEV(A:A)".into(), None);
    g.set_formula(3, 3, "=LARGE(A:A,3)".into(), None);
    g.set_formula(4, 3, "=PERCENTILE(A:A,0.5)".into(), None);
    let begin = std::time::Instant::now();
    g.evaluate_all();
    assert!(begin.elapsed().as_secs() < 5, "{:?}", begin.elapsed());
    assert_eq!(super::super::try_formula::show(&g, "C1"), "99999.5");
    assert_eq!(super::super::try_formula::show(&g, "C3"), "199997");
    assert_eq!(super::super::try_formula::show(&g, "C4"), "99999.5");
    assert_eq!(eval(&[], "=1"), "1");
}
