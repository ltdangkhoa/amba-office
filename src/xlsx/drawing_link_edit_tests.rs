//! `set_drawing_link` on the synthetic navigation workbook of `view::tests_shape_links`
//! (anchors: 0 picture, 1 button → `rId3` `#'TOTAL SUMMARY'!A1`, 2 rectangle → `rId4`
//! external with a tooltip, 3 group with a linked member, 4 connector, 5 `rId7`, 6 `rId8`,
//! 7 a missing relationship, 8 no link).

use serde_json::json;

use super::drawing_edit::{move_drawing, Corner, Placement};
use super::drawing_link_edit::{set_drawing_link, DrawingLinkError};
use super::test_support::{part_text, run};
use super::view::tests_shape_links::shape_link_book;
use super::view::{DrawingLink, LinkPlace, ViewWorkbook};
use crate::edit::Edited;
use crate::gate::verify_xlsx_edit;

fn links(bytes: &[u8]) -> Vec<(u32, DrawingLink)> {
    ViewWorkbook::from_bytes(bytes.to_vec())
        .unwrap()
        .sheet_drawing_links(0)
        .unwrap()
}

fn link_at(bytes: &[u8], anchor: u32) -> Option<DrawingLink> {
    links(bytes)
        .into_iter()
        .find(|(a, _)| *a == anchor)
        .map(|(_, l)| l)
}

fn rels(bytes: &[u8]) -> String {
    part_text(bytes, "xl/drawings/_rels/drawing1.xml.rels")
}

/// The edit, checked by the gate.
fn set(input: &[u8], anchor: u32, link: Option<&DrawingLink>) -> Edited {
    let out = set_drawing_link(input, "Sheet1", anchor, link).unwrap();
    let gate = verify_xlsx_edit(input, &out.bytes, &out.scope);
    assert!(gate.ok, "gate: {:#?}", gate.problems);
    out
}

fn without(mut all: Vec<(u32, DrawingLink)>, anchor: u32) -> Vec<(u32, DrawingLink)> {
    all.retain(|(a, _)| *a != anchor);
    all
}

#[test]
fn adds_an_external_link_with_a_tooltip_to_a_plain_shape() {
    let book = shape_link_book();
    let link = DrawingLink::to_url("https://example.com/new").with_tooltip(Some("Open it"));
    let out = set(&book, 8, Some(&link));
    assert_eq!(link_at(&out.bytes, 8), Some(link));
    let r = rels(&out.bytes);
    assert!(
        r.contains("Target=\"https://example.com/new\" TargetMode=\"External\""),
        "{r}"
    );
    // Every other link reads as before.
    assert_eq!(without(links(&out.bytes), 8), links(&book));
}

#[test]
fn replaces_a_url_with_a_location_and_drops_the_unused_relationship() {
    let book = shape_link_book();
    let out = set(&book, 2, Some(&DrawingLink::to_location("Jump")));
    let got = link_at(&out.bytes, 2).unwrap();
    assert_eq!(got.location.as_deref(), Some("Jump"));
    assert_eq!(got.url, None);
    assert_eq!(got.tooltip, None);
    assert_eq!(
        got.place,
        Some(LinkPlace {
            sheet: "TOTAL SUMMARY".into(),
            cell: "B4".into()
        })
    );
    let r = rels(&out.bytes);
    assert!(
        !r.contains("example.com/report") && r.contains("Target=\"#Jump\""),
        "{r}"
    );
}

#[test]
fn replaces_a_location_with_a_url() {
    let book = shape_link_book();
    let out = set(
        &book,
        1,
        Some(&DrawingLink::to_url("https://example.com/totals")),
    );
    assert_eq!(
        link_at(&out.bytes, 1),
        Some(DrawingLink::to_url("https://example.com/totals"))
    );
    let r = rels(&out.bytes);
    assert!(
        !r.contains("TOTAL SUMMARY") && !r.contains("\"rId3\""),
        "{r}"
    );
    assert!(!part_text(&out.bytes, "xl/drawings/drawing1.xml").contains("\"rId3\""));
}

#[test]
fn removes_a_link_and_its_relationship() {
    let book = shape_link_book();
    let out = set(&book, 5, None);
    assert_eq!(link_at(&out.bytes, 5), None);
    assert!(!rels(&out.bytes).contains("#Missing!C3"));
    assert_eq!(links(&out.bytes), without(links(&book), 5));
    // A group's removal also clears its members' links.
    let out = set(&book, 3, None);
    assert_eq!(link_at(&out.bytes, 3), None);
    assert!(!rels(&out.bytes).contains("It''s"));
}

