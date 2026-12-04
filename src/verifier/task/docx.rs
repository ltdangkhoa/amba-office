//! docx expectations + block-level fidelity diff.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::{docx_edits, TaskResult};
use crate::verifier::model_doc::{self, Block, Para};
use crate::verifier::revisions;

type Parts = BTreeMap<String, Vec<u8>>;

fn para_pairs(blocks: &[Block]) -> Vec<(String, String)> {
    blocks
        .iter()
        .filter_map(|b| {
            if let Block::P(p) = b {
                Some((p.style.clone(), p.text.clone()))
            } else {
                None
            }
        })
        .collect()
}

pub(super) fn verify_docx(orig: &Parts, out: &Parts, spec: &Value, r: &mut TaskResult) {
    let o = match model_doc::load_docx(orig) {
        Ok(m) => m,
        Err(e) => {
            r.notes
                .push(format!("original does not load as a document model: {e}"));
            return;
        }
    };
    let ex = &spec["expect"];
    // Tracked changes: the marks must be there, and "accept all" must give the expected result.
    let accepted;
    let out = if let Some(tc) = ex.get("tracked_changes") {
        let marks = revisions::marks(out);
        let ins_del = marks
            .iter()
            .filter(|m| matches!(m.kind.as_str(), "ins" | "del"))
            .count();
        if ins_del == 0 {
            r.expectation_failures
                .push("no tracked changes (w:ins / w:del) in the output".into());
        }
        if let Some(author) = tc["author"].as_str() {
            let others: BTreeSet<&str> = marks
                .iter()
                .filter(|m| m.author != author)
                .map(|m| m.author.as_str())
                .collect();
            if !others.is_empty() {
                r.expectation_failures.push(format!(
                    "tracked changes by {others:?}, expected author {author:?}"
                ));
            }
        }
        accepted = revisions::accept_all(out);
        &accepted
    } else {
        out
    };
    let a = match model_doc::load_docx(out) {
        Ok(m) => m,
        Err(e) => {
            r.expectation_failures.push(format!("does not open: {e}"));
            return;
        }
    };
    let mut expected = o.blocks.clone();
    if let Some(rs) = ex.get("replace_section") {
        let heading = rs["heading"].as_str().unwrap();
        let Some(hi) = expected
            .iter()
            .position(|b| matches!(b, Block::P(p) if p.text == heading))
        else {
            r.expectation_failures.push(format!(
                "task spec: heading {heading:?} not in the original"
            ));
            return;
        };
        let level = if let Block::P(p) = &expected[hi] {
            p.style.clone()
        } else {
            unreachable!()
        };
        let end = expected[hi + 1..]
            .iter()
            .position(|b| matches!(b, Block::P(p) if p.style == level))
            .map(|i| hi + 1 + i)
            .unwrap_or(expected.len());
        let removed: Vec<Block> = expected.drain(hi + 1..end).collect();
        let new: Vec<(String, String)> = rs["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| {
                (
                    b[0].as_str().unwrap().to_string(),
                    b[1].as_str().unwrap().to_string(),
                )
            })
            .collect();
        // Actual blocks in the replaced region
        let ahi = a
            .blocks
            .iter()
            .position(|b| matches!(b, Block::P(p) if p.text == heading));
        let Some(ahi) = ahi else {
            r.expectation_failures.push("heading missing".into());
            return;
        };
        let aend = a.blocks[ahi + 1..]
            .iter()
            .position(|b| matches!(b, Block::P(p) if p.style == level))
            .map(|i| ahi + 1 + i)
            .unwrap_or(a.blocks.len());
        let got = para_pairs(&a.blocks[ahi + 1..aend]);
        if got != new {
            r.expectation_failures
                .push(format!("section body: expected {new:?} got {got:?}"));
        }
        // Formatting consistency of the new paragraphs vs. originals of the same style.
        for b in &a.blocks[ahi + 1..aend] {
            if let Block::P(p) = b {
                let peers: Vec<&Para> = removed
                    .iter()
                    .filter_map(|x| if let Block::P(q) = x { Some(q) } else { None })
                    .filter(|q| q.style == p.style)
                    .collect();
                if !peers.is_empty() && !peers.iter().any(|q| q.ppr == p.ppr) {
                    r.expectation_failures
                        .push(format!("new '{}' paragraph has different paragraph properties than the original {} paragraphs", p.style, p.style));
                }
                let peer_rprs: Vec<&String> = peers
                    .iter()
                    .flat_map(|q| q.runs.iter().map(|x| &x.0))
                    .collect();
                if !peers.is_empty() && p.runs.iter().any(|x| !peer_rprs.contains(&&x.0)) {
                    r.notes.push(format!(
                        "new '{}' paragraph uses run formatting not seen in the replaced section",
                        p.style
                    ));
                }
            }
        }
        let tail: Vec<Block> = expected.drain(hi + 1..).collect();
        let a_new: Vec<Block> = a.blocks[ahi + 1..aend].to_vec();
        expected.extend(a_new);
        expected.extend(tail);
    }
    if let Some(ti) = ex.get("table_insert_row") {
        let idx = ti["table"].as_u64().unwrap() as usize;
        let at = ti["at"].as_u64().unwrap() as usize;
        let from = ti["clone_from"].as_u64().unwrap() as usize;
        let texts: Vec<String> = ti["cells"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        // independent assertion on the output table
        let got_row: Option<Vec<String>> = a
            .blocks
            .iter()
            .filter_map(|b| {
                if let Block::Table { rows, .. } = b {
                    Some(rows)
                } else {
                    None
                }
            })
            .nth(idx)
            .and_then(|rows| rows.get(at))
            .map(|row| {
                row.iter()
                    .map(|c| c.1.iter().map(|p| p.text.clone()).collect::<String>())
                    .collect()
            });
        if got_row.as_ref() != Some(&texts) {
            r.expectation_failures.push(format!(
                "table {idx} row {at}: expected {texts:?} got {got_row:?}"
            ));
        }
        let mut n = 0;
        for b in expected.iter_mut() {
            if let Block::Table { rows, .. } = b {
                if n == idx {
                    let mut row = rows[from].clone();
                    for (cell, t) in row.iter_mut().zip(&texts) {
                        let p = &mut cell.1[0];
                        p.text = t.clone();
                        let rpr = p.runs.first().map(|x| x.0.clone()).unwrap_or_default();
                        p.runs = if t.is_empty() {
                            vec![]
                        } else {
                            vec![(rpr, t.clone())]
                        };
                    }
                    rows.insert(at, row);
                }
                n += 1;
            }
        }
    }
    let mut hf = o.hf.clone();
    let hf_req = docx_edits::apply(&a, out, ex, &mut expected, &mut hf, r);
    // Compare block by block
    if expected.len() != a.blocks.len() {
        r.fidelity_diffs.push(format!(
            "block count: expected {} got {}",
            expected.len(),
            a.blocks.len()
        ));
    }
    let mut shown = 0;
    for (i, (e, g)) in expected.iter().zip(a.blocks.iter()).enumerate() {
        if e != g {
            shown += 1;
            if shown <= 8 {
                let desc = match (e, g) {
                    (Block::P(x), Block::P(y)) => {
                        let mut w = vec![];
                        if x.style != y.style {
                            w.push(format!("style {} -> {}", x.style, y.style));
                        }
                        if x.text != y.text {
                            w.push(format!("text {:?} -> {:?}", x.text, y.text));
                        }
                        if x.ppr != y.ppr {
                            w.push("paragraph properties".into());
                        }
                        if x.runs != y.runs && x.text == y.text {
                            w.push("run formatting".into());
                        }
                        if x.fields != y.fields {
                            w.push(format!("fields {:?} -> {:?}", x.fields, y.fields));
                        }
                        format!(
                            "paragraph {i} ({:?}): {}",
                            x.text.chars().take(30).collect::<String>(),
                            w.join(", ")
                        )
                    }
                    (Block::Table { rows: x, tblpr: tx }, Block::Table { rows: y, tblpr: ty }) => {
                        let mut w = vec![];
                        if tx != ty {
                            w.push("table properties".to_string());
                        }
                        if x.len() != y.len() {
                            w.push(format!("rows {} -> {}", x.len(), y.len()));
                        }
                        for (ri, (rx, ry)) in x.iter().zip(y.iter()).enumerate() {
                            for (ci, (cx, cy)) in rx.iter().zip(ry.iter()).enumerate() {
                                if cx.0 != cy.0 {
                                    w.push(format!("r{ri}c{ci} cell properties"));
                                }
                                if cx.1 != cy.1 {
                                    let tx: Vec<&String> = cx.1.iter().map(|p| &p.text).collect();
                                    let ty: Vec<&String> = cy.1.iter().map(|p| &p.text).collect();
                                    w.push(if tx != ty {
                                        format!("r{ri}c{ci} text {tx:?} -> {ty:?}")
                                    } else {
                                        format!("r{ri}c{ci} formatting")
                                    });
                                }
                            }
                        }
                        format!("table {i}: {}", w.join(", "))
                    }
                    _ => format!("block {i}: kind changed"),
                };
                r.fidelity_diffs.push(desc);
            }
        }
    }
    if shown > 8 {
        r.fidelity_diffs
            .push(format!("… {} more block differences", shown - 8));
    }
    if (hf_req && o.sect_core != a.sect_core) || (!hf_req && o.sect != a.sect) {
        r.fidelity_diffs
            .push("section properties (page size/margins/header refs) changed".into());
    }
    let mut hf_sorted = hf.clone();
    let mut a_hf = a.hf.clone();
    hf_sorted.sort_by(|x, y| x.0.cmp(&y.0));
    a_hf.sort_by(|x, y| x.0.cmp(&y.0));
    if hf_sorted != a_hf {
        r.fidelity_diffs.push("headers/footers changed".into());
    }
    if o.styles != a.styles {
        r.fidelity_diffs
            .push("styles.xml semantically changed".into());
    }
    if o.numbering != a.numbering {
        r.fidelity_diffs
            .push("numbering.xml semantically changed".into());
    }
    if o.media != a.media {
        r.fidelity_diffs.push("embedded media changed".into());
    }
    if o.comments != a.comments {
        r.fidelity_diffs.push(format!(
            "comments changed: {:?} -> {:?}",
            o.comments, a.comments
        ));
    }
    if o.notes != a.notes {
        r.fidelity_diffs.push("footnotes/endnotes changed".into());
    }
    let anchors = |m: &model_doc::DocxModel| {
        m.blocks
            .iter()
            .map(|b| {
                if let Block::P(p) = b {
                    p.inline
                        .iter()
                        .filter(|i| i.starts_with("commentRange"))
                        .count()
                } else {
                    0
                }
            })
            .sum::<usize>()
    };
    if let Some(n) = ex["comment_anchors"].as_u64() {
        if anchors(&a) as u64 != n * 2 {
            r.expectation_failures.push(format!(
                "expected {n} anchored comment range(s), found {} range marks",
                anchors(&a)
            ));
        }
    }
}
