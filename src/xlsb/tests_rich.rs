//! Sheets with hyperlinks, notes, filters, conditional formats and validations (BIN17):
//! record order on save, row and column edits that move them.

use serde_json::json;

use super::records::{self, rt};
use super::save::entries;
use super::test_writer::*;
use crate::edit::edit_xlsb_bytes;
use crate::xlsx::ops::Op;

pub(super) const S2: &str = "Chi tiết";
const AFILTER: u16 = 0x00A1;
const PROTECTION: u16 = 0x0217;
const MARGINS: u16 = 0x01DC;

pub(super) fn ops(v: serde_json::Value) -> Vec<Op> {
    serde_json::from_value(v).expect("ops")
}

pub(super) fn save(book: &[u8], v: serde_json::Value) -> Vec<u8> {
    edit_xlsb_bytes(book, &ops(v))
        .unwrap_or_else(|e| panic!("{}: {}", e.code, e.reason))
        .bytes
}

pub(super) fn book_with(s2: SheetSpec, extra: &[(String, Vec<u8>)]) -> Vec<u8> {
    let base = package(
        &workbook_part(&sample_book()),
        &styles_part(&sample_styles()),
        Some(&sst_part(&SAMPLE_STRINGS)),
        &[sheet_part(&sample_sheet1()), sheet_part(&s2)],
    );
    if extra.is_empty() {
        return base;
    }
    let mut parts = entries(&base).unwrap();
    for (name, data) in extra {
        match parts.iter_mut().find(|p| &p.0 == name) {
            Some(p) => p.1 = data.clone(),
            None => parts.push((name.clone(), data.clone())),
        }
    }
    zip_parts(&parts)
}

pub(super) fn part(bytes: &[u8], name: &str) -> Vec<u8> {
    entries(bytes)
        .unwrap()
        .into_iter()
        .find(|e| e.0 == name)
        .unwrap_or_else(|| panic!("{name} missing"))
        .1
}

/// The top-level record types of a worksheet part after its cell table.
fn families(data: &[u8]) -> Vec<u16> {
    let recs = records::all(data).unwrap();
    let end = recs
        .iter()
        .position(|r| r.rt == rt::END_SHEET_DATA)
        .unwrap();
    recs[end + 1..]
        .iter()
        .filter(|r| r.depth == 1)
        .map(|r| r.rt)
        .collect()
}

fn protected_filtered_sheet() -> SheetSpec {
    let mut s2 = sample_sheet2();
    s2.after_data = vec![
        rec(PROTECTION, &[0; 66]),
        rec(AFILTER, &B::new().rfx(0, 1, 0, 0).0),
        mark(AFILTER + 1),
    ];
    s2.tail = vec![rec(MARGINS, &[0; 48])];
    s2
}

#[test]
fn a_first_merge_goes_after_protection_and_the_filter() {
    let book = book_with(protected_filtered_sheet(), &[]);
    let out = save(
        &book,
        json!([{ "op": "merge_cells", "sheet": S2, "range": "A5:B5" }]),
    );
    let fam = families(&part(&out, "xl/worksheets/sheet2.bin"));
    let pos = |t: u16| fam.iter().position(|&x| x == t).unwrap();
    assert!(pos(PROTECTION) < pos(AFILTER));
    assert!(pos(AFILTER) < pos(rt::BEGIN_MERGE_CELLS));
    assert!(pos(rt::BEGIN_MERGE_CELLS) < pos(MARGINS));
}

const CF: u16 = 0x01CD;
const DVAL: u16 = 0x0040;

fn hlink(r: u32, c: u32) -> Vec<u8> {
    let body = B::new()
        .rfx(r, r, c, c)
        .wide("rId9")
        .wide("")
        .wide("")
        .wide("");
    rec(rt::HLINK, &body.0)
}

/// A whole-number validation (1 to 10) on `range`.
fn validation(range: (u32, u32, u32, u32)) -> Vec<Vec<u8>> {
    let (r1, r2, c1, c2) = range;
    let mut dval = B::new().u32(1).u32(1).rfx(r1, r2, c1, c2);
    for _ in 0..4 {
        dval = dval.u32(u32::MAX);
    }
    let dval = dval.formula(&ptg::int(1), &[]).formula(&ptg::int(10), &[]);
    vec![
        rec(0x023D, &B::new().raw(&[0; 14]).u32(1).0),
        rec(DVAL, &dval.0),
        mark(0x023E),
    ]
}

