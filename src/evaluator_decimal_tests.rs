//! Rounding and comparing keep every digit that can be typed, and undo what binary arithmetic left
//! behind it.

use super::super::{evaluate_formula_result, SheetGrid, Val};

fn show(formula: &str) -> String {
    let mut g = SheetGrid::new();
    for (row, n) in [1e-10, 2e-10, 0.0, 5.0].into_iter().enumerate() {
        g.set_number(row + 1, 1, n);
    }
    match evaluate_formula_result(formula, &mut g) {
        Ok(Val::Num(n)) => format!("{n:?}"),
        Ok(Val::Bool(b)) => b.to_string(),
        Ok(Val::Text(t)) => format!("'{t}"),
        Ok(Val::Empty) => "empty".into(),
        Err(e) => e.unwrap_or("-").to_string(),
    }
}

fn all(cases: &[(&str, &str)]) {
    let wrong: Vec<String> = cases
        .iter()
        .map(|(f, want)| (f, want, show(f)))
        .filter(|(_, want, got)| *want != got)
        .map(|(f, want, got)| format!("{f}: {got}, not {want}"))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn rounding_keeps_the_digits_that_were_typed() {
    all(&[
        ("=ROUNDDOWN(1234567.9999,0)", "1234567.0"),
        ("=ROUNDUP(1234567.0001,0)", "1234568.0"),
        ("=ROUND(2.4999999999,0)", "2.0"),
        ("=ROUND(2.49999999999999,0)", "2.0"),
        ("=ROUND(-2.4999999999,0)", "-2.0"),
        ("=ROUNDDOWN(0.99999999999,0)", "0.0"),
        ("=ROUNDUP(0.0000000001,0)", "1.0"),
        ("=ROUNDUP(100000000000.001,2)", "100000000000.01"),
        ("=ROUNDDOWN(999999999999.999,2)", "999999999999.99"),
        ("=ROUND(1234567890.12345,4)", "1234567890.1235"),
        ("=ROUND(0.000000000123456,14)", "1.2346e-10"),
        // Whole numbers of 16 digits are as they are.
        ("=ROUND(9007199254740991,0)", "9007199254740991.0"),
        ("=ROUNDUP(9007199254740991,2)", "9007199254740991.0"),
        ("=ROUNDDOWN(9007199254740991,-1)", "9007199254740990.0"),
        ("=ROUND(1/3,20)", "0.3333333333333333"),
        ("=ROUND(149,-2)", "100.0"),
        ("=ROUND(150,-2)", "200.0"),
        ("=ROUND(50,-2)", "100.0"),
        ("=ROUND(49,-2)", "0.0"),
        ("=ROUND(5,-2)", "0.0"),
        ("=ROUNDUP(5,-2)", "100.0"),
        ("=ROUND(-0.4,0)", "0.0"),
    ]);
}

#[test]
fn rounding_undoes_what_binary_arithmetic_left() {
    all(&[
        ("=ROUND(1.005,2)", "1.01"),
        ("=ROUND(2.675,2)", "2.68"),
        ("=ROUND(-1.005,2)", "-1.01"),
        ("=ROUND(1.1*1.1,2)", "1.21"),
        ("=ROUNDUP(1.1*1.1,2)", "1.21"),
        ("=ROUNDUP(4/3*3,0)", "4.0"),
        ("=ROUNDDOWN((0.1+0.7)*10,0)", "8.0"),
        ("=ROUNDDOWN(4.35*100,0)", "435.0"),
        ("=ROUNDUP(0.1+0.2,1)", "0.3"),
        ("=ROUND(0.1+0.2,15)", "0.3"),
        ("=ROUNDDOWN(1.15*100,0)", "115.0"),
        ("=ROUNDUP(33.3*3,1)", "99.9"),
        ("=ROUND(1.255*100,0)", "126.0"),
    ]);
}

#[test]
fn small_numbers_are_not_nothing() {
    all(&[
        ("=1E-10=0", "false"),
        ("=1E-10>0", "true"),
        ("=0.0000000001=0.0000000002", "false"),
        ("=A1=A2", "false"),
        ("=A1<A2", "true"),
        ("=IF(A1,1,2)", "1.0"),
        ("=NOT(A1)", "false"),
        ("=AND(A1,1)", "true"),
        ("=OR(A1,0)", "true"),
        ("=XOR(A1,0)", "true"),
        ("=1/0.0000000000001", "10000000000000.0"),
        ("=1/1E-20", "1e20"),
        ("=1/0", "#DIV/0!"),
        ("=1E+300/1E-300", "#NUM!"),
        ("=ROUND(MOD(0.0000000000005,0.0000000000002),15)", "1e-13"),
        ("=SUMPRODUCT(A4/A1:A2)", "75000000000.0"),
        ("=COUNTIF(A1:A4,0)", "1.0"),
        ("=COUNTIF(A1:A4,1E-10)", "1.0"),
        ("=COUNTIF(A1:A4,\"<>0\")", "3.0"),
        ("=MATCH(0,A1:A4,0)", "3.0"),
        ("=MATCH(2E-10,A1:A4,0)", "2.0"),
        ("=1234.0000000001&\"\"", "'1234.0000000001"),
        ("=1E-10&\"\"", "'1E-10"),
        ("=12&\"\"", "'12"),
        ("=(0.1+0.2)&\"\"", "'0.3"),
    ]);
}

#[test]
fn what_binary_arithmetic_leaves_is_no_difference() {
    all(&[
        ("=0.1+0.2=0.3", "true"),
        ("=0.1+0.2>0.3", "false"),
        ("=1.1*1.1=1.21", "true"),
        ("=100.1+200.2-300.3=0", "true"),
        ("=0.1+0.2-0.3", "0.0"),
        ("=-(0.1+0.2)+0.3", "0.0"),
        // Kept in parentheses and in a function, as the saved values of workbooks show.
        ("=(0.1+0.2-0.3)", "5.551115123125783e-17"),
        ("=-(0.1+0.2-0.3)", "-5.551115123125783e-17"),
        ("=IF(1,0.1+0.2-0.3,0)", "5.551115123125783e-17"),
        ("=1*(0.1+0.2-0.3)", "5.551115123125783e-17"),
        ("=(0.1+0.2-0.3)+0", "5.551115123125783e-17"),
        ("=AND(0.1+0.2-0.3,1)", "false"),
        ("=NOT(0.1+0.2-0.3)", "true"),
        ("=0.3-0.1-0.2=0", "true"),
        ("=IF(0.1+0.2-0.3,1,2)", "2.0"),
        ("=1/(0.1+0.2-0.3)", "#DIV/0!"),
        ("=SUMPRODUCT(1/(A4-A4+0.1+0.2-0.3))", "#DIV/0!"),
        // Digits that can be typed stay.
        ("=1.00000000000001-1=0", "false"),
        ("=9.99999999999999=9.99999999999998", "false"),
        ("=1000000000000001-1000000000000000", "1.0"),
    ]);
}

/// Numbers of up to 15 digits against the same rounding in whole numbers.
#[test]
fn every_size_of_number_rounds_as_its_digits_say() {
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    for _ in 0..60_000 {
        let len = 1 + next(15) as u32;
        // Digits that are all 9 or 0 behind the first are where a tolerance does harm.
        let digits = match next(4) {
            0 => 10u64.pow(len) - 1 - next(2),
            1 => 10u64.pow(len - 1) + next(2),
            2 => 5 * 10u64.pow(len - 1) - next(2),
            _ => next(10u64.pow(len)),
        } as i128;
        let exp = next(26) as i32 - 24;
        let places = next(16) as i32 - 5;
        let up = next(2) == 0;
        let sign = if up { "-" } else { "" };
        let x = format!("{sign}{digits}E{exp}");
        // digits·10^exp in units of 10^-places
        let shift = exp + places;
        let [near, away, toward] = match shift {
            0.. => {
                let n = digits * 10i128.pow(shift as u32);
                [n; 3]
            }
            _ => {
                let unit = 10i128.pow((-shift) as u32);
                let (n, rest) = (digits / unit, digits % unit);
                let more = |b: bool| n + i128::from(b);
                [more(rest * 2 >= unit), more(rest > 0), n]
            }
        };
        for (name, n) in [("ROUND", near), ("ROUNDUP", away), ("ROUNDDOWN", toward)] {
            let want: f64 = format!("{sign}{n}E{}", -places).parse().unwrap();
            let got = show(&format!("={name}({x},{places})"));
            assert_eq!(got, format!("{:?}", want + 0.0), "={name}({x},{places})");
        }
    }
}
