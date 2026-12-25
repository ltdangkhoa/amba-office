//! Hyperlink edits saved back into `.xlsb` (BIN17c): new, edited and removed BrtHLink
//! records, their sheet relationships, and the gate checks on both. Threaded comments
//! refuse the edits that would move or rewrite them.

use serde_json::json;

use super::links_out::Key;
use super::records::{self, rt};
use super::save::entries;
use super::test_writer::*;
use super::tests_rich::{book_with, hlink_to, noted_book, ops, part, save, REL, S2};
use crate::edit::{edit_xlsb_bytes, edit_xlsb_with};

const SHEET: &str = "xl/worksheets/sheet2.bin";
const RELS: &str = "xl/worksheets/_rels/sheet2.bin.rels";
const MARGINS: u16 = 0x01DC;

/// (row, col, url, location, tooltip) of each link of `S2` after converting `bytes`.
fn links(bytes: &[u8]) -> Vec<Key> {
    let twin = super::convert(bytes).unwrap().xlsx;
    let mut wb = crate::xlsx::Workbook::open(twin).unwrap();
    let p = wb.sheet_part(S2).unwrap();
    super::links_out::keys(&wb.read_notes(&p).unwrap().links)
}

fn rels(bytes: &[u8]) -> String {
    String::from_utf8(part(bytes, RELS)).unwrap()
}

fn families(data: &[u8]) -> Vec<u16> {
    records::all(data)
        .unwrap()
        .into_iter()
        .filter(|r| r.depth == 1 && matches!(r.rt, rt::HLINK | MARGINS))
        .map(|r| r.rt)
        .collect()
}

fn url(r: u32, c: u32, u: &str) -> Key {
    (r, c, Some(u.into()), None, None)
}

