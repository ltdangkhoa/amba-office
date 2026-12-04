use super::super::RefEdit;
use super::{object, Move, Rect};

/// Moves `Src!A1:B3` to `to` at D10 (+9 rows, +3 cols).
fn mv(to: &str) -> RefEdit {
    RefEdit::Move {
        sheet: "Src".into(),
        area: [0, 0, 2, 1],
        to_sheet: to.into(),
        drow: 9,
        dcol: 3,
        absolute_only: false,
    }
}

#[test]
fn untouched_ranges_are_left_alone() {
    let e = mv("Src");
    assert!(object("F1:F9", "Src", &e).is_none());
    assert!(object("A1:B3", "Other", &e).is_none());
}

#[test]
fn a_range_wholly_inside_moves_and_its_formulas_point_at_the_same_cells() {
    let e = mv("Src");
    let o = object("A1:A3", "Src", &e).unwrap();
    assert_eq!(o.sqref(), "D10:D12");
    // B1 moved with the block; C1 stayed; $B$1 moved; a relative reference outside stays.
    assert_eq!(o.formula("A1>B1"), "D10>E10");
    assert_eq!(o.formula("A1>C1"), "D10>C1");
    assert_eq!(o.formula("A1>$B$1"), "D10>$E$10");
}

#[test]
fn a_range_that_partly_overlaps_is_split_and_its_anchor_follows() {
    let e = mv("Src");
    let o = object("A1:A10", "Src", &e).unwrap();
    assert_eq!(o.sqref(), "A4:A10");
    // The anchor went from A1 to A4: relative references follow it, absolute ones stay.
    assert_eq!(o.formula("A1>F1"), "A4>F4");
    assert_eq!(o.formula("A1>$F$1"), "A4>$F$1");
    // The moved part is a copy anchored on its own top-left (F-x-cut3): D10 still tests F1.
    assert_eq!(o.copy_sqref().as_deref(), Some("D10:D12"));
    assert!(o.copy_on_same_sheet());
    assert_eq!(o.copy_formula("A1>F1"), "D10>F1");
}

/// Every cell of a split object tests the same cells as before: a mixed `$B2>A$1` rule on
/// B2:C5 cut at B4:C5 (part of it) down and right by (+5, +2).
#[test]
fn each_part_of_a_split_tests_the_cells_it_tested() {
    let e = RefEdit::Move {
        sheet: "S".into(),
        area: [3, 1, 4, 2],
        to_sheet: "S".into(),
        drow: 5,
        dcol: 2,
        absolute_only: false,
    };
    let o = object("B2:C5", "S", &e).unwrap();
    assert_eq!(o.sqref(), "B2:C3");
    assert_eq!(o.formula("$B2>B$1"), "$B2>B$1");
    assert_eq!(o.copy_sqref().as_deref(), Some("D9:E10"));
    // D9 was B4: it read $B4 (moved to $D9) and B$1 (stayed).
    assert_eq!(o.copy_formula("$B2>B$1"), "$D9>B$1");
    // Cut the top half instead: the kept part re-anchors on B4, the copy on D7.
    let top = RefEdit::Move {
        sheet: "S".into(),
        area: [1, 1, 2, 2],
        to_sheet: "S".into(),
        drow: 5,
        dcol: 2,
        absolute_only: false,
    };
    let o = object("B2:C5", "S", &top).unwrap();
    assert_eq!(o.sqref(), "B4:C5");
    assert_eq!(o.formula("$B2>B$1"), "$B4>B$1");
    assert_eq!(o.copy_sqref().as_deref(), Some("D7:E8"));
    assert_eq!(o.copy_formula("$B2>B$1"), "$D7>B$1");
}

#[test]
fn pasted_over_parts_are_gone() {
    let e = mv("Src");
    let o = object("D10:D20", "Src", &e).unwrap();
    assert_eq!(o.sqref(), "D13:D20");
    assert_eq!(object("E11", "Src", &e).unwrap().sqref(), "");
    let other = mv("Dest");
    assert_eq!(object("D10:E12 H1", "Dest", &other).unwrap().sqref(), "H1");
}

#[test]
fn a_move_to_another_sheet_leaves_a_copy_there() {
    let e = mv("Dest");
    let o = object("A1:A10", "Src", &e).unwrap();
    assert_eq!(o.sqref(), "A4:A10");
    assert_eq!(o.copy_sqref().as_deref(), Some("D10:D12"));
    assert_eq!(o.copy_formula("A1>C1"), "D10>Src!C1");
    let whole = object("B1:B3", "Src", &e).unwrap();
    assert_eq!(whole.sqref(), "");
    assert_eq!(whole.copy_sqref().as_deref(), Some("E10:E12"));
    assert_eq!(whole.copy_formula("B1=A1"), "E10=D10");
}

#[test]
fn places_and_rectangles() {
    let e = mv("Src");
    let m = Move::of(&e).unwrap();
    let r = |a: &str| Rect::parse(a).unwrap();
    assert_eq!(m.place("Src", r("B2")), Some(Some(r("E11"))));
    assert_eq!(m.place("Src", r("E11")), Some(None));
    assert_eq!(m.place("Src", r("A1:A4")), None);
    assert!(r("A1:A4").splits(&m.src));
    assert_eq!(
        r("A1:C3")
            .minus(&r("B2"))
            .iter()
            .map(Rect::a1)
            .collect::<Vec<_>>(),
        ["A1:C1", "A3:C3", "A2", "C2"]
    );
}
