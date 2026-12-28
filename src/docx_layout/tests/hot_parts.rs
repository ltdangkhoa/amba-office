//! Parsed parts shared by exact bytes (WL5, [`crate::hot_parts`]) on a 30-page document: a hit
//! lays out and edits exactly as a cold read, and other bytes (an external write) miss.

use std::sync::OnceLock;

use crate::verifier::package::Package;

use super::super::{layout_parts, LayoutOptions, PagedDocument};
use super::{fonts, layout, perf_doc};
use crate::edit_docx::{edit_full, Pre};
use crate::hot_parts::{shared, HotParts, MAX_BYTES, MAX_ENTRIES};
use crate::opc::Parts;

const DOC: &str = "word/document.xml";

/// A 30-page document whose first paragraph starts with `tag`: bytes no other test builds,
/// so a cache starts cold for it.
fn doc30(tag: &str) -> Vec<u8> {
    let first = format!(r#"<w:t xml:space="preserve">{tag} </w:t></w:r><w:r><w:t"#);
    perf_doc::package(perf_doc::body(21).replacen("<w:t", &first, 1), "")
}

fn main_part(bytes: &[u8]) -> Vec<u8> {
    Package::open(bytes.to_vec()).unwrap().read(DOC).unwrap()
}

/// The layout without a cache.
fn cold_layout(bytes: &[u8]) -> PagedDocument {
    let mut parts = Parts::open(bytes.to_vec()).unwrap();
    layout_parts(&mut parts, DOC, fonts(), &LayoutOptions::default(), true).unwrap()
}

/// This file's own cache: other tests running at once fill the shared one.
fn local() -> &'static HotParts {
    static LOCAL: OnceLock<HotParts> = OnceLock::new();
    LOCAL.get_or_init(|| HotParts::new(MAX_ENTRIES, MAX_BYTES))
}

/// The layout through `local()`.
fn hot_layout(bytes: &[u8]) -> PagedDocument {
    let mut parts = Parts::open(bytes.to_vec()).unwrap().with_hot(local());
    layout_parts(&mut parts, DOC, fonts(), &LayoutOptions::default(), true).unwrap()
}

fn edit(bytes: &[u8]) -> Vec<u8> {
    let ops = crate::docx::ops::parse_ops(
        &serde_json::json!([{"op": "set_text", "block": 40, "text": "Pay in 14 days."}]),
    )
    .unwrap();
    let media = Default::default();
    edit_full(bytes, Pre::default(), &ops, false, None, media, |_| Ok(()))
        .unwrap()
        .bytes
}

#[test]
fn a_hit_lays_out_as_a_cold_read() {
    let bytes = doc30("hot-layout");
    let raw = main_part(&bytes);
    assert!(!local().contains(&raw));
    let first = hot_layout(&bytes);
    assert!(
        local().contains(&raw),
        "the layout keeps the parsed main part"
    );
    assert_eq!(first, cold_layout(&bytes));
    assert_eq!(hot_layout(&bytes), first);
}

/// Through the shared cache the engine uses: the second edit and layout find the tree the
/// first ones parsed (unless other tests pushed it out meanwhile; equal either way).
#[test]
fn a_hit_edits_as_a_cold_read() {
    let bytes = doc30("hot-edit");
    assert!(!shared().contains(&main_part(&bytes)));
    let cold = edit(&bytes);
    // The first edit changed its own copy of the tree: the kept one is still the parse.
    assert_eq!(edit(&bytes), cold);
    assert_eq!(layout(&bytes), cold_layout(&bytes));
    // The edit's output is laid out cold, then hot.
    assert_eq!(layout(&cold), cold_layout(&cold));
    assert_eq!(layout(&cold), cold_layout(&cold));
}

#[test]
fn other_bytes_miss_even_at_the_same_length() {
    let bytes = doc30("hot-AAAA");
    let before = hot_layout(&bytes);
    // An external writer changed one word and kept the size.
    let changed = doc30("hot-BBBB");
    assert_eq!(main_part(&bytes).len(), main_part(&changed).len());
    assert!(!local().contains(&main_part(&changed)));
    let after = hot_layout(&changed);
    assert_eq!(after, cold_layout(&changed));
    assert_ne!(after, before);
}
