//! Values with the name of a function are those of its published documentation.

use super::super::try_formula::{check, column, eval};

const CELLS: &[(&str, &str)] = &[
    ("A1", "7.5"),
    ("A2", "'12"),
    ("A3", "word"),
    ("A4", "TRUE"),
    ("A5", "!#N/A"),
    ("A6", "=0.1+0.2"),
    ("A7", "=(0.1+0.2-0.3)"),
];

#[test]
fn ceiling_and_floor() {
    check(
        CELLS,
        &[
            // CEILING
            ("=CEILING(2.5,1)", "3"),
            ("=CEILING(-2.5,-2)", "-4"),
            ("=CEILING(-2.5,2)", "-2"),
            ("=CEILING(1.5,0.1)", "1.5"),
            ("=CEILING(0.234,0.01)", "0.24"),
            // FLOOR
            ("=FLOOR(3.7,2)", "2"),
            ("=FLOOR(-2.5,-2)", "-2"),
            ("=FLOOR(2.5,-2)", "#NUM!"),
            ("=FLOOR(1.58,0.1)", "1.5"),
            ("=FLOOR(0.234,0.01)", "0.23"),
            // CEILING.MATH
            ("=CEILING.MATH(24.3,5)", "25"),
            ("=CEILING.MATH(6.7)", "7"),
            ("=CEILING.MATH(-8.1,2)", "-8"),
            ("=CEILING.MATH(-5.5,2,-1)", "-6"),
            // FLOOR.MATH
            ("=FLOOR.MATH(24.3,5)", "20"),
            ("=FLOOR.MATH(6.7)", "6"),
            ("=FLOOR.MATH(-8.1,2)", "-10"),
            ("=FLOOR.MATH(-5.5,2,-1)", "-4"),
            ("=CEILING(2.5,-1)", "#NUM!"),
            ("=FLOOR(-2.5,2)", "-4"),
            ("=CEILING(0.3,0.1)", "0.3"),
            ("=FLOOR(0.3,0.1)", "0.3"),
            ("=FLOOR(4.35,0.01)", "4.35"),
            ("=CEILING(1000000000000.01,1)", "1000000000001"),
            ("=CEILING(0,5)", "0"),
            ("=CEILING(D9,5)", "0"),
            ("=CEILING(-0.5,1)", "0"),
            ("=CEILING(A2,5)", "15"),
            ("=CEILING(TRUE,5)", "5"),
            ("=CEILING(A3,5)", "#VALUE! ?"),
            ("=CEILING(A5,5)", "#N/A"),
            // A step of 0, and a number that a calculation left beside a step.
            ("=CEILING(5,0)", "-"),
            ("=FLOOR(5,0)", "-"),
            ("=CEILING(A6,0.1)", "-"),
            ("=FLOOR(A7,1)", "-"),
            ("=CEILING(5)", "-"),
            ("=CEILING(5,)", "-"),
            ("=CEILING.MATH(-5.5,,1)", "-"),
        ],
    );
    let cells = &[("A1", "1.2"), ("A2", "word"), ("A3", "-3.5")];
    assert_eq!(
        column(cells, "=IFERROR(CEILING(A1:A3,1),\"-\")", 3),
        ["2", "-", "-3"]
    );
    assert_eq!(eval(&cells[..1], "=SUMPRODUCT(CEILING(A1:A3,1))"), "2");
    assert_eq!(eval(&cells[2..], "=SUM(FLOOR(A3:A3,1),1)"), "-3");
}

#[test]
fn mround_trunc_and_quotient() {
    check(
        CELLS,
        &[
            // MROUND
            ("=MROUND(10,3)", "9"),
            ("=MROUND(-10,-3)", "-9"),
            ("=MROUND(5,-2)", "#NUM!"),
            ("=MROUND(7.5,5)", "10"),
            ("=MROUND(A1,5)", "10"),
            ("=MROUND(1.32,0.2)", "1.4"),
            ("=MROUND(0,3)", "0"),
            // Half a step of a decimal: the documentation leaves it open.
            ("=MROUND(1.3,0.2)", "-"),
            ("=MROUND(6.05,0.1)", "-"),
            ("=MROUND(5,0)", "-"),
            ("=MROUND(TRUE,2)", "-"),
            ("=MROUND(A3,2)", "#VALUE! ?"),
            ("=MROUND(A1:A2,2)", "#VALUE! ??"),
            // TRUNC
            ("=TRUNC(8.9)", "8"),
            ("=TRUNC(-8.9)", "-8"),
            ("=TRUNC(0.45)", "0"),
            ("=TRUNC(4.35,2)", "4.35"),
            ("=TRUNC(8.21,2)", "8.21"),
            ("=TRUNC(-1.299,2)", "-1.29"),
            ("=TRUNC(1234567.9999)", "1234567"),
            ("=TRUNC(1299,-2)", "1200"),
            ("=TRUNC(99,-3)", "0"),
            ("=TRUNC(1.5,300)", "1.5"),
            ("=TRUNC(1.5,-300)", "0"),
            ("=TRUNC(A6,1)", "-"),
            ("=TRUNC(A5,1)", "#N/A"),
            // QUOTIENT
            ("=QUOTIENT(5,2)", "2"),
            ("=QUOTIENT(4.5,3.1)", "1"),
            ("=QUOTIENT(-10,3)", "-3"),
            ("=QUOTIENT(1,0)", "#DIV/0!"),
            ("=QUOTIENT(1,D9)", "#DIV/0!"),
            ("=QUOTIENT(0.3,0.1)", "3"),
            ("=QUOTIENT(A6,0.1)", "-"),
            ("=QUOTIENT(A4,1)", "-"),
            ("=QUOTIENT(1)", "-"),
        ],
    );
}

