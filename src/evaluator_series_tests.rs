//! Values with the name of a function are those of its published documentation.

use super::super::super::try_formula::check;

/// Numbers from A1 down, as many as are given.
fn down(col: &str, v: &[&'static str]) -> Vec<(String, &'static str)> {
    (1..)
        .zip(v)
        .map(|(r, v)| (format!("{col}{r}"), *v))
        .collect()
}

#[track_caller]
fn check_lists(lists: &[(&str, &[&'static str])], cases: &[(&str, &str)]) {
    let cells: Vec<(String, &str)> = lists.iter().flat_map(|(c, v)| down(c, v)).collect();
    let cells: Vec<(&str, &str)> = cells.iter().map(|(a, v)| (a.as_str(), *v)).collect();
    check(&cells, cases);
}

#[test]
fn means() {
    check_lists(
        &[
            ("A", &["4", "5", "8", "7", "11", "4", "3"]),
            ("B", &["1", "word", "!#N/A"]),
        ],
        &[
            ("=ROUND(GEOMEAN(A1:A7),6)", "5.476987"),
            ("=ROUND(HARMEAN(A1:A7),6)", "5.028376"),
            ("=GEOMEAN(A1:A7,0)", "#NUM! ?"),
            ("=GEOMEAN(C1:C3)", "#NUM! ?"),
            ("=ROUND(AVEDEV(4,5,6,7,5,4,3),6)", "1.020408"),
            ("=DEVSQ(4,5,8,7,11,4,3)", "48"),
            ("=MODE(5.6,4,4,3,2,4)", "4"),
            ("=MODE.SNGL(A1:A7)", "4"),
            ("=MODE(7,3,3,7)", "7"),
            ("=MODE(1,2,3)", "#N/A ?"),
            ("=ROUND(SKEW(3,4,5,2,3,4,5,6,4,7),6)", "0.359543"),
            ("=ROUND(SKEW.P(3,4,5,2,3,4,5,6,4,7),6)", "0.303193"),
            ("=SKEW(1,2)", "#DIV/0! ?"),
            ("=ROUND(KURT(3,4,5,2,3,4,5,6,4,7),9)", "-0.151799637"),
            ("=KURT(1,2,3)", "#DIV/0! ?"),
            ("=KURT(2,2,2,2)", "#DIV/0! ?"),
            ("=KURT(B1:B3)", "#N/A"),
            ("=GEOMEAN(B1:B2)", "1"),
            ("=GEOMEAN(B1:B3)", "#N/A"),
            ("=GEOMEAN(\"word\")", "#VALUE! ?"),
            ("=GEOMEAN(4,9)", "6"),
        ],
    );
}

#[test]
fn texts_and_logicals_count() {
    check_lists(
        &[
            ("A", &["10", "7", "9", "2", "word"]),
            ("B", &["TRUE", "FALSE", "3"]),
        ],
        &[
            ("=AVERAGEA(A1:A5)", "5.6"),
            ("=AVERAGEA(A1:A4,C1)", "7"),
            ("=AVERAGEA(C1:C3)", "#DIV/0! ?"),
            ("=MAXA(B1:B2)", "1"),
            ("=MINA(A1:A5)", "0"),
            ("=MINA(A1:A4)", "2"),
            ("=VARPA(B1:B2)", "0.25"),
            ("=STDEVPA(B1:B2)", "0.5"),
            ("=VARA(B1:B2)", "0.5"),
            ("=ROUND(STDEVA(B1:B2),6)", "0.707107"),
            ("=STDEVP(1,3)", "1"),
            ("=VARP(1,3,\"5\")", "2.66666666666667"),
            ("=VARA(1)", "#DIV/0! ?"),
        ],
    );
}

#[test]
fn two_lists() {
    check_lists(
        &[
            ("A", &["6", "7", "9", "15", "21"]),
            ("B", &["20", "28", "31", "38", "40"]),
            ("C", &["2", "3", "9", "1", "8", "7", "5"]),
            ("D", &["6", "5", "11", "7", "5", "4", "4"]),
            ("E", &["1", "1", "1", "word", "5"]),
            ("F", &["3", "2", "4", "5", "6"]),
            ("G", &["9", "7", "12", "15", "17"]),
        ],
        &[
            ("=ROUND(FORECAST(30,A1:A5,B1:B5),6)", "10.607253"),
            ("=ROUND(FORECAST.LINEAR(30,A1:A5,B1:B5),6)", "10.607253"),
            ("=ROUND(CORREL(F1:F5,G1:G5),6)", "0.997054"),
            ("=ROUND(PEARSON(F1:F5,G1:G5),6)", "0.997054"),
            ("=ROUND(RSQ(C1:C7,D1:D7),5)", "0.05795"),
            ("=ROUND(SLOPE(C1:C7,D1:D7),6)", "0.305556"),
            ("=ROUND(STEYX(C1:C7,D1:D7),6)", "3.305719"),
            ("=COVAR(F1:F5,G1:G5)", "5.2"),
            ("=COVARIANCE.P(F1:F5,G1:G5)", "5.2"),
            ("=COVARIANCE.S(F1:F5,G1:G5)", "6.5"),
            ("=INTERCEPT(F1:F5,F1:F5)", "0"),
            ("=SLOPE(A1:A3,E1:E3)", "#DIV/0! ?"),
            // The row with a word is left out.
            ("=SLOPE(A1:A5,E1:E5)", "3.41666666666667"),
            ("=CORREL(A1:A5,B1:B4)", "#N/A ?"),
            ("=CORREL(A1:A5,A1:E1)", "-"),
            ("=CORREL(1,2)", "-"),
            ("=FORECAST(\"word\",A1:A5,B1:B5)", "#VALUE! ?"),
        ],
    );
    check_lists(
        &[
            ("A", &["2", "3", "9", "1", "8", "7", "5"]),
            ("B", &["6", "5", "11", "7", "5", "4", "4"]),
        ],
        &[
            ("=SUMXMY2(A1:A7,B1:B7)", "79"),
            ("=SUMX2MY2(A1:A7,B1:B7)", "-55"),
            ("=SUMX2PY2(A1:A7,B1:B7)", "521"),
        ],
    );
}

#[test]
fn payments_on_their_dates() {
    check_lists(
        &[
            ("A", &["-10000", "2750", "4250", "3250", "2750"]),
            ("B", &["39448", "39508", "39751", "39859", "39904"]),
            (
                "C",
                &["-120000", "39000", "30000", "21000", "37000", "46000"],
            ),
            ("D", &["-10000", "2750", "-50", "3250", "2750"]),
            ("E", &["39448", "39508", "word", "39859", "39904"]),
            ("F", &["39448", "39400", "39751", "39859", "39904"]),
        ],
        &[
            ("=ROUND(XIRR(A1:A5,B1:B5),6)", "0.373363"),
            ("=ROUND(XIRR(A1:A5,B1:B5,0.1),6)", "0.373363"),
            ("=ROUND(XNPV(0.09,A1:A5,B1:B5),4)", "2086.6476"),
            ("=XNPV(0,A1:A5,B1:B5)", "-"),
            ("=ROUND(XNPV(XIRR(A1:A5,B1:B5),A1:A5,B1:B5),6)", "0"),
            ("=XIRR(D1:D5,B1:B5)", "-"),
            ("=XIRR(A2:A5,B2:B5)", "#NUM! ?"),
            ("=XIRR(A1:A5,E1:E5)", "-"),
            ("=XIRR(A1:A5,F1:F5)", "#NUM! ?"),
            ("=ROUND(MIRR(C1:C6,10%,12%),6)", "0.126094"),
            ("=ROUND(MIRR(C1:C4,10%,12%),6)", "-0.048045"),
            ("=MIRR(A2:A5,10%,12%)", "#DIV/0! ?"),
        ],
    );
}

#[test]
fn a_trend_at_one_place() {
    check_lists(
        &[
            ("A", &["1", "2", "3", "4"]),
            ("B", &["3", "5", "7", "9"]),
            ("C", &["1", "x", "3", "4"]),
            ("D", &["5", "5", "5", "5"]),
            ("E", &["10"]),
        ],
        &[
            ("=TREND(B1:B4,A1:A4,E1)", "21"),
            ("=TREND(B1:B4,A1:A4,0)", "1"),
            ("=TREND(C1:C4,A1:A4,5)", "#VALUE! ?"),
            ("=TREND(B1:B4,D1:D4,5)", "-"),
            ("=TREND(B1:B4,A1:B4,5)", "-"),
            ("=TREND(B1:B4,A1:A4)", "-"),
        ],
    );
}
