//! Edit-op truth table for the binary sheet formats (`.xls`, `.xlsb`).
//!
//! Every op of the xlsx vocabulary ([`crate::xlsx::ops::Op`]) runs on a synthetic book
//! through the entry points the host uses ([`edit_xls_bytes`], [`edit_xlsb_bytes`]). Each
//! (format, op) has exactly one allowed outcome:
//!
//! - **Saved**: the save succeeds and the saved file, converted again by the crate's own
//!   reader, shows the change the op made to the twin;
//! - **Refused** with a stable code, and nothing is written.
//!
//! A save that succeeds while the converted file lacks the change is a silent drop and fails
//! the test. The table is data: a later save feature flips its row from refused to saved.

use std::collections::BTreeMap;

use crate::edit::{edit_xls_bytes, edit_xlsb_bytes};
use crate::xlsx::ops::Op;
use crate::xlsx::read::{Formulas, Workbook};

/// The outcome a row expects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Want {
    Saved,
    Refused(&'static str),
}
use Want::{Refused, Saved};

/// The format under test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fmt {
    Xls,
    Xlsb,
}

/// What a probe reads from an xlsx twin.
#[derive(Clone, Copy, Debug)]
enum Probe {
    /// Every cell of every sheet: sheet name, position, value and formula.
    Cells,
    /// [`Probe::Cells`] with each cell's format index.
    Styled,
    /// Start tags `<name ...>` in the parts whose name starts with the prefix.
    Tags(&'static str, &'static str),
    /// Whole elements `<name ...>...</name>` in the parts whose name starts with the prefix.
    Elems(&'static str, &'static str),
    /// The number of parts whose name starts with the prefix.
    Parts(&'static str),
}

const WS: &str = "xl/worksheets/sheet";
const WB: &str = "xl/workbook.xml";

/// One op of the table: its name, the batch as JSON text (placeholders below), what shows
/// its effect, and the outcome each format must give.
///
/// Placeholders: `{S1}`/`{S2}` the first and second sheet, `{N}` a plain number cell on the
/// first sheet, `{XF}` a cell format index it does not use, `{NOTE}` a cell of the first sheet that holds a note (xlsb), `{LINK}` a cell
/// of the second sheet that holds a hyperlink (xlsb).
struct Row {
    op: &'static str,
    batch: &'static str,
    probes: &'static [Probe],
    xls: Want,
    xlsb: Want,
}

const X_EDIT: &str = "xls_edit_unsupported";
const X_FAIL: &str = "xls_edit_failed";
const X_STRUCT: &str = "xls_structure_unsupported";
const B_EDIT: &str = "xlsb_edit_unsupported";
const B_FAIL: &str = "xlsb_edit_failed";
const B_STRUCT: &str = "xlsb_structure_unsupported";

const CELLS: &[Probe] = &[Probe::Cells];
const SHEETS: &[Probe] = &[Probe::Cells, Probe::Tags(WB, "sheet")];

#[rustfmt::skip]
const ROWS: &[Row] = &[
    Row { op: "set_cells",
          batch: r#"[{"op":"set_cells","sheet":"{S1}","cells":[{"ref":"E7","value":42},{"ref":"F7","formula":"E7*2"}]}]"#,
          probes: CELLS, xls: Saved, xlsb: Saved },
    Row { op: "set_range",
          batch: r#"[{"op":"set_range","sheet":"{S1}","start":"E7","rows":[[1,"chữ"],[2,"=E7+E8"]]}]"#,
          probes: CELLS, xls: Saved, xlsb: Saved },
    Row { op: "clear_cells",
          batch: r#"[{"op":"clear_cells","sheet":"{S1}","range":"{N}"}]"#,
          probes: CELLS, xls: Saved, xlsb: Saved },
    Row { op: "set_format",
          batch: r#"[{"op":"set_format","sheet":"{S1}","range":"{N}","style":{"bold":true,"fill":"FFFF00"}}]"#,
          probes: &[Probe::Styled], xls: Saved, xlsb: Saved },
    Row { op: "copy_format",
          batch: r#"[{"op":"set_cells","sheet":"{S1}","cells":[{"ref":"E7","value":1},{"ref":"E8","value":2}],"style":{"italic":true}},{"op":"copy_format","sheet":"{S1}","from":"E7","to":"E8:E9"}]"#,
          probes: &[Probe::Styled], xls: Saved, xlsb: Saved },
    Row { op: "set_cell_xf",
          batch: r#"[{"op":"set_cell_xf","sheet":"{S1}","cells":[{"ref":"{N}","xf":{XF}}]}]"#,
          probes: &[Probe::Styled], xls: Saved, xlsb: Saved },
    Row { op: "insert_rows",
          batch: r#"[{"op":"insert_rows","sheet":"{S2}","before":1}]"#,
          probes: CELLS, xls: Saved, xlsb: Saved },
    Row { op: "delete_rows",
          batch: r#"[{"op":"set_cells","sheet":"{S2}","cells":[{"ref":"A9","value":5}]},{"op":"delete_rows","sheet":"{S2}","from":8}]"#,
          probes: CELLS, xls: Saved, xlsb: Saved },
    Row { op: "insert_cols",
          batch: r#"[{"op":"insert_cols","sheet":"{S2}","before":"A"}]"#,
          probes: CELLS, xls: Saved, xlsb: Saved },
    Row { op: "delete_cols",
          batch: r#"[{"op":"set_cells","sheet":"{S2}","cells":[{"ref":"F1","value":5}]},{"op":"delete_cols","sheet":"{S2}","from":"E"}]"#,
          probes: CELLS, xls: Saved, xlsb: Saved },
    Row { op: "append_rows",
          batch: r#"[{"op":"append_rows","sheet":"{S2}","rows":[[11]]}]"#,
          probes: CELLS, xls: Refused(X_STRUCT), xlsb: Refused(B_STRUCT) },
    Row { op: "add_sheet",
          batch: r#"[{"op":"add_sheet","name":"Mới"}]"#,
          probes: SHEETS, xls: Saved, xlsb: Saved },
    Row { op: "rename_sheet",
          batch: r#"[{"op":"rename_sheet","from":"{S2}","to":"Đổi tên"}]"#,
          probes: SHEETS, xls: Saved, xlsb: Saved },
    Row { op: "delete_sheet",
          batch: r#"[{"op":"delete_sheet","name":"{S2}","allow_ref_errors":true}]"#,
          probes: SHEETS, xls: Saved, xlsb: Refused(B_STRUCT) },
    Row { op: "copy_sheet",
          batch: r#"[{"op":"copy_sheet","from":"{S2}","name":"Bản sao"}]"#,
          probes: SHEETS, xls: Refused(X_EDIT), xlsb: Refused(B_EDIT) },
    Row { op: "move_sheet",
          batch: r#"[{"op":"move_sheet","name":"{S2}","to":0}]"#,
          probes: SHEETS, xls: Saved, xlsb: Saved },
    Row { op: "set_sheet_hidden",
          batch: r#"[{"op":"set_sheet_hidden","name":"{S2}","hidden":true}]"#,
          probes: &[Probe::Tags(WB, "sheet")], xls: Refused(X_EDIT), xlsb: Refused(B_EDIT) },
    Row { op: "set_tab_color",
          batch: r#"[{"op":"set_tab_color","name":"{S2}","color":"FF0000"}]"#,
          probes: &[Probe::Tags(WS, "tabColor")], xls: Refused(X_EDIT), xlsb: Refused(B_EDIT) },
    Row { op: "set_col_width",
          batch: r#"[{"op":"set_col_width","sheet":"{S2}","cols":{"B":30}}]"#,
          probes: &[Probe::Tags(WS, "col")], xls: Saved, xlsb: Saved },
    Row { op: "set_row_height",
          batch: r#"[{"op":"set_row_height","sheet":"{S2}","rows":{"1":40}}]"#,
          probes: &[Probe::Tags(WS, "row")], xls: Saved, xlsb: Saved },
    Row { op: "grow_row_height",
          batch: r#"[{"op":"grow_row_height","sheet":"{S2}","rows":{"1":44}}]"#,
          probes: &[Probe::Tags(WS, "row")], xls: Saved, xlsb: Saved },
    Row { op: "set_default_size",
          batch: r#"[{"op":"set_default_size","sheet":"{S2}","row_height":30,"col_width":20}]"#,
          probes: &[Probe::Tags(WS, "sheetFormatPr")], xls: Refused(X_EDIT), xlsb: Refused(B_EDIT) },
    Row { op: "sort_range",
          batch: r#"[{"op":"set_cells","sheet":"{S2}","cells":[{"ref":"C1","value":9},{"ref":"C2","value":3},{"ref":"C3","value":5}]},{"op":"sort_range","sheet":"{S2}","range":"C1:C3","key":"C"}]"#,
          probes: CELLS, xls: Saved, xlsb: Refused(B_EDIT) },
    Row { op: "set_auto_filter",
          batch: r#"[{"op":"set_auto_filter","sheet":"{S1}","range":"E1:E3","hide":[2]}]"#,
          probes: &[Probe::Elems(WS, "autoFilter"), Probe::Tags(WS, "row")], xls: Refused(X_EDIT), xlsb: Refused(B_EDIT) },
    Row { op: "set_freeze",
          batch: r#"[{"op":"set_freeze","sheet":"{S2}","rows":2,"cols":1}]"#,
          probes: &[Probe::Tags(WS, "pane")], xls: Saved, xlsb: Saved },
    Row { op: "set_comment",
          batch: r#"[{"op":"set_comment","sheet":"{S2}","cell":"B2","text":"Ghi chú mới"}]"#,
          probes: &[Probe::Elems("xl/comments", "comment")], xls: Refused(X_EDIT), xlsb: Saved },
    Row { op: "reply_comment",
          batch: r#"[{"op":"reply_comment","sheet":"{S1}","cell":"{NOTE}","text":"Trả lời"}]"#,
          probes: &[Probe::Elems("xl/threadedComments", "threadedComment")], xls: Refused(X_EDIT), xlsb: Saved },
    Row { op: "resolve_comment",
          batch: r#"[{"op":"resolve_comment","sheet":"{S1}","cell":"{NOTE}"}]"#,
          probes: &[Probe::Tags("xl/threadedComments", "threadedComment")], xls: Refused(X_FAIL), xlsb: Saved },
    Row { op: "delete_comment",
          batch: r#"[{"op":"delete_comment","sheet":"{S1}","cell":"{NOTE}"}]"#,
          probes: &[Probe::Elems("xl/comments", "comment")], xls: Refused(X_FAIL), xlsb: Saved },
    Row { op: "set_hyperlink",
          batch: r#"[{"op":"set_hyperlink","sheet":"{S2}","cell":"B1","url":"https://example.com/a"}]"#,
          probes: &[Probe::Tags(WS, "hyperlink"), Probe::Tags("xl/worksheets/_rels/", "Relationship")], xls: Refused(X_EDIT), xlsb: Saved },
    Row { op: "delete_hyperlink",
          batch: r#"[{"op":"delete_hyperlink","sheet":"{S2}","cell":"{LINK}"}]"#,
          probes: &[Probe::Tags(WS, "hyperlink")], xls: Refused(X_FAIL), xlsb: Saved },
    Row { op: "set_page_setup",
          batch: r#"[{"op":"set_page_setup","sheet":"{S2}","setup":{"orientation":"landscape"}}]"#,
          probes: &[Probe::Tags(WS, "pageSetup")], xls: Refused(X_EDIT), xlsb: Refused(B_EDIT) },
    Row { op: "merge_cells",
          batch: r#"[{"op":"merge_cells","sheet":"{S2}","range":"C5:D6"}]"#,
          probes: &[Probe::Tags(WS, "mergeCell")], xls: Saved, xlsb: Saved },
    Row { op: "unmerge_cells",
          batch: r#"[{"op":"unmerge_cells","sheet":"{S1}","range":"{MERGE}"}]"#,
          probes: &[Probe::Tags(WS, "mergeCell")], xls: Saved, xlsb: Saved },
    Row { op: "insert_cells",
          batch: r#"[{"op":"set_cells","sheet":"{S2}","cells":[{"ref":"H1","value":3}]},{"op":"insert_cells","sheet":"{S2}","range":"H1","shift":"down"}]"#,
          probes: CELLS, xls: Refused(X_STRUCT), xlsb: Refused(B_STRUCT) },
    Row { op: "delete_cells",
          batch: r#"[{"op":"set_cells","sheet":"{S2}","cells":[{"ref":"H2","value":3}]},{"op":"delete_cells","sheet":"{S2}","range":"H1","shift":"up"}]"#,
          probes: CELLS, xls: Refused(X_STRUCT), xlsb: Refused(B_STRUCT) },
    Row { op: "move_references",
          batch: r#"[{"op":"set_cells","sheet":"{S2}","cells":[{"ref":"E1","value":3},{"ref":"F1","formula":"E1+1"}]},{"op":"move_references","sheet":"{S2}","range":"E1","to_sheet":"{S2}","to":"E5"},{"op":"set_cells","sheet":"{S2}","cells":[{"ref":"E1","value":null},{"ref":"E5","value":3}]}]"#,
          probes: CELLS, xls: Refused(X_STRUCT), xlsb: Refused(B_STRUCT) },
    Row { op: "add_conditional_format",
          batch: r#"[{"op":"add_conditional_format","sheet":"{S1}","range":"E1:E4","operator":"greaterThan","value":1,"fill":"FF0000"}]"#,
          probes: &[Probe::Elems(WS, "conditionalFormatting")], xls: Refused(X_EDIT), xlsb: Refused(B_EDIT) },
    Row { op: "set_cf_range",
          batch: r#"[{"op":"set_cf_range","sheet":"{S2}","from":"A1:B4","to":"A1:B5"}]"#,
          probes: &[Probe::Elems(WS, "conditionalFormatting")], xls: Refused(X_FAIL), xlsb: Refused(B_FAIL) },
    Row { op: "add_data_validation",
          batch: r#"[{"op":"add_data_validation","sheet":"{S1}","range":"E1:E4","type":"list","values":["Có","Không"]}]"#,
          probes: &[Probe::Elems(WS, "dataValidation")], xls: Refused(X_EDIT), xlsb: Refused(B_EDIT) },
    Row { op: "set_defined_name",
          batch: r#"[{"op":"set_defined_name","name":"Tong","refers_to":"={S2Q}!$A$1"}]"#,
          probes: &[Probe::Elems(WB, "definedName")], xls: Refused(X_EDIT), xlsb: Refused(B_EDIT) },
    Row { op: "delete_defined_name",
          batch: r#"[{"op":"set_defined_name","name":"Tong","refers_to":"={S2Q}!$A$1"},{"op":"delete_defined_name","name":"Tong"},{"op":"set_cells","sheet":"{S2}","cells":[{"ref":"E1","value":1}]}]"#,
          probes: &[Probe::Elems(WB, "definedName"), Probe::Cells], xls: Refused(X_EDIT), xlsb: Refused(B_EDIT) },
    Row { op: "resize_table",
          batch: r#"[{"op":"resize_table","table":"Bang1","ref":"A1:B5"}]"#,
          probes: &[Probe::Tags("xl/tables/", "table")], xls: Refused(X_FAIL), xlsb: Refused(B_FAIL) },
    Row { op: "add_table",
          batch: r#"[{"op":"set_cells","sheet":"{S2}","cells":[{"ref":"E1","value":"Tên"},{"ref":"E2","value":1}]},{"op":"add_table","sheet":"{S2}","range":"E1:E2"}]"#,
          probes: &[Probe::Parts("xl/tables/")], xls: Refused(X_EDIT), xlsb: Refused(B_EDIT) },
    Row { op: "refresh_pivot",
          batch: r#"[{"op":"refresh_pivot"}]"#,
          probes: &[Probe::Parts("xl/pivotTables/")], xls: Refused(X_FAIL), xlsb: Refused(B_FAIL) },
    Row { op: "create_pivot",
          batch: r#"[{"op":"set_cells","sheet":"{S2}","cells":[{"ref":"E1","value":"Vùng"},{"ref":"F1","value":"Số"},{"ref":"E2","value":"Bắc"},{"ref":"F2","value":3}]},{"op":"create_pivot","source":"{S2Q}!E1:F2","pivot":{"rows":["Vùng"],"values":["Số"]}}]"#,
          probes: &[Probe::Parts("xl/pivotTables/")], xls: Refused(X_EDIT), xlsb: Refused(B_EDIT) },
    Row { op: "add_chart",
          batch: r#"[{"op":"add_chart","sheet":"{S2}","anchor":"H2","series":[{"values":"{S2Q}!$A$1:$A$2"}]}]"#,
          probes: &[Probe::Parts("xl/charts/")], xls: Refused(X_EDIT), xlsb: Refused(B_EDIT) },
];

/// Every op of the xlsx vocabulary, so a new op cannot miss the table.
const OP_NAMES: &[&str] = &[
    "set_cells",
    "set_range",
    "clear_cells",
    "set_format",
    "copy_format",
    "set_cell_xf",
    "insert_rows",
    "delete_rows",
    "insert_cols",
    "delete_cols",
    "append_rows",
    "add_sheet",
    "rename_sheet",
    "delete_sheet",
    "copy_sheet",
    "move_sheet",
    "set_sheet_hidden",
    "set_tab_color",
    "set_col_width",
    "set_row_height",
    "grow_row_height",
    "set_default_size",
    "sort_range",
    "set_auto_filter",
    "set_freeze",
    "set_comment",
    "reply_comment",
    "resolve_comment",
    "delete_comment",
    "set_hyperlink",
    "delete_hyperlink",
    "set_page_setup",
    "merge_cells",
    "unmerge_cells",
    "insert_cells",
    "delete_cells",
    "move_references",
    "add_conditional_format",
    "set_cf_range",
    "add_data_validation",
    "set_defined_name",
    "delete_defined_name",
    "resize_table",
    "add_table",
    "refresh_pivot",
    "create_pivot",
    "add_chart",
];

/// The `op` tag of `op`, as serde writes it (kept in step with [`Op`] by the match: a new
/// variant does not compile until it is named here and given a row).
fn tag(op: &Op) -> &'static str {
    match op {
        Op::SetCells { .. } => "set_cells",
        Op::SetRange { .. } => "set_range",
        Op::ClearCells { .. } => "clear_cells",
        Op::SetFormat { .. } => "set_format",
        Op::CopyFormat { .. } => "copy_format",
        Op::SetCellXf { .. } => "set_cell_xf",
        Op::InsertRows { .. } => "insert_rows",
        Op::DeleteRows { .. } => "delete_rows",
        Op::InsertCols { .. } => "insert_cols",
        Op::DeleteCols { .. } => "delete_cols",
        Op::AppendRows { .. } => "append_rows",
        Op::AddSheet { .. } => "add_sheet",
        Op::RenameSheet { .. } => "rename_sheet",
        Op::DeleteSheet { .. } => "delete_sheet",
        Op::CopySheet { .. } => "copy_sheet",
        Op::MoveSheet { .. } => "move_sheet",
        Op::SetSheetHidden { .. } => "set_sheet_hidden",
        Op::SetTabColor { .. } => "set_tab_color",
        Op::SetColWidth { .. } => "set_col_width",
        Op::SetRowHeight { .. } => "set_row_height",
        Op::GrowRowHeight { .. } => "grow_row_height",
        Op::SetDefaultSize { .. } => "set_default_size",
        Op::SortRange { .. } => "sort_range",
        Op::SetAutoFilter { .. } => "set_auto_filter",
        Op::SetFreeze { .. } => "set_freeze",
        Op::SetComment { .. } => "set_comment",
        Op::ReplyComment(_) => "reply_comment",
        Op::ResolveComment(_) => "resolve_comment",
        Op::DeleteComment { .. } => "delete_comment",
        Op::SetHyperlink { .. } => "set_hyperlink",
        Op::DeleteHyperlink { .. } => "delete_hyperlink",
        Op::SetPageSetup { .. } => "set_page_setup",
        Op::MergeCells { .. } => "merge_cells",
        Op::UnmergeCells { .. } => "unmerge_cells",
        Op::InsertCells { .. } => "insert_cells",
        Op::DeleteCells { .. } => "delete_cells",
        Op::MoveReferences { .. } => "move_references",
        Op::AddConditionalFormat { .. } => "add_conditional_format",
        Op::SetCfRange { .. } => "set_cf_range",
        Op::AddDataValidation { .. } => "add_data_validation",
        Op::SetDefinedName { .. } => "set_defined_name",
        Op::DeleteDefinedName { .. } => "delete_defined_name",
        Op::ResizeTable { .. } => "resize_table",
        Op::AddTable { .. } => "add_table",
        Op::RefreshPivot { .. } => "refresh_pivot",
        Op::CreatePivot(_) => "create_pivot",
        Op::AddChart { .. } => "add_chart",
    }
}

