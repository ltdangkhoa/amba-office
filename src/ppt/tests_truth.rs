//! Edit-op truth table for `.ppt`: every pptx op runs on the synthetic sample deck through
//! [`crate::edit_pptx::edit_ppt_with`], the entry point the host uses. Each op either saves,
//! and the saved deck converted again reads like the edited twin (every slide's shapes with
//! their boxes, text, notes, layout and the rest of their XML), or is refused with a stable
//! code. A save that succeeds while the deck lacks the change fails the test.

use super::test_writer::sample;
use super::tests_save::{run, slides};
use super::twin;
use crate::pptx::ops::{parse_ops, Op};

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

const SHAPES: &str = "ppt_shape_unsupported";
const FAILED: &str = "ppt_edit_failed";

#[rustfmt::skip]
const ROWS: &[Row] = &[
    Row { op: "set_text", want: Saved,
          batch: r#"[{"op":"set_text","slide":1,"placeholder":"title","text":"Doanh thu năm"}]"# },
    Row { op: "replace_text", want: Saved,
          batch: r#"[{"op":"set_text","slide":1,"placeholder":"title","text":"Doanh thu năm"},{"op":"replace_text","slide":1,"find":"năm","replace":"quý"}]"# },
    Row { op: "set_notes", want: Saved,
          batch: r#"[{"op":"set_notes","slide":1,"text":"Ghi chú mới"}]"# },
    Row { op: "add_slide", want: Saved,
          batch: r#"[{"op":"add_slide","layout":1,"position":2}]"# },
    Row { op: "duplicate_slide", want: Refused(SHAPES),
          batch: r#"[{"op":"duplicate_slide","slide":1}]"# },
    Row { op: "delete_slide", want: Saved,
          batch: r#"[{"op":"delete_slide","slide":3}]"# },
    Row { op: "move_slide", want: Saved,
          batch: r#"[{"op":"move_slide","slide":3,"to":1}]"# },
    // The sample deck has one layout, so the op itself fails.
    Row { op: "change_layout", want: Refused(FAILED),
          batch: r#"[{"op":"change_layout","slide":2,"layout":1}]"# },
    Row { op: "delete_shape", want: Refused(SHAPES),
          batch: r#"[{"op":"delete_shape","slide":2,"shape_id":2}]"# },
    Row { op: "duplicate_shape", want: Refused(SHAPES),
          batch: r#"[{"op":"duplicate_shape","slide":2,"shape_id":2}]"# },
    Row { op: "paste_shapes", want: Refused(SHAPES),
          batch: r#"[{"op":"paste_shapes","slide":1,"from_slide":2,"shape_ids":[2]}]"# },
    Row { op: "set_shape_order", want: Refused(SHAPES),
          batch: r#"[{"op":"set_shape_order","slide":2,"shape_id":2,"to":"front"}]"# },
    Row { op: "set_shape_xfrm", want: Saved,
          batch: r#"[{"op":"set_shape_xfrm","slide":2,"shape_id":2,"x":1587500,"y":793750,"cx":3175000,"cy":1587500,"rot":5400000}]"# },
    Row { op: "set_table", want: Refused(SHAPES),
          batch: r#"[{"op":"set_table","slide":3,"rows":[["Mới"]]}]"# },
    Row { op: "add_table_rows", want: Refused(SHAPES),
          batch: r#"[{"op":"add_table_rows","slide":3,"rows":[["a","b"]]}]"# },
    Row { op: "delete_table_rows", want: Refused(SHAPES),
          batch: r#"[{"op":"delete_table_rows","slide":3,"from":2}]"# },
    Row { op: "add_table_columns", want: Refused(SHAPES),
          batch: r#"[{"op":"add_table_columns","slide":3}]"# },
    Row { op: "delete_table_columns", want: Refused(SHAPES),
          batch: r#"[{"op":"delete_table_columns","slide":3,"from":2}]"# },
    Row { op: "add_table", want: Refused(SHAPES),
          batch: r#"[{"op":"add_table","slide":1,"rows":[["a","b"]],"x":457200,"y":457200,"cx":3000000,"cy":800000}]"# },
    Row { op: "set_chart_data", want: Refused(FAILED),
          batch: r#"[{"op":"set_chart_data","slide":1,"series":[{"name":"S","values":[1]}]}]"# },
    Row { op: "set_data_labels", want: Refused(FAILED),
          batch: r#"[{"op":"set_data_labels","slide":1,"show_value":true}]"# },
    Row { op: "add_chart", want: Refused(SHAPES),
          batch: r#"[{"op":"add_chart","slide":1,"categories":["A","B"],"series":[{"name":"S","values":[1,2]}],"x":457200,"y":457200,"cx":3000000,"cy":2000000}]"# },
    Row { op: "set_picture", want: Refused(FAILED),
          batch: r#"[{"op":"set_picture","slide":2,"shape_id":3,"image":"hinh.png"}]"# },
    Row { op: "add_picture", want: Refused(FAILED),
          batch: r#"[{"op":"add_picture","slide":1,"image":"hinh.png","x":457200,"y":457200,"cx":914400,"cy":914400}]"# },
];

/// The `op` tag of `op` (a new variant does not compile until it is named here and given
/// a row).
fn tag(op: &Op) -> &'static str {
    match op {
        Op::SetText { .. } => "set_text",
        Op::ReplaceText { .. } => "replace_text",
        Op::SetNotes { .. } => "set_notes",
        Op::AddSlide { .. } => "add_slide",
        Op::DuplicateSlide { .. } => "duplicate_slide",
        Op::DeleteSlide { .. } => "delete_slide",
        Op::MoveSlide { .. } => "move_slide",
        Op::ChangeLayout { .. } => "change_layout",
        Op::DeleteShape { .. } => "delete_shape",
        Op::DuplicateShape { .. } => "duplicate_shape",
        Op::PasteShapes { .. } => "paste_shapes",
        Op::SetShapeOrder { .. } => "set_shape_order",
        Op::SetShapeXfrm { .. } => "set_shape_xfrm",
        Op::SetTable { .. } => "set_table",
        Op::AddTableRows { .. } => "add_table_rows",
        Op::DeleteTableRows { .. } => "delete_table_rows",
        Op::AddTableColumns { .. } => "add_table_columns",
        Op::DeleteTableColumns { .. } => "delete_table_columns",
        Op::AddTable { .. } => "add_table",
        Op::SetChartData { .. } => "set_chart_data",
        Op::SetDataLabels { .. } => "set_data_labels",
        Op::AddChart { .. } => "add_chart",
        Op::SetPicture { .. } => "set_picture",
        Op::AddPicture { .. } => "add_picture",
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Saved,
    Refused(String),
    Dropped(String),
    NoChange,
}

fn outcome(row: &Row) -> Outcome {
    let input = sample(false);
    let v: serde_json::Value = serde_json::from_str(row.batch).expect("batch");
    let ops = parse_ops(&v).unwrap_or_else(|e| panic!("{}: {e}", row.op));
    assert!(
        ops.iter().any(|o| tag(o) == row.op),
        "{}: no such op",
        row.op
    );
    let base = unnumbered(slides(&input));
    let out = match run(&input, v) {
        Ok(out) => out,
        Err(e) => {
            eprintln!("{}: {}: {}", row.op, e.code, e.reason);
            return Outcome::Refused(e.code.to_string());
        }
    };
    let want = unnumbered(twin::read(&out.twin).expect("edited twin"));
    if want == base {
        return Outcome::NoChange;
    }
    let got = unnumbered(slides(&out.bytes));
    if got == want {
        Outcome::Saved
    } else {
        Outcome::Dropped(diff(&got, &want))
    }
}

/// `deck` without its slide ids, which the compacting save numbers afresh.
fn unnumbered(mut deck: Vec<twin::Slide>) -> Vec<twin::Slide> {
    for s in &mut deck {
        s.id = 0;
    }
    deck
}

/// Where two decks first differ, for the failure message.
fn diff(got: &[twin::Slide], want: &[twin::Slide]) -> String {
    if got.len() != want.len() {
        return format!("{} slides saved, the edit has {}", got.len(), want.len());
    }
    for (k, (a, b)) in got.iter().zip(want).enumerate() {
        let parts = [
            ("id", format!("{:?}", a.id), format!("{:?}", b.id)),
            (
                "shapes",
                format!("{:?}", a.shapes),
                format!("{:?}", b.shapes),
            ),
            ("notes", format!("{:?}", a.notes), format!("{:?}", b.notes)),
            (
                "layout",
                format!("{:?}", a.layout),
                format!("{:?}", b.layout),
            ),
        ];
        if let Some((what, x, y)) = parts.into_iter().find(|p| p.1 != p.2) {
            let at = x.bytes().zip(y.bytes()).take_while(|(p, q)| p == q).count();
            let from = (0..=at.saturating_sub(80))
                .rev()
                .find(|i| x.is_char_boundary(*i) && y.is_char_boundary(*i))
                .unwrap_or(0);
            let cut = |v: &str| v[from..].chars().take(300).collect::<String>();
            return format!(
                "slide {}: {what}: saved {} | edit {}",
                k + 1,
                cut(&x),
                cut(&y)
            );
        }
    }
    String::new()
}

#[test]
fn the_table_has_every_op() {
    let all = [
        "set_text",
        "replace_text",
        "set_notes",
        "add_slide",
        "duplicate_slide",
        "delete_slide",
        "move_slide",
        "change_layout",
        "delete_shape",
        "duplicate_shape",
        "paste_shapes",
        "set_shape_order",
        "set_shape_xfrm",
        "set_table",
        "add_table_rows",
        "delete_table_rows",
        "add_table_columns",
        "delete_table_columns",
        "add_table",
        "set_chart_data",
        "set_data_labels",
        "add_chart",
        "set_picture",
        "add_picture",
    ];
    let rows: std::collections::BTreeSet<&str> = ROWS.iter().map(|r| r.op).collect();
    assert_eq!(rows, all.into_iter().collect());
}

#[test]
fn ppt_ops_are_saved_or_refused_never_dropped() {
    let mut bad = Vec::new();
    for row in ROWS {
        let got = outcome(row);
        eprintln!("Ppt\t{}\t{got:?}", row.op);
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

/// The binary gate's round trip compares each slide shape's look (fill, line, geometry,
/// flips), not only its box and text: a twin whose rectangle became an ellipse does not match
/// the saved deck.
#[test]
fn the_binary_gate_rejects_a_slide_shape_that_lost_its_look() {
    let input = sample(false);
    let e = run(
        &input,
        serde_json::json!([{ "op": "set_shape_xfrm", "slide": 2, "shape_id": 2, "x": 1_587_500 }]),
    )
    .unwrap();
    let base = super::convert(&input).unwrap();
    let ok = crate::gate_bin::verify_ppt_save(&input, &base, &e.twin, &e.bytes, &e.scope);
    assert!(ok.ok, "{:?}", ok.problems);
    let parts: Vec<(String, Vec<u8>)> = crate::pptx::test_support::parts(&e.twin)
        .into_iter()
        .map(|(name, bytes)| {
            if name == "ppt/slides/slide2.xml" {
                let xml = String::from_utf8(bytes).unwrap();
                assert!(xml.contains("prst=\"rect\""), "{xml}");
                (
                    name,
                    xml.replacen("prst=\"rect\"", "prst=\"ellipse\"", 1)
                        .into_bytes(),
                )
            } else {
                (name, bytes)
            }
        })
        .collect();
    let twin = crate::xlsb::test_writer::zip_parts(&parts);
    let r = crate::gate_bin::verify_ppt_save(&input, &base, &twin, &e.bytes, &e.scope);
    assert!(
        r.problems.iter().any(|p| p.contains("lost properties")),
        "{:?}",
        r.problems
    );
}