/// "Chi tiết" with a filter on A1:C4, a format on A1:B4, a validation on C1:C4 and links
/// on B2 and C1.
fn rich_sheet(rule: &[u8]) -> SheetSpec {
    let mut s2 = sample_sheet2();
    s2.after_data = vec![rec(AFILTER, &B::new().rfx(0, 3, 0, 2).0), mark(AFILTER + 1)];
    s2.tail = cond_format((0, 3, 0, 1), rule);
    s2.tail.extend(validation((0, 3, 2, 2)));
    s2.tail
        .extend([hlink(1, 1), hlink(0, 2), rec(MARGINS, &[0; 48])]);
    s2
}

/// (record type, ranges) of every ranged record of a worksheet part.
fn ranged(data: &[u8]) -> Vec<(u16, Vec<[u32; 4]>)> {
    records::all(data)
        .unwrap()
        .into_iter()
        .filter_map(|r| Some((r.rt, super::ranges::of(r.rt, &data[r.body.clone()])?)))
        .collect()
}

fn row_then_col() -> serde_json::Value {
    json!([
        { "op": "insert_rows", "sheet": S2, "before": 1, "count": 1 },
        { "op": "delete_cols", "sheet": S2, "from": "B", "count": 1 }
    ])
}

#[test]
fn links_filters_formats_and_validations_follow_rows_and_columns() {
    let book = book_with(rich_sheet(&ptg::int(5)), &[]);
    let out = save(&book, row_then_col());
    let sheet = part(&out, "xl/worksheets/sheet2.bin");
    assert_eq!(
        ranged(&sheet),
        vec![
            (AFILTER, vec![[1, 4, 0, 1]]),
            (CF, vec![[1, 4, 0, 0]]),
            (DVAL, vec![[1, 4, 1, 1]]),
            // B2 went with column B; C1 is now B2.
            (rt::HLINK, vec![[1, 1, 1, 1]]),
        ]
    );
    assert_eq!(super::order::out_of_order(&sheet), None);
}

#[test]
fn a_rule_with_references_or_a_filtered_column_refuses() {
    let book = book_with(rich_sheet(&ptg::cell(0, 0, false)), &[]);
    let e = edit_xlsb_bytes(&book, &ops(row_then_col())).err().unwrap();
    assert_eq!(e.code, "xlsb_structure_unsupported");
    assert!(e.reason.contains("conditional formats"), "{}", e.reason);
    let mut s2 = rich_sheet(&ptg::int(5));
    s2.after_data
        .insert(1, rec(0x00A3, &B::new().u32(1).u16(0).0));
    s2.after_data.insert(2, mark(0x00A4));
    let book = book_with(s2, &[]);
    let cols = json!([{ "op": "insert_cols", "sheet": S2, "before": "B", "count": 1 }]);
    let e = edit_xlsb_bytes(&book, &ops(cols)).err().unwrap();
    assert!(e.reason.contains("filter"), "{}", e.reason);
    // Rows still move under a filter.
    save(
        &book,
        json!([{ "op": "insert_rows", "sheet": S2, "before": 2, "count": 1 }]),
    );
}

#[test]
fn the_gate_rejects_a_link_left_behind() {
    let book = book_with(rich_sheet(&ptg::int(5)), &[]);
    let r = crate::edit::edit_xlsb_with(
        &book,
        &ops(row_then_col()),
        |_| Ok(()),
        |bytes| {
            let mut parts = entries(bytes).unwrap();
            let p = parts
                .iter_mut()
                .find(|p| p.0 == "xl/worksheets/sheet2.bin")
                .unwrap();
            let link = records::all(&p.1)
                .unwrap()
                .into_iter()
                .find(|r| r.rt == rt::HLINK)
                .unwrap();
            p.1[link.body.start] += 1;
            *bytes = zip_parts(&parts);
        },
    );
    assert_eq!(r.err().unwrap().code, "gate_bin_rejected");
}

