use std::path::PathBuf;
use std::sync::LazyLock;

use amba_office::numfmt::Locale;
use amba_office::xlsx::shift_cells::CellShift;
use amba_office::xlsx::view::{CellValue, ViewWorkbook};
use amba_office_session::plan_paste::PasteCell;
use amba_office_session::plan_sheets::SheetOp;
use amba_office_session::plan_structure::{StructureAction, StructureAxis};
use amba_office_session::{CellArea, Version, MAX_ROWS};
use rust_xlsxwriter::{Format, Workbook};
use serde_json::json;

use crate::changes::{
    change_lines, change_sheets, clear, fill, fill_preview, paste, put_cells, sheet_delete_preview,
    shift_cells, Block, Drag, Lines, Saved,
};
use crate::edits::{edit_cells, undo};
use crate::edits_tests::Desk;
use crate::error::Kind;
use crate::looks::{
    calculate, cell_format, default_size, edit_cond_formats, edit_name, format, freeze, hide_lines,
    number_preview, number_text, resize, set_validation, HideLines, NumberText, Resized, Sizes,
};
use crate::objects::add_chart;
use crate::views::{region, stats, Cell};
use crate::Result;

/// Data: 1 to 5 in A1:A5, the first bold; `=SUM(A1:A5)` in C1; D1:E1 merged. More: a formula
/// that reads Data. Made once: a workbook holds the time it was made.
fn book() -> Vec<u8> {
    static BOOK: LazyLock<Vec<u8>> = LazyLock::new(make_book);
    BOOK.clone()
}

fn make_book() -> Vec<u8> {
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    let bold = Format::new().set_bold();
    s.write_number_with_format(0, 0, 1.0, &bold).unwrap();
    for r in 1..5 {
        s.write_number(r, 0, f64::from(r + 1)).unwrap();
    }
    s.write_formula(0, 2, "=SUM(A1:A5)").unwrap();
    s.merge_range(0, 3, 0, 4, "wide", &bold).unwrap();
    let more = wb.add_worksheet().set_name("More").unwrap();
    more.write_formula(0, 0, "=Data!A2").unwrap();
    wb.save_to_buffer().unwrap()
}

fn area(first_row: u32, first_col: u32, last_row: u32, last_col: u32) -> CellArea {
    CellArea {
        first_row,
        first_col,
        last_row,
        last_col,
    }
}

fn down(from: u32, to: u32) -> Drag {
    Drag {
        source: area(from, 0, 4, 0),
        target: area(from, 0, to, 0),
        toggle: false,
    }
}

fn lines(axis: StructureAxis, action: StructureAction, at: u32, count: u32) -> Lines {
    Lines {
        axis,
        action,
        at,
        count,
    }
}

/// `value` with the format of A1, pasted at `row`, `col`.
fn like_a1(row: u32, col: u32, value: &str) -> PasteCell {
    let mut cell = PasteCell::new(row, col, value);
    cell.style_from = Some("Data!A1".into());
    cell
}

fn block(cells: Vec<PasteCell>, cut: Option<serde_json::Value>) -> Block {
    Block {
        cells,
        merges: Vec::new(),
        values_only: false,
        cut: cut.map(|c| serde_json::from_value(c).unwrap()),
    }
}

/// A1:A2 cut and pasted at C4.
fn cut_two() -> Block {
    let source =
        json!({ "sheet": "Data", "firstRow": 0, "firstCol": 0, "lastRow": 1, "lastCol": 0 });
    block(vec![like_a1(3, 2, "1"), like_a1(4, 2, "2")], Some(source))
}

fn sheet_ops(ops: serde_json::Value) -> Vec<SheetOp> {
    serde_json::from_value(ops).unwrap()
}

fn area_json(first_row: u32, first_col: u32, last_row: u32, last_col: u32) -> serde_json::Value {
    json!({ "firstRow": first_row, "firstCol": first_col, "lastRow": last_row, "lastCol": last_col })
}