fn fixture(fmt: Fmt) -> Vec<u8> {
    match fmt {
        Fmt::Xls => crate::xls::test_writer::sample_book(),
        Fmt::Xlsb => crate::xlsb::test_writer::rich(),
    }
}

fn fill(fmt: Fmt, batch: &str) -> String {
    let (s1, s2, n, note, link, merge, xf) = match fmt {
        Fmt::Xls => ("Sổ", "Data", "B1", "B1", "B1", "C1:D2", "17"),
        Fmt::Xlsb => ("Doanh thu", "Chi tiết", "B3", "A1", "C1", "A1:C1", "1"),
    };
    batch
        .replace("{S2Q}", &format!("'{s2}'"))
        .replace("{S1}", s1)
        .replace("{S2}", s2)
        .replace("{NOTE}", note)
        .replace("{LINK}", link)
        .replace("{MERGE}", merge)
        .replace("{XF}", xf)
        .replace("{N}", n)
}

fn convert(fmt: Fmt, bytes: &[u8]) -> Vec<u8> {
    match fmt {
        Fmt::Xls => crate::xls::convert(bytes).expect("convert .xls").xlsx,
        Fmt::Xlsb => crate::xlsb::convert(bytes).expect("convert .xlsb").xlsx,
    }
}

/// Removes every ` name="..."` attribute: ids the converter and the editor number apart.
fn strip_attr(s: &str, name: &str) -> String {
    let key = format!(" {name}=\"");
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find(&key) {
        out.push_str(&rest[..at]);
        let after = &rest[at + key.len()..];
        rest = after.find('"').map_or("", |end| &after[end + 1..]);
    }
    out.push_str(rest);
    out
}