/// x2t (ONLYOFFICE) reads the moved filter, format and link where the save put them, and
/// as many validations as in the original. Run with `X2T=/path/to/x2t cargo test --
/// --ignored x2t`.
#[test]
#[ignore = "needs ONLYOFFICE x2t (X2T env var)"]
fn x2t_reads_moved_links_filters_formats_and_validations() {
    let x2t = std::env::var("X2T").expect("X2T");
    let dir = std::env::temp_dir().join(format!("bin17-x2t-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sheet_xml = |name: &str, bytes: &[u8]| {
        let (input, output) = (
            dir.join(format!("{name}.xlsb")),
            dir.join(format!("{name}.xlsx")),
        );
        std::fs::write(&input, bytes).unwrap();
        let status = std::process::Command::new(&x2t)
            .arg(&input)
            .arg(&output)
            .status()
            .unwrap();
        assert!(status.success(), "x2t failed on {name}");
        let xlsx = std::fs::read(&output).unwrap();
        String::from_utf8(part(&xlsx, "xl/worksheets/sheet2.xml")).unwrap()
    };
    let book = book_with(rich_sheet(&ptg::int(5)), &[]);
    let before = sheet_xml("original", &book);
    let xml = sheet_xml("moved", &save(&book, row_then_col()));
    std::fs::remove_dir_all(&dir).ok();
    for want in [
        r#"<autoFilter ref="A2:B5""#,
        r#"sqref="A2:A5""#,
        r#"ref="B2""#,
    ] {
        assert!(xml.contains(want), "{want} missing in {xml}");
    }
    assert_eq!(xml.matches("<hyperlink ").count(), 1, "{xml}");
    let dv = |x: &str| x.matches("<dataValidation ").count();
    assert_eq!(dv(&before), dv(&xml));
    if dv(&xml) > 0 {
        assert!(xml.contains(r#"sqref="B2:B5""#), "{xml}");
    }
}

pub(super) const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// "Chi tiết" with an external link on B2 (rId1), a link to `Doanh thu!A1` on C1 and a
/// note on A2, through the sheet's relationships.
pub(super) fn noted_book() -> Vec<u8> {
    let mut s2 = sample_sheet2();
    let to_place = B::new()
        .rfx(0, 0, 2, 2)
        .wide("")
        .wide("'Doanh thu'!A1")
        .wide("Đến tổng")
        .wide("");
    s2.tail = vec![hlink_to(1, 1, "rId1"), rec(rt::HLINK, &to_place.0)];
    let rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/hyperlink" Target="https://ambadesk.com/" TargetMode="External"/><Relationship Id="rId2" Type="{REL}/comments" Target="../comments1.bin"/></Relationships>"#
    );
    book_with(
        s2,
        &[
            (
                "xl/worksheets/_rels/sheet2.bin.rels".into(),
                rels.into_bytes(),
            ),
            (
                "xl/comments1.bin".into(),
                comments_part("Kế toán", (1, 0), "Số liệu tạm"),
            ),
        ],
    )
}

pub(super) fn hlink_to(r: u32, c: u32, rel: &str) -> Vec<u8> {
    let body = B::new()
        .rfx(r, r, c, c)
        .wide(rel)
        .wide("")
        .wide("")
        .wide("");
    rec(rt::HLINK, &body.0)
}

#[test]
fn notes_and_links_show_in_the_twin() {
    let twin = super::convert(&noted_book()).unwrap().xlsx;
    let mut wb = crate::xlsx::Workbook::open(twin).unwrap();
    let part = wb.sheet_part(S2).unwrap();
    let notes = wb.read_notes(&part).unwrap();
    assert_eq!(notes.comments.len(), 1);
    let c = &notes.comments[0];
    assert_eq!(
        (c.row, c.col, c.author.as_str(), c.text.as_str()),
        (1, 0, "Kế toán", "Số liệu tạm")
    );
    let links: Vec<_> = notes
        .links
        .iter()
        .map(|l| serde_json::to_value(l).unwrap())
        .collect();
    assert_eq!(links.len(), 2, "{links:?}");
    let text = serde_json::to_string(&links).unwrap();
    assert!(text.contains("https://ambadesk.com/"), "{text}");
    assert!(text.contains("'Doanh thu'!A1"), "{text}");
    assert!(text.contains("Đến tổng"), "{text}");
}