/// One action of the format bar on Data.
fn look(
    d: &Desk,
    id: &str,
    areas: &[CellArea],
    action: serde_json::Value,
    base: &str,
) -> Result<Saved> {
    let action = serde_json::from_value(action).unwrap();
    format(&d.office, id, "Data", areas, &action, base).map(|f| f.saved)
}

/// `[column, width]` and `[row, height]` pairs, as the page sends them.
fn sizes(cols: serde_json::Value, rows: serde_json::Value) -> Sizes {
    let pairs = |list: serde_json::Value, line: &str, size: &str| -> Vec<_> {
        let list = list.as_array().unwrap().clone();
        list.into_iter()
            .map(|p| json!({ line: p[0], size: p[1] }))
            .collect()
    };
    let (cols, rows) = (pairs(cols, "col", "width"), pairs(rows, "row", "height"));
    serde_json::from_value(json!({ "cols": cols, "rows": rows })).unwrap()
}

type Change = fn(&Desk, &str, &str) -> Result<Saved>;

/// One of each kind of change.
const KINDS: &[(&str, Change)] = &[
    ("fill", |d, id, base| {
        fill(&d.office, id, "Data", down(0, 8), base).map(|f| f.saved)
    }),
    ("paste", |d, id, base| {
        let mut b = block(vec![like_a1(6, 0, "x"), like_a1(6, 1, "y")], None);
        b.merges = vec![area(6, 0, 6, 1)];
        paste(&d.office, id, "Data", &b, base, Locale::EnUs).map(|p| p.saved)
    }),
    ("cut", |d, id, base| {
        paste(&d.office, id, "Data", &cut_two(), base, Locale::EnUs).map(|p| p.saved)
    }),
    ("insert rows", |d, id, base| {
        let l = lines(StructureAxis::Rows, StructureAction::Insert, 1, 2);
        change_lines(&d.office, id, "Data", l, base)
    }),
    ("delete a column", |d, id, base| {
        let l = lines(StructureAxis::Cols, StructureAction::Delete, 0, 1);
        change_lines(&d.office, id, "Data", l, base)
    }),
    ("shift cells", |d, id, base| {
        let a = area(1, 0, 1, 0);
        shift_cells(&d.office, id, "Data", a, CellShift::Down, base)
    }),
    ("clear", |d, id, base| {
        let areas = [area(0, 0, 1, 0), area(4, 0, 4, 0)];
        clear(&d.office, id, "Data", &areas, base)
    }),
    ("format", |d, id, base| {
        look(
            d,
            id,
            &[area(0, 0, 4, 0)],
            json!({ "kind": "style", "style": { "italic": true } }),
            base,
        )
    }),
    ("borders of whole columns", |d, id, base| {
        let whole = [area(0, 1, MAX_ROWS - 1, 2)];
        let action = json!({ "kind": "border", "preset": "all", "color": "FF0000" });
        look(d, id, &whole, action, base)
    }),
    ("painter", |d, id, base| {
        let from = area_json(0, 0, 0, 0);
        look(
            d,
            id,
            &[area(1, 0, 4, 0)],
            json!({ "kind": "copyFormat", "from": from }),
            base,
        )
    }),
    ("merge", |d, id, base| {
        look(d, id, &[area(0, 0, 1, 1)], json!({ "kind": "merge" }), base)
    }),
    ("unmerge", |d, id, base| {
        look(
            d,
            id,
            &[area(0, 3, 0, 3)],
            json!({ "kind": "unmerge" }),
            base,
        )
    }),
    ("clear formats", |d, id, base| {
        look(d, id, &[area(0, 0, 0, 0)], json!({ "kind": "clear" }), base)
    }),
    ("resize", |d, id, base| {
        let to = sizes(json!([[0, 20.0], [2, 0.0]]), json!([[1, 40.0], [2, null]]));
        resize(&d.office, id, "Data", &to, base).map(|r| r.saved)
    }),
    ("default sizes", |d, id, base| {
        let to = serde_json::from_value(json!({ "colWidth": 12.0 })).unwrap();
        default_size(&d.office, id, "Data", to, base)
    }),
    ("hide rows", |d, id, base| {
        hide_lines(&d.office, id, "Data", hide("rows", 1, 2, true), base)
    }),
    ("hide columns", |d, id, base| {
        hide_lines(&d.office, id, "Data", hide("cols", 1, 1, true), base)
    }),
    ("ignore numbers stored as text", |d, id, base| {
        let to = (NumberText::Ignore, Locale::EnUs);
        number_text(&d.office, id, "Data", &[area(0, 0, 1, 0)], to, base)
    }),
    ("a conditional format", |d, id, base| {
        let change = json!({ "change": "add", "range": "A:B",
            "rule": { "type": "cellIs", "operator": "greaterThan", "formulas": ["1,5"] },
            "style": { "fill": "FFC7CE" } });
        let change = serde_json::from_value(change).unwrap();
        edit_cond_formats(&d.office, id, "Data", change, Locale::ViVn, base)
    }),
    ("data validation", |d, id, base| {
        let rule = json!({ "kind": "decimal", "formula1": "1,5", "formula2": "9" });
        let rule = serde_json::from_value(rule).unwrap();
        set_validation(&d.office, id, "Data", "A:A", rule, Locale::ViVn, base)
    }),
    ("a defined name", |d, id, base| {
        let change = json!({ "change": "add", "name": "Rate", "refersTo": "0,5", "on": "Data" });
        let change = serde_json::from_value(change).unwrap();
        edit_name(&d.office, id, change, Locale::ViVn, base)
    }),
    ("a new chart", |d, id, base| {
        let chart =
            json!({ "ranges": [area(0, 0, 9, 1)], "type": "column", "place": area(3, 3, 18, 10) });
        let chart = serde_json::from_value(chart).unwrap();
        add_chart(&d.office, id, "Data", &chart, base)
    }),
    ("calculate", |d, id, base| calculate(&d.office, id, base)),
    ("freeze", |d, id, base| {
        freeze(&d.office, id, "Data", 1, 2, base)
    }),
    ("sheets", |d, id, base| {
        let ops = sheet_ops(json!([
            { "kind": "add", "after": "Data" },
            { "kind": "rename", "sheet": "More", "to": "Rest" },
            { "kind": "duplicate", "sheet": "Data" },
            { "kind": "move", "sheet": "Rest", "to": 0 },
            { "kind": "tabColor", "sheet": "Rest", "color": "FF8000" },
            { "kind": "hide", "sheet": "Data" },
        ]));
        change_sheets(&d.office, id, &ops, base).map(|c| c.saved)
    }),
    ("delete a sheet", |d, id, base| {
        let ops = sheet_ops(json!([{ "kind": "delete", "sheet": "Data" }]));
        change_sheets(&d.office, id, &ops, base).map(|c| c.saved)
    }),
];