#[test]
fn even_odd_and_sign() {
    check(
        CELLS,
        &[
            // EVEN
            ("=EVEN(1.5)", "2"),
            ("=EVEN(3)", "4"),
            ("=EVEN(2)", "2"),
            ("=EVEN(-1)", "-2"),
            // ODD
            ("=ODD(1.5)", "3"),
            ("=ODD(3)", "3"),
            ("=ODD(2)", "3"),
            ("=ODD(-1)", "-1"),
            ("=ODD(-2)", "-3"),
            ("=EVEN(0)", "0"),
            ("=ODD(0)", "1"),
            ("=EVEN(A3)", "#VALUE! ?"),
            // ISEVEN
            ("=ISEVEN(-1)", "FALSE"),
            ("=ISEVEN(2.5)", "TRUE"),
            ("=ISEVEN(5)", "FALSE"),
            ("=ISEVEN(0)", "TRUE"),
            // ISODD
            ("=ISODD(-1)", "TRUE"),
            ("=ISODD(2.5)", "FALSE"),
            ("=ISODD(5)", "TRUE"),
            ("=ISODD(A2)", "FALSE"),
            ("=ISODD(\"x\")", "#VALUE! ?"),
            ("=ISODD(TRUE)", "-"),
            ("=ISODD(1E+20)", "-"),
            ("=ISEVEN(A5)", "#N/A"),
            // SIGN
            ("=SIGN(10)", "1"),
            ("=SIGN(4-4)", "0"),
            ("=SIGN(-0.00001)", "-1"),
            ("=SIGN(A7)", "-"),
        ],
    );
}

#[test]
fn logarithms() {
    check(
        CELLS,
        &[
            ("=ROUND(PI(),10)", "3.1415926536"),
            ("=PI(1)", "-"),
            // EXP
            ("=ROUND(EXP(1),8)", "2.71828183"),
            ("=ROUND(EXP(2),7)", "7.3890561"),
            ("=EXP(1000)", "#NUM!"),
            ("=EXP(-1000)", "0"),
            // LN
            ("=ROUND(LN(86),7)", "4.4543473"),
            ("=ROUND(LN(2.7182818),7)", "1"),
            ("=ROUND(LN(EXP(3)),10)", "3"),
            ("=LN(0)", "#NUM!"),
            ("=LN(D9)", "#NUM!"),
            ("=LN(-1)", "#NUM!"),
            ("=LN(A7)", "-"),
            // LOG
            ("=LOG(10)", "1"),
            ("=LOG(8,2)", "3"),
            ("=ROUND(LOG(86,2.7182818),7)", "4.4543473"),
            ("=LOG(125,5)", "3"),
            ("=LOG(5,1)", "#DIV/0! ?"),
            ("=LOG(5,0)", "#NUM!"),
            ("=LOG(5,)", "-"),
            // LOG10
            ("=ROUND(LOG10(86),4)", "1.9345"),
            ("=LOG10(10)", "1"),
            ("=LOG10(100000)", "5"),
            ("=LOG10(1E+5)", "5"),
            ("=LOG10(\"x\")", "#VALUE! ?"),
            ("=IFERROR(LOG10(-1),0)", "0"),
        ],
    );
}

#[test]
fn a_very_small_number_is_a_part_of_a_step() {
    check(
        &[],
        &[
            ("=CEILING(1E-17,1)", "1"),
            ("=FLOOR(1E-17,1)", "0"),
            ("=EVEN(1E-17)", "2"),
            ("=TRUNC(1234567.9999)", "1234567"),
        ],
    );
}
