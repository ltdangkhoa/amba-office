//! The workbooks with pivot tables: those `amba-office` tests with.

use std::path::Path;

use amba_office::xlsx::pivot::fixture::{monthly_book, ranked_book, sales_book, source_book};

/// Writes the fixture of `kind`; `None` when it is not one of these:
///
/// - `pivot-xlsx`: `Data!A1:D6` and on `Pivot` a pivot at A3:G11, Region › Product by Quarter, Sum
///   and Count of Amount;
/// - `pivot-calc-xlsx`: the same with a calculated field, which a refresh refuses;
/// - `pivot-dated-xlsx`: dates grouped by Years › Months at A3:B11;
/// - `pivot-ranked-xlsx`: products sorted by Sum of Amount, largest first, at A3:B7;
/// - `pivot-source-xlsx`: `Data!A1:D9` and no pivot yet.
pub fn write(kind: &str, path: &Path) -> Option<Result<(), String>> {
    let book = match kind {
        "pivot-xlsx" => sales_book(false),
        "pivot-calc-xlsx" => sales_book(true),
        "pivot-dated-xlsx" => monthly_book(),
        "pivot-ranked-xlsx" => ranked_book(),
        "pivot-source-xlsx" => source_book(),
        _ => return None,
    };
    Some(std::fs::write(path, book).map_err(|e| e.to_string()))
}