#[test]
fn a_shared_relationship_is_reused_and_kept_until_no_one_uses_it() {
    let book = shape_link_book();
    let to_totals = DrawingLink::to_location("'TOTAL SUMMARY'!A1");
    let shared = set(&book, 8, Some(&to_totals));
    let r = rels(&shared.bytes);
    assert_eq!(r.matches("#'TOTAL SUMMARY'!A1").count(), 1, "{r}");
    assert_eq!(link_at(&shared.bytes, 8), link_at(&book, 1));
    // Removing the button's link keeps the relationship the other shape uses.
    let one_left = set(&shared.bytes, 1, None);
    assert!(rels(&one_left.bytes).contains("#'TOTAL SUMMARY'!A1"));
    assert_eq!(link_at(&one_left.bytes, 8), link_at(&book, 1));
    let none_left = set(&one_left.bytes, 8, None);
    assert!(!rels(&none_left.bytes).contains("TOTAL SUMMARY"));
}

#[test]
fn a_tooltip_alone_is_set_and_removed_on_the_same_relationship() {
    let book = shape_link_book();
    let base = DrawingLink::to_location("'TOTAL SUMMARY'!A1");
    let tipped = set(
        &book,
        1,
        Some(&base.clone().with_tooltip(Some("Go to totals"))),
    );
    assert_eq!(
        link_at(&tipped.bytes, 1).unwrap().tooltip.as_deref(),
        Some("Go to totals")
    );
    assert_eq!(rels(&tipped.bytes), rels(&book));
    let plain = set(&tipped.bytes, 1, Some(&base));
    assert_eq!(link_at(&plain.bytes, 1), link_at(&book, 1));
    assert!(!part_text(&plain.bytes, "xl/drawings/drawing1.xml").contains("Go to totals"));
    // The external link's tooltip goes when the link is set without one.
    let out = set(
        &book,
        2,
        Some(&DrawingLink::to_url("https://example.com/report")),
    );
    assert_eq!(rels(&out.bytes), rels(&book));
    assert_eq!(link_at(&out.bytes, 2).unwrap().tooltip, None);
}

#[test]
fn bad_indexes_and_links_are_refused() {
    let book = shape_link_book();
    let url = DrawingLink::to_url("https://example.com");
    let err = |anchor, link: Option<&DrawingLink>| {
        set_drawing_link(&book, "Sheet1", anchor, link)
            .err()
            .expect("refused")
    };
    assert_eq!(err(99, Some(&url)), DrawingLinkError::NoObject(99));
    assert_eq!(err(99, Some(&url)).code(), "no_object");
    let mut both = url.clone();
    both.location = Some("A1".into());
    assert_eq!(err(1, Some(&both)).code(), "bad_link");
    assert_eq!(err(1, Some(&DrawingLink::to_url("  "))).code(), "bad_link");
    let long = "x".repeat(300);
    assert_eq!(
        err(1, Some(&url.clone().with_tooltip(Some(&long)))).code(),
        "bad_link"
    );
    assert!(set_drawing_link(&book, "Nope", 1, Some(&url)).is_err());
    // JSON input as hosts send it; `place` is not read.
    let parsed: DrawingLink =
        serde_json::from_value(json!({ "location": "Jump", "tooltip": "t", "place": 1 })).unwrap();
    assert_eq!(
        parsed,
        DrawingLink::to_location("Jump").with_tooltip(Some("t"))
    );
}

#[test]
fn the_new_link_survives_cell_edits_and_moves() {
    let book = shape_link_book();
    let link = DrawingLink::to_url("https://example.com/new");
    let out = set(&book, 8, Some(&link));
    let want = links(&out.bytes);
    let (edited, _) = run(
        &out.bytes,
        json!([{ "op": "set_cells", "sheet": "Sheet1", "cells": [{ "ref": "B2", "value": 5 }] }]),
    );
    assert_eq!(links(&edited.bytes), want);
    let corner = |row, col| Corner {
        row,
        col,
        dx: 0.0,
        dy: 0.0,
    };
    let p = Placement {
        from: corner(30, 4),
        to: corner(32, 7),
        x: 256.0,
        y: 600.0,
        width: 192.0,
        height: 40.0,
    };
    let moved = move_drawing(&edited.bytes, "Sheet1", 8, &p).unwrap();
    assert_eq!(links(&moved.bytes), want);
    // And the link can be removed again from the moved file.
    let cleared = set(&moved.bytes, 8, None);
    assert_eq!(links(&cleared.bytes), links(&book));
}
