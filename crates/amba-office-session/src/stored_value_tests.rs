//! A number in a cell keeps its value: what the editor shows for it, typed back, and what a copy of
//! it pastes are the same number, in every language the grid can have.

use rust_xlsxwriter::{Format, Workbook};
use serde_json::json;

use super::*;
use crate::plan_paste::{plan_paste, Paste, PasteCell};

const LOCALES: [Locale; 2] = [Locale::EnUs, Locale::ViVn];
const CODES: [&str; 6] = [
    "General",
    "#,##0.00",
    "0.000%",
    "dd/mm/yyyy",
    "dd/mm/yyyy hh:mm:ss",
    "h:mm:ss",
];
const PERCENT: u32 = 2;

/// One cell of each of `CODES`, in column A.
fn book() -> ViewWorkbook {
    let mut book = Workbook::new();
    let s = book.add_worksheet().set_name("Data").unwrap();
    for (row, code) in CODES.iter().enumerate() {
        let f = Format::new().set_num_format(*code);
        s.write_number_with_format(row as u32, 0, 1.0, &f).unwrap();
    }
    ViewWorkbook::from_bytes(book.save_to_buffer().unwrap()).unwrap()
}

/// Always the same numbers, spread over all of `u64`.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// Numbers with up to 15 digits, of any size, and of every length of decimals.
fn decimals() -> Vec<f64> {
    let mut dice = Dice(1);
    let mut out = vec![0.0, 12.345, -999.125, 0.125, 1234.567, 999.999, 1.0, 100.0];
    for i in 0..6_000u64 {
        let digits = dice.next() % 10u64.pow(1 + (i % 15) as u32);
        let sign = if i % 2 == 0 { "" } else { "-" };
        let places = dice.next() % 18;
        out.push(format!("{sign}{digits}e-{places}").parse().unwrap());
        out.push(format!("{sign}{digits}e{places}").parse().unwrap());
    }
    out.retain(|n: &f64| *n != 0.0 || n.is_sign_positive());
    out
}

/// Any number a cell can have, by its bits.
fn any() -> Vec<f64> {
    let mut dice = Dice(2);
    let all = (0..4_000).map(|_| f64::from_bits(dice.next()));
    all.filter(|n| n.is_finite()).collect()
}

fn typed_back(table: &StyleTable, xf: u32, n: f64) -> (String, Option<f64>) {
    let text = input_of(&CellValue::Number(n), None, table, xf);
    let class = table.num_format(xf).input_class();
    let back = cell_spec("A1", &text, &table.format_options(), class).0["value"].as_f64();
    (text, back)
}

fn assert_kept(numbers: &[f64], rows: &[u32]) {
    let wb = book();
    let s = wb.sheet("Data").unwrap();
    for locale in LOCALES {
        let table = wb.style_table(locale).unwrap();
        let mut wrong = Vec::new();
        for &row in rows {
            let xf = s.cell(row, 0).unwrap().style;
            for &n in numbers {
                let (text, back) = typed_back(&table, xf, n);
                if back != Some(n) {
                    wrong.push(format!(
                        "{} {}: {n} is edited as {text} and read as {back:?}",
                        locale.tag(),
                        CODES[row as usize]
                    ));
                }
            }
        }
        let first = &wrong[..wrong.len().min(12)];
        assert!(
            wrong.is_empty(),
            "{} wrong:\n{}",
            wrong.len(),
            first.join("\n")
        );
    }
}

#[test]
fn a_number_typed_back_is_the_same_number() {
    assert_kept(&decimals(), &[0, 1, PERCENT]);
    // A percentage is shown with 15 digits at most; every other number with all it has.
    assert_kept(&any(), &[0, 1]);
}

#[test]
fn each_number_of_three_digits_and_three_decimals_is_kept() {
    let all: Vec<f64> = (1..=999_999)
        .map(|n| format!("{n}e-3").parse().unwrap())
        .collect();
    let some: Vec<f64> = all.iter().step_by(17).map(|n| -n).collect();
    assert_kept(&all, &[0]);
    assert_kept(&some, &[0, 1]);
    let parts: Vec<f64> = (1..=999_999)
        .step_by(7)
        .map(|n| format!("{n}e-5").parse().unwrap())
        .collect();
    assert_kept(&parts, &[PERCENT]);
}

#[test]
fn dates_and_times_are_kept_and_so_are_numbers_that_are_none() {
    let mut dice = Dice(3);
    let secs = |n: u64| (n % 86_400) as f64 / 86_400.0;
    let days: Vec<f64> = (0..3_000)
        .map(|_| (1 + dice.next() % 2_958_465) as f64)
        .collect();
    let whole: Vec<f64> = days.iter().map(|d| d + secs(dice.next())).collect();
    assert_kept(&days, &[3, 4, 5]);
    assert_kept(&whole, &[3, 4]);
    let times: Vec<f64> = (1..86_400).step_by(37).map(secs).collect();
    assert_kept(&times, &[3, 4, 5]);
    // No date can show these: the editor has the number.
    assert_kept(&[-1.234, -12.345, 0.0], &[3, 4]);
}

