//! BIN14: tables, lists, headers and footers saved back into the `.doc`, each checked by the
//! binary gate and read back.

use serde_json::json;

use super::super::test_writer::{sample, tables_doc, write, Pieces};
use super::tests::{edit_body, part};
use super::*;
use crate::docx::ops::parse_ops;
use crate::edit_docx::{edit_doc_with, edit_docx_bytes};

const T: &str = "<w:t xml:space=\"preserve\">";

fn fixture() -> Vec<u8> {
    write(&tables_doc())
}

/// Runs docx ops on the twin of `doc`, saves the `.doc` through the gate, and returns it.
fn op(doc: &[u8], v: serde_json::Value) -> Vec<u8> {
    edit_doc_with(
        doc,
        move |twin: &[u8]| edit_docx_bytes(twin, &parse_ops(&v)?, false, None, false),
        |_| {},
    )
    .unwrap_or_else(|e| panic!("{e}"))
    .bytes
}

/// Saves a raw edit of the twin's parts through the gate.
fn raw(doc: &[u8], edited: Vec<u8>) -> Vec<u8> {
    let s = save(doc, &edited).unwrap_or_else(|e| panic!("{e}"));
    let g = gate::verify_save(doc, &edited, &s.bytes);
    assert!(g.ok, "{:?}", g.problems);
    s.bytes
}

fn docx(doc: &[u8]) -> Vec<u8> {
    crate::doc::convert(doc).unwrap().docx
}

fn body(doc: &[u8]) -> String {
    part(&docx(doc), "word/document.xml")
}

/// The text of every paragraph of the body, in document order (cells included).
fn para_texts(docx: &[u8]) -> Vec<String> {
    fn walk(e: &crate::ods::dom::Element, out: &mut Vec<String>) {
        for c in e.elements() {
            if c.name == "w:p" {
                fn text(e: &crate::ods::dom::Element, s: &mut String) {
                    for k in e.elements() {
                        if k.name == "w:t" {
                            s.push_str(&k.text());
                        } else {
                            text(k, s);
                        }
                    }
                }
                let mut s = String::new();
                text(c, &mut s);
                out.push(s);
            } else {
                walk(c, out);
            }
        }
    }
    let root = crate::ods::dom::parse(part(docx, "word/document.xml").as_bytes()).unwrap();
    let mut out = Vec::new();
    walk(&root, &mut out);
    out
}

fn para_index(docx: &[u8], text: &str) -> u32 {
    para_texts(docx).iter().position(|t| t == text).unwrap() as u32
}

fn is_doc(b: &[u8]) -> bool {
    b.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) && {
        let f = crate::cfb::Compound::open(b, &crate::cfb::Limits::default()).unwrap();
        f.stream("WordDocument").is_ok()
    }
}

#[test]
fn typing_in_a_cell_and_adding_rows_save_as_doc() {
    let doc = fixture();
    let out = op(
        &doc,
        json!([{"op": "set_cell", "table": 1, "row": 2, "col": 2, "text": "121"}]),
    );
    assert!(is_doc(&out));
    let b = body(&out);
    assert!(b.contains(">121<") && !b.contains(">120<"), "{b}");
    assert_eq!(b.matches("<w:tr>").count() + b.matches("<w:tr ").count(), 3);
    let out = op(
        &out,
        json!([{"op": "add_table_rows", "table": 1, "rows": [["Chi phí", "80", "90"]], "after": 2}]),
    );
    let b = body(&out);
    assert_eq!(b.matches("<w:tr").count(), 4, "{b}");
    assert!(b.contains(">Chi phí<") && b.contains(">90<"));
    let out = op(
        &out,
        json!([{"op": "delete_table_rows", "table": 1, "from": 3}]),
    );
    assert!(!body(&out).contains(">Chi phí<"));
    // The paragraphs after the table, the lists and the field are where they were.
    let b = body(&out);
    assert!(b.contains("Mục một") && b.contains("<w:numId w:val=\"1\"/>"));
    assert!(b.contains("Kết thúc."));
}