fn open(d: &Desk) -> (String, String, PathBuf) {
    let (id, base) = d.show("a.xlsx", &book());
    (id, base, d.dir.path().join("a.xlsx"))
}

fn read(path: &PathBuf) -> Vec<u8> {
    std::fs::read(path).unwrap()
}

fn number(path: &PathBuf, sheet: &str, row: u32, col: u32) -> Option<f64> {
    let wb = ViewWorkbook::from_bytes(read(path)).unwrap();
    let s = wb.sheet(sheet).unwrap();
    match s.cell(row, col)?.value {
        CellValue::Number(n) => Some(n),
        _ => None,
    }
}

#[test]
fn every_change_is_one_revision_and_undo_puts_back_the_same_bytes() {
    for (what, make) in KINDS {
        let d = Desk::new();
        let (id, base, path) = open(&d);
        let done = make(&d, &id, &base).unwrap_or_else(|e| panic!("{what}: {e:?}"));
        assert_ne!(read(&path), book(), "{what}");
        let now = Version::of_file(&path).unwrap().to_string();
        assert_eq!(done.file_version, now, "{what}");
        assert_eq!(d.version(&id), now, "{what}");
        let rev = done.revision_id.unwrap();
        undo(&d.office, &id, &rev, &done.file_version).unwrap();
        assert_eq!(read(&path), book(), "{what}");
        // The page made these changes itself.
        assert_eq!(d.reports(), [], "{what}");
    }
}

