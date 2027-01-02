//! The xlsx and pptx gates on big packages (XG1): parts are compared by bytes only, the
//! workbook and deck are parsed once per side, and the original's issues are worked out only
//! when the output has some. Each test tampers with a verified edit and checks the gate still
//! refuses it. `verify_profile_*` (ignored) print the time.

use std::time::Instant;

use crate::verifier::package::Package;
use rust_xlsxwriter::{DocProperties, ExcelDateTime, Workbook};
use serde_json::json;

use crate::edit::{edit_xlsx_bytes, Edited};
use crate::edit_pptx::DeckEdited;
use crate::gate::verify_xlsx_edit;
use crate::gate_pptx::verify_pptx_edit;
use crate::pptx::motion_deck::motion_deck;
use crate::pptx::test_support as deck;
use crate::xlsx::ops::parse_ops;

/// `bytes` with `f` applied to its package.
fn tamper(bytes: &[u8], f: impl FnOnce(&mut Package)) -> Vec<u8> {
    let mut p = Package::open(bytes.to_vec()).unwrap();
    f(&mut p);
    p.save().unwrap()
}

fn replace(p: &mut Package, part: &str, from: &str, to: &str) {
    let s = p.read_str(part).unwrap();
    assert!(s.contains(from), "{part} has no {from:?}");
    p.write(part, s.replacen(from, to, 1).into_bytes());
}

fn has(p: &[String], what: &str) -> bool {
    p.iter().any(|x| x.contains(what))
}

// ---- xlsx -------------------------------------------------------------------------------

/// 20 sheets of 1,500 rows (text, numbers, formulas).
fn book20() -> Vec<u8> {
    let mut wb = Workbook::new();
    let created = ExcelDateTime::from_ymd(2026, 1, 1).unwrap();
    wb.set_properties(&DocProperties::new().set_creation_datetime(&created));
    for s in 0..20 {
        let ws = wb.add_worksheet().set_name(format!("S{s}")).unwrap();
        for r in 0..1_500u32 {
            ws.write_string(r, 0, format!("Row {r} of sheet {s}").as_str())
                .unwrap();
            ws.write_number(r, 1, f64::from(r) * 1.5).unwrap();
            ws.write_number(r, 2, f64::from(r % 7)).unwrap();
            ws.write_formula(r, 3, format!("=B{0}*C{0}", r + 1).as_str())
                .unwrap();
        }
    }
    crate::xlsx::test_support::as_saved(wb.save_to_buffer().unwrap())
}

fn xlsx_edit(input: &[u8]) -> Edited {
    let ops = parse_ops(&json!([{"op": "set_cells", "sheet": "S3",
        "cells": [{"ref": "A5", "value": "edited"}, {"ref": "D6", "formula": "=B6+1"}]}]))
    .unwrap();
    edit_xlsx_bytes(input, &ops).unwrap()
}

const S3: &str = "xl/worksheets/sheet4.xml";
const S9: &str = "xl/worksheets/sheet10.xml";

fn xlsx_problems(input: &[u8], e: &Edited, out: &[u8]) -> Vec<String> {
    let g = verify_xlsx_edit(input, out, &e.scope);
    assert_eq!(g.ok, g.problems.is_empty());
    g.problems
}

#[test]
fn xlsx_passes_the_edit_and_counts_parts_by_bytes() {
    let input = book20();
    let e = xlsx_edit(&input);
    let g = verify_xlsx_edit(&input, &e.bytes, &e.scope);
    assert!(g.ok, "{:?}", g.problems);
    assert_eq!(
        g.parts_changed,
        vec!["xl/sharedStrings.xml".to_string(), S3.to_string()]
    );
    assert!(g.parts_added.is_empty() && g.parts_removed.is_empty());
    assert_eq!(g.parts_identical, g.parts_total - 2);
}