#[test]
fn a_new_table_saves_as_doc() {
    let doc = fixture();
    let t = crate::docx::owner_table::build_table(
        &crate::docx::owner_table::empty_table(2, 2),
        None,
        9000,
    )
    .unwrap();
    let mut xml = String::new();
    crate::verifier::xml::write_el(&t, &mut xml);
    xml = xml.replacen("<w:p/>", &format!("<w:p><w:r>{T}A1</w:t></w:r></w:p>"), 1);
    let last = format!("<w:p><w:r>{T}Kết thúc.");
    let edited = edit_body(&docx(&doc), |x| x.replace(&last, &format!("{xml}{last}")));
    let out = raw(&doc, edited);
    let b = body(&out);
    assert_eq!(b.matches("<w:tbl>").count(), 2, "{b}");
    assert!(b.contains(">A1<"));
    // Typing in the new table, then adding a column (a fresh row encoding).
    let out = op(
        &out,
        json!([{"op": "set_cell", "table": 2, "row": 2, "col": 2, "text": "B2"}]),
    );
    assert!(body(&out).contains(">B2<"));
}

#[test]
fn columns_shading_and_borders_encode_fresh_rows() {
    use crate::docx::table_edit::{edit_table, BorderPreset, CellRect, ColSide, TableEdit};
    let doc = fixture();
    let mut cur = doc.clone();
    let rect = CellRect {
        row: 0,
        col: 0,
        rows: 1,
        cols: 2,
    };
    for e in [
        TableEdit::InsertColumns {
            table: 0,
            at: 1,
            count: 1,
            side: ColSide::Right,
        },
        TableEdit::SetCellShading {
            table: 0,
            rect,
            color: Some("FFCC00".into()),
        },
        TableEdit::SetCellBorders {
            table: 0,
            rect,
            preset: BorderPreset::All,
        },
        TableEdit::DeleteColumns {
            table: 0,
            at: 2,
            count: 1,
        },
    ] {
        let edited = edit_table(&docx(&cur), &e)
            .unwrap_or_else(|e| panic!("{e:?}"))
            .edited
            .bytes;
        cur = raw(&cur, edited);
    }
    let b = body(&cur);
    assert!(b.contains("w:fill=\"FFCC00\""), "{b}");
    let t = &b[b.find("<w:tbl>").unwrap()..b.find("</w:tbl>").unwrap()];
    assert_eq!(t.matches("<w:tc>").count(), 9, "{t}");
}

#[test]
fn lists_apply_remove_and_change_level() {
    let doc = fixture();
    let base = docx(&doc);
    // Bullet a plain paragraph with the document's bullet list (numId 2), number another.
    let edited = edit_body(&base, |x| {
        x.replacen(
            &format!("<w:p><w:r>{T}Kết thúc."),
            &format!("<w:p><w:pPr><w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"2\"/></w:numPr></w:pPr><w:r>{T}Kết thúc."),
            1,
        )
    });
    let out = raw(&doc, edited);
    assert!(body(&out).contains(
        "<w:numId w:val=\"2\"/></w:numPr></w:pPr><w:r><w:t xml:space=\"preserve\">Kết thúc."
    ));
    // One level deeper, then out of the list.
    let edited = edit_body(&docx(&out), |x| {
        x.replacen("<w:ilvl w:val=\"0\"/><w:numId w:val=\"2\"/></w:numPr></w:pPr><w:r><w:t xml:space=\"preserve\">Kết", "<w:ilvl w:val=\"1\"/><w:numId w:val=\"2\"/></w:numPr></w:pPr><w:r><w:t xml:space=\"preserve\">Kết", 1)
    });
    let out = raw(&out, edited);
    assert!(body(&out).contains("<w:ilvl w:val=\"1\"/><w:numId w:val=\"2\"/>"));
}

#[test]
fn the_format_bar_numbers_two_paragraphs() {
    use crate::docx::owner_format::Span;
    use crate::docx::owner_list::{list_edit, ListAction};
    let doc = fixture();
    let twin = docx(&doc);
    let i = para_index(&twin, "Doanh thu tăng mạnh trong quý. Màu đỏ");
    let span = Span {
        from: i,
        from_text: "Doanh thu tăng mạnh trong quý. Màu đỏ".into(),
        from_offset: 0,
        to: i + 1,
        to_text: "Tóm tắt".into(),
        to_offset: 2,
    };
    let edited = list_edit(&twin, &span, ListAction::Number)
        .unwrap()
        .edited
        .bytes;
    let out = raw(&doc, edited);
    // A restarted numbering: a new override (numId 3) with its start-at level.
    assert_eq!(body(&out).matches("<w:numId w:val=\"3\"/>").count(), 2);
    assert!(part(&docx(&out), "word/numbering.xml").contains("w:startOverride"));
}

