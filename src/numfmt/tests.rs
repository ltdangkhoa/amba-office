//! Table-driven checks: format code × value × locale → text.
//!
//! Expected values are Excel's output (Windows, en-US and vi-VN system locales). Where
//! Excel and LibreOffice differ, the case says which one it follows.

use super::*;

#[derive(Clone, Copy)]
enum In {
    N(f64),
    T(&'static str),
    B(bool),
}
use In::*;

const E: Locale = Locale::EnUs;
const V: Locale = Locale::ViVn;

const ACC: &str = r#"_(* #,##0_);_(* (#,##0);_(* "-"??_);_(@_)"#;
const ACC_VN: &str = r#"_-* #,##0_-;-* #,##0_-;_-* "-"_-;_-@_-"#;
/// Thursday 2026-03-05 09:07:04 (serial 46086 + 32824 s).
const DATE_MENU_SAMPLE: f64 = 46086.0 + 32824.0 / 86400.0;
const KMB: &str = r#"[>=1000000]0.0,,"M";[>=1000]0.0,"K";0"#;

#[rustfmt::skip]
const CASES: &[(&str, In, Locale, &str)] = &[
    // Commas before the decimal point scale as those behind the last digit do.
    ("#,.#,", N(1234567.0), E, "1.2"),
    ("#,.#,", N(-1234567.0), E, "-1.2"),
    ("0,.0", N(1234567.0), E, "1234.6"),
    ("0.#,", N(1234567.0), E, "1234.6"),
    ("#,##0,.0", N(1234567890.0), E, "1,234,567.9"),
    ("#,##0.0", N(1234567.0), E, "1,234,567.0"),
    // `m` behind seconds is minutes; beside `[h]` and `[s]` the plain part has the whole time too.
    (r#"s:m" @ hour "[hh]"#, N(3.14155), E, "50:23 @ hour 75"),
    (r#"s:m" @ hour "[hh]"#, N(0.0), E, "0:0 @ hour 00"),
    (r#"[h]" of "h" hours, "mm:ss"#, N(3.14155), E, "75 of 75 hours, 23:50"),
    (r#"[s]" of "ss"#, N(3.14155), E, "271430 of 271430"),
    (r#"[s]" of "ss"#, N(0.0), E, "0 of 00"),
    ("h:mm:ss", N(3.14155), E, "3:23:50"),
    ("[h]:mm:ss", N(3.14155), E, "75:23:50"),
    ("mm:ss", N(3.14155), E, "23:50"),
    ("ss dd/mm", N(46086.0), E, "00 05/03"),
    // General
    ("General", N(0.0), E, "0"),
    ("General", N(1234.5), E, "1234.5"),
    ("General", N(1234.5), V, "1234,5"),
    ("General", N(-0.5), E, "-0.5"),
    ("General", N(123456789012.0), E, "1.23457E+11"),
    ("General", N(1e-10), E, "1E-10"),
    ("General", N(0.30000000000000004), E, "0.3"),
    ("General", N(0.3333333333333333), E, "0.333333333"),
    ("General", N(12345678901.0), E, "12345678901"),
    ("General", N(100000.0), E, "100000"),
    ("General", T("abc"), E, "abc"),
    ("General", N(1234567.891), V, "1234567,891"),
    ("General", B(true), E, "TRUE"),
    ("[Blue]General", N(5.0), E, "5"),
    (r#""Total "General"#, N(12.5), E, "Total 12.5"),
    ("", N(2.5), E, "2.5"),
    // Integers and decimals
    ("0", N(1234.5), E, "1235"),
    ("0", N(-1234.5), E, "-1235"),
    ("0", N(0.4), E, "0"),
    ("0", N(-0.4), E, "-0"),
    ("0", N(1e20), E, "100000000000000000000"),
    ("0.00", N(3.14259), E, "3.14"),
    ("0.00", N(2.675), E, "2.68"),
    ("0.00", N(-0.001), E, "-0.00"),
    ("0.00", N(1234.5), V, "1234,50"),
    ("0.00", T("12"), E, "12"),
    ("0.000", N(1e-4), E, "0.000"),
    ("0.0", N(0.05), E, "0.1"),
    ("0.0", N(0.04999), E, "0.0"),
    ("#", N(0.4), E, ""),
    ("#", N(12.0), E, "12"),
    ("#.##", N(0.5), E, ".5"),
    ("#.##", N(5.0), E, "5."),
    ("0.0#", N(1.5), E, "1.5"),
    ("0.0#", N(1.567), E, "1.57"),
    ("0.0?", N(1.5), E, "1.5 "),
    ("???.??", N(1.5), E, "  1.5 "),
    // A blank for each separator that has no digit before it.
    ("?,?????????", N(1234567.0), E, "    1,234,567"),
    ("?,?????????", N(-1234567.0), E, "-    1,234,567"),
    ("?,????????", N(1234567.0), E, "  1,234,567"),
    ("?,???", N(5.0), E, "    5"),
    ("?,???", N(1234.0), E, "1,234"),
    ("000", N(7.0), E, "007"),
    ("00000", N(1234.0), E, "01234"),
    ("000-00-0000", N(123456789.0), E, "123-45-6789"),
    ("(###) ###-####", N(8005551234.0), E, "(800) 555-1234"),
    ("0\\.0", N(5.0), E, "0.5"),
    ("0\\.0", N(123.0), E, "12.3"),
    // Thousands separators and scaling
    ("#,##0", N(1234567.0), E, "1,234,567"),
    ("#,##0", N(1234567.0), V, "1.234.567"),
    ("#,##0", N(0.0), E, "0"),
    ("#,##0", N(-1234.4), E, "-1,234"),
    ("#,##0", N(999.5), E, "1,000"),
    ("#,##0", N(1234567890123456789.0), E, "1,234,567,890,123,460,000"),
    ("#,##0", N(-1234.0), V, "-1.234"),
    ("#,##0", N(500.0), V, "500"),
    ("#,##0.00", N(1234567.891), E, "1,234,567.89"),
    ("#,##0.00", N(1234567.891), V, "1.234.567,89"),
    ("#,##0.00", N(0.5), V, "0,50"),
    ("#,##0.00", N(-0.005), V, "-0,01"),
    ("#,###", N(0.0), E, ""),
    ("#,###", N(1234.0), E, "1,234"),
    ("000,000", N(5.0), E, "000,005"),
    ("#,##0,", N(1234567.0), E, "1,235"),
    ("#,##0,,", N(1234567890.0), E, "1,235"),
    (r#"0.0,,"M""#, N(1234567.0), E, "1.2M"),
    (r#"#,##0.0,,"tr""#, N(1234567890.0), V, "1.234,6tr"),
    (r#"#,##0,"K""#, N(999.0), E, "1K"),
    // Percent
    ("0%", N(0.256), E, "26%"),
    ("0%", N(1.0), E, "100%"),
    ("0%", N(0.005), E, "1%"),
    ("0.00%", N(0.12345), E, "12.35%"),
    ("0.0%", N(-0.05), E, "-5.0%"),
    ("0.0%", N(0.0005), E, "0.1%"),
    ("0.00%", N(0.5), V, "50,00%"),
    ("#,##0.0%", N(12.3456), V, "1.234,6%"),
    // Scientific
    ("0.00E+00", N(12345.0), E, "1.23E+04"),
    ("0.00E+00", N(0.00012345), E, "1.23E-04"),
    ("0.00E+00", N(0.0), E, "0.00E+00"),
    ("0.00E+00", N(-12345.0), E, "-1.23E+04"),
    ("0.00E-00", N(12345.0), E, "1.23E04"),
    ("0.00E-00", N(0.012), E, "1.20E-02"),
    ("##0.0E+0", N(12345.0), E, "12.3E+3"),
    ("##0.0E+0", N(1234567.0), E, "1.2E+6"),
    ("##0.0E+0", N(0.00012), E, "120.0E-6"),
    ("0.0E+0", N(999999.0), E, "1.0E+6"),
    ("0.00E+00", N(1234.5), V, "1,23E+03"),
    ("00.00E+00", N(12345.0), E, "12.35E+03"),
    ("0.00E+00", N(1e100), E, "1.00E+100"),
    ("0.00e+00", N(12345.0), E, "1.23e+04"),
    // Fractions
    ("# ?/?", N(1.5), E, "1 1/2"),
    ("# ?/?", N(0.5), E, " 1/2"),
    ("# ?/?", N(5.0), E, "5    "),
    ("# ?/?", N(0.3333), E, " 1/3"),
    ("# ?/?", N(-1.5), E, "-1 1/2"),
    ("# ?/?", N(0.97), E, "1    "),
    // Excel shows "0" for zero here; LibreOffice and this crate keep the blank fraction.
    ("# ?/?", N(0.0), E, "0    "),
    ("# ??/??", N(3.14259), E, "3  1/7 "),
    ("# ??/??", N(2.1414), E, "2 14/99"),
    ("# ??/??", N(1.5), E, "1  1/2 "),
    ("?/?", N(1.5), E, "3/2"),
    ("?/?", N(0.0), E, "0/1"),
    ("# ?/4", N(1.25), E, "1 1/4"),
    ("# ?/4", N(1.1), E, "1    "),
    ("# ??/16", N(2.5), E, "2  8/16"),
    ("0/100", N(0.25), E, "25/100"),
    ("# ???/???", N(0.142857), E, "   1/7  "),
    // Sections
    ("#,##0;(#,##0)", N(1234.0), E, "1,234"),
    ("#,##0;(#,##0)", N(-1234.0), E, "(1,234)"),
    ("#,##0;(#,##0)", N(0.0), E, "0"),
    ("#,##0;(#,##0)", N(-1234.0), V, "(1.234)"),
    ("#,##0;(#,##0);\"-\"", N(0.0), V, "-"),
    ("#,##0_);(#,##0)", N(1234.0), E, "1,234 "),
    ("#,##0_);(#,##0)", N(-1234.0), E, "(1,234)"),
    ("#,##0_);(#,##0)", N(1234.5), V, "1.235 "),
    ("#,##0_);[Red](#,##0)", N(-5.0), E, "(5)"),
    ("#,##0.00_);(#,##0.00)", N(0.0), V, "0,00 "),
    ("#,##0.00_);(#,##0.00)", N(-0.004), E, "(0.00)"),
    ("#,##0;-#,##0", N(-1234.0), V, "-1.234"),
    ("#,##0;[Red]-#,##0", N(-1234.0), V, "-1.234"),
    ("0;-0;\"zero\"", N(0.0), E, "zero"),
    ("0;-0;;@", N(0.0), E, ""),
    ("0;-0;;@", T("x"), E, "x"),
    ("0.00;;", N(-5.0), E, ""),
    (";;;", N(5.0), E, ""),
    (";;;", T("abc"), E, ""),
    ("0;0", N(-5.0), E, "5"),
    ("\"+\"0;\"-\"0;0", N(5.0), E, "+5"),
    ("\"+\"0;\"-\"0;0", N(-5.0), E, "-5"),
    ("\"+\"0;\"-\"0;0", N(0.0), E, "0"),
    ("0.00;-0.00;0;\"Text: \"@", T("hi"), E, "Text: hi"),
    ("0.00;-0.00;0;\"Text: \"@", N(-1.5), E, "-1.50"),
    ("@", T("abc"), E, "abc"),
    ("@", N(1234.5), E, "1234.5"),
    ("\"Qty: \"@", T("5"), E, "Qty: 5"),
    ("0", T("abc"), E, "abc"),
    ("[Red]0", T("abc"), E, "abc"),
    ("0", B(false), V, "FALSE"),
    // Conditions
    (KMB, N(2500000.0), E, "2.5M"),
    (KMB, N(2500.0), E, "2.5K"),
    (KMB, N(250.0), E, "250"),
    (KMB, N(-2500.0), E, "-2500"),
    (KMB, N(2500000.0), V, "2,5M"),
    ("[<1]0.00;0", N(0.5), E, "0.50"),
    ("[<1]0.00;0", N(5.0), E, "5"),
    ("[=1]\"one\";\"other\"", N(1.0), E, "one"),
    ("[=1]\"one\";\"other\"", N(2.0), E, "other"),
    ("[Red][<=100]0;[Blue][>100]0", N(150.0), E, "150"),
    ("[Red][<=100]0;[Blue][>100]0", N(50.0), E, "50"),
    ("[<0]\"neg \"0;0", N(-5.0), E, "neg 5"),
    // Literals and currency
    ("\\$#,##0", N(1234.0), E, "$1,234"),
    ("$#,##0.00", N(1234.5), E, "$1,234.50"),
    ("$#,##0.00", N(-1234.5), E, "-$1,234.50"),
    (r#"#,##0 "đ""#, N(1500000.0), V, "1.500.000 đ"),
    (r#"#,##0\ "₫""#, N(1500000.0), V, "1.500.000 ₫"),
    (r#"#,##0.00 "₫""#, N(-1234.5), V, "-1.234,50 ₫"),
    ("[$₫-42A]#,##0", N(1500000.0), V, "₫1.500.000"),
    ("#,##0 [$₫-42A]", N(1500000.0), V, "1.500.000 ₫"),
    ("#,##0 [$VND]", N(1000.0), E, "1,000 VND"),
    ("[$$-409]#,##0.00", N(1000.0), E, "$1,000.00"),
    ("0\" kg\"", N(5.0), E, "5 kg"),
    ("0 \"pcs\"", N(5.0), E, "5 pcs"),
    ("#,##0 VND", N(1000.0), E, "1,000 VND"),
    ("0 \"%\"", N(5.0), E, "5 %"),
    // Accounting
    (ACC, N(1234.0), E, " 1,234 "),
    (ACC, N(-1234.0), E, " (1,234)"),
    (ACC, N(0.0), E, " -   "),
    (ACC, T("abc"), E, " abc "),
    (ACC, N(1234567.0), V, " 1.234.567 "),
    (ACC_VN, N(1234567.0), V, " 1.234.567 "),
    (ACC_VN, N(-1234567.0), V, "-1.234.567 "),
    (ACC_VN, N(0.0), V, " - "),
    (ACC_VN, T("Tổng"), V, " Tổng "),
    // Dates (46000 = Tuesday 2025-12-09, 45292 = Monday 2024-01-01)
    ("dd/mm/yyyy", N(45292.0), V, "01/01/2024"),
    ("dd/mm/yyyy", N(45292.75), V, "01/01/2024"),
    ("dd/mm/yyyy", N(46000.0), E, "09/12/2025"),
    ("dd/mm/yyyy", T("abc"), V, "abc"),
    ("dd/mm/yyyy", N(-1.0), E, "########"),
    ("dd/mm/yyyy", N(3_000_000.0), E, "########"),
    ("d/m/yyyy", N(46000.9), V, "9/12/2025"),
    ("m/d/yyyy", N(46000.0), E, "12/9/2025"),
    ("m/d/yyyy", N(60.0), E, "2/29/1900"),
    ("m/d/yyyy", N(0.0), E, "1/0/1900"),
    ("m/d/yyyy", N(1.0), E, "1/1/1900"),
    ("m/d/yyyy", N(61.0), E, "3/1/1900"),
    ("d-mmm-yy", N(46000.0), E, "9-Dec-25"),
    ("mmm-yy", N(46000.0), E, "Dec-25"),
    ("dd mmm", N(45292.0), E, "01 Jan"),
    ("dddd, mmmm d, yyyy", N(46000.0), E, "Tuesday, December 9, 2025"),
    ("ddd", N(46000.0), E, "Tue"),
    ("dddd", N(0.0), E, "Saturday"),
    ("dddd", N(61.0), E, "Thursday"),
    ("mmmmm", N(46000.0), E, "D"),
    ("yy", N(46000.0), E, "25"),
    ("yyyy-mm-dd hh:mm", N(45292.75), E, "2024-01-01 18:00"),
    ("d/m/yy h:mm", N(46000.5), E, "9/12/25 12:00"),
    ("dd/mm/yyyy hh:mm", N(45292.999999), E, "02/01/2024 00:00"),
    ("yyyy\"年\"m\"月\"d\"日\"", N(46000.0), E, "2025年12月9日"),
    // Vietnamese names
    ("[$-42A]dd mmmm yyyy", N(46000.0), E, "09 Tháng Mười Hai 2025"),
    ("[$-42A]dd mmmm yyyy", N(45292.0), V, "01 Tháng Giêng 2024"),
    ("[$-42A]dddd", N(46000.0), E, "Thứ Ba"),
    ("[$-42A]ddd dd/mm", N(45292.0), E, "T2 01/01"),
    ("[$-42A]dddd", N(46001.0 + 4.0), E, "Chủ Nhật"),
    ("dddd", N(45292.0), V, "Thứ Hai"),
    ("mmm yyyy", N(46000.0), V, "Thg12 2025"),
    ("[$-409]mmmm", N(46000.0), V, "December"),
    ("[$-1010409]d mmmm yyyy", N(46000.0), V, "9 December 2025"),
    ("\"Ngày \"dd\" tháng \"mm\" năm \"yyyy", N(46000.0), V, "Ngày 09 tháng 12 năm 2025"),
    // The grid's date menu (X33, `formatAdapter.ts` DATE_CODES): Thursday 2026-03-05 09:07:04.
    ("dd/mm/yyyy", N(DATE_MENU_SAMPLE), E, "05/03/2026"),
    ("dd/mm/yyyy", N(DATE_MENU_SAMPLE), V, "05/03/2026"),
    ("d/m/yyyy", N(DATE_MENU_SAMPLE), E, "5/3/2026"),
    ("d/m/yyyy", N(DATE_MENU_SAMPLE), V, "5/3/2026"),
    ("dd-mm-yyyy", N(DATE_MENU_SAMPLE), E, "05-03-2026"),
    ("dd-mm-yyyy", N(DATE_MENU_SAMPLE), V, "05-03-2026"),
    ("yyyy-mm-dd", N(DATE_MENU_SAMPLE), E, "2026-03-05"),
    ("yyyy-mm-dd", N(DATE_MENU_SAMPLE), V, "2026-03-05"),
    ("dd/mm/yy", N(DATE_MENU_SAMPLE), E, "05/03/26"),
    ("dd/mm/yy", N(DATE_MENU_SAMPLE), V, "05/03/26"),
    ("d mmm yyyy", N(DATE_MENU_SAMPLE), E, "5 Mar 2026"),
    ("d mmm yyyy", N(DATE_MENU_SAMPLE), V, "5 Thg3 2026"),
    ("dddd, d mmmm yyyy", N(DATE_MENU_SAMPLE), E, "Thursday, 5 March 2026"),
    ("dddd, d mmmm yyyy", N(DATE_MENU_SAMPLE), V, "Thứ Năm, 5 Tháng Ba 2026"),
    ("[$-42A]dddd, d \"tháng\" m \"năm\" yyyy", N(DATE_MENU_SAMPLE), E, "Thứ Năm, 5 tháng 3 năm 2026"),
    ("[$-42A]dddd, d \"tháng\" m \"năm\" yyyy", N(DATE_MENU_SAMPLE), V, "Thứ Năm, 5 tháng 3 năm 2026"),
    ("mm/yyyy", N(DATE_MENU_SAMPLE), E, "03/2026"),
    ("mm/yyyy", N(DATE_MENU_SAMPLE), V, "03/2026"),
    ("hh:mm", N(DATE_MENU_SAMPLE), E, "09:07"),
    ("hh:mm", N(DATE_MENU_SAMPLE), V, "09:07"),
    ("hh:mm:ss", N(DATE_MENU_SAMPLE), E, "09:07:04"),
    ("hh:mm:ss", N(DATE_MENU_SAMPLE), V, "09:07:04"),
    ("dd/mm/yyyy hh:mm", N(DATE_MENU_SAMPLE), E, "05/03/2026 09:07"),
    ("dd/mm/yyyy hh:mm", N(DATE_MENU_SAMPLE), V, "05/03/2026 09:07"),
    // System long date / time
    ("[$-F800]dddd, mmmm dd, yyyy", N(46000.0), E, "Tuesday, December 9, 2025"),
    ("[$-F800]dddd, mmmm dd, yyyy", N(46000.0), V, "Thứ Ba, 09 Tháng Mười Hai 2025"),
    ("[$-x-sysdate]dddd, mmmm dd, yyyy", N(46000.0), E, "Tuesday, December 9, 2025"),
    ("[$-F400]h:mm:ss AM/PM", N(0.75), E, "6:00:00 PM"),
    ("[$-F400]h:mm:ss AM/PM", N(0.75), V, "18:00:00"),
    // Times
    ("h:mm", N(45292.5), E, "12:00"),
    ("h:mm AM/PM", N(45292.5), E, "12:00 PM"),
    ("h:mm AM/PM", N(0.25), E, "6:00 AM"),
    ("h:mm AM/PM", N(0.0), E, "12:00 AM"),
    ("hh:mm:ss", N(0.5 + 1.0 / 86400.0), E, "12:00:01"),
    ("h:mm:ss AM/PM", N(0.75), V, "6:00:00 CH"),
    ("h:mm:ss AM/PM", N(0.25), V, "6:00:00 SA"),
    ("h:mm A/P", N(0.75), E, "6:00 P"),
    ("h:mm a/p", N(0.25), E, "6:00 a"),
    ("[h]:mm:ss", N(1.5), E, "36:00:00"),
    ("[h]:mm", N(2.75), E, "66:00"),
    ("[mm]:ss", N(0.0625), E, "90:00"),
    ("[ss]", N(0.001), E, "86"),
    ("mm:ss", N(0.0625), E, "30:00"),
    ("mm:ss.0", N(0.000012), E, "00:01.0"),
    ("mm:ss.0", N(0.000012), V, "00:01,0"),
    ("hh:mm:ss.000", N(0.5000123), E, "12:00:01.063"),
    ("mmss.0", N(0.000012), E, "0001.0"),
    ("h \"giờ\" mm \"phút\"", N(0.5104166666666666), V, "12 giờ 15 phút"),
    ("h:mm", N(-0.5), E, "########"),
    // Built-in VN accounting codes resolved from ids (see `builtins` below for ids)
    (r#"_(* #,##0.00_);_(* \(#,##0.00\);_(* "-"??_);_(@_)"#, N(1234.5), E, " 1,234.50 "),
    (r#"_(* #,##0.00_);_(* \(#,##0.00\);_(* "-"??_);_(@_)"#, N(-1234.5), E, " (1,234.50)"),
    (r#"_(* #,##0.00_);_(* \(#,##0.00\);_(* "-"??_);_(@_)"#, N(0.0), E, " -   "),
    (r#"_("$"* #,##0.00_);_("$"* \(#,##0.00\);_("$"* "-"??_);_(@_)"#, N(1234.5), E, " $1,234.50 "),
];

fn run(code: &str, v: In, loc: Locale) -> Formatted {
    let opts = FormatOptions {
        locale: loc,
        ..Default::default()
    };
    let value = match v {
        N(n) => Value::Number(n),
        T(t) => Value::Text(t),
        B(b) => Value::Bool(b),
    };
    format(value, code, &opts)
}

#[test]
fn format_table() {
    let mut failures = Vec::new();
    for (code, v, loc, want) in CASES {
        let got = run(code, *v, *loc).text;
        if got != *want {
            let shown = match v {
                N(n) => n.to_string(),
                T(t) => format!("{t:?}"),
                B(b) => b.to_string(),
            };
            failures.push(format!(
                "{code:?} × {shown} ({}) → {got:?}, want {want:?}",
                loc.tag()
            ));
        }
    }
    assert!(CASES.len() >= 150, "{} cases", CASES.len());
    assert!(
        failures.is_empty(),
        "{} of {} cases failed:\n{}",
        failures.len(),
        CASES.len(),
        failures.join("\n")
    );
}

#[test]
fn colours_and_alignment() {
    let red = Some(Rgba::rgb(255, 0, 0));
    assert_eq!(run("#,##0_);[Red](#,##0)", N(-5.0), E).color, red);
    assert_eq!(run("#,##0_);[Red](#,##0)", N(5.0), E).color, None);
    assert_eq!(
        run("[Red][<=100]0;[Blue][>100]0", N(150.0), E).color,
        Some(Rgba::rgb(0, 0, 255))
    );
    assert_eq!(
        run("[Color10]0", N(1.0), E).color,
        Some(Rgba::rgb(0, 128, 0))
    );
    assert_eq!(run("[Red]0", T("x"), E).color, None);
    assert_eq!(run("0;0;0;[Red]@", T("x"), E).color, red);
    assert_eq!(run("0", N(1.0), E).align, AlignHint::Right);
    assert_eq!(run("0", T("a"), E).align, AlignHint::Left);
    assert_eq!(run("0", B(true), E).align, AlignHint::Center);
    assert_eq!(
        format(Value::Error("#DIV/0!"), "0", &FormatOptions::default()).text,
        "#DIV/0!"
    );
    assert_eq!(
        format(Value::Empty, "0", &FormatOptions::default()).text,
        ""
    );
}

#[test]
fn fill_position() {
    let f = run(ACC, N(1234.0), E);
    assert_eq!(f.fill, Some(Fill { at: 1, ch: ' ' }));
    let f = run(r#"_("$"* #,##0.00_)"#, N(1.0), E);
    assert_eq!(
        (f.text.as_str(), f.fill),
        (" $1.00 ", Some(Fill { at: 2, ch: ' ' }))
    );
    let f = run("**0", N(5.0), E);
    assert_eq!(
        (f.text.as_str(), f.fill),
        ("5", Some(Fill { at: 0, ch: '*' }))
    );
}

/// `(char index, width char)` of each pad.
fn pads(f: &Formatted) -> Vec<(usize, char)> {
    f.pads.iter().map(|p| (p.at, p.ch)).collect()
}

#[test]
fn pads_of_accounting_sections() {
    const A: &str = r#"_(* #,##0_);_(* \(#,##0\);_(* "-"??_);_(@_)"#;
    let f = run(A, N(100197.6), E);
    assert_eq!(f.text, " 100,198 ");
    assert_eq!(pads(&f), [(0, '('), (8, ')')]);
    let f = run(A, N(-1234.0), E);
    assert_eq!(f.text, " (1,234)");
    assert_eq!(pads(&f), [(0, '(')]);
    // The zero section: `"-"??_)` is a dash, two digit-wide blanks and a `)`-wide blank.
    let f = run(A, N(0.0), E);
    assert_eq!(f.text, " -   ");
    assert_eq!(pads(&f), [(0, '('), (2, '0'), (3, '0'), (4, ')')]);
    let f = run(A, T("abc"), E);
    assert_eq!(
        (f.text.as_str(), pads(&f)),
        (" abc ", vec![(0, '('), (4, ')')])
    );
    // Blank `?` decimals and a `_x` with a non-ASCII width char; no pads without either.
    let f = run("0.0??", N(1.5), E);
    assert_eq!(
        (f.text.as_str(), pads(&f)),
        ("1.5  ", vec![(3, '0'), (4, '0')])
    );
    let f = run("\"đ\"0_€", N(7.0), E);
    assert_eq!((f.text.as_str(), pads(&f)), ("đ7 ", vec![(2, '€')]));
    assert!(run("#,##0.00", N(1.5), E).pads.is_empty());
    assert!(run("General", N(1.5), E).pads.is_empty());
    // Serialised only when present.
    let json = serde_json::to_string(&run("0", N(1.0), E)).unwrap();
    assert!(!json.contains("pads"), "{json}");
    let back: Formatted = serde_json::from_str(&serde_json::to_string(&f).unwrap()).unwrap();
    assert_eq!(back, f);
}

#[test]
fn date1904() {
    let o = FormatOptions {
        date1904: true,
        locale: E,
    };
    assert_eq!(
        format(Value::Number(0.0), "m/d/yyyy dddd", &o).text,
        "1/1/1904 Friday"
    );
    assert_eq!(
        format(Value::Number(1461.0), "m/d/yyyy", &o).text,
        "1/1/1908"
    );
}

#[test]
fn builtins() {
    assert_eq!(builtin_code(14, E), Some("m/d/yyyy"));
    assert_eq!(builtin_code(14, V), Some("dd/mm/yyyy"));
    assert_eq!(builtin_code(22, V), Some("dd/mm/yyyy h:mm"));
    assert_eq!(builtin_code(31, V), Some("dd/mm/yyyy"));
    assert_eq!(builtin_code(164, E), None);
    let vi = FormatOptions {
        locale: V,
        ..Default::default()
    };
    let f = |id: u32, v: f64| format(Value::Number(v), builtin_code(id, V).unwrap(), &vi).text;
    assert_eq!(f(14, 46000.0), "09/12/2025");
    assert_eq!(f(3, 1234567.0), "1.234.567");
    assert_eq!(f(4, 1234.5), "1.234,50");
    assert_eq!(f(5, -1234.0), "-1.234 ₫");
    assert_eq!(f(10, 0.1234), "12,34%");
    assert_eq!(f(42, 1234567.0), " 1.234.567 ₫ ");
    assert_eq!(f(42, -5.0), "-5 ₫ ");
    assert_eq!(f(42, 0.0), " - ₫ ");
    assert_eq!(f(44, 1234.5), " 1.234,50 ₫ ");
    assert_eq!(f(46, 1.5), "36:00:00");
    assert_eq!(f(48, 12345.0), "12,3E+3");
    let en = FormatOptions::default();
    let g = |id: u32, v: f64| format(Value::Number(v), builtin_code(id, E).unwrap(), &en).text;
    assert_eq!(g(5, -1234.0), "($1,234)");
    assert_eq!(g(13, 0.75), "  3/4 ");
    assert_eq!(g(15, 46000.0), "9-Dec-25");
    assert_eq!(g(37, -1234.0), "(1,234)");
    assert_eq!(g(41, 0.0), " - ");
    assert_eq!(g(47, 0.000012), "0001.0");
    assert!(NumFormat::parse(builtin_code(22, E).unwrap()).is_date_time());
    assert!(!NumFormat::parse("#,##0").is_date_time());
}

/// Every month and day name through the formatter, for both locales. vi-VN as
/// Windows and Excel show it (checked against `x2t` at LCID 1066): January is
/// "Tháng Giêng".
#[test]
fn month_and_day_name_tables() {
    let vi_long = [
        "Tháng Giêng",
        "Tháng Hai",
        "Tháng Ba",
        "Tháng Tư",
        "Tháng Năm",
        "Tháng Sáu",
        "Tháng Bảy",
        "Tháng Tám",
        "Tháng Chín",
        "Tháng Mười",
        "Tháng Mười Một",
        "Tháng Mười Hai",
    ];
    let en_long = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    // The 1st of each month of 2024 (2024-01-01 is serial 45292).
    let firsts = [
        45292.0, 45323.0, 45352.0, 45383.0, 45413.0, 45444.0, 45474.0, 45505.0, 45536.0, 45566.0,
        45597.0, 45627.0,
    ];
    for (m, serial) in firsts.into_iter().enumerate() {
        assert_eq!(run("[$-42A]mmmm", N(serial), E).text, vi_long[m]);
        assert_eq!(run("mmmm", N(serial), V).text, vi_long[m]);
        assert_eq!(
            run("[$-42A]mmm", N(serial), E).text,
            format!("Thg{}", m + 1)
        );
        assert_eq!(run("[$-42A]mmmmm", N(serial), E).text, "T");
        assert_eq!(run("mmmm", N(serial), E).text, en_long[m]);
        assert_eq!(run("mmm", N(serial), E).text, en_long[m][..3]);
        assert_eq!(run("mmmmm", N(serial), E).text, en_long[m][..1]);
    }
    // 2024-01-07 (serial 45298) is a Sunday.
    let vi_days = [
        "Chủ Nhật",
        "Thứ Hai",
        "Thứ Ba",
        "Thứ Tư",
        "Thứ Năm",
        "Thứ Sáu",
        "Thứ Bảy",
    ];
    let vi_short = ["CN", "T2", "T3", "T4", "T5", "T6", "T7"];
    let en_days = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    for d in 0..7 {
        let serial = N(45298.0 + d as f64);
        assert_eq!(run("[$-42A]dddd", serial, E).text, vi_days[d]);
        assert_eq!(run("[$-42A]ddd", serial, E).text, vi_short[d]);
        assert_eq!(run("dddd", serial, E).text, en_days[d]);
        assert_eq!(run("ddd", serial, E).text, en_days[d][..3]);
    }
}