#[test]
fn xlsx_ill_formed_changed_part_is_refused() {
    let input = book20();
    let e = xlsx_edit(&input);
    let out = tamper(&e.bytes, |p| replace(p, S3, "</sheetData>", "</sheetDat>"));
    let p = xlsx_problems(&input, &e, &out);
    assert!(has(&p, &format!("ill-formed XML in {S3}")), "{p:?}");
}

#[test]
fn xlsx_change_to_an_undeclared_sheet_is_refused() {
    let input = book20();
    let e = xlsx_edit(&input);
    let out = tamper(&e.bytes, |p| replace(p, S9, "<v>3</v>", "<v>4</v>"));
    let p = xlsx_problems(&input, &e, &out);
    assert!(has(&p, "outside the requested change"), "{p:?}");
}

#[test]
fn xlsx_undeclared_cell_on_the_edited_sheet_is_refused() {
    let input = book20();
    let e = xlsx_edit(&input);
    let out = tamper(&e.bytes, |p| replace(p, S3, "<v>9</v>", "<v>10</v>"));
    let p = xlsx_problems(&input, &e, &out);
    assert!(has(&p, "outside the requested change"), "{p:?}");
}

#[test]
fn xlsx_removed_part_is_refused() {
    let input = book20();
    let e = xlsx_edit(&input);
    let out = tamper(&e.bytes, |p| p.remove(S9));
    let g = verify_xlsx_edit(&input, &out, &e.scope);
    assert!(!g.ok);
    assert_eq!(g.parts_removed, vec![S9.to_string()]);
}

#[test]
fn xlsx_added_part_without_content_type_is_refused() {
    let input = book20();
    let e = xlsx_edit(&input);
    let out = tamper(&e.bytes, |p| p.write("xl/stray.bin", vec![1, 2, 3]));
    let g = verify_xlsx_edit(&input, &out, &e.scope);
    assert_eq!(g.parts_added, vec!["xl/stray.bin".to_string()]);
    assert!(has(&g.problems, "no content type for part xl/stray.bin"));
}

#[test]
fn xlsx_invalid_formula_in_a_written_cell_is_refused() {
    let input = book20();
    let e = xlsx_edit(&input);
    let out = tamper(&e.bytes, |p| replace(p, S3, "<f>B6+1</f>", "<f>SUM(</f>"));
    let p = xlsx_problems(&input, &e, &out);
    assert!(has(&p, "is invalid"), "{p:?}");
}

#[test]
fn xlsx_not_a_package_is_refused() {
    let input = book20();
    let e = xlsx_edit(&input);
    assert!(!verify_xlsx_edit(&input, b"nope", &e.scope).ok);
    assert!(!verify_xlsx_edit(b"nope", &e.bytes, &e.scope).ok);
}

/// Time of the xlsx gate (run with `--ignored --nocapture`).
#[test]
#[ignore]
fn verify_profile_xlsx() {
    let input = book20();
    let e = xlsx_edit(&input);
    for _ in 0..5 {
        let t = Instant::now();
        let g = verify_xlsx_edit(&input, &e.bytes, &e.scope);
        assert!(g.ok, "{:?}", g.problems);
        eprintln!(
            "verify xlsx 20 sheets ({} KB): {:?}",
            e.bytes.len() / 1024,
            t.elapsed()
        );
    }
}

// ---- pptx -------------------------------------------------------------------------------

/// The corpus deck with 80 slide copies.
fn deck80() -> Vec<u8> {
    let ops: Vec<_> = (0..80)
        .map(|_| json!({"op": "duplicate_slide", "slide": 1}))
        .collect();
    deck::run(&deck::fixture("deck_filled.pptx"), json!(ops)).bytes
}

fn pptx_edit(input: &[u8]) -> DeckEdited {
    deck::run(
        input,
        json!([{"op": "set_text", "slide": 2, "placeholder": "title", "text": "New title"}]),
    )
}

fn pptx_problems(input: &[u8], e: &DeckEdited, out: &[u8]) -> Vec<String> {
    let g = verify_pptx_edit(input, out, &e.scope);
    assert_eq!(g.ok, g.problems.is_empty());
    g.problems
}