#[test]
fn a_file_changed_on_the_disk_refuses_every_change() {
    for (what, make) in KINDS {
        let d = Desk::new();
        let (id, base, path) = open(&d);
        let mut outside = Workbook::new();
        for name in ["Data", "More", "New"] {
            let s = outside.add_worksheet().set_name(name).unwrap();
            s.write_string(0, 0, "from outside").unwrap();
        }
        let outside = outside.save_to_buffer().unwrap();
        d.put("a.xlsx", &outside);
        let e = make(&d, &id, &base).unwrap_err();
        assert_eq!(e.kind, Kind::Conflict, "{what}");
        let now = Version::of_file(&path).unwrap().to_string();
        assert_eq!(e.current_version, Some(now), "{what}");
        assert_eq!(read(&path), outside, "{what}");
    }
}

/// The folder would let the file be replaced; the file itself is asked.
#[test]
fn a_protected_file_refuses_every_change() {
    for (what, make) in KINDS {
        let d = Desk::new();
        let (id, base, path) = open(&d);
        let was = std::fs::metadata(&path).unwrap().permissions();
        let mut protected = was.clone();
        protected.set_readonly(true);
        std::fs::set_permissions(&path, protected).unwrap();
        let e = make(&d, &id, &base).unwrap_err();
        assert_eq!(
            (e.kind, e.code.as_str()),
            (Kind::Invalid, "read_only"),
            "{what}"
        );
        assert_eq!(read(&path), book(), "{what}");
        std::fs::set_permissions(&path, was).unwrap();
    }
}

#[test]
fn a_store_that_fails_stops_every_change() {
    for (what, make) in KINDS {
        let d = Desk::new();
        let (id, base, path) = open(&d);
        let store = d.dir.path().join("app/revisions");
        std::fs::remove_dir_all(&store).unwrap();
        std::fs::write(&store, b"in the way").unwrap();
        let e = make(&d, &id, &base).unwrap_err();
        assert_eq!(
            (e.kind, e.code.as_str()),
            (Kind::Failed, "record"),
            "{what}"
        );
        assert_eq!(read(&path), book(), "{what}");
    }
}

#[test]
fn a_fill_goes_on_with_the_series_and_can_be_written_again() {
    let d = Desk::new();
    let (id, base, path) = open(&d);
    let shown = fill_preview(&d.office, &id, "Data", down(0, 8), Locale::EnUs).unwrap();
    assert_eq!(shown.text.as_deref(), Some("9"));
    let done = fill(&d.office, &id, "Data", down(0, 8), &base).unwrap();
    assert_eq!(number(&path, "Data", 8, 0), Some(9.0));
    assert_eq!((done.before.len(), done.after.len()), (4, 4));
    let filled = read(&path);
    let rev = done.saved.revision_id.unwrap();
    let back = undo(&d.office, &id, &rev, &done.saved.file_version).unwrap();
    let base = back.file_version;
    put_cells(&d.office, &id, "Data", &done.after, &base).unwrap();
    assert_eq!(read(&path), filled);
}

#[test]
fn a_cut_moves_the_cells_and_what_reads_them() {
    let d = Desk::new();
    let (id, base, path) = open(&d);
    let done = paste(&d.office, &id, "Data", &cut_two(), &base, Locale::EnUs).unwrap();
    assert_eq!((done.area, done.cells), (area(3, 2, 4, 2), 2));
    assert_eq!(number(&path, "Data", 0, 0), None);
    assert_eq!(number(&path, "Data", 4, 2), Some(2.0));
    let wb = ViewWorkbook::from_bytes(read(&path)).unwrap();
    let more = wb.sheet("More").unwrap();
    let cell = more.cell(0, 0).unwrap();
    assert_eq!(cell.formula.as_deref(), Some("Data!C5"));
}

