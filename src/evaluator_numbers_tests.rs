//! Values with the name of a function are those of its published documentation.

use super::super::try_formula::{check, column};

#[test]
fn angles() {
    check(
        &[
            ("A1", "!#N/A"),
            ("A2", "word"),
            ("A3", "0.5"),
            ("A4", "=(0.1+0.2-0.3)"),
        ],
        &[
            ("=SIN(0)", "0"),
            ("=ROUND(SIN(PI()/2),12)", "1"),
            ("=ROUND(SIN(30*PI()/180),12)", "0.5"),
            ("=ROUND(COS(1.047),7)", "0.5001711"),
            ("=ROUND(TAN(0.785),5)", "0.9992"),
            ("=SIN(134217728)", "#NUM! ?"),
            ("=ROUND(ASIN(-0.5),9)", "-0.523598776"),
            ("=ROUND(ACOS(-0.5),9)", "2.094395102"),
            ("=ASIN(2)", "#NUM!"),
            ("=ROUND(ATAN(1),9)", "0.785398163"),
            ("=ROUND(ATAN2(1,1),9)", "0.785398163"),
            ("=ROUND(ATAN2(-1,-1),9)", "-2.35619449"),
            ("=ATAN2(0,0)", "#DIV/0!"),
            ("=ATAN2(A4,0)", "-"),
            ("=ROUND(SINH(1),6)", "1.175201"),
            ("=ROUND(COSH(4),6)", "27.308233"),
            ("=SINH(1000)", "#NUM! ?"),
            ("=ROUND(TANH(0.5),6)", "0.462117"),
            ("=DEGREES(PI())", "180"),
            ("=ROUND(RADIANS(270),6)", "4.712389"),
            ("=SIN(A1)", "#N/A"),
            ("=SIN(A2)", "#VALUE! ?"),
            ("=ROUND(SIN(A3),6)", "0.479426"),
            ("=SIN()", "-"),
        ],
    );
    assert_eq!(
        column(
            &[("A1", "0"), ("A2", "180")],
            "=ROUND(COS(RADIANS(A1:A2)),9)",
            2
        ),
        ["1", "-1"]
    );
}

#[test]
fn whole_numbers() {
    check(
        &[("A1", "24"), ("A2", "36"), ("A3", "TRUE")],
        &[
            ("=FACT(5)", "120"),
            ("=FACT(1.9)", "1"),
            ("=FACT(0)", "1"),
            ("=FACT(-1)", "#NUM!"),
            ("=FACT(171)", "#NUM! ?"),
            ("=COMBIN(8,2)", "28"),
            ("=COMBIN(49,6)", "13983816"),
            ("=COMBIN(5,0)", "1"),
            ("=COMBIN(2,3)", "#NUM!"),
            ("=COMBIN(1000000,500000)", "#NUM! ?"),
            ("=PERMUT(100,3)", "970200"),
            ("=PERMUT(3,2)", "6"),
            ("=PERMUT(0,0)", "-"),
            ("=GCD(5,2)", "1"),
            ("=GCD(24,36)", "12"),
            ("=GCD(5,0)", "5"),
            ("=GCD(A1,A2)", "12"),
            ("=GCD(A1:A2)", "-"),
            ("=GCD(A3,2)", "-"),
            ("=GCD(-5,2)", "#NUM!"),
            ("=LCM(5,2)", "10"),
            ("=LCM(24,36)", "72"),
            ("=LCM(3,0)", "0"),
        ],
    );
}

#[test]
fn bases_and_roman_numbers() {
    check(
        &[],
        &[
            ("=BASE(7,2)", "111"),
            ("=BASE(100,16)", "64"),
            ("=BASE(15,2,10)", "0000001111"),
            ("=BASE(0,2)", "0"),
            ("=BASE(5,1)", "#NUM! ?"),
            ("=DECIMAL(\"FF\",16)", "255"),
            ("=DECIMAL(111,2)", "7"),
            ("=DECIMAL(\"zap\",36)", "45745"),
            ("=DECIMAL(\"2\",2)", "#NUM! ??"),
            ("=DEC2BIN(9,4)", "1001"),
            ("=DEC2BIN(-100)", "1110011100"),
            ("=DEC2BIN(9,3)", "#NUM!"),
            ("=DEC2BIN(512)", "#NUM!"),
            ("=DEC2HEX(100,4)", "0064"),
            ("=DEC2HEX(-54)", "FFFFFFFFCA"),
            ("=DEC2OCT(58,3)", "072"),
            ("=DEC2OCT(-100)", "7777777634"),
            ("=BIN2DEC(1100100)", "100"),
            ("=BIN2DEC(1111111111)", "-1"),
            ("=BIN2DEC(12)", "#NUM! ?"),
            ("=HEX2DEC(\"A5\")", "165"),
            ("=HEX2DEC(\"FFFFFFFF5B\")", "-165"),
            ("=OCT2DEC(54)", "44"),
            ("=OCT2DEC(7777777533)", "-165"),
            ("=ROMAN(499,0)", "CDXCIX"),
            ("=ROMAN(2013)", "MMXIII"),
            ("=ROMAN(499,4)", "-"),
            ("=ROMAN(4000)", "#VALUE! ?"),
            ("=ARABIC(\"LVII\")", "57"),
            ("=ARABIC(\"mcmxii\")", "1912"),
            ("=ARABIC(\"-X\")", "-10"),
            ("=ARABIC(\"IIX\")", "-"),
            ("=ARABIC(\"A1\")", "#VALUE! ?"),
        ],
    );
}
