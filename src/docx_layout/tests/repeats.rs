//! Headers and footers higher than the page, and what a document may repeat on its pages.

use super::fixture::{p, Fx};
use super::{layout, runs};

const PAGE_H: f32 = 841.9;
const FIELD: &str = r#"<w:p><w:r><w:t xml:space="preserve">No. </w:t></w:r><w:fldSimple w:instr=" PAGE "><w:r><w:t>1</w:t></w:r></w:fldSimple></w:p>"#;

fn sect(kind: &str, id: &str) -> String {
    format!(
        r#"<w:{kind}Reference w:type="default" r:id="{id}"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1134" w:right="850" w:bottom="1134" w:left="1701" w:header="709" w:footer="709" w:gutter="0"/>"#
    )
}

fn lines(name: &str, n: usize) -> String {
    (1..=n)
        .map(|i| p(None, "", &format!("{name} {i}.")))
        .collect()
}

/// The first run of every line named `name`: its number and baseline.
fn shown(doc: &super::PagedDocument, page: usize, name: &str) -> Vec<(u32, f32)> {
    let number = |t: &str| t.strip_prefix(name)?.trim().strip_suffix('.')?.parse().ok();
    runs(&doc.pages[page].list)
        .into_iter()
        .filter_map(|r| Some((number(&r.text)?, r.y)))
        .collect()
}

#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn a_header_higher_than_the_page_is_drawn_to_its_foot() {
    let fx = |n| Fx {
        body: lines("Body", 6),
        sect: sect("header", "rIdH1"),
        headers: vec![FIELD.to_string() + &lines("Head", n)],
        ..Fx::default()
    };
    let (short, tall) = (layout(&fx(20).build()), layout(&fx(400).build()));
    let (a, b) = (shown(&short, 0, "Head"), shown(&tall, 0, "Head"));
    assert_eq!(a.len(), 20);
    assert!(b.len() < 60, "{} lines on one page", b.len());
    // What is on the page stands where it always did, down to the foot.
    assert_eq!(a[..], b[..20]);
    assert!(b.last().unwrap().1 > PAGE_H - 30.0, "{b:?}");
    assert!(tall.pages.len() > 2);
    for (i, page) in tall.pages.iter().enumerate() {
        let text = super::page_text(&page.list);
        assert!(text.contains(&format!("No. {}", i + 1)), "{text}");
        assert_eq!(shown(&tall, i, "Head"), b);
    }
}

#[test]
#[cfg_attr(not(feature = "bundled-fonts"), ignore = "needs the bundled fonts")]
fn a_footer_higher_than_the_page_shows_its_end() {
    let fx = |n| Fx {
        body: lines("Body", 3),
        sect: sect("footer", "rIdF1"),
        footers: vec![lines("Foot", n)],
        ..Fx::default()
    };
    let (short, tall) = (layout(&fx(20).build()), layout(&fx(400).build()));
    let (a, b) = (shown(&short, 0, "Foot"), shown(&tall, 0, "Foot"));
    assert_eq!(b.last().unwrap().0, 400);
    assert!(b.len() < 60, "{} lines on one page", b.len());
    assert!(b[0].1 < 30.0, "{b:?}");
    for (x, y) in a.iter().rev().zip(b.iter().rev()) {
        assert!((x.1 - y.1).abs() < 0.05, "{x:?} {y:?}");
    }
}

#[test]
fn a_document_that_repeats_too_much_is_cut() {
    // One paragraph of 20,000 characters on lines 1 pt high: all of it is on every page.
    let dense = p(
        None,
        r#"<w:spacing w:before="0" w:after="0" w:line="20" w:lineRule="exact"/>"#,
        &"ab ".repeat(6_667),
    );
    let pages: String = (0..90)
        .map(|_| r#"<w:p><w:r><w:br w:type="page"/></w:r></w:p>"#)
        .collect();
    let doc = layout(
        &Fx {
            body: pages.clone(),
            sect: sect("header", "rIdH1"),
            headers: vec![dense],
            ..Fx::default()
        }
        .build(),
    );
    assert!(doc.truncated);
    assert!((35..45).contains(&doc.pages.len()), "{}", doc.pages.len());
    // The same pages under a header of one line are all there.
    let doc = layout(
        &Fx {
            body: pages,
            sect: sect("header", "rIdH1"),
            headers: vec![lines("Head", 1)],
            ..Fx::default()
        }
        .build(),
    );
    assert!(!doc.truncated && doc.pages.len() >= 90);
}

#[test]
fn the_heading_rows_of_a_table_count_on_every_page() {
    // A heading row of a fixed small height that holds far more than it shows.
    let row = |pr: &str, cell: &str| {
        format!(
            r#"<w:tr><w:trPr>{pr}</w:trPr><w:tc><w:tcPr><w:tcW w:w="9000" w:type="dxa"/></w:tcPr>{cell}</w:tc></w:tr>"#
        )
    };
    let table = |inside: usize| {
        let head = row(
            r#"<w:trHeight w:val="300" w:hRule="exact"/><w:tblHeader/>"#,
            &"<w:p/>".repeat(inside),
        );
        let rows = row(
            r#"<w:trHeight w:val="8000" w:hRule="exact"/>"#,
            &p(None, "", "Row"),
        );
        let body = format!(
            r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="9000"/></w:tblGrid>{head}{}</w:tbl><w:p/>"#,
            rows.repeat(200)
        );
        let sect = super::fixture::A4.to_string();
        layout(
            &Fx {
                body,
                sect,
                ..Fx::default()
            }
            .build(),
        )
    };
    assert!(!table(1).truncated);
    assert!(table(1_000).truncated);
}