/// The part of the n-th slide (1-based) in presentation order, read from the rels.
fn slide_part(bytes: &[u8], n: usize) -> String {
    let parts = deck::parts(bytes);
    let pres = String::from_utf8(parts["ppt/presentation.xml"].clone()).unwrap();
    let rels = String::from_utf8(parts["ppt/_rels/presentation.xml.rels"].clone()).unwrap();
    let rid = pres
        .split("<p:sldId ")
        .nth(n)
        .and_then(|s| s.split("r:id=\"").nth(1))
        .and_then(|s| s.split('"').next())
        .unwrap();
    let rel = rels
        .split("<Relationship ")
        .find(|r| r.contains(&format!("Id=\"{rid}\"")))
        .unwrap();
    let target = rel
        .split("Target=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    format!("ppt/{}", target.trim_start_matches("/ppt/"))
}

#[test]
fn pptx_passes_the_edit_and_counts_parts_by_bytes() {
    let input = deck80();
    let e = pptx_edit(&input);
    let g = verify_pptx_edit(&input, &e.bytes, &e.scope);
    assert!(g.ok, "{:?}", g.problems);
    assert_eq!(g.parts_changed, vec![slide_part(&input, 2)]);
    assert_eq!(g.parts_identical, g.parts_total - 1);
}

#[test]
fn pptx_ill_formed_changed_part_is_refused() {
    let input = deck80();
    let e = pptx_edit(&input);
    let part = slide_part(&input, 2);
    let out = tamper(&e.bytes, |p| replace(p, &part, "</p:spTree>", "</p:spTre>"));
    let p = pptx_problems(&input, &e, &out);
    assert!(has(&p, &format!("ill-formed XML in {part}")), "{p:?}");
}

#[test]
fn pptx_change_to_an_undeclared_slide_is_refused() {
    let input = deck80();
    let e = pptx_edit(&input);
    let part = slide_part(&input, 5);
    let out = tamper(&e.bytes, |p| {
        let s = p.read_str(&part).unwrap();
        let i = s.find("<a:t>").unwrap() + 5;
        p.write(&part, format!("{}X{}", &s[..i], &s[i..]).into_bytes());
    });
    let p = pptx_problems(&input, &e, &out);
    assert!(has(&p, "outside the requested change"), "{p:?}");
    assert!(has(&p, &format!("part {part} changed")), "{p:?}");
}

#[test]
fn pptx_change_to_a_theme_is_refused() {
    let input = deck80();
    let e = pptx_edit(&input);
    let out = tamper(&e.bytes, |p| {
        replace(p, "ppt/theme/theme1.xml", "<a:theme ", "<a:theme x=\"1\" ")
    });
    let p = pptx_problems(&input, &e, &out);
    assert!(
        has(
            &p,
            "outside the requested change: ppt/theme/theme1.xml changed"
        ),
        "{p:?}"
    );
}

#[test]
fn pptx_removed_part_is_refused() {
    let input = deck80();
    let e = pptx_edit(&input);
    let part = slide_part(&input, 7);
    let out = tamper(&e.bytes, |p| p.remove(&part));
    let g = verify_pptx_edit(&input, &out, &e.scope);
    assert_eq!(g.parts_removed, vec![part.clone()]);
    assert!(
        has(&g.problems, "dangling relationship"),
        "{:?}",
        g.problems
    );
    assert!(has(&g.problems, "slide part missing"), "{:?}", g.problems);
}

#[test]
fn pptx_orphan_added_part_is_refused() {
    let input = deck80();
    let e = pptx_edit(&input);
    let out = tamper(&e.bytes, |p| p.write("ppt/media/stray.png", vec![0; 8]));
    let p = pptx_problems(&input, &e, &out);
    assert!(
        has(&p, "orphan part left in the package: ppt/media/stray.png"),
        "{p:?}"
    );
}

#[test]
fn pptx_changed_slide_order_is_refused() {
    let input = deck80();
    let e = pptx_edit(&input);
    let out = tamper(&e.bytes, |p| {
        let s = p.read_str("ppt/presentation.xml").unwrap();
        let tag = |from: usize| {
            let a = from + s[from..].find("<p:sldId ").unwrap();
            (a, a + s[a..].find("/>").unwrap() + 2)
        };
        let (a1, b1) = tag(0);
        let (a2, b2) = tag(b1);
        let swapped = format!(
            "{}{}{}{}{}",
            &s[..a1],
            &s[a2..b2],
            &s[b1..a2],
            &s[a1..b1],
            &s[b2..]
        );
        p.write("ppt/presentation.xml", swapped.into_bytes());
    });
    let p = pptx_problems(&input, &e, &out);
    assert!(has(&p, "slide order"), "{p:?}");
}

/// A picture, a chart or a film without its id is broken: an edit cannot bring one in, but one
/// that was there before does not block it. The empty links of the film and the button are none.
#[test]
fn pptx_empty_reference_is_refused_unless_it_was_there() {
    let d = motion_deck(true);
    let text = |t: &str| json!([{"op": "set_text", "slide": 1, "placeholder": "title", "text": t}]);
    let e = deck::run(&d.bytes, text("New title"));
    let xml = deck::part_text(&d.bytes, &d.slides[0]);
    for (tag, attr) in [
        ("<a:blip ", "r:embed"),
        ("<c:chart ", "r:id"),
        ("<a:videoFile ", "r:link"),
    ] {
        let start = xml.find(tag).unwrap_or_else(|| panic!("no {tag}"));
        let key = format!("{attr}=\"");
        let at = start + xml[start..].find(&key).unwrap() + key.len();
        let whole = format!("{key}{}\"", &xml[at..at + xml[at..].find('"').unwrap()]);
        let broken = |bytes: &[u8]| {
            let empty = format!("{key}\"");
            tamper(bytes, |p| replace(p, &d.slides[0], &whole, &empty))
        };
        let p = pptx_problems(&d.bytes, &e, &broken(&e.bytes));
        assert!(has(&p, "an empty reference"), "{tag}: {p:?}");
        // `run` asserts that the gate takes it.
        let e = deck::run(&broken(&d.bytes), text("Newer title"));
        assert!(!deck::part_text(&e.bytes, &d.slides[0]).contains(&whole));
    }
}

/// The link of a film has an empty id; one that names a missing relationship is a fault.
#[test]
fn pptx_reference_without_a_relationship_is_refused() {
    let d = motion_deck(true);
    let new = json!([{"op": "set_text", "slide": 1, "placeholder": "title", "text": "New title"}]);
    let e = deck::run(&d.bytes, new);
    let out = tamper(&e.bytes, |p| {
        replace(p, &d.slides[0], r#"r:id="""#, r#"r:id="rId99""#)
    });
    let p = pptx_problems(&d.bytes, &e, &out);
    assert!(has(&p, "reference rId99 has no relationship"), "{p:?}");
}

#[test]
fn pptx_not_a_package_is_refused() {
    let input = deck80();
    let e = pptx_edit(&input);
    assert!(!verify_pptx_edit(&input, b"nope", &e.scope).ok);
    assert!(!verify_pptx_edit(b"nope", &e.bytes, &e.scope).ok);
}

/// Time of the pptx gate (run with `--ignored --nocapture`).
#[test]
#[ignore]
fn verify_profile_pptx() {
    let input = deck80();
    let e = pptx_edit(&input);
    for _ in 0..5 {
        let t = Instant::now();
        let g = verify_pptx_edit(&input, &e.bytes, &e.scope);
        assert!(g.ok, "{:?}", g.problems);
        eprintln!(
            "verify pptx 81 slides ({} KB): {:?}",
            e.bytes.len() / 1024,
            t.elapsed()
        );
    }
}
