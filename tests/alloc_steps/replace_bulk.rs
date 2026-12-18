//! "Replace all" as one owner write, measured: the scan, the one `set_cells` op of every
//! replaced cell, the edit, the gate, and what a revision would keep (the file before and
//! after, and the changed-cell rows, at most 2 000).
//!
//! The input is the 100 000-row synthetic sheet; column B holds 2 000 codes `C-00001`, so
//! replacing `C-` by `K-` matches one cell per row and the scan's limit sets how many are
//! replaced (10 000, 50 000 or 100 000).

use amba_office::edit::edit_xlsx_bytes;
use amba_office::gate::verify_xlsx_edit;
use amba_office::numfmt::Locale;
use amba_office::xlsx::ops::Op;
use amba_office::xlsx::replace::{scan, Options, Outcome};
use amba_office::xlsx::view::ViewWorkbook;
use amba_office::xlsx::{apply::apply_ops, recalc::recalc, Workbook};

use super::{mb, Probe, Sample};

/// The A1 name of 0-based (`row`, `col`).
fn a1(row: u32, col: u32) -> String {
    let mut c = col + 1;
    let mut letters = Vec::new();
    while c > 0 {
        let r = (c - 1) % 26;
        letters.push(b'A' + r as u8);
        c = (c - 1) / 26;
    }
    letters.reverse();
    format!("{}{}", String::from_utf8(letters).unwrap(), row + 1)
}

/// The replace of `limit` cells on `input`, step by step.
pub(super) fn replace_cases(input: &[u8], limit: usize, out: &mut Vec<Sample>) {
    let tag = format!("replace {}k", limit / 1000);
    let p = Probe::start();
    let wb = ViewWorkbook::from_bytes(input.to_vec()).unwrap();
    let table = wb.style_table(Locale::default()).unwrap();
    let s = scan(
        &wb,
        &table,
        "Data",
        "C-",
        "K-",
        &Options::default(),
        None,
        limit,
    )
    .unwrap();
    let mut sample = p.finish(&format!("{tag} open + scan"));
    sample.note = format!("{} hits, capped {}", s.hits.len(), s.capped);
    out.push(sample);
    assert_eq!(s.replaced(), limit, "{tag}: one match per row");

    // What the host sends: one `set_cells` op of every replaced cell (text cells stay text).
    let p = Probe::start();
    let cells: Vec<serde_json::Value> = s
        .hits
        .iter()
        .filter_map(|h| match &h.outcome {
            Outcome::Replace(t) => Some(serde_json::json!({
                "ref": a1(h.row, h.col),
                "value": t.strip_prefix('\'').unwrap_or(t),
            })),
            Outcome::Skipped => None,
        })
        .collect();
    let op: Op = serde_json::from_value(serde_json::json!({
        "op": "set_cells", "sheet": "Data", "cells": cells,
    }))
    .unwrap();
    drop((s, wb, table));
    out.push(p.finish(&format!("{tag} build 1 set_cells op")));

    // The edit's steps first (open, apply, recalc, save), then the whole edit as the host runs it.
    let p = Probe::start();
    let mut wb = Workbook::open(input.to_vec()).unwrap();
    out.push(p.finish(&format!("{tag}  edit: open")));
    let p = Probe::start();
    apply_ops(&mut wb, std::slice::from_ref(&op)).unwrap();
    out.push(p.finish(&format!("{tag}  edit: apply_ops")));
    let p = Probe::start();
    recalc(&mut wb).unwrap();
    out.push(p.finish(&format!("{tag}  edit: recalc")));
    let p = Probe::start();
    drop(wb.save().unwrap());
    out.push(p.finish(&format!("{tag}  edit: save")));

    let p = Probe::start();
    let edited = edit_xlsx_bytes(input, std::slice::from_ref(&op)).unwrap();
    let mut sample = p.finish(&format!("{tag} edit_xlsx_bytes"));
    sample.note = format!(
        "out {} MB, recalc {}",
        mb(edited.bytes.len() as f64),
        edited.recalc.updated
    );
    out.push(sample);
    drop(op);

    let p = Probe::start();
    let gate = verify_xlsx_edit(input, &edited.bytes, &edited.scope);
    let mut sample = p.finish(&format!("{tag} verify_xlsx_edit"));
    sample.note = format!("ok {}, {} changed cells", gate.ok, gate.changed_cells.len());
    out.push(sample);
    assert!(gate.ok, "{tag}: {:?}", gate.problems);
    // The gate lists at most 2 000 changed cells for the revision's diff.
    assert_eq!(gate.changed_cells.len(), limit.min(2_000));

    // The revision keeps the file before and after plus the cell diff rows.
    let p = Probe::start();
    let diff = serde_json::to_vec(&gate.changed_cells).unwrap();
    let mut sample = p.finish(&format!("{tag} revision cell diff json"));
    sample.note = format!(
        "diff {} MB + before {} MB + after {} MB",
        mb(diff.len() as f64),
        mb(input.len() as f64),
        mb(edited.bytes.len() as f64)
    );
    out.push(sample);
}