#[test]
fn a_new_link_gets_a_record_and_a_relationship() {
    let book = noted_book();
    let out = save(
        &book,
        json!([{ "op": "set_hyperlink", "sheet": S2, "cell": "A1", "url": "https://example.com/a" }]),
    );
    assert!(links(&out).contains(&url(0, 0, "https://example.com/a")));
    assert_eq!(links(&out).len(), 3);
    let rels = rels(&out);
    assert!(rels.contains(r#"Target="https://example.com/a""#), "{rels}");
    assert!(rels.contains("comments1.bin"), "{rels}");
    assert_eq!(super::order::out_of_order(&part(&out, SHEET)), None);
    // Every other part is untouched.
    let (a, b) = (entries(&book).unwrap(), entries(&out).unwrap());
    for (name, data) in &a {
        if name != SHEET && name != RELS {
            assert_eq!(&b.iter().find(|e| &e.0 == name).unwrap().1, data, "{name}");
        }
    }
}

#[test]
fn an_edited_link_drops_its_old_relationship() {
    let out = save(
        &noted_book(),
        json!([{ "op": "set_hyperlink", "sheet": S2, "cell": "B2", "url": "https://example.com/b", "tooltip": "Mới" }]),
    );
    let got = links(&out);
    assert!(got.contains(&(
        1,
        1,
        Some("https://example.com/b".into()),
        None,
        Some("Mới".into())
    )));
    assert!(!got
        .iter()
        .any(|l| l.2.as_deref() == Some("https://example.org/")));
    let rels = rels(&out);
    assert!(!rels.contains("example.org"), "{rels}");
    assert_eq!(rels.matches("/hyperlink\"").count(), 1, "{rels}");
}

#[test]
fn a_removed_place_link_leaves_the_relationships_alone() {
    let book = noted_book();
    let out = save(
        &book,
        json!([{ "op": "delete_hyperlink", "sheet": S2, "cell": "C1" }]),
    );
    assert_eq!(links(&out), vec![url(1, 1, "https://example.org/")]);
    assert_eq!(part(&out, RELS), part(&book, RELS));
    let recs = families(&part(&out, SHEET));
    assert_eq!(recs.iter().filter(|&&t| t == rt::HLINK).count(), 1);
}

#[test]
fn links_on_a_sheet_without_relationships() {
    let mut s2 = sample_sheet2();
    s2.tail = vec![rec(MARGINS, &[0; 48])];
    let book = book_with(s2, &[]);
    // A place needs no relationship part.
    let out = save(
        &book,
        json!([{ "op": "set_hyperlink", "sheet": S2, "cell": "B3", "location": "'Doanh thu'!A1" }]),
    );
    assert_eq!(
        links(&out),
        vec![(2, 1, None, Some("'Doanh thu'!A1".into()), None)]
    );
    assert!(entries(&out).unwrap().iter().all(|e| e.0 != RELS));
    assert_eq!(families(&part(&out, SHEET)), vec![rt::HLINK, MARGINS]);
    // An address creates it.
    let out = save(
        &out,
        json!([{ "op": "set_hyperlink", "sheet": S2, "cell": "A1", "url": "mailto:ke.toan@example.com" }]),
    );
    assert_eq!(links(&out).len(), 2);
    assert!(rels(&out).contains("mailto:ke.toan@example.com"));
    assert_eq!(
        families(&part(&out, SHEET)),
        vec![rt::HLINK, rt::HLINK, MARGINS]
    );
}

#[test]
fn a_link_with_row_edits_in_one_batch_refuses() {
    let e = edit_xlsb_bytes(
        &noted_book(),
        &ops(json!([
            { "op": "set_hyperlink", "sheet": "Doanh thu", "cell": "A1", "url": "https://example.com/" },
            { "op": "insert_rows", "sheet": "Doanh thu", "before": 1, "count": 1 }
        ])),
    )
    .err()
    .unwrap();
    assert_eq!(e.code, "xlsb_edit_unsupported", "{}", e.reason);
}

fn tampered(f: impl FnOnce(&mut Vec<(String, Vec<u8>)>)) -> &'static str {
    let r = edit_xlsb_with(
        &noted_book(),
        &ops(
            json!([{ "op": "set_hyperlink", "sheet": S2, "cell": "A1", "url": "https://example.com/a" }]),
        ),
        |_| Ok(()),
        |bytes| {
            let mut parts = entries(bytes).unwrap();
            f(&mut parts);
            *bytes = zip_parts(&parts);
        },
    );
    r.err().map_or("ok", |e| e.code)
}

#[test]
fn the_gate_checks_links_and_their_relationships() {
    assert_eq!(tampered(|_| {}), "ok");
    // The new link's record went missing.
    assert_eq!(
        tampered(|parts| {
            let p = parts.iter_mut().find(|p| p.0 == SHEET).unwrap();
            let last = records::all(&p.1)
                .unwrap()
                .into_iter()
                .rfind(|r| r.rt == rt::HLINK)
                .unwrap();
            p.1.drain(last.header.start..last.body.end);
        }),
        "gate_bin_rejected"
    );
    // A relationship other than a link target changed.
    assert_eq!(
        tampered(|parts| {
            let p = parts.iter_mut().find(|p| p.0 == RELS).unwrap();
            p.1 = String::from_utf8(p.1.clone())
                .unwrap()
                .replace("comments1.bin", "comments2.bin")
                .into_bytes();
        }),
        "gate_bin_rejected"
    );
}

/// "Chi tiết" with a note on A2 that is the fallback of a threaded comment.
fn threaded_book() -> Vec<u8> {
    let mut s2 = sample_sheet2();
    s2.tail = vec![hlink_to(1, 1, "rId1")];
    let rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/hyperlink" Target="https://example.org/" TargetMode="External"/><Relationship Id="rId2" Type="{REL}/comments" Target="../comments1.bin"/><Relationship Id="rId3" Type="http://schemas.microsoft.com/office/2017/10/relationships/threadedComment" Target="../threadedComments/threadedComment1.xml"/></Relationships>"#
    );
    let thread = r#"<?xml version="1.0" encoding="UTF-8"?><ThreadedComments xmlns="http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments"><threadedComment ref="A2" dT="2026-11-30T08:00:00.00" personId="{1}" id="{2}"><text>Số liệu tạm</text></threadedComment></ThreadedComments>"#;
    book_with(
        s2,
        &[
            (RELS.into(), rels.into_bytes()),
            (
                "xl/comments1.bin".into(),
                comments_part("Kế toán", (1, 0), "Số liệu tạm"),
            ),
            (
                "xl/threadedComments/threadedComment1.xml".into(),
                thread.as_bytes().to_vec(),
            ),
        ],
    )
}

#[test]
fn threaded_comments_refuse_moves() {
    let book = threaded_book();
    for op in [
        json!({ "op": "insert_rows", "sheet": S2, "before": 1, "count": 1 }),
        json!({ "op": "insert_cols", "sheet": S2, "before": "A", "count": 1 }),
    ] {
        let e = edit_xlsb_bytes(&book, &ops(json!([op.clone()])))
            .err()
            .unwrap_or_else(|| panic!("{op} was saved"));
        assert!(e.reason.contains("threaded comments"), "{op}: {}", e.reason);
    }
    // Other sheets and the links still save.
    save(
        &book,
        json!([{ "op": "insert_rows", "sheet": "Doanh thu", "before": 1, "count": 1 }]),
    );
    let out = save(
        &book,
        json!([{ "op": "set_hyperlink", "sheet": S2, "cell": "A1", "url": "https://example.com/" }]),
    );
    assert_eq!(links(&out).len(), 2);
}

