use super::*;

const N: char = NOTE_CH;

fn inner(s: &str) -> String {
    s.replace('^', &N.to_string())
}

#[test]
fn fit_maps_labels_both_ways() {
    let f = NoteFit::of(&inner("text^more"), "text12more").unwrap();
    assert_eq!(f.inner(4), Some(4));
    assert_eq!(f.inner(5), None);
    assert_eq!(f.inner(6), Some(5));
    assert_eq!(f.inner(10), Some(9));
    assert_eq!(f.outer(4), 4);
    assert_eq!(f.outer(5), 6);
    assert_eq!(f.inner_text("text12more"), inner("text^more"));
}

#[test]
fn fit_without_notes_is_equality() {
    assert!(NoteFit::of("abc", "abc").unwrap().is_empty());
    assert!(NoteFit::of("abc", "abd").is_none());
}

#[test]
fn fit_prefers_a_label_and_allows_an_empty_one() {
    // A label beside digits: the text around it pins it.
    let f = NoteFit::of(&inner("a^1 b"), "a11 b").unwrap();
    assert_eq!(f.inner(2), Some(2));
    // A reference the page does not show (custom mark, text box).
    let f = NoteFit::of(&inner("a^*b"), "a*b").unwrap();
    assert_eq!(f.inner(1), Some(1));
    assert_eq!(f.inner(2), Some(3));
    assert_eq!(f.inner_text("a*b"), inner("a^*b"));
    // Two references in a row.
    let f = NoteFit::of(&inner("x^^y"), "x12y").unwrap();
    assert_eq!(f.inner(2), Some(2));
    // Whitespace is never a label.
    assert!(NoteFit::of(&inner("a^b"), "a b").is_none());
}

#[test]
fn insertion_inside_a_label_snaps_to_an_edge() {
    let f = NoteFit::of(&inner("a^b"), "a12b").unwrap();
    // "1" typed before the label "12" diffs as an insertion inside it.
    assert_eq!(insertion_at(&f, "a12b", "a112b", 2, "1"), Ok(1));
    assert_eq!(
        insertion_at(&f, "a12b", "a1x2b", 2, "x"),
        Err(ParaRefusal::Note)
    );
}