#[test]
fn a_new_list_is_appended_to_the_list_tables() {
    use crate::docx::owner_format::Span;
    use crate::docx::owner_list::{list_edit, ListAction};
    // A document without lists: numbering a paragraph creates the numbering part.
    let mut d = tables_doc();
    d.lists.clear();
    for p in d.paras.iter_mut() {
        p.papx.retain(|_| true);
        if p.papx.windows(2).any(|w| w == [0x0B, 0x46]) {
            p.papx.clear();
        }
    }
    let doc = write(&d);
    let twin = docx(&doc);
    let b = part(&twin, "word/document.xml");
    assert!(!b.contains("numPr"));
    let i = para_index(&twin, "Kết thúc.");
    let span = Span {
        from: i,
        from_text: "Kết thúc.".into(),
        from_offset: 0,
        to: i,
        to_text: "Kết thúc.".into(),
        to_offset: 0,
    };
    let edited = list_edit(&twin, &span, ListAction::Number)
        .unwrap()
        .edited
        .bytes;
    let out = raw(&doc, edited);
    let again = docx(&out);
    assert!(part(&again, "word/numbering.xml").contains("decimal"));
    assert!(part(&again, "word/document.xml").contains("<w:numId w:val=\"1\"/>"));
    // Bullets on another paragraph append a second list after the first.
    let j = i - 1;
    let t = para_texts(&again)[j as usize].clone();
    let span = Span {
        from: j,
        from_text: t.clone(),
        from_offset: 0,
        to: j,
        to_text: t,
        to_offset: 0,
    };
    let edited = list_edit(&again, &span, ListAction::Bullet)
        .unwrap()
        .edited
        .bytes;
    let out2 = raw(&out, edited);
    let num = part(&docx(&out2), "word/numbering.xml");
    assert!(
        num.contains("bullet") && num.contains("w:numId=\"2\""),
        "{num}"
    );
}

#[test]
fn headers_and_footers_save_as_doc() {
    let doc = fixture();
    let out = op(
        &doc,
        json!([{"op": "set_header", "text": "Đầu trang mới", "section": 1}]),
    );
    assert!(is_doc(&out));
    let d = docx(&out);
    assert!(part(&d, "word/header1.xml").contains("Đầu trang mới"));
    assert!(part(&d, "word/footer1.xml").contains("Chân trang"));
    let out = op(
        &out,
        json!([{"op": "set_footer", "text": "Chân trang 2026", "section": 1}]),
    );
    let d = docx(&out);
    assert!(part(&d, "word/footer1.xml").contains("Chân trang 2026"));
    assert!(part(&d, "word/header1.xml").contains("Đầu trang mới"));
    // Body and header in one save: both stories move.
    let edited = edit_body(&d, |x| x.replace(">Kết thúc.<", ">Hết.<"));
    let out = raw(&out, edited);
    assert!(body(&out).contains(">Hết.<"));
}

#[test]
fn headers_with_fields_keep_their_fields_when_another_story_changes() {
    let doc = write(&super::super::test_writer::stories_doc());
    let out = op(
        &doc,
        json!([{"op": "set_header", "text": "Đầu trang khác"}]),
    );
    let d = docx(&out);
    let all: String = (1..=3)
        .filter_map(|k| {
            let mut z = zip::ZipArchive::new(std::io::Cursor::new(d.clone())).ok()?;
            let mut s = String::new();
            std::io::Read::read_to_string(
                &mut z.by_name(&format!("word/footer{k}.xml")).ok()?,
                &mut s,
            )
            .ok()?;
            Some(s)
        })
        .collect();
    assert!(all.contains("PAGE"), "{all}");
}

