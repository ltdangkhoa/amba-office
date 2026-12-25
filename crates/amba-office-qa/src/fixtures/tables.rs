//! The workbooks of the scenarios about tables.

use std::path::Path;

use rust_xlsxwriter::{Color, Format, Formula, Table, TableColumn, TableFunction, Workbook, XlsxError};

use super::sheets::patch_zip;

/// `x-parity-tables`: ⌘A through tables, calculated columns, the default size.
/// - `Tables`: `Sales` on B2:D6 (header row 2), values in E2:E10 touching it; `Totals` on H2:I8
///   with a totals row (row 8); a plain block K2:L5 outside any table;
/// - `Calc`: `CalcTbl` on A1:C4 (Qty, Unit price, Amount = `[@Qty]*[@[Unit price]]`).
pub fn parity9_xlsx(path: &Path) -> Result<(), XlsxError> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Tables")?;
    for r in 2..6u32 {
        s.write_string(r, 1, format!("Mục {r}").as_str())?;
        s.write_number(r, 2, f64::from(r))?;
        s.write_number(r, 3, f64::from(r) * 2.0)?;
    }
    let sales = ["Tên", "Số", "Tiền"].map(|h| TableColumn::new().set_header(h));
    s.add_table(1, 1, 5, 3, &Table::new().set_name("Sales").set_columns(&sales))?;
    for r in 1..10u32 {
        s.write_number(r, 4, f64::from(r) * 100.0)?;
    }
    for r in 2..7u32 {
        s.write_string(r, 7, format!("Dòng {r}").as_str())?;
        s.write_number(r, 8, f64::from(r))?;
    }
    let totals = [
        TableColumn::new().set_header("Nhãn").set_total_label("Tổng"),
        TableColumn::new().set_header("Giá trị").set_total_function(TableFunction::Sum),
    ];
    s.add_table(1, 7, 7, 8, &Table::new().set_name("Totals").set_columns(&totals).set_total_row(true))?;
    for r in 1..5u32 {
        s.write_number(r, 10, f64::from(r))?;
        s.write_number(r, 11, f64::from(r) * 3.0)?;
    }
    let c = wb.add_worksheet().set_name("Calc")?;
    for r in 1..=3u32 {
        c.write_number(r, 0, f64::from(r))?;
        c.write_number(r, 1, 10.0)?;
    }
    let calc = [
        TableColumn::new().set_header("Qty"),
        TableColumn::new().set_header("Unit price"),
        TableColumn::new().set_header("Amount").set_formula(Formula::new("[@Qty]*[@[Unit price]]")),
    ];
    c.add_table(0, 0, 3, 2, &Table::new().set_name("CalcTbl").set_columns(&calc))?;
    wb.save(path)
}