/// Also drops what the converters write apart from the op's effect: a column's default
/// format (`style`) and whether a row height is automatic (`customHeight`; an automatic
/// height the edit grew is saved as a custom one).
fn normalize(s: &str) -> String {
    [
        "r:id",
        "Id",
        "sheetId",
        "xr:uid",
        "id",
        "personId",
        "dT",
        "style",
        "customHeight",
    ]
    .iter()
    .fold(s.to_string(), |acc, a| strip_attr(&acc, a))
}

/// The `<name ...>` start tags of `xml` (`whole`: through the matching end tag).
fn elements(xml: &str, name: &str, whole: bool) -> Vec<String> {
    let open = format!("<{name}");
    let close = format!("</{name}>");
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = xml[at..].find(&open) {
        let start = at + i;
        let next = xml[start + open.len()..].chars().next();
        if !matches!(next, Some(' ' | '>' | '/')) {
            at = start + open.len();
            continue;
        }
        let tag_end = xml[start..].find('>').map_or(xml.len(), |e| start + e + 1);
        let end = if whole && !xml[..tag_end].ends_with("/>") {
            xml[tag_end..]
                .find(&close)
                .map_or(xml.len(), |e| tag_end + e + close.len())
        } else {
            tag_end
        };
        out.push(normalize(&xml[start..end]));
        at = end;
    }
    out
}