/// The value written for each of `numbers`, copied from a cell with `code` and pasted into row
/// `to`, whose cells have the formats of `CODES`.
fn pasted(wb: &ViewWorkbook, locale: Locale, text: &str, n: f64, to: u32, values: bool) -> f64 {
    // As a page sends it.
    let cell = json!({ "row": to, "col": 0, "value": text, "raw": n, "styleFrom": "Data!A1" });
    let cells: Vec<PasteCell> = vec![serde_json::from_value(cell).unwrap()];
    let paste = Paste::new("Data", &cells, locale).with_values_only(values);
    let plan = plan_paste(wb, &paste).unwrap();
    let written = plan.ops.iter().find_map(|op| match op {
        amba_office::xlsx::ops::Op::SetCells { cells, .. } => cells[0].value.clone(),
        _ => None,
    });
    written.and_then(|v| v.as_f64()).unwrap_or(f64::NAN)
}

#[test]
fn a_copied_number_is_pasted_bit_for_bit() {
    let wb = book();
    let s = wb.sheet("Data").unwrap();
    let mut numbers = vec![
        12.345,
        -999.125,
        0.12345,
        0.5,
        46_000.000_002_893_52,
        1.0 / 3.0,
    ];
    numbers.extend(decimals().into_iter().step_by(40));
    numbers.extend(any().into_iter().step_by(40));
    for locale in LOCALES {
        let table = wb.style_table(locale).unwrap();
        for row in 0..CODES.len() as u32 {
            let xf = s.cell(row, 0).unwrap().style;
            for &n in &numbers {
                let shown = input_of(&CellValue::Number(n), None, &table, xf);
                // The grid's own text, and the plain one of a formula's result or of other apps.
                for text in [shown, format!("{n}")] {
                    for values in [false, true] {
                        let got = pasted(&wb, locale, &text, n, row, values);
                        let what = (locale.tag(), CODES[row as usize], &text, values);
                        assert_eq!(got.to_bits(), n.to_bits(), "{what:?}: {got}");
                    }
                }
            }
        }
    }
}

/// In a text cell the digits are the text: nothing is added to them.
#[test]
fn a_number_in_a_text_cell_is_edited_as_its_digits() {
    let mut book = Workbook::new();
    let text = Format::new().set_num_format("@");
    let s = book.add_worksheet().set_name("Data").unwrap();
    s.write_number_with_format(0, 0, 12.345, &text).unwrap();
    let wb = ViewWorkbook::from_bytes(book.save_to_buffer().unwrap()).unwrap();
    let xf = wb.sheet("Data").unwrap().cell(0, 0).unwrap().style;
    for locale in LOCALES {
        let table = wb.style_table(locale).unwrap();
        let shown = input_of(&CellValue::Number(12.345), None, &table, xf);
        assert_eq!(shown, "12.345");
        let class = table.num_format(xf).input_class();
        let (spec, format) = cell_spec("A1", &shown, &table.format_options(), class);
        assert_eq!((&spec["value"], format), (&json!("12.345"), None));
        assert_eq!(
            input_of(&CellValue::Text("12.345"), None, &table, xf),
            "12.345"
        );
    }
}

/// `#N/A` in a cell is an error, which a formula asks for; the same text is another thing.
#[test]
fn an_error_value_is_pasted_as_one_and_its_text_as_a_text() {
    let wb = book();
    for locale in LOCALES {
        let table = wb.style_table(locale).unwrap();
        let opts = table.format_options();
        for error in ["#N/A", "#DIV/0!", "#REF!"] {
            let shown = input_of(&CellValue::Error(error), None, &table, 0);
            assert_eq!(shown, error);
            let (spec, _) = cell_spec("A1", &shown, &opts, InputClass::General);
            assert_eq!(spec, json!({ "ref": "A1", "value": error, "error": true }));
            let text = input_of(&CellValue::Text(error), None, &table, 0);
            let (spec, _) = cell_spec("A1", &text, &opts, InputClass::General);
            assert_eq!(spec, json!({ "ref": "A1", "value": error }));
        }
        // Typed in a text cell it is a text, and what is no error value always is.
        let (spec, _) = cell_spec("A1", "#N/A", &opts, InputClass::Text);
        assert_eq!(spec, json!({ "ref": "A1", "value": "#N/A" }));
        let (spec, _) = cell_spec("A1", "#1", &opts, InputClass::General);
        assert_eq!(spec, json!({ "ref": "A1", "value": "#1" }));
    }
}
