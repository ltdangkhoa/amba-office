//! Edit-op truth table for `.doc`: every docx op runs on a synthetic document through
//! [`edit_doc_with`], the entry point the host uses. Each op either saves, and the saved file
//! converted again shows the edited twin (the gate's own comparison: body blocks, section
//! properties, stories, notes, comments, lists and every other part), or is refused with a
//! stable code. A save that succeeds while the file lacks the change fails the test.

use serde_json::Value;

use super::super::test_writer::{sample_doc, tables_doc, write, Pieces};
use super::gate::{bookmark_ids, comparable};
use crate::docx::ops::{parse_ops, Op};
use crate::edit_docx::{edit_doc_with, edit_docx_bytes};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Want {
    Saved,
    Refused(&'static str),
}
use Want::{Refused, Saved};

/// One op: its name, the batch and the outcome it must give.
struct Row {
    op: &'static str,
    batch: &'static str,
    want: Want,
}

/// The tables fixture (two sections, a table, lists, a header and a footer), or the sample
/// made one section for the ops that refuse to merge sections.
fn fixture(op: &str) -> Vec<u8> {
    match op {
        "replace_section" | "replace_body" => {
            let mut doc = sample_doc(Pieces::Unicode);
            for p in &mut doc.paras {
                if p.end == 0x0C {
                    p.end = 0x0D;
                }
            }
            doc.sections.truncate(1);
            write(&doc)
        }
        _ => write(&tables_doc()),
    }
}

#[rustfmt::skip]
const ROWS: &[Row] = &[
    Row { op: "replace_text", want: Saved,
          batch: r#"[{"op":"replace_text","find":"Tóm tắt","replace":"Tổng kết"}]"# },
    Row { op: "set_text", want: Saved,
          batch: r#"[{"op":"set_text","block":3,"text":"Tóm tắt năm"}]"# },
    Row { op: "insert_blocks", want: Saved,
          batch: r#"[{"op":"insert_blocks","block":3,"position":"after","blocks":["Đoạn mới"]}]"# },
    Row { op: "delete_blocks", want: Saved,
          batch: r#"[{"op":"delete_blocks","block":3}]"# },
    Row { op: "replace_section", want: Saved,
          batch: r#"[{"op":"replace_section","heading":"Báo cáo quý","blocks":["Mục mới"]}]"# },
    Row { op: "replace_body", want: Saved,
          batch: r#"[{"op":"replace_body","blocks":["Chỉ một đoạn"]}]"# },
    Row { op: "set_style", want: Saved,
          batch: r#"[{"op":"set_style","block":3,"style":"heading 1"}]"# },
    Row { op: "set_cell", want: Saved,
          batch: r#"[{"op":"set_cell","table":1,"row":2,"col":2,"text":"121"}]"# },
    Row { op: "set_table", want: Saved,
          batch: r#"[{"op":"set_table","table":1,"start_row":2,"start_col":2,"rows":[["7","8"]]}]"# },
    Row { op: "add_table_rows", want: Saved,
          batch: r#"[{"op":"add_table_rows","table":1,"rows":[["Chi phí","80","90"]],"after":2}]"# },
    Row { op: "delete_table_rows", want: Saved,
          batch: r#"[{"op":"delete_table_rows","table":1,"from":3}]"# },
    Row { op: "set_header", want: Saved,
          batch: r#"[{"op":"set_header","text":"Đầu trang mới","section":1}]"# },
    Row { op: "set_footer", want: Saved,
          batch: r#"[{"op":"set_footer","text":"Chân trang mới","section":1}]"# },
    Row { op: "update_fields", want: Refused("doc_edit_unsupported"),
          batch: r#"[{"op":"set_text","block":3,"text":"Tóm tắt năm"},{"op":"update_fields"}]"# },
    Row { op: "set_page", want: Refused("doc_section_unsupported"),
          batch: r#"[{"op":"set_page","section":1,"size":"Letter","margins_mm":{"top":30}}]"# },
    Row { op: "set_page", want: Refused("doc_section_unsupported"),
          batch: r#"[{"op":"set_page","orientation":"portrait"}]"# },
    Row { op: "format_paragraphs", want: Saved,
          batch: r#"[{"op":"format_paragraphs","target":{"block":3},"align":"center","space_after_pt":6}]"# },
    Row { op: "format_runs", want: Saved,
          batch: r#"[{"op":"format_runs","target":{"block":3},"bold":true,"color":"C00000"}]"# },
    Row { op: "insert_page_break", want: Saved,
          batch: r#"[{"op":"insert_page_break","before_block":3}]"# },
];

/// The `op` tag of `op` (a new variant does not compile until it is named here and given
/// a row).
fn tag(op: &Op) -> &'static str {
    match op {
        Op::ReplaceText { .. } => "replace_text",
        Op::SetText { .. } => "set_text",
        Op::InsertBlocks { .. } => "insert_blocks",
        Op::DeleteBlocks { .. } => "delete_blocks",
        Op::ReplaceSection { .. } => "replace_section",
        Op::ReplaceBody { .. } => "replace_body",
        Op::SetStyle { .. } => "set_style",
        Op::SetCell { .. } => "set_cell",
        Op::SetTable { .. } => "set_table",
        Op::AddTableRows { .. } => "add_table_rows",
        Op::DeleteTableRows { .. } => "delete_table_rows",
        Op::SetHeader { .. } => "set_header",
        Op::SetFooter { .. } => "set_footer",
        Op::UpdateFields { .. } => "update_fields",
        Op::SetPage { .. } => "set_page",
        Op::FormatParagraphs { .. } => "format_paragraphs",
        Op::FormatRuns { .. } => "format_runs",
        Op::InsertPageBreak { .. } => "insert_page_break",
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Saved,
    Refused(String),
    Dropped(String),
    NoChange,
}

fn run(row: &Row) -> Outcome {
    let input = fixture(row.op);
    let v: Value = serde_json::from_str(row.batch).expect("batch");
    let ops = parse_ops(&v).unwrap_or_else(|e| panic!("{}: {e}", row.op));
    assert!(
        ops.iter().any(|o| tag(o) == row.op),
        "{}: no such op",
        row.op
    );
    let base = crate::doc::convert(&input).expect("convert").docx;
    let out = match edit_doc_with(
        &input,
        |twin| edit_docx_bytes(twin, &ops, false, None, false),
        |_| {},
    ) {
        Ok(out) => out,
        Err(e) => {
            eprintln!("{}: {e}", row.op);
            return Outcome::Refused(e.code.to_string());
        }
    };
    let edited = &out.edited.bytes;
    let want = comparable(edited, None).expect("edited");
    if want == comparable(&base, None).expect("base") {
        let doc = |b: &[u8]| crate::docx::test_support::part_text(b, "word/document.xml");
        if doc(edited) != doc(&base) {
            let again = crate::doc::convert(&out.bytes).expect("saved").docx;
            eprintln!(
                "BLIND base:\n{}\nedit:\n{}\nsaved:\n{}",
                doc(&base),
                doc(edited),
                doc(&again)
            );
        }
        return Outcome::NoChange;
    }
    let again = crate::doc::convert(&out.bytes).expect("saved").docx;
    let got = comparable(&again, Some(&bookmark_ids(edited))).expect("saved");
    if got == want {
        Outcome::Saved
    } else {
        Outcome::Dropped(format!("saved {:?}\nedit {:?}", got.0, want.0))
    }
}

#[test]
fn the_table_has_every_op() {
    let all = [
        "replace_text",
        "set_text",
        "insert_blocks",
        "delete_blocks",
        "replace_section",
        "replace_body",
        "set_style",
        "set_cell",
        "set_table",
        "add_table_rows",
        "delete_table_rows",
        "set_header",
        "set_footer",
        "update_fields",
        "set_page",
        "format_paragraphs",
        "format_runs",
        "insert_page_break",
    ];
    let rows: std::collections::BTreeSet<&str> = ROWS.iter().map(|r| r.op).collect();
    assert_eq!(rows, all.into_iter().collect());
}

#[test]
fn doc_ops_are_saved_or_refused_never_dropped() {
    let mut bad = Vec::new();
    for row in ROWS {
        let got = run(row);
        eprintln!("Doc\t{}\t{got:?}", row.op);
        let ok = match (&got, row.want) {
            (Outcome::Saved, Saved) => true,
            (Outcome::Refused(c), Refused(w)) => c == w,
            _ => false,
        };
        if !ok {
            bad.push(format!("{}: want {:?}, got {got:?}", row.op, row.want));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n\n"));
}