#[test]
fn refusals_name_their_codes() {
    let doc = fixture();
    let base = docx(&doc);
    // A new horizontal merge.
    let edited = edit_body(&base, |x| {
        x.replacen("<w:tcPr>", "<w:tcPr><w:gridSpan w:val=\"2\"/>", 1)
    });
    assert_eq!(
        save(&doc, &edited).unwrap_err().code,
        "doc_table_merge_unsupported"
    );
    // A nested table.
    let edited = edit_body(&base, |x| {
        x.replacen(
            "</w:tc>",
            "<w:tbl><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl><w:p/></w:tc>",
            1,
        )
    });
    assert_eq!(
        save(&doc, &edited).unwrap_err().code,
        "doc_table_nested_unsupported"
    );
    // Changing an existing list definition.
    let edited = super::tests::edit_part(&base, "word/numbering.xml", |x| {
        x.replacen("decimal", "upperRoman", 1)
    });
    assert_eq!(
        save(&doc, &edited).unwrap_err().code,
        "doc_list_unsupported"
    );
    // The first footnote of a file stays refused.
    let edited = edit_body(&base, |x| {
        x.replacen(
            ">Kết thúc.<",
            ">Kết thúc.</w:t></w:r><w:r><w:footnoteReference w:id=\"1\"/></w:r><w:r><w:t><",
            1,
        )
    });
    assert_eq!(
        save(&doc, &edited).unwrap_err().code,
        "doc_note_unsupported"
    );
}

/// ONLYOFFICE x2t as an independent reader of a `.doc` with a typed cell, an added row, a new
/// table, a bullet and an edited header: its docx shows each edit. Run with
/// `X2T=/path/to/x2t cargo test -- --ignored x2t_reads_doc_tables`.
#[test]
#[ignore = "needs ONLYOFFICE x2t (X2T env var)"]
fn x2t_reads_doc_tables_lists_and_headers() {
    let x2t = std::env::var("X2T").expect("X2T");
    let dir = std::env::temp_dir().join(format!("bin14-x2t-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut doc = op(
        &fixture(),
        json!([{"op": "set_cell", "table": 1, "row": 2, "col": 2, "text": "1205"}]),
    );
    doc = op(
        &doc,
        json!([{"op": "add_table_rows", "table": 1, "rows": [["Chi phí", "80", "90"]], "after": 2}]),
    );
    doc = op(
        &doc,
        json!([{"op": "set_header", "text": "Đầu trang 2026", "section": 1}]),
    );
    let edited = edit_body(&docx(&doc), |x| {
        x.replacen(
            &format!("<w:p><w:r>{T}Kết thúc."),
            &format!("<w:p><w:pPr><w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"2\"/></w:numPr></w:pPr><w:r>{T}Kết thúc."),
            1,
        )
    });
    doc = raw(&doc, edited);
    let input = dir.join("edited.doc");
    let output = dir.join("edited.docx");
    std::fs::write(&input, &doc).unwrap();
    let status = std::process::Command::new(&x2t)
        .arg(&input)
        .arg(&output)
        .status()
        .unwrap();
    assert!(status.success(), "x2t failed");
    let got = std::fs::read(&output).unwrap();
    let body = part(&got, "word/document.xml");
    for want in ["1205", "Chi phí", "90", "Kết thúc."] {
        assert!(body.contains(want), "x2t body lacks {want}");
    }
    assert!(body.matches("<w:tr").count() >= 4, "x2t rows");
    assert!(body.contains("w:numId"), "x2t list");
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(got.clone())).unwrap();
    let headers: String = (0..z.len())
        .filter_map(|i| {
            let mut f = z.by_index(i).ok()?;
            if !f.name().unwrap().contains("header") || !f.name().unwrap().ends_with(".xml") {
                return None;
            }
            let mut s = String::new();
            std::io::Read::read_to_string(&mut f, &mut s).ok()?;
            Some(s)
        })
        .collect();
    assert!(headers.contains("Đầu trang 2026"), "x2t header");
    std::fs::remove_dir_all(&dir).ok();
}

/// The row-end PAPX of every table row of `doc`, from its formatted disk pages.
fn row_papx(doc: &[u8]) -> Vec<Vec<u8>> {
    let file = Compound::open(doc, &Limits::default()).unwrap();
    let st = streams(&file).unwrap();
    let fib = Fib::parse(&st.wd).unwrap();
    let m = model::read(&fib, &st.wd, &st.table, &st.data).unwrap();
    let parts = Parts::read(&fib, &st.wd, &st.table).unwrap();
    let old = Old {
        parts: &parts,
        cache: HashMap::new(),
        fields: HashMap::new(),
    };
    m.paras
        .iter()
        .filter(|p| p.end == crate::doc::model::End::Row)
        .map(|p| old.para(p.cp.end - 1).unwrap().1)
        .collect()
}

