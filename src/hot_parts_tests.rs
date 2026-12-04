//! The hot parts cache: its bounds, and a hit is a copy (layout and edit equality on a
//! 30-page document: `docx_layout/tests/hot_parts.rs`).

use crate::verifier::xml::{self, Doc};

use super::HotParts;

fn doc(text: &str) -> Doc {
    xml::parse(format!("<a><b>{text}</b></a>").as_bytes()).unwrap()
}

#[test]
fn the_cache_stays_within_its_bounds() {
    let hot = HotParts::new(3, 1000);
    for i in 0..10 {
        let raw = format!("<a><b>{i}</b></a>");
        hot.keep(raw.as_bytes(), &doc(&i.to_string()));
        assert!(hot.len() <= 3);
    }
    assert!(hot.contains(b"<a><b>9</b></a>") && !hot.contains(b"<a><b>6</b></a>"));
    // A use moves an entry to the front: the oldest unused one goes next.
    assert!(hot.get(b"<a><b>7</b></a>").is_some());
    hot.keep(b"<a><b>x</b></a>", &doc("x"));
    assert!(hot.contains(b"<a><b>7</b></a>") && !hot.contains(b"<a><b>8</b></a>"));
    // Bytes: a part over half the budget is not kept; others push old ones out.
    hot.keep(&vec![b' '; 600], &doc("big"));
    assert!(!hot.contains(&vec![b' '; 600]));
    let mid = vec![b'm'; 450];
    hot.keep(&mid, &doc("m1"));
    let mid2 = vec![b'n'; 450];
    hot.keep(&mid2, &doc("m2"));
    assert!(hot.bytes() <= 1000 && hot.contains(&mid2) && hot.contains(&mid));
    hot.keep(&vec![b'o'; 450], &doc("m3"));
    assert!(hot.bytes() <= 1000 && !hot.contains(&mid));
}

#[test]
fn a_hit_is_a_copy() {
    let hot = HotParts::new(4, 1000);
    hot.keep(b"<a><b>1</b></a>", &doc("1"));
    let mut d = hot.get(b"<a><b>1</b></a>").unwrap();
    d.root.name = "changed".into();
    assert_eq!(hot.get(b"<a><b>1</b></a>").unwrap().root.name, "a");
}