/// Plain values take the way of typed cells, except over merged cells and spilled results.
#[test]
fn values_are_pasted_over_merged_cells_as_whole_ones_only() {
    let d = Desk::new();
    let (id, base, path) = open(&d);
    let plain = |row, col, value: &str| PasteCell::new(row, col, value);
    let s = &d.office;
    let part = block(vec![plain(0, 4, "x")], None);
    let e = paste(s, &id, "Data", &part, &base, Locale::EnUs).unwrap_err();
    assert_eq!(e.code, "merged_part");
    let clear = block(vec![plain(1, 4, "7"), plain(2, 4, "=E2*2")], None);
    let done = paste(s, &id, "Data", &clear, &base, Locale::EnUs).unwrap();
    assert_eq!((done.area, done.cells), (area(1, 4, 2, 4), 2));
    assert_eq!(number(&path, "Data", 2, 4), Some(14.0));
    let base = done.saved.file_version;
    let whole = block(vec![plain(0, 3, "1"), plain(0, 4, "2")], None);
    paste(s, &id, "Data", &whole, &base, Locale::EnUs).unwrap();
    assert_eq!(number(&path, "Data", 0, 4), Some(2.0));
}

/// Every one of these is refused by a check of its own, before or while it is worked out.
/// Plain texts go the way of typed cells, which must not read them as typed ones.
#[test]
fn plain_numbers_are_pasted_by_their_look_and_typed_by_the_signs() {
    let d = Desk::new();
    let (id, base, path) = open(&d);
    let mut old = PasteCell::new(7, 1, "1.234");
    old.numbers = Some(Locale::ViVn.numbers());
    let b = block(vec![PasteCell::new(7, 0, "454,800")], None);
    let done = paste(&d.office, &id, "Data", &b, &base, Locale::ViVn).unwrap();
    assert_eq!(number(&path, "Data", 7, 0), Some(454_800.0));
    let base = done.saved.file_version;
    let done = paste(
        &d.office,
        &id,
        "Data",
        &block(vec![old], None),
        &base,
        Locale::EnUs,
    )
    .unwrap();
    assert_eq!(number(&path, "Data", 7, 1), Some(1234.0));
    // As the page sends a typed cell, with today's signs and with those it was typed with.
    let base = done.saved.file_version;
    let cells = json!([
        { "row": 7, "col": 0, "value": "454,800" },
        { "row": 7, "col": 1, "value": "1.234", "numbers": Locale::EnUs.numbers() },
    ]);
    let cells = serde_json::from_value(cells).unwrap();
    edit_cells(&d.office, &id, "Data", cells, &base, Locale::ViVn).unwrap();
    assert_eq!(number(&path, "Data", 7, 0), Some(454.8));
    assert_eq!(number(&path, "Data", 7, 1), Some(1.234));
}

