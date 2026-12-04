//! Formats numbers, dates and times the way Excel shows them, in `vi-VN` and `en-US`.
//!
//! ```text
//! cargo run -p amba-office --example number_format_vi
//! ```

use amba_office::numfmt::{format, FormatOptions, Locale, Value};

fn main() {
    let vi = FormatOptions {
        locale: Locale::ViVn,
        ..Default::default()
    };
    let en = FormatOptions {
        locale: Locale::EnUs,
        ..Default::default()
    };

    let cases: &[(Value, &str)] = &[
        (Value::Number(1234567.891), "#,##0.00"),
        (Value::Number(-1234.5), "#,##0.00;[Red](#,##0.00)"),
        (Value::Number(0.256), "0.0%"),
        (Value::Number(2500000.0), "#,##0 \"₫\""),
        (Value::Number(46000.0), "dd/mm/yyyy"),
        (Value::Number(46000.75), "dddd, d mmmm yyyy h:mm AM/PM"),
        (Value::Number(1.5), "# ?/?"),
        (Value::Text("Ghi chú"), "@\" (VND)\""),
    ];

    println!("{:<34} {:>32} {:>32}", "format code", "vi-VN", "en-US");
    for (value, code) in cases {
        let v = format(*value, code, &vi);
        let e = format(*value, code, &en);
        let colour = if v.color.is_some() {
            "  (coloured)"
        } else {
            ""
        };
        println!("{code:<34} {:>32} {:>32}{colour}", v.text, e.text);
    }

    // The `vi-VN` grouping and decimal separators are the reverse of `en-US`.
    assert_eq!(
        format(Value::Number(1234.5), "#,##0.00", &vi).text,
        "1.234,50"
    );
    assert_eq!(
        format(Value::Number(1234.5), "#,##0.00", &en).text,
        "1,234.50"
    );
}