/// The steps of the `x-xlsb-rich` QA scenario, one save each.
#[test]
fn the_rich_book_takes_row_column_link_and_merge_edits() {
    let mut book = rich();
    for step in [
        json!({ "op": "insert_rows", "sheet": S2, "before": 1, "count": 1 }),
        json!({ "op": "delete_cols", "sheet": S2, "from": "B", "count": 1 }),
        json!({ "op": "set_hyperlink", "sheet": S2, "cell": "A6", "url": "https://example.com/a" }),
        json!({ "op": "set_hyperlink", "sheet": S2, "cell": "A6", "url": "https://example.com/b" }),
        json!({ "op": "merge_cells", "sheet": S2, "range": "A7:B7" }),
    ] {
        book = save(&book, json!([step]));
    }
    assert_eq!(
        links(&book),
        vec![
            url(1, 1, "https://example.org/"),
            url(5, 0, "https://example.com/b")
        ]
    );
    let sheet = part(&book, SHEET);
    let ranged: Vec<_> = records::all(&sheet)
        .unwrap()
        .into_iter()
        .filter_map(|r| Some((r.rt, super::ranges::of(r.rt, &sheet[r.body.clone()])?)))
        .collect();
    assert!(ranged.contains(&(0x00A1, vec![[1, 4, 0, 1]])), "{ranged:?}");
    assert!(ranged.contains(&(0x01CD, vec![[1, 4, 0, 0]])), "{ranged:?}");
    // The note steps: add D7, edit it, delete A1, insert a row above D7.
    const S1: &str = "Doanh thu";
    for step in [
        json!({ "op": "set_comment", "sheet": S1, "cell": "D7", "text": "Cần đối chiếu", "author": "AMBA" }),
        json!({ "op": "set_comment", "sheet": S1, "cell": "D7", "text": "Đã đối chiếu", "author": "AMBA" }),
        json!({ "op": "delete_comment", "sheet": S1, "cell": "A1" }),
        json!({ "op": "insert_rows", "sheet": S1, "before": 7, "count": 1 }),
    ] {
        book = save(&book, json!([step]));
    }
    let twin = super::convert(&book).unwrap().xlsx;
    let mut wb = crate::xlsx::Workbook::open(twin).unwrap();
    let part = wb.sheet_part(S1).unwrap();
    let notes = super::notes_out::keys(&wb.read_notes(&part).unwrap().comments);
    assert_eq!(notes, vec![(7, 3, "AMBA".into(), "Đã đối chiếu".into())]);
}

/// `S2` with `n` links to addresses of their own and `n` notes by authors of their own.
fn crowded(n: u32) -> Vec<u8> {
    let mut s2 = sample_sheet2();
    s2.tail = (0..n).map(|i| hlink_to(i, 0, &format!("rId{i}"))).collect();
    let mut rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="notes" Type="{REL}/comments" Target="../comments1.bin"/>"#
    );
    for i in 0..n {
        rels += &format!(
            r#"<Relationship Id="rId{i}" Type="{REL}/hyperlink" Target="https://example.org/{i}" TargetMode="External"/>"#
        );
    }
    rels += "</Relationships>";
    let mut comments = Vec::new();
    let mut put = |t: u16, body: &[u8]| records::put_record(&mut comments, t, body);
    use super::notes::{BEGIN_COMMENT, COMMENT_AUTHOR, COMMENT_TEXT};
    put(0x0274, &[]);
    put(0x0276, &[]);
    for i in 0..n {
        put(COMMENT_AUTHOR, &B::new().wide(&format!("A{i}")).0);
    }
    put(0x0277, &[]);
    put(0x0279, &[]);
    for i in 0..n {
        let mut begin = i.to_le_bytes().to_vec();
        begin.extend(B::new().rfx(i, i, 1, 1).0);
        begin.extend([0; 16]);
        put(BEGIN_COMMENT, &begin);
        let mut text = vec![0];
        text.extend(B::new().wide(&format!("N{i}")).0);
        put(COMMENT_TEXT, &text);
        put(0x027C, &[]);
    }
    put(0x027A, &[]);
    put(0x0275, &[]);
    book_with(
        s2,
        &[
            (RELS.into(), rels.into_bytes()),
            ("xl/comments1.bin".into(), comments),
        ],
    )
}

/// The time grows with the number of links and notes, not with its square, which took minutes.
#[test]
fn many_links_and_notes_open_and_save_in_time() {
    const MANY: u32 = 20_000;
    let book = crowded(MANY);
    let start = std::time::Instant::now();
    let read = links(&book);
    assert_eq!(read.len(), MANY as usize);
    assert!(read.contains(&url(
        MANY - 1,
        0,
        &format!("https://example.org/{}", MANY - 1)
    )));
    let opened = start.elapsed();
    let out = save(
        &book,
        json!([
            { "op": "set_hyperlink", "sheet": S2, "cell": "D1", "url": "https://example.com/a" },
            { "op": "set_comment", "sheet": S2, "cell": "D1", "text": "Mới", "author": "A7" }
        ]),
    );
    let all = start.elapsed();
    assert_eq!(links(&out).len(), MANY as usize + 1);
    assert!(all.as_secs() < 30, "opened in {opened:?}, all in {all:?}");
}