#[test]
fn a_change_that_is_refused_writes_nothing() {
    let d = Desk::new();
    let (id, base, path) = open(&d);
    let s = &d.office;
    let across = block(vec![like_a1(0, 4, "x")], None);
    let mut short = cut_two();
    short.cells.pop();
    let same = sheet_ops(json!([{ "kind": "rename", "sheet": "More", "to": "Data" }]));
    let last = sheet_ops(
        json!([{ "kind": "hide", "sheet": "Data" }, { "kind": "hide", "sheet": "More" }]),
    );
    let sideways = Drag {
        target: area(0, 1, 8, 1),
        ..down(0, 8)
    };
    let none = lines(StructureAxis::Rows, StructureAction::Insert, 0, 0);
    let refused = [
        paste(s, &id, "Data", &across, &base, Locale::EnUs).err(),
        paste(s, &id, "Data", &short, &base, Locale::EnUs).err(),
        paste(s, &id, "None", &across, &base, Locale::EnUs).err(),
        change_sheets(s, &id, &same, &base).err(),
        change_sheets(s, &id, &last, &base).err(),
        change_sheets(s, &id, &[], &base).err(),
        fill(s, &id, "Data", sideways, &base).err(),
        put_cells(s, &id, "Data", &[], &base).err(),
        change_lines(s, &id, "Data", none, &base).err(),
        shift_cells(s, &id, "Data", area(0, 3, 0, 3), CellShift::Down, &base).err(),
        look(&d, &id, &[], json!({ "kind": "clear" }), &base).err(),
        look(
            &d,
            &id,
            &[area(0, 0, 0, 0)],
            json!({ "kind": "merge" }),
            &base,
        )
        .err(),
        look(
            &d,
            &id,
            &[area(0, 4, 1, 4)],
            json!({ "kind": "merge" }),
            &base,
        )
        .err(),
        look(
            &d,
            &id,
            &[area(2, 0, 2, 0)],
            json!({ "kind": "unmerge" }),
            &base,
        )
        .err(),
        look(
            &d,
            &id,
            &[area(0, 0, 0, 0)],
            json!({ "kind": "style", "style": {} }),
            &base,
        )
        .err(),
        resize(s, &id, "Data", &Sizes::default(), &base).err(),
        resize(
            s,
            &id,
            "Data",
            &sizes(json!([[0, 900.0]]), json!([])),
            &base,
        )
        .err(),
        resize(s, &id, "None", &sizes(json!([[0, 9.0]]), json!([])), &base).err(),
        default_size(s, &id, "Data", Default::default(), &base).err(),
        hide_lines(s, &id, "None", hide("rows", 0, 1, true), &base).err(),
        hide_lines(s, &id, "Data", hide("rows", 0, 0, true), &base).err(),
        hide_lines(s, &id, "Data", hide("cols", 16_383, 2, true), &base).err(),
        number_text(
            s,
            &id,
            "None",
            &[area(0, 0, 1, 0)],
            (NumberText::Convert, Locale::EnUs),
            &base,
        )
        .err(),
        freeze(s, &id, "None", 1, 0, &base).err(),
        freeze(s, &id, "Data", u32::MAX, 0, &base).err(),
    ];
    for (i, e) in refused.into_iter().enumerate() {
        let e = e.unwrap_or_else(|| panic!("change {i} was written"));
        assert_eq!(e.kind, Kind::Invalid, "{i}: {e:?}");
    }
    assert_eq!(read(&path), book());
    assert_eq!(d.version(&id), base);
}

#[test]
fn the_sheets_come_back_with_the_one_to_show() {
    let d = Desk::new();
    let (id, base, path) = open(&d);
    assert_eq!(
        sheet_delete_preview(&d.office, &id, "Data")
            .unwrap()
            .ref_errors,
        1
    );
    let add = sheet_ops(json!([{ "kind": "add", "after": "Data" }]));
    let done = change_sheets(&d.office, &id, &add, &base).unwrap();
    let names: Vec<_> = done.sheets.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["Data", done.active.as_str(), "More"]);
    assert_ne!(read(&path), book());
}

#[test]
fn the_format_bar_reads_what_it_has_written() {
    let d = Desk::new();
    let (id, base, path) = open(&d);
    let s = &d.office;
    let at = Cell { row: 0, col: 0 };
    let read_at = || cell_format(s, &id, "Data", at, Locale::EnUs).unwrap();
    assert!(read_at().bold);
    let code = json!({ "kind": "style", "style": { "num_format": "0.00" } });
    let done = look(&d, &id, &[area(0, 0, 4, 0)], code, &base).unwrap();
    assert_eq!(
        (read_at().bold, read_at().num_format.as_str()),
        (true, "0.00")
    );
    let shown = number_preview(s, &id, "Data", at, "0.0%", Locale::EnUs).unwrap();
    assert_eq!((shown.text.as_str(), shown.sample), ("100.0%", false));
    // Looking at a code writes nothing.
    assert_eq!(d.version(&id), done.file_version);
    assert_eq!(number(&path, "Data", 4, 0), Some(5.0));
}

