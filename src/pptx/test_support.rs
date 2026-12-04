//! Fixtures and helpers for deck engine tests (the synthetic decks in `tests/corpus`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::verifier::package::read_all;
use serde_json::Value;

use super::apply::Inputs;
use super::ops::parse_ops;
use crate::edit_pptx::{edit_pptx_bytes, DeckEdited};
use crate::gate::GateReport;
use crate::gate_pptx::verify_pptx_edit;

pub fn fixture(name: &str) -> Vec<u8> {
    crate::host_corpus::fixture(name)
}

/// The AMBA repository's `tests/office-corpus` (the app's own tests read it).
pub fn corpus_dir() -> PathBuf {
    crate::host_corpus::dir().expect("tests/office-corpus of the AMBA repository")
}

/// A third-party template of that corpus (`templates/pptx/<name>`).
pub fn template(name: &str) -> Vec<u8> {
    let p = corpus_dir().join("templates/pptx").join(name);
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

pub fn try_run_with(
    input: &[u8],
    ops: Value,
    media: &[(String, Vec<u8>)],
) -> Result<(DeckEdited, GateReport), String> {
    let ops = parse_ops(&ops)?;
    let inputs = Inputs { media, limit: None };
    let e = edit_pptx_bytes(input, &ops, &inputs, false)?;
    let g = verify_pptx_edit(input, &e.bytes, &e.scope);
    Ok((e, g))
}

/// Applies ops and asserts the gate passes.
pub fn run(input: &[u8], ops: Value) -> DeckEdited {
    let (e, g) = try_run_with(input, ops, &[]).unwrap_or_else(|e| panic!("edit failed: {e}"));
    assert!(g.ok, "gate rejected: {:?}", g.problems);
    e
}

pub fn parts(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    read_all(bytes).unwrap()
}

pub fn part_text(bytes: &[u8], name: &str) -> String {
    String::from_utf8(
        parts(bytes)
            .remove(name)
            .unwrap_or_else(|| panic!("no part {name}")),
    )
    .unwrap()
}

/// Parts whose bytes differ, plus added and removed parts.
pub fn changed(a: &[u8], b: &[u8]) -> Vec<String> {
    let (pa, pb) = (parts(a), parts(b));
    let mut v: Vec<String> = pa
        .iter()
        .filter(|(k, x)| pb.get(*k) != Some(x))
        .map(|(k, _)| k.clone())
        .collect();
    v.extend(pb.keys().filter(|k| !pa.contains_key(*k)).cloned());
    v
}

pub fn inspect(bytes: &[u8]) -> Value {
    super::Deck::open(bytes.to_vec())
        .unwrap()
        .inspect(None)
        .unwrap()
}

/// A 2×1 PNG.
pub fn png() -> Vec<u8> {
    vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, 0x49, 0x48, 0x44, 0x52, 0,
        0, 0, 2, 0, 0, 0, 1, 8, 2, 0, 0, 0, 0x7B, 0x40, 0xE8, 0xDD, 0, 0, 0, 0x0E, 0x49, 0x44,
        0x41, 0x54, 0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0, 0x05, 0x00, 0x01, 0xFF,
        0x56, 0xC7, 0x2F, 0x0D, 0, 0, 0, 0, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ]
}
