//! Edits of tables written and undone, and what is refused.

use rust_xlsxwriter::{Table, TableColumn, Workbook};

use super::*;
use crate::test_store::{refusal, Desk};

/// `Data`: the table Sales on A1:C4 (Item, Qty, an empty Total) with `=B2*10` in C2, "next" in
/// A5, and plain cells F1:G3.
fn book() -> Vec<u8> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    let cols = ["Item", "Qty", "Total"].map(|h| TableColumn::new().set_header(h));
    let t = Table::new().set_name("Sales").set_columns(&cols);
    s.add_table(0, 0, 3, 2, &t).unwrap();
    for r in 1..4u32 {
        s.write_string(r, 0, format!("Item {r}")).unwrap();
        s.write_number(r, 1, f64::from(r)).unwrap();
    }
    s.write_formula(1, 2, "=B2*10").unwrap();
    s.write_string(4, 0, "next").unwrap();
    for (r, (name, score)) in [("Name", "Score"), ("x", "1"), ("y", "2")]
        .iter()
        .enumerate()
    {
        s.write_string(r as u32, 5, *name).unwrap();
        s.write_string(r as u32, 6, *score).unwrap();
    }
    wb.save_to_buffer().unwrap()
}

fn area(first_row: u32, last_row: u32, first_col: u32, last_col: u32) -> CellArea {
    CellArea {
        first_row,
        first_col,
        last_row,
        last_col,
    }
}

/// The ranges of the tables on `Data` once `op` is written.
fn tables(op: Op) -> Vec<String> {
    let d = Desk::new("a.xlsx", book());
    let ops = plan_table(&d.view(), "Data", op).unwrap();
    let saved = d.apply_and_undo(&ops);
    let tables = saved.tables("Data").unwrap();
    tables.iter().map(|t| t.range.to_a1()).collect()
}

#[test]
fn a_table_grows_and_shrinks() {
    assert_eq!(tables(add_table_row_op("Sales").unwrap()), ["A1:C5"]);
    assert_eq!(tables(expand_table_op("Sales", 4, 0).unwrap()), ["A1:C5"]);
    let menu = |e: TableMenuEdit| tables(table_menu_op("Sales", &e).unwrap());
    let (row, col) = (1, 1);
    let rows = TableMenuEdit::InsertRows {
        row,
        col,
        count: 2,
        below: true,
    };
    assert_eq!(menu(rows), ["A1:C6"]);
    let cols = TableMenuEdit::InsertColumns {
        row,
        col,
        count: 1,
        right: false,
    };
    assert_eq!(menu(cols), ["A1:D4"]);
    let range = area(1, 2, 0, 0);
    assert_eq!(menu(TableMenuEdit::DeleteRows { range }), ["A1:C2"]);
    let last = TableMenuEdit::DeleteColumns {
        range: area(1, 1, 2, 2),
        allow_ref_errors: false,
    };
    assert_eq!(menu(last), ["A1:B4"]);
    let range = area(4, 4, 0, 2);
    assert_eq!(menu(TableMenuEdit::ExpandRange { range }), ["A1:C5"]);
    let fill = TableMenuEdit::FillColumn {
        row: 1,
        col: 2,
        overwrite: false,
    };
    assert_eq!(menu(fill), ["A1:C4"]);
}

#[test]
fn a_table_is_made_resized_and_given_up() {
    let design = |e: TableDesignEdit| tables(table_design_op("Data", "Sales", &e).unwrap());
    let create = TableDesignEdit::Create {
        range: area(0, 2, 5, 6),
        has_headers: true,
    };
    let mut both = design(create);
    both.sort();
    assert_eq!(both, ["A1:C4", "F1:G3"]);
    let range = area(0, 4, 0, 1);
    assert_eq!(design(TableDesignEdit::Resize { range }), ["A1:B5"]);
    assert!(design(TableDesignEdit::ConvertToRange).is_empty());
    let options = TableOptions {
        banded_rows: Some(false),
        ..TableOptions::default()
    };
    assert_eq!(design(TableDesignEdit::Options(options)), ["A1:C4"]);
}

#[test]
fn an_option_left_out_stays_out() {
    let options = TableOptions {
        header_row: Some(false),
        last_column: Some(true),
        ..TableOptions::default()
    };
    let op = table_design_op("Data", "Sales", &TableDesignEdit::Options(options)).unwrap();
    let Op::SetTableOptions {
        table,
        header_row,
        totals_row,
        banded_rows,
        banded_columns,
        first_column,
        last_column,
    } = op
    else {
        panic!("{op:?}");
    };
    assert_eq!(table, "Sales");
    assert_eq!((header_row, last_column), (Some(false), Some(true)));
    assert_eq!((totals_row, first_column), (None, None));
    assert_eq!((banded_rows, banded_columns), (None, None));
}

#[test]
fn refusals_have_their_code_and_text() {
    let is = |got: Result<Op, SessionError>, code: &str, text: &str| {
        assert_eq!(refusal(got), (code.to_string(), text.to_string()));
    };
    let outside = ("outside_sheet", "the cell is outside the sheet");
    let unnamed = ("no_table", "no table named");
    let empty = ("no_cells", "the range is empty");
    is(add_table_row_op(" "), unnamed.0, unnamed.1);
    is(expand_table_op("", MAX_ROWS, 0), unnamed.0, unnamed.1);
    is(expand_table_op("Sales", MAX_ROWS, 0), outside.0, outside.1);
    is(expand_table_op("Sales", 0, MAX_COLS), outside.0, outside.1);

    let rows = |count| TableMenuEdit::InsertRows {
        row: 1,
        col: 0,
        count,
        below: false,
    };
    for count in [0, MAX_INSERT + 1] {
        let text = "1 to 10000 rows or columns per insert";
        is(table_menu_op("Sales", &rows(count)), "too_many_lines", text);
    }
    is(table_menu_op("", &rows(0)), unnamed.0, unnamed.1);
    let delete = |range| table_menu_op("Sales", &TableMenuEdit::DeleteRows { range });
    is(delete(area(3, 2, 0, 0)), empty.0, empty.1);
    is(delete(area(0, 0, 0, MAX_COLS)), outside.0, outside.1);

    let design = |sheet: &str, table: &str, e: TableDesignEdit| table_design_op(sheet, table, &e);
    let none = TableDesignEdit::Options(TableOptions::default());
    let e = design("Data", "Sales", none);
    is(e, "no_option", "no table option to change");
    let e = design("Data", "", TableDesignEdit::ConvertToRange);
    is(e, unnamed.0, unnamed.1);
    let create = |range| TableDesignEdit::Create {
        range,
        has_headers: true,
    };
    let e = design(" ", "", create(area(0, 1, 0, 0)));
    is(e, "no_sheet", "no sheet named");
    let e = design("Data", "", create(area(0, 1, 1, 0)));
    is(e, empty.0, empty.1);

    let wb = ViewWorkbook::from_bytes(book()).unwrap();
    let op = add_table_row_op("Sales").unwrap();
    let (code, text) = refusal(plan_table(&wb, "None", op));
    assert_eq!(
        (code.as_str(), text.as_str()),
        ("no_sheet", "no sheet named None")
    );
}