#[test]
fn a_merge_says_how_many_values_it_drops() {
    let d = Desk::new();
    let (id, base, path) = open(&d);
    let merge = serde_json::from_value(json!({ "kind": "merge" })).unwrap();
    let done = format(&d.office, &id, "Data", &[area(0, 0, 4, 0)], &merge, &base).unwrap();
    assert_eq!(done.cleared, 4);
    assert_eq!(number(&path, "Data", 0, 0), Some(1.0));
    assert_eq!(number(&path, "Data", 1, 0), None);
}

/// Merged results of a formula would leave it no room. Other formats of them are fine.
#[test]
fn the_results_of_a_formula_are_not_merged() {
    let d = Desk::new();
    let mut wb = Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    s.write_dynamic_array_formula(0, 0, 2, 0, "=SEQUENCE(3)")
        .unwrap();
    let bytes = wb.save_to_buffer().unwrap();
    let (id, base) = d.show("spill.xlsx", &bytes);
    let path = d.dir.path().join("spill.xlsx");
    let merge = || json!({ "kind": "merge" });
    for part in [area(0, 0, 2, 0), area(1, 0, 1, 1), area(2, 0, 5, 0)] {
        let e = look(&d, &id, &[part], merge(), &base).unwrap_err();
        assert_eq!((e.kind, e.code.as_str()), (Kind::Invalid, "merge_spill"));
    }
    assert_eq!(read(&path), bytes);
    let beside = look(&d, &id, &[area(0, 1, 2, 1)], merge(), &base).unwrap();
    let bold = json!({ "kind": "style", "style": { "bold": true } });
    look(&d, &id, &[area(0, 0, 2, 0)], bold, &beside.file_version).unwrap();
}

/// The page undoes a resize with the sizes before, once other changes came after it.
#[test]
fn a_resize_answers_the_sizes_before_and_the_heights_shown() {
    let d = Desk::new();
    let (id, base, _) = open(&d);
    let s = &d.office;
    let to = sizes(json!([[0, 20.0]]), json!([[1, 40.0], [2, 0.0]]));
    let first = resize(s, &id, "Data", &to, &base).unwrap();
    let base = &first.saved.file_version;
    let hide = sizes(json!([[0, 0.0]]), json!([[1, null], [2, null]]));
    let next = resize(s, &id, "Data", &hide, base).unwrap();
    assert_eq!(next.cols[0].previous, 20.0);
    let before: Vec<_> = next.rows.iter().map(|r| r.previous).collect();
    assert_eq!(before, [Some(40.0), Some(0.0)]);
    let shown = |r: &Resized| r.rows.iter().map(|r| r.shown).collect::<Vec<_>>();
    assert_eq!(shown(&first), [40.0, 0.0]);
    assert!(shown(&next).iter().all(|h| *h > 0.0 && *h < 40.0));
    // As the page reads it.
    let sent = serde_json::to_value(&next).unwrap();
    assert_eq!(
        sent["cols"][0],
        json!({ "col": 0, "width": 0.0, "previous": 20.0 })
    );
    assert_eq!(sent["rows"][0]["height"], json!(null));
    assert!(sent["fileVersion"].is_string() && sent["revisionId"].is_string());
}

#[test]
fn a_number_stored_as_text_counts_once_it_is_one() {
    let d = Desk::new();
    let (id, base, path) = open(&d);
    let typed = json!([{ "row": 0, "col": 5, "value": "'0042" }]);
    let typed = serde_json::from_value(typed).unwrap();
    let done = edit_cells(&d.office, &id, "Data", typed, &base, Locale::EnUs).unwrap();
    assert_eq!(number(&path, "Data", 0, 5), None);
    let to = (
        serde_json::from_value(json!("convert")).unwrap(),
        Locale::EnUs,
    );
    let at = [area(0, 5, 0, 5)];
    number_text(&d.office, &id, "Data", &at, to, &done.file_version).unwrap();
    assert_eq!(number(&path, "Data", 0, 5), Some(42.0));
}

