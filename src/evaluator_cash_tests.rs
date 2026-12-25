//! Values with the name of a function are those of its published documentation.

use crate::evaluator::try_formula::check;

#[test]
fn present_value_of_payments() {
    check(
        &[
            ("A2", "0.1"),
            ("A3", "-10000"),
            ("A4", "3000"),
            ("A5", "4200"),
            ("A6", "6800"),
            ("B2", "0.08"),
            ("B3", "-40000"),
            ("B4", "8000"),
            ("B5", "9200"),
            ("B6", "10000"),
            ("B7", "12000"),
            ("B8", "14500"),
            ("C1", "100"),
            ("C2", "word"),
            ("C4", "TRUE"),
            ("C5", "100"),
            ("D1", "!#N/A"),
        ],
        &[
            // NPV
            ("=ROUND(NPV(A2,A3,A4,A5,A6),2)", "1188.44"),
            ("=ROUND(NPV(B2,B4:B8)+B3,2)", "1922.06"),
            ("=ROUND(NPV(B2,B4:B8,-9000)+B3,2)", "-3749.47"),
            // What is no number takes no period.
            ("=ROUND(NPV(10%,C1:C5)-(100/1.1+100/1.21),9)", "0"),
            ("=NPV(0,C1:C5)", "200"),
            ("=NPV(10%,E1:E5)", "-"),
            ("=NPV(10%,\"5\")", "-"),
            ("=NPV(10%,TRUE)", "-"),
            ("=NPV(10%,1,)", "-"),
            ("=NPV(-1,1)", "-"),
            ("=NPV(10%,D1,1)", "#N/A ??"),
            ("=NPV(D1,1)", "#N/A"),
            ("=NPV(10%)", "-"),
        ],
    );
}

#[test]
fn rate_of_return() {
    check(
        &[
            ("A2", "-70000"),
            ("A3", "12000"),
            ("A4", "15000"),
            ("A5", "18000"),
            ("A6", "21000"),
            ("A7", "26000"),
            ("B1", "-100"),
            ("B2", "230"),
            ("B3", "-132"),
            ("C1", "-1"),
            ("C2", "word"),
            ("C4", "2"),
        ],
        &[
            // IRR
            ("=ROUND(IRR(A2:A6),3)", "-0.021"),
            ("=ROUND(IRR(A2:A7),3)", "0.087"),
            ("=ROUND(IRR(A2:A4,-10%),3)", "-0.444"),
            ("=ROUND(NPV(IRR(A2:A7),A2:A7),6)", "0"),
            ("=ROUND(IRR(C1:C4),9)", "1"),
            ("=IRR(A3:A6)", "#NUM! ?"),
            ("=IFERROR(IRR(D1:D9),0)", "0"),
            // Two rates are right: 10 % and 20 %.
            ("=IRR(B1:B3)", "-"),
            // Nothing is found from so far away.
            ("=IRR(A2:A7,100)", "-"),
            ("=IRR(5)", "-"),
        ],
    );
}