fn probe(twin: &[u8], p: Probe) -> String {
    let parts = crate::xlsx::test_support::parts(twin);
    let texts = |prefix: &str| -> Vec<(String, String)> {
        parts
            .iter()
            .filter(|(k, _)| k.starts_with(prefix))
            .map(|(k, v)| (k.clone(), String::from_utf8_lossy(v).into_owned()))
            .collect()
    };
    match p {
        Probe::Cells | Probe::Styled => {
            let wb = Workbook::from_bytes(twin.to_vec()).expect("twin");
            let mut out = String::new();
            for name in wb.sheet_names() {
                out.push_str(&format!("[{name}]"));
                let sheet = wb.sheet(&name, Formulas::Cached).expect("sheet");
                for c in sheet.cells() {
                    let blank = matches!(c.value, crate::xlsx::read::Value::Empty);
                    if blank && c.formula.is_none() && (c.style == 0 || matches!(p, Probe::Cells)) {
                        continue;
                    }
                    out.push_str(&format!(" {},{}={:?}", c.row, c.col, c.value));
                    if let Some(f) = &c.formula {
                        out.push_str(&format!(" ={f}"));
                    }
                    if matches!(p, Probe::Styled) {
                        out.push_str(&format!(" s{}", c.style));
                    }
                }
            }
            out
        }
        Probe::Tags(prefix, name) | Probe::Elems(prefix, name) => texts(prefix)
            .iter()
            .map(|(k, x)| {
                let found = elements(x, name, matches!(p, Probe::Elems(..)));
                format!("{k}: {}", found.join(" "))
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Probe::Parts(prefix) => texts(prefix).len().to_string(),
    }
}

fn probes(twin: &[u8], ps: &[Probe]) -> String {
    ps.iter()
        .map(|p| probe(twin, *p))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The ops of `batch`, read from JSON as a host sends them.
fn parse(batch: &str) -> Result<Vec<Op>, String> {
    serde_json::from_str(batch).map_err(|e| e.to_string())
}

/// What one (format, op) did.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Saved,
    Refused(String),
    /// The save succeeded but the converted file does not show the change.
    Dropped(String),
    /// The op did not change what the probes read (a broken row).
    NoChange,
}

fn run(fmt: Fmt, row: &Row) -> Outcome {
    let input = fixture(fmt);
    let ops = parse(&fill(fmt, row.batch)).unwrap_or_else(|e| panic!("{}: bad batch: {e}", row.op));
    assert!(
        ops.iter().any(|o| tag(o) == row.op),
        "{}: the batch does not hold the op",
        row.op
    );
    let base = convert(fmt, &input);
    let res = match fmt {
        Fmt::Xls => edit_xls_bytes(&input, &ops),
        Fmt::Xlsb => edit_xlsb_bytes(&input, &ops),
    };
    let out = match res {
        Ok(out) => out,
        Err(e) => {
            eprintln!("{fmt:?} {}: {e}", row.op);
            return Outcome::Refused(e.code.to_string());
        }
    };
    let want = probes(&out.twin.bytes, row.probes);
    if want == probes(&base, row.probes) {
        return Outcome::NoChange;
    }
    let got = probes(&convert(fmt, &out.bytes), row.probes);
    if got == want {
        Outcome::Saved
    } else {
        Outcome::Dropped(format!("saved:\n{got}\nedit:\n{want}"))
    }
}

fn check(fmt: Fmt) {
    let mut table = BTreeMap::new();
    let mut bad = Vec::new();
    for row in ROWS {
        let want = match fmt {
            Fmt::Xls => row.xls,
            Fmt::Xlsb => row.xlsb,
        };
        let got = run(fmt, row);
        let ok = match (&got, want) {
            (Outcome::Saved, Saved) => true,
            (Outcome::Refused(c), Refused(w)) => c == w,
            _ => false,
        };
        table.insert(row.op, format!("{got:?}"));
        if !ok {
            bad.push(format!("{fmt:?} {}: want {want:?}, got {got:?}", row.op));
        }
    }
    for (op, got) in &table {
        eprintln!("{fmt:?}\t{op}\t{}", got.lines().next().unwrap_or(""));
    }
    assert!(bad.is_empty(), "{}", bad.join("\n\n"));
}

#[test]
fn the_table_names_every_op_once() {
    let rows: Vec<&str> = ROWS.iter().map(|r| r.op).collect();
    assert_eq!(rows, OP_NAMES, "one row per op, in table order");
}

#[test]
fn xls_ops_are_saved_or_refused_never_dropped() {
    check(Fmt::Xls);
}

#[test]
fn xlsb_ops_are_saved_or_refused_never_dropped() {
    check(Fmt::Xlsb);
}

/// Whole-column, whole-row and whole-sheet formats are column and row styles, which the
/// binary savers do not write yet: refused with the edit code, never saved without them.
#[test]
fn whole_axis_formats_are_refused_in_binary_books() {
    let batches = [
        r#"[{"op":"set_format","sheet":"{S1}","range":"B:B","style":{"bold":true}}]"#,
        r#"[{"op":"set_format","sheet":"{S1}","range":"A2:XFD2","style":{"italic":true}}]"#,
        r#"[{"op":"set_format","sheet":"{S1}","range":"A1:XFD1048576","style":{"fill":"FFFF00"}}]"#,
        r#"[{"op":"set_cell_xf","sheet":"{S1}","cells":[{"ref":"C:C","xf":{XF}}]}]"#,
        r#"[{"op":"copy_format","sheet":"{S1}","from":"{N}","to":"D:D"}]"#,
    ];
    for fmt in [Fmt::Xls, Fmt::Xlsb] {
        let input = fixture(fmt);
        for b in batches {
            let ops = parse(&fill(fmt, b)).unwrap();
            let res = match fmt {
                Fmt::Xls => edit_xls_bytes(&input, &ops),
                Fmt::Xlsb => edit_xlsb_bytes(&input, &ops),
            };
            let e = res.err().unwrap_or_else(|| panic!("{fmt:?} {b}: saved"));
            let want = match fmt {
                Fmt::Xls => X_EDIT,
                Fmt::Xlsb => B_EDIT,
            };
            assert_eq!(e.code, want, "{fmt:?} {b}: {}", e.reason);
            assert!(e.reason.contains("AxisFormats"), "{}", e.reason);
        }
    }
}

/// Deleting every row of a sheet empties it (one edit, not a million row deletions): the
/// binary savers either write the empty sheet or refuse with a stable code.
#[test]
fn clearing_a_sheet_in_binary_books_is_saved_or_refused() {
    let batch =
        r#"[{"op":"delete_rows","sheet":"{S2}","from":1,"count":1048576,"allow_ref_errors":true}]"#;
    for fmt in [Fmt::Xls, Fmt::Xlsb] {
        let input = fixture(fmt);
        let ops = parse(&fill(fmt, batch)).unwrap();
        let res = match fmt {
            Fmt::Xls => edit_xls_bytes(&input, &ops),
            Fmt::Xlsb => edit_xlsb_bytes(&input, &ops),
        };
        match res {
            Ok(out) => {
                let wb = Workbook::from_bytes(convert(fmt, &out.bytes)).unwrap();
                let sheet = wb.sheet(&fill(fmt, "{S2}"), Formulas::Cached).unwrap();
                let left = sheet.cells().count();
                eprintln!("{fmt:?}: saved, {left} cell(s) left");
                assert_eq!(left, 0, "{fmt:?}: cells left after a clear");
            }
            Err(e) => {
                eprintln!("{fmt:?}: refused {} ({})", e.code, e.reason);
                assert!(
                    e.code.ends_with("_unsupported"),
                    "{fmt:?}: {} {}",
                    e.code,
                    e.reason
                );
            }
        }
    }
}