/// `x-parity-grow`: tables that grow as a person types.
/// - `Tables`: `Sales` on B2:D6 (Mục, Số, Tiền = `[@Số]*2`; yellow fills, Số `0.00`), nothing
///   below it nor in E; `Totals` on H2:I8 with a totals row (row 8, SUM of Giá trị); `Khac` on
///   K2:L5 with M empty (a typed value names its new column `Column1`);
/// - `Loc`: `Loc` on A1:B6 (Nhóm, Số) with its filter on and Nhóm filtered to `A` (rows 3, 5
///   hidden), so the layout carries `autoFilter` and `filteredCols: [0]`.
pub fn parity10_xlsx(path: &Path) -> Result<(), String> {
    let e = |e: XlsxError| e.to_string();
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Tables").map_err(e)?;
    let fill = Format::new().set_background_color(Color::RGB(0xFFF2CC));
    let num = fill.clone().set_num_format("0.00");
    for r in 2..6u32 {
        s.write_string_with_format(r, 1, format!("Mục {}", r - 1).as_str(), &fill).map_err(e)?;
        s.write_number_with_format(r, 2, f64::from(r - 1), &num).map_err(e)?;
        s.write_blank(r, 3, &num).map_err(e)?;
    }
    let sales = [
        TableColumn::new().set_header("Mục"),
        TableColumn::new().set_header("Số"),
        TableColumn::new().set_header("Tiền").set_formula(Formula::new("[@Số]*2")).set_format(num.clone()),
    ];
    s.add_table(1, 1, 5, 3, &Table::new().set_name("Sales").set_columns(&sales)).map_err(e)?;
    for r in 2..7u32 {
        s.write_string(r, 7, format!("Dòng {r}").as_str()).map_err(e)?;
        s.write_number(r, 8, f64::from(r)).map_err(e)?;
    }
    let totals = [
        TableColumn::new().set_header("Nhãn").set_total_label("Tổng"),
        TableColumn::new().set_header("Giá trị").set_total_function(TableFunction::Sum),
    ];
    s.add_table(1, 7, 7, 8, &Table::new().set_name("Totals").set_columns(&totals).set_total_row(true)).map_err(e)?;
    for r in 2..5u32 {
        s.write_string(r, 10, format!("K{r}").as_str()).map_err(e)?;
        s.write_number(r, 11, f64::from(r)).map_err(e)?;
    }
    let khac = [TableColumn::new().set_header("Mã"), TableColumn::new().set_header("SL")];
    s.add_table(1, 10, 4, 11, &Table::new().set_name("Khac").set_columns(&khac)).map_err(e)?;
    let l = wb.add_worksheet().set_name("Loc").map_err(e)?;
    for (r, (g, n)) in [("A", 1), ("B", 2), ("A", 3), ("B", 4), ("A", 5)].iter().enumerate() {
        let r = r as u32 + 1;
        l.write_string(r, 0, *g).map_err(e)?;
        l.write_number(r, 1, f64::from(*n)).map_err(e)?;
        if *g == "B" {
            l.set_row_hidden(r).map_err(e)?;
        }
    }
    let loc = [TableColumn::new().set_header("Nhóm"), TableColumn::new().set_header("Số")];
    l.add_table(0, 0, 5, 1, &Table::new().set_name("Loc").set_columns(&loc)).map_err(e)?;
    wb.save(path).map_err(e)?;
    patch_zip(path, |name, xml| {
        if name.starts_with("xl/tables/") && xml.contains(r#"displayName="Loc""#) {
            xml.replace(
                r#"<autoFilter ref="A1:B6"/>"#,
                r#"<autoFilter ref="A1:B6"><filterColumn colId="0"><filters><filter val="A"/></filters></filterColumn></autoFilter>"#,
            )
        } else {
            xml
        }
    })?;
    // rust_xlsxwriter caches 0 for every formula; recalc so Tiền and the totals row open
    // with real values (D3..D6 = 2,4,6,8; I8 = 20).
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let (out, _) = amba_office::xlsx::recalc::recalc_package(bytes).map_err(|e| e.to_string())?;
    std::fs::write(path, out).map_err(|e| e.to_string())
}