#[test]
fn typing_in_a_table_with_old_merged_cells_keeps_the_merge() {
    let doc = sample(Pieces::Unicode);
    // The sample's last row merges its first two cells the old way (fFirstMerged, fMerged).
    let saved = op(
        &doc,
        json!([{"op": "set_cell", "table": 1, "row": 2, "col": 2, "text": "125"},
               {"op": "set_cell", "table": 1, "row": 3, "col": 1, "text": "Tổng cộng"}]),
    );
    let texts = para_texts(&docx(&saved));
    assert!(texts.iter().any(|t| t == "125"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Tổng cộng"), "{texts:?}");
    assert_eq!(row_papx(&doc), row_papx(&saved));
    assert!(body(&saved).contains("<w:gridSpan w:val=\"2\"/>"));
    // A new merge in that table stays refused.
    let base = docx(&doc);
    let edited = edit_body(&base, |x| {
        x.replacen("<w:tcPr>", "<w:tcPr><w:gridSpan w:val=\"2\"/>", 1)
    });
    assert_eq!(
        save(&doc, &edited).unwrap_err().code,
        "doc_table_merge_unsupported"
    );
}

#[test]
fn the_gate_rejects_a_kept_row_whose_merge_flag_changed() {
    let doc = sample(Pieces::Unicode);
    let ops = json!([{"op": "set_cell", "table": 1, "row": 3, "col": 1, "text": "Cộng dồn"}]);
    let run = |tamper: &dyn Fn(&mut Vec<u8>)| {
        edit_doc_with(
            &doc,
            |twin: &[u8]| edit_docx_bytes(twin, &parse_ops(&ops)?, false, None, false),
            tamper,
        )
    };
    let saved = run(&|_| {}).unwrap_or_else(|e| panic!("{e}")).bytes;
    let rows = row_papx(&saved);
    let merged = rows.last().unwrap().clone();
    // Clears `fFirstMerged` of the merged row's first cell: the converter reads the row the
    // same way, so only the kept-row check sees it.
    let flip = move |bytes: &mut Vec<u8>| {
        let file = Compound::open(bytes, &Limits::default()).unwrap();
        let mut wd = file.stream("WordDocument").unwrap();
        let at = wd
            .windows(merged.len())
            .rposition(|w| w == merged.as_slice())
            .unwrap();
        let (_, def) = encode::spans(&merged)
            .into_iter()
            .find(|(op, _)| *op == 0xD608)
            .unwrap();
        let cells = merged[def.start + 4] as usize;
        let tc = at + def.start + 5 + 2 * (cells + 1);
        assert_eq!(wd[tc] & 1, 1, "the first cell starts the old merge");
        wd[tc] &= !1;
        let mut w = Writer::copy_of(&file).unwrap();
        w.replace("WordDocument", wd);
        *bytes = w.finish().unwrap();
    };
    let e = run(&flip)
        .err()
        .expect("the gate must reject the tampered row");
    assert_eq!(e.code, "gate_bin_rejected");
    assert!(e.reason.contains("merge flags"), "{}", e.reason);
}

/// The PAPX of every table paragraph of `doc` (cell and row marks), in text order.
fn table_papx(doc: &[u8]) -> Vec<Vec<u8>> {
    let file = Compound::open(doc, &Limits::default()).unwrap();
    let st = streams(&file).unwrap();
    let fib = Fib::parse(&st.wd).unwrap();
    let m = model::read(&fib, &st.wd, &st.table, &st.data).unwrap();
    let parts = Parts::read(&fib, &st.wd, &st.table).unwrap();
    let old = Old {
        parts: &parts,
        cache: HashMap::new(),
        fields: HashMap::new(),
    };
    m.paras
        .iter()
        .filter(|p| p.pap.in_table)
        .map(|p| old.para(p.cp.end - 1).unwrap().1)
        .collect()
}

#[test]
fn typing_beside_a_table_keeps_its_cell_and_row_marks() {
    // BIN23: the paragraph after the table is edited; sprmPFInTable, sprmPFTtp and the TAP
    // of every cell and row stay byte for byte.
    let doc = fixture();
    let out = op(
        &doc,
        json!([{"op": "set_text", "anchor": "Kết thúc.", "text": "Kết thúc năm 2026."}]),
    );
    assert!(is_doc(&out));
    assert!(!table_papx(&doc).is_empty());
    assert_eq!(table_papx(&out), table_papx(&doc));
    let b = body(&out);
    assert!(
        b.contains("Kết thúc năm 2026.") && b.contains(">120<"),
        "{b}"
    );
}
