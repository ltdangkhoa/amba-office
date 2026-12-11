use super::*;
use crate::pptx::table::{tbl_mut, texts};
use crate::verifier::xml::parse;

/// A table frame from rows of cells; each cell is `text` or `text|attr=v,attr=v`.
fn frame(widths: &[i64], rows: &[&[&str]]) -> El {
    let mut x = String::from(
        r#"<p:graphicFrame xmlns:p="p" xmlns:a="a"><p:xfrm><a:off x="100" y="0"/><a:ext cx="0" cy="0"/></p:xfrm><a:graphic><a:graphicData><a:tbl><a:tblPr/><a:tblGrid>"#,
    );
    for w in widths {
        x += &format!(r#"<a:gridCol w="{w}"><a:extLst><a:ext uri="u"/></a:extLst></a:gridCol>"#);
    }
    x += "</a:tblGrid>";
    for (r, row) in rows.iter().enumerate() {
        x += &format!(r#"<a:tr h="{}">"#, 100 * (r + 1));
        for &c in row.iter() {
            let (text, attrs) = c.split_once('|').unwrap_or((c, ""));
            let attrs: String = attrs
                .split(',')
                .filter(|a| !a.is_empty())
                .map(|a| {
                    let (k, v) = a.split_once('=').unwrap();
                    format!(r#" {k}="{v}""#)
                })
                .collect();
            x += &format!(
                r#"<a:tc{attrs}><a:txBody><a:bodyPr/><a:p><a:r><a:rPr b="1"/><a:t>{text}</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc>"#
            );
        }
        x += "</a:tr>";
    }
    x += "</a:tbl></a:graphicData></a:graphic></p:graphicFrame>";
    parse(x.as_bytes()).unwrap().root
}

fn attr(f: &mut El, r: usize, c: usize, k: &str) -> Option<String> {
    let t = tbl_mut(f).unwrap();
    let tr = t.els().filter(|e| e.local() == "tr").nth(r).unwrap();
    let tc = tr.els().filter(|e| e.local() == "tc").nth(c).unwrap();
    tc.get(k).map(str::to_string)
}

fn widths(f: &mut El) -> Vec<i64> {
    let t = tbl_mut(f).unwrap();
    t.child("tblGrid")
        .unwrap()
        .els()
        .map(|c| c.get("w").unwrap().parse().unwrap())
        .collect()
}

#[test]
fn rows_go_in_at_the_top_middle_and_end_and_copy_formatting() {
    let mut f = frame(&[1000, 2000], &[&["a", "b"], &["c", "d"]]);
    let t = tbl_mut(&mut f).unwrap();
    insert_rows_at(t, 0, 1, None).unwrap();
    insert_rows_at(t, 2, 2, None).unwrap();
    insert_rows_at(t, 5, 1, None).unwrap();
    assert_eq!(
        texts(t),
        [
            ["", ""],
            ["a", "b"],
            ["", ""],
            ["", ""],
            ["c", "d"],
            ["", ""]
        ]
    );
    // The copy keeps the run properties and the row height, not the row's extension ids.
    let tr = t.els().filter(|e| e.local() == "tr").nth(2).unwrap();
    assert_eq!(tr.get("h"), Some("100"));
    assert!(tr.find_all("rPr").iter().all(|r| r.get("b") == Some("1")));
    assert!(insert_rows_at(t, 7, 1, None).is_err());
    delete_rows(t, 0, 1).unwrap();
    delete_rows(t, 1, 2).unwrap();
    assert_eq!(texts(t), [["a", "b"], ["c", "d"], ["", ""]]);
    assert!(delete_rows(t, 0, 3).is_err());
    assert!(delete_rows(t, 2, 2).is_err());
}

#[test]
fn a_row_inside_a_vertical_merge_widens_it_and_one_at_its_edge_does_not() {
    // (0,0) spans rows 0–1.
    let mut f = frame(
        &[1000, 1000],
        &[&["m|rowSpan=2", "b"], &["|vMerge=1", "d"], &["e", "f"]],
    );
    let t = tbl_mut(&mut f).unwrap();
    insert_rows_at(t, 1, 1, None).unwrap();
    insert_rows_at(t, 3, 1, None).unwrap();
    assert_eq!(attr(&mut f, 0, 0, "rowSpan").as_deref(), Some("3"));
    assert_eq!(attr(&mut f, 1, 0, "vMerge").as_deref(), Some("1"));
    assert_eq!(attr(&mut f, 1, 1, "vMerge"), None);
    assert_eq!(attr(&mut f, 3, 0, "vMerge"), None);
    assert_eq!(attr(&mut f, 3, 0, "rowSpan"), None);
}

#[test]
fn deleting_a_merge_origin_moves_it_down_with_its_text() {
    let mut f = frame(
        &[1000, 1000],
        &[
            &["m|rowSpan=3", "b"],
            &["|vMerge=1", "d"],
            &["|vMerge=1", "f"],
        ],
    );
    let t = tbl_mut(&mut f).unwrap();
    delete_rows(t, 0, 1).unwrap();
    assert_eq!(texts(t)[0], ["m", "d"]);
    assert_eq!(attr(&mut f, 0, 0, "rowSpan").as_deref(), Some("2"));
    assert_eq!(attr(&mut f, 0, 0, "vMerge"), None);
    let t = tbl_mut(&mut f).unwrap();
    delete_rows(t, 1, 1).unwrap();
    assert_eq!(attr(&mut f, 0, 0, "rowSpan"), None);
}

#[test]
fn a_two_by_two_merge_stays_whole_when_a_row_and_a_column_go_in() {
    let mut f = frame(
        &[1000, 1000, 1000],
        &[
            &["m|rowSpan=2,gridSpan=2", "|hMerge=1", "c"],
            &["|vMerge=1", "|hMerge=1,vMerge=1", "f"],
        ],
    );
    let t = tbl_mut(&mut f).unwrap();
    insert_rows_at(t, 1, 1, None).unwrap();
    insert_cols_at(t, 1, 1, None).unwrap();
    assert_eq!(attr(&mut f, 0, 0, "rowSpan").as_deref(), Some("3"));
    assert_eq!(attr(&mut f, 0, 0, "gridSpan").as_deref(), Some("3"));
    for (r, c) in [(1, 1), (1, 2), (2, 1)] {
        assert_eq!(
            attr(&mut f, r, c, "hMerge").as_deref(),
            Some("1"),
            "({r},{c})"
        );
    }
    assert_eq!(attr(&mut f, 0, 3, "hMerge"), None);
    assert_eq!(widths(&mut f).len(), 4);
}

#[test]
fn columns_go_in_and_out_with_their_widths_and_merges() {
    let mut f = frame(
        &[1000, 2000, 3000],
        &[&["m|gridSpan=2", "|hMerge=1", "c"], &["d", "e", "f"]],
    );
    let t = tbl_mut(&mut f).unwrap();
    insert_cols_at(t, 0, 1, None).unwrap();
    insert_cols_at(t, 4, 1, None).unwrap();
    assert_eq!(texts(t), [["", "m", "", "c", ""], ["", "d", "e", "f", ""]]);
    assert_eq!(widths(&mut f), [1000, 1000, 2000, 3000, 3000]);
    let t = tbl_mut(&mut f).unwrap();
    // The copied grid column drops PowerPoint's column id.
    assert!(t
        .child("tblGrid")
        .unwrap()
        .els()
        .next()
        .unwrap()
        .children
        .is_empty());
    delete_cols(t, 0, 2).unwrap();
    assert_eq!(texts(t), [["m", "c", ""], ["e", "f", ""]]);
    assert_eq!(attr(&mut f, 0, 0, "gridSpan"), None);
    assert_eq!(attr(&mut f, 0, 0, "hMerge"), None);
    fit_width(&mut f, None);
    assert_eq!(widths(&mut f), [2000, 3000, 3000]);
    let cx = |f: &El| {
        f.child("xfrm")
            .unwrap()
            .child("ext")
            .unwrap()
            .get("cx")
            .map(str::to_string)
    };
    assert_eq!(cx(&f).as_deref(), Some("8000"));
    let t = tbl_mut(&mut f).unwrap();
    assert!(delete_cols(t, 0, 3).is_err());
    assert!(insert_cols_at(t, 4, 1, None).is_err());
}

#[test]
fn a_table_that_grows_past_the_limit_is_scaled_back() {
    let mut f = frame(&[1000, 3000], &[&["a", "b"]]);
    fit_width(&mut f, Some(2000));
    assert_eq!(widths(&mut f), [500, 1500]);
    assert_eq!(
        f.child("xfrm").unwrap().child("ext").unwrap().get("cx"),
        Some("2000")
    );
}
