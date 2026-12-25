//! Formats inside a text through a write: the string is taken as it is, or changed where the text is.

use serde_json::{json, Value};

use super::*;
use crate::edit::edit_xlsx_bytes;
use crate::gate::verify_xlsx_edit;
use crate::verifier::package::Package;
use crate::xlsx::ops::parse_ops;

const RED: &str = "<r><rPr><b/><color rgb=\"FFFF0000\"/></rPr><t>Red</t></r><r><t xml:space=\"preserve\"> apple</t></r>";
const KANA: &str =
    "<t>\u{8ab2}</t><rPh sb=\"0\" eb=\"1\"><t>\u{30ab}</t></rPh><phoneticPr fontId=\"1\"/>";

/// A1 `Red apple` with a red word, A2 a text with phonetic marks, A3 a plain text.
fn book() -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let s = wb.add_worksheet().set_name("Data").unwrap();
    for (r, t) in ["one", "two", "Plain"].iter().enumerate() {
        s.write_string(r as u32, 0, *t).unwrap();
    }
    let mut p = Package::open(wb.save_to_buffer().unwrap()).unwrap();
    let xml = String::from_utf8(p.read(SST).unwrap()).unwrap();
    let xml = xml.replace("<t>one</t>", RED).replace("<t>two</t>", KANA);
    assert!(xml.contains(RED) && xml.contains(KANA), "{xml}");
    p.write(SST, xml.into_bytes());
    p.save().unwrap()
}

/// The items of the shared strings after a write, and the index each written cell has.
fn written(cells: Value) -> (Vec<String>, Vec<usize>) {
    let input = book();
    let ops = parse_ops(&json!([{ "op": "set_cells", "sheet": "Data", "cells": cells }])).unwrap();
    let out = edit_xlsx_bytes(&input, &ops).unwrap();
    let gate = verify_xlsx_edit(&input, &out.bytes, &out.scope);
    assert!(gate.ok, "{:?}", gate.problems);
    let mut wb = Workbook::open(out.bytes).unwrap();
    let items = wb.doc(SST).unwrap().root.els().map(item_xml).collect();
    let part = wb.sheets().unwrap()[0].part.clone();
    let mut at = Vec::new();
    for c in cells.as_array().unwrap() {
        let name = c["ref"].as_str().unwrap();
        let root = &wb.doc(&part).unwrap().root;
        let cell = root
            .child("sheetData")
            .unwrap()
            .els()
            .flat_map(El::els)
            .find(|c| c.get("r") == Some(name))
            .unwrap();
        at.push(cell.child("v").unwrap().text().parse().unwrap());
    }
    (items, at)
}

#[test]
fn a_copy_takes_the_string_as_it_is() {
    let (items, at) = written(json!([
        { "ref": "C1", "value": "Red apple", "runs": { "string": 0 } },
        { "ref": "C2", "value": "\u{8ab2}", "runs": { "string": 1 } },
        { "ref": "C3", "value": "Red apple" },
    ]));
    assert_eq!(at[..2], [0, 1], "no copy of an entry is made");
    assert!(items[1].contains("rPh"), "{items:?}");
    assert_ne!(at[2], 0, "a text without `runs` is plain");
    assert_eq!(items[at[2]], "<si><t>Red apple</t></si>");
}

#[test]
fn a_changed_text_keeps_the_formats_of_the_rest() {
    let (items, at) = written(json!([
        { "ref": "C1", "value": "Red pear", "runs": { "string": 0, "edits": [[4, 9, "pear"]] } },
        { "ref": "C2", "value": "Reddish apple", "runs": { "string": 0, "edits": [[3, 3, "dish"]] } },
        { "ref": "C3", "value": "Red pear", "runs": { "string": 0, "edits": [[4, 9, "pear"]] } },
        { "ref": "C4", "value": "Blue apple", "runs": { "string": 0, "edits": [[0, 3, "Blue"]] } },
    ]));
    assert!(items[at[0]].contains(">Red</t>") && items[at[0]].contains("> pear</t>"));
    assert!(items[at[1]].contains(">Reddish</t>"), "{items:?}");
    assert_eq!(
        at[2], at[0],
        "equal texts with equal formats share an entry"
    );
    assert!(items[at[3]].contains(">Blue</t>") && items[at[3]].contains("FFFF0000"));
    assert_eq!(items.len(), 6, "{items:?}");
}

#[test]
fn what_does_not_fit_is_written_plain() {
    let (items, at) = written(json!([
        // The string is another one, is plain, or is not there; the change is outside of it.
        { "ref": "C1", "value": "Green", "runs": { "string": 0 } },
        { "ref": "C2", "value": "Plain", "runs": { "string": 2 } },
        { "ref": "C3", "value": "Far", "runs": { "string": 99 } },
        { "ref": "C4", "value": "Out", "runs": { "string": 0, "edits": [[40, 50, "x"]] } },
        // Nothing but a text is left of it.
        { "ref": "C5", "value": "apple", "runs": { "string": 1, "edits": [[0, 1, "apple"]] } },
    ]));
    for (at, text) in at.iter().zip(["Green", "Plain", "Far", "Out", "apple"]) {
        assert_eq!(items[*at], format!("<si><t>{text}</t></si>"));
    }
}

#[test]
fn the_one_change_between_two_texts() {
    let edits = |old: &str, new: &str| KeptRuns::edited(0, old, new).map(|k| k.edits);
    let one = |a, b, t: &str| Some(vec![(a, b, t.to_string())]);
    assert_eq!(edits("Red apple", "Red apple"), Some(vec![]));
    assert_eq!(edits("Red apple", "Red pple"), one(4, 5, ""));
    assert_eq!(edits("Red apple", "Red big apple"), one(4, 4, "big "));
    assert_eq!(edits("aaa", "aa"), one(2, 3, ""));
    assert_eq!(edits("Red", "xyz"), None);
    assert_eq!(edits("Đỏ táo", "Đỏ cam"), one(3, 6, "cam"));
}