/// What the page sends.
fn hide(axis: &str, at: u32, count: u32, hidden: bool) -> HideLines {
    serde_json::from_value(json!({ "axis": axis, "at": at, "count": count, "hidden": hidden }))
        .unwrap()
}

#[test]
fn hidden_rows_and_columns_come_back_with_their_sizes() {
    let d = Desk::new();
    let (id, base, path) = open(&d);
    let to = sizes(json!([[1, 20.0]]), json!([[2, 40.0]]));
    let base = resize(&d.office, &id, "Data", &to, &base).unwrap();
    let base = base.saved.file_version;
    let shown = || {
        let wb = ViewWorkbook::from_bytes(read(&path)).unwrap();
        let sheet = wb.sheet("Data").unwrap();
        (
            sheet.row_hidden(2),
            sheet.col_hidden(1),
            sheet.row_height(2),
            sheet.col_width(1),
        )
    };
    let set = |axis: &str, hidden: bool, base: &str| {
        let lines = hide(axis, 1, 2, hidden);
        let done = hide_lines(&d.office, &id, "Data", lines, base).unwrap();
        assert!(done.revision_id.is_some());
        done.file_version
    };
    let base = set("rows", true, &base);
    let base = set("cols", true, &base);
    assert_eq!(shown(), (true, true, 40.0, 20.0));
    let base = set("rows", false, &base);
    set("cols", false, &base);
    assert_eq!(shown(), (false, false, 40.0, 20.0));
}

#[test]
fn frozen_panes_are_in_the_file_and_go_again() {
    let d = Desk::new();
    let (id, base, path) = open(&d);
    let frozen = || {
        let wb = ViewWorkbook::from_bytes(read(&path)).unwrap();
        let sheet = wb.sheet("Data").unwrap();
        sheet.frozen().map(|f| (f.rows, f.cols))
    };
    let done = freeze(&d.office, &id, "Data", 1, 2, &base).unwrap();
    assert_eq!(frozen(), Some((1, 2)));
    freeze(&d.office, &id, "Data", 0, 0, &done.file_version).unwrap();
    assert_eq!(frozen(), None);
}

/// The merged cells D1:E1 have the value in D1, and C1 stands beside it.
#[test]
fn the_region_of_a_cell_ends_at_the_first_empty_line() {
    let d = Desk::new();
    let (id, _, _) = open(&d);
    let at = |sheet: &str, row, col| region(&d.office, &id, sheet, Cell { row, col });
    assert_eq!(at("Data", 2, 0).unwrap(), area(0, 0, 4, 0));
    assert_eq!(at("Data", 0, 2).unwrap(), area(0, 2, 0, 3));
    assert_eq!(at("Data", 20, 9).unwrap(), area(20, 9, 20, 9));
    assert_eq!(at("None", 0, 0).unwrap_err().code, "no_sheet");
}

#[test]
fn the_figures_of_a_selection_count_the_whole_sheet() {
    let d = Desk::new();
    let (id, base, _) = open(&d);
    let s = &d.office;
    let whole = [area(0, 0, MAX_ROWS - 1, 0)];
    let of = |areas: &[CellArea]| stats(s, &id, "Data", areas, Locale::EnUs).unwrap();
    let got = of(&whole);
    assert_eq!((got.sum, got.count, got.average), (15.0, 5, Some(3.0)));
    assert_eq!(
        (got.min, got.max, got.partial),
        (Some(1.0), Some(5.0), false)
    );
    clear(s, &id, "Data", &[area(4, 0, 4, 0)], &base).unwrap();
    assert_eq!(of(&whole).sum, 10.0);
}