/// `x-parity-table-menu`: the table menu, calculated columns, paste growth,
/// table names in formula hints and the fill handle stopping at a table.
/// - `Menu`: `Sales` on A1:C4 (Item, Qty = 1..3, Amount = `[@Qty]*2`), G1 = `SUM(Sales[Qty])`,
///   "side 1..3" in E2:E4 and "under" in A7;
/// - `Fill`: `Tot` on A1:B5 with a totals row (Label r1..r3, Value: B2 = 10, B3:B4 empty; row 5
///   "Total" / SUBTOTAL of Value), and "x6".."x9" in A6:A9 under it (data beside B running past
///   the table).
pub fn parity11_xlsx(path: &Path) -> Result<(), String> {
    let e = |e: XlsxError| e.to_string();
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Menu").map_err(e)?;
    for r in 1..4u32 {
        s.write_string(r, 0, format!("Item {r}").as_str()).map_err(e)?;
        s.write_number(r, 1, f64::from(r)).map_err(e)?;
        s.write_string(r, 4, format!("side {r}").as_str()).map_err(e)?;
    }
    s.write_string(6, 0, "under").map_err(e)?;
    s.write_formula(0, 6, Formula::new("=SUM(Sales[Qty])")).map_err(e)?;
    let sales = [TableColumn::new().set_header("Item"), TableColumn::new().set_header("Qty"), TableColumn::new().set_header("Amount").set_formula(Formula::new("[@Qty]*2"))];
    s.add_table(0, 0, 3, 2, &Table::new().set_name("Sales").set_columns(&sales)).map_err(e)?;
    let f = wb.add_worksheet().set_name("Fill").map_err(e)?;
    for r in 1..4u32 {
        f.write_string(r, 0, format!("r{r}").as_str()).map_err(e)?;
    }
    f.write_number(1, 1, 10.0).map_err(e)?;
    for r in 5..9u32 {
        f.write_string(r, 0, format!("x{}", r + 1).as_str()).map_err(e)?;
    }
    let tot = [TableColumn::new().set_header("Label").set_total_label("Total"), TableColumn::new().set_header("Value").set_total_function(TableFunction::Sum)];
    f.add_table(0, 0, 4, 1, &Table::new().set_name("Tot").set_columns(&tot).set_total_row(true)).map_err(e)?;
    wb.save(path).map_err(e)?;
    // rust_xlsxwriter caches 0 for every formula: recalc so G1 = 6, C2:C4 = 2, 4, 6 and B5 = 10.
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let (out, _) = amba_office::xlsx::recalc::recalc_package(bytes).map_err(|e| e.to_string())?;
    std::fs::write(path, out).map_err(|e| e.to_string())
}

/// `x-table-options` and `x-table-design-2`: the design of a table.
/// - `Opts`: `Nums` on A1:C4 (Item a..c, Qty 1..3, Price 10/20/30; banded rows on), "below" in
///   A5 right under it (a totals row moves it down) and E1 = `SUM(Nums[Price])` = 60;
/// - `Plain`: no table, A1:C5 with the text headers Item / Qty / Price over Item a..d,
///   Qty 1..4 and Price 5..8 (Ctrl+T makes it `Table1`).
pub fn table_design_xlsx(path: &Path) -> Result<(), String> {
    let e = |e: XlsxError| e.to_string();
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Opts").map_err(e)?;
    for r in 1..4u32 {
        s.write_string(r, 0, format!("Item {}", char::from(b'a' + r as u8 - 1)).as_str()).map_err(e)?;
        s.write_number(r, 1, f64::from(r)).map_err(e)?;
        s.write_number(r, 2, f64::from(r * 10)).map_err(e)?;
    }
    s.write_string(4, 0, "below").map_err(e)?;
    s.write_formula(0, 4, Formula::new("=SUM(Nums[Price])")).map_err(e)?;
    let cols = [TableColumn::new().set_header("Item"), TableColumn::new().set_header("Qty"), TableColumn::new().set_header("Price")];
    s.add_table(0, 0, 3, 2, &Table::new().set_name("Nums").set_columns(&cols)).map_err(e)?;
    let p = wb.add_worksheet().set_name("Plain").map_err(e)?;
    for (c, h) in ["Item", "Qty", "Price"].iter().enumerate() {
        p.write_string(0, c as u16, *h).map_err(e)?;
    }
    for r in 1..5u32 {
        p.write_string(r, 0, format!("Item {}", char::from(b'a' + r as u8 - 1)).as_str()).map_err(e)?;
        p.write_number(r, 1, f64::from(r)).map_err(e)?;
        p.write_number(r, 2, f64::from(r + 4)).map_err(e)?;
    }
    wb.save(path).map_err(e)?;
    // rust_xlsxwriter caches 0 for every formula: recalc so E1 = 60.
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let (out, _) = amba_office::xlsx::recalc::recalc_package(bytes).map_err(|e| e.to_string())?;
    std::fs::write(path, out).map_err(|e| e.to_string())
}
