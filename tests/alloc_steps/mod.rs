//! The xlsx edit and its verification gate, measured whole and step by step.
//!
//! The steps replay what `edit_xlsx_bytes` and `verify_xlsx_edit` do, one after another,
//! through the public API, so each step's own peak shows where the memory goes. The gate's
//! private expected-model step (the original model with the declared cells replaced) is left
//! out; the diff runs on the original model.

use std::io::Cursor;

use amba_office::edit::edit_xlsx_bytes;
use amba_office::gate::verify_xlsx_edit;
use amba_office::verifier::{checks, model_xlsx, package, wellformed};
use amba_office::xlsx::ops::Op;
use amba_office::xlsx::{apply::apply_ops, recalc::recalc, Workbook};
use calamine::{open_workbook_from_rs, Reader, Xlsx};

use super::{mb, Probe, Sample};

fn one_cell() -> Op {
    serde_json::from_value(serde_json::json!({
        "op": "set_cells",
        "sheet": "Data",
        "cells": [{ "ref": "C5", "value": 42 }],
    }))
    .unwrap()
}

/// The whole edit and the whole gate on `input` (one cell set); with `steps`, their steps too.
pub(super) fn edit_gate_cases(tag: &str, input: &[u8], steps: bool, out: &mut Vec<Sample>) {
    let p = Probe::start();
    let edited = edit_xlsx_bytes(input, &[one_cell()]).unwrap();
    let mut s = p.finish(&format!("{tag} edit_xlsx_bytes (1 cell)"));
    s.note = format!("out {} MB", mb(edited.bytes.len() as f64));
    out.push(s);
    let p = Probe::start();
    let gate = verify_xlsx_edit(input, &edited.bytes, &edited.scope);
    let mut s = p.finish(&format!("{tag} verify_xlsx_edit"));
    s.note = format!("ok {}", gate.ok);
    out.push(s);
    assert!(
        gate.ok,
        "{tag}: the gate rejected a plain edit: {:?}",
        gate.problems
    );
    if steps {
        edit_steps(tag, input, out);
        gate_steps(tag, input, &edited.bytes, out);
    }
}

fn step<T>(out: &mut Vec<Sample>, case: String, f: impl FnOnce() -> T) -> T {
    let p = Probe::start();
    let v = f();
    out.push(p.finish(&case));
    v
}

fn edit_steps(tag: &str, input: &[u8], out: &mut Vec<Sample>) {
    let mut wb = step(out, format!("{tag}  edit: open"), || {
        Workbook::open(input.to_vec()).unwrap()
    });
    step(out, format!("{tag}  edit: apply_ops"), || {
        apply_ops(&mut wb, &[one_cell()]).unwrap()
    });
    step(out, format!("{tag}  edit: recalc"), || {
        recalc(&mut wb).unwrap()
    });
    let bytes = step(out, format!("{tag}  edit: save"), || wb.save().unwrap());
    drop(bytes);
}

fn gate_steps(tag: &str, orig_bytes: &[u8], out_bytes: &[u8], out: &mut Vec<Sample>) {
    let (orig, after) = step(out, format!("{tag}  gate: read_all x2"), || {
        (
            package::read_all(orig_bytes).unwrap(),
            package::read_all(out_bytes).unwrap(),
        )
    });
    step(out, format!("{tag}  gate: well-formed + structure"), || {
        for (name, b) in &after {
            if orig.get(name) != Some(b) && wellformed::is_xml_part(name) {
                wellformed::check(b).unwrap();
            }
        }
        checks::structure_issues(&after)
    });
    step(out, format!("{tag}  gate: calamine pass"), || {
        let mut wb = open_workbook_from_rs::<Xlsx<_>, _>(Cursor::new(out_bytes.to_vec())).unwrap();
        for name in wb.sheet_names().to_vec() {
            let _ = wb.worksheet_range(&name);
            let _ = wb.worksheet_formula(&name);
        }
    });
    let o = step(
        out,
        format!("{tag}  gate: model load + pack (original)"),
        || {
            let mut o = model_xlsx::load(&orig).unwrap();
            for s in &mut o.sheets {
                s.cells = std::mem::take(&mut s.cells).into_iter().collect();
            }
            o
        },
    );
    drop(orig);
    let a = step(out, format!("{tag}  gate: model load (output)"), || {
        model_xlsx::load(&after).unwrap()
    });
    drop(after);
    step(out, format!("{tag}  gate: diff"), || {
        model_xlsx::diff(&o, &a, &[], &[])
    });
}
