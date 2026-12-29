use std::io::Write;
use std::time::Instant;

use serde_json::{json, Value};
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use super::edit_cells_fast;
use crate::edit::edit_xlsx_bytes;
use crate::gate::verify_xlsx_edit;
use crate::gate_cells::verify_cell_patch;
use crate::xlsx::ops::{parse_ops, Op};
use crate::xlsx::test_support::{part_text, parts, saved_value};

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// Extra parts of a test book.
#[derive(Default, Clone)]
pub(crate) struct Extra {
    /// Formulas after the rows: (cell, formula, cached value).
    pub tail: Vec<(String, String, String)>,
    /// A second sheet `Other` with this sheetData body.
    pub other: Option<String>,
    /// `<definedNames>` body of the workbook.
    pub names: Option<String>,
    /// A calcChain part.
    pub calc_chain: bool,
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// `Data`: a header row and `rows` rows like a sales export: A a date, B a code (shared
/// string), C–G whole amounts, H `SUM(C:G)` with its cached value; every cache current.
pub(crate) fn long_book(rows: u32, extra: &Extra) -> Vec<u8> {
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(1));
    let codes = 50u32;
    let mut sst = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><sst xmlns="{MAIN}" count="{}" uniqueCount="{}"><si><t>Code</t></si>"#,
        codes + 1,
        codes + 1
    );
    for i in 0..codes {
        sst.push_str(&format!("<si><t>KH-{i:03}</t></si>"));
    }
    sst.push_str("</sst>");
    let other_sheet = extra.other.is_some();
    let mut types =
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/>"#
    .to_string();
    if other_sheet {
        types.push_str(r#"<Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#);
    }
    if extra.calc_chain {
        types.push_str(r#"<Override PartName="/xl/calcChain.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.calcChain+xml"/>"#);
    }
    types.push_str("</Types>");
    let mut sheets = r#"<sheet name="Data" sheetId="1" r:id="rId1"/>"#.to_string();
    let mut rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="{REL}/styles" Target="styles.xml"/><Relationship Id="rId3" Type="{REL}/sharedStrings" Target="sharedStrings.xml"/>"#
    );
    if other_sheet {
        sheets.push_str(r#"<sheet name="Other" sheetId="2" r:id="rId4"/>"#);
        rels.push_str(&format!(
            r#"<Relationship Id="rId4" Type="{REL}/worksheet" Target="worksheets/sheet2.xml"/>"#
        ));
    }
    if extra.calc_chain {
        rels.push_str(&format!(
            r#"<Relationship Id="rId5" Type="{REL}/calcChain" Target="calcChain.xml"/>"#
        ));
    }
    rels.push_str("</Relationships>");
    let names = extra
        .names
        .as_ref()
        .map(|n| format!("<definedNames>{n}</definedNames>"))
        .unwrap_or_default();
    let workbook = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="{MAIN}" xmlns:r="{REL}"><sheets>{sheets}</sheets>{names}</workbook>"#
    );
    let styles = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="{MAIN}"><numFmts count="1"><numFmt numFmtId="164" formatCode="dd/mm/yyyy"/></numFmts><fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf/></cellStyleXfs><cellXfs count="3"><xf/><xf numFmtId="164" applyNumberFormat="1"/><xf numFmtId="3" applyNumberFormat="1"/></cellXfs></styleSheet>"#
    );
    let root_rels = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
    );
    for (name, body) in [
        ("[Content_Types].xml", types),
        ("_rels/.rels", root_rels),
        ("xl/workbook.xml", workbook),
        ("xl/_rels/workbook.xml.rels", rels),
        ("xl/styles.xml", styles),
        ("xl/sharedStrings.xml", sst),
    ] {
        zip.start_file(name, opts).unwrap();
        zip.write_all(body.as_bytes()).unwrap();
    }
    if extra.calc_chain {
        zip.start_file("xl/calcChain.xml", opts).unwrap();
        zip.write_all(format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><calcChain xmlns="{MAIN}"><c r="H2" i="1"/></calcChain>"#).as_bytes()).unwrap();
    }
    zip.start_file("xl/worksheets/sheet1.xml", opts).unwrap();
    let last = rows + 1 + u32::from(!extra.tail.is_empty());
    let mut buf = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="{MAIN}" xmlns:r="{REL}"><dimension ref="A1:H{last}"/><sheetFormatPr defaultRowHeight="15"/><cols><col min="3" max="8" width="15" customWidth="1"/></cols><sheetData><row r="1"><c r="B1" t="s"><v>0</v></c></row>"#
    );
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for r in 2..=rows + 1 {
        let code = 1 + r % codes;
        buf.push_str(&format!(
            r#"<row r="{r}"><c r="A{r}" s="1"><v>{}</v></c><c r="B{r}" t="s"><v>{code}</v></c>"#,
            45_292 + r % 1_461
        ));
        let mut sum = 0i64;
        for c in ["C", "D", "E", "F", "G"] {
            let v = (rng.next() % 2_000_000) as i64 - 300_000;
            sum += v;
            buf.push_str(&format!(r#"<c r="{c}{r}" s="2"><v>{v}</v></c>"#));
        }
        buf.push_str(&format!(
            r#"<c r="H{r}" s="2"><f>SUM(C{r}:G{r})</f><v>{sum}</v></c></row>"#
        ));
        if buf.len() > 1 << 20 {
            zip.write_all(buf.as_bytes()).unwrap();
            buf.clear();
        }
    }
    if !extra.tail.is_empty() {
        buf.push_str(&format!(r#"<row r="{last}">"#));
        for (at, f, v) in &extra.tail {
            buf.push_str(&format!(r#"<c r="{at}"><f>{f}</f><v>{v}</v></c>"#));
        }
        buf.push_str("</row>");
    }
    buf.push_str(r#"</sheetData><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/></worksheet>"#);
    zip.write_all(buf.as_bytes()).unwrap();
    if let Some(body) = &extra.other {
        zip.start_file("xl/worksheets/sheet2.xml", opts).unwrap();
        zip.write_all(
            format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="{MAIN}"><sheetData>{body}</sheetData></worksheet>"#).as_bytes(),
        )
        .unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn ops(v: Value) -> Vec<Op> {
    parse_ops(&v).unwrap()
}

/// The `<sheetData>` element of a sheet part.
fn sheet_data(xml: &str) -> &str {
    let a = xml.find("<sheetData").unwrap();
    let b = xml.find("</sheetData>").unwrap();
    &xml[a..b]
}

/// The fast edit equals the engine's: same sheet data, shared strings, styles, workbook
/// part and the same set of parts; both gates accept it.
fn same_as_engine(input: &[u8], ops: &[Op]) -> super::FastEdited {
    let fast = edit_cells_fast(input, ops)
        .unwrap()
        .expect("the splice takes this batch");
    let full = edit_xlsx_bytes(input, ops).unwrap();
    let sheet = "xl/worksheets/sheet1.xml";
    let (a, b) = (part_text(&full.bytes, sheet), part_text(&fast.bytes, sheet));
    let (x, y) = (sheet_data(&a), sheet_data(&b));
    if x != y {
        let i = x.bytes().zip(y.bytes()).take_while(|(p, q)| p == q).count();
        let lo = x[..i].rfind("<row").unwrap_or(0);
        panic!(
            "sheet data differs at {i}:\nengine: {}\nfast:   {}",
            &x[lo..(i + 200).min(x.len())],
            &y[lo..(i + 200).min(y.len())]
        );
    }
    for p in ["xl/sharedStrings.xml", "xl/styles.xml", "xl/workbook.xml"] {
        assert_eq!(part_text(&full.bytes, p), part_text(&fast.bytes, p), "{p}");
    }
    // No formula of another sheet has a value that is older than the edit.
    let other = "xl/worksheets/sheet2.xml";
    if parts(&full.bytes).contains_key(other) {
        assert_eq!(part_text(&full.bytes, other), part_text(&fast.bytes, other));
    }
    let names = |b: &[u8]| parts(b).keys().cloned().collect::<Vec<_>>();
    assert_eq!(names(&full.bytes), names(&fast.bytes));
    assert_eq!(full.recalc.updated, fast.recalc.updated, "updated");
    assert_eq!(full.recalc.unresolved, fast.recalc.unresolved);
    let gate = verify_cell_patch(
        input,
        &fast.bytes,
        &fast.patch.part,
        &fast.patch.orig_xml,
        &fast.patch.xml,
        ops,
        &fast.patch.recalculated,
    );
    assert!(gate.ok, "scoped gate: {:?}", gate.problems);
    let full_gate = verify_xlsx_edit(input, &fast.bytes, &fast.scope);
    assert!(
        full_gate.ok,
        "full gate on the fast output: {:?}",
        full_gate.problems
    );
    let mut a: Vec<_> = gate
        .changed_cells
        .iter()
        .map(|c| format!("{c:?}"))
        .collect();
    let mut b: Vec<_> = full_gate
        .changed_cells
        .iter()
        .map(|c| format!("{c:?}"))
        .collect();
    a.sort();
    b.sort();
    assert_eq!(a, b, "changed cells of the two gates");
    fast
}

#[test]
fn a_number_recalculates_its_row_total_only() {
    let input = long_book(30, &Extra::default());
    let o = ops(
        json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "D7", "value": 1234 }] }]),
    );
    let fast = same_as_engine(&input, &o);
    assert_eq!(fast.patch.recalculated, [(6, 7)]);
    assert_eq!(fast.recalc.evaluated, 1);
    assert_eq!(fast.patch.cells.len(), 2);
}

#[test]
fn texts_formulas_blanks_new_cells_and_rows_match_the_engine() {
    let extra = Extra {
        tail: vec![
            ("C32".into(), "SUM(H2:H31)".into(), "0".into()),
            ("D32".into(), "C32*2".into(), "0".into()),
        ],
        ..Default::default()
    };
    let input = long_book(30, &extra);
    // The tail's caches are stale (0): make them current first, as Excel would have them.
    let (input, _) = crate::xlsx::recalc::recalc_package(input).unwrap();
    let cases = [
        json!([{ "ref": "B5", "value": "a new code" }, { "ref": "B6", "value": "KH-003" }]),
        json!([{ "ref": "E9", "value": null }]),
        json!([{ "ref": "I4", "formula": "=H4*2" }, { "ref": "J4", "formula": "I4+1" }]),
        json!([{ "ref": "C3", "formula": "D3+1" }]),
        json!([{ "ref": "K40", "value": 5 }, { "ref": "A45", "value": true }]),
        json!([{ "ref": "G31", "value": -5.25 }, { "ref": "F2", "date": "2026-12-20" }]),
        json!([{ "ref": "H10", "value": 1 }]),
        json!([{ "ref": "B12", "value": "=not a formula", "text": true }]),
    ];
    for cells in cases {
        let o = ops(json!([{ "op": "set_cells", "sheet": "Data", "cells": cells }]));
        same_as_engine(&input, &o);
    }
    // A format change through `style` adds a format, as the engine does.
    let o = ops(
        json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "C4", "value": 0.5 }], "style": { "num_format": "0.0%" } }]),
    );
    same_as_engine(&input, &o);
}

#[test]
fn random_edits_match_a_whole_sheet_recalculation() {
    let extra = Extra {
        tail: vec![("C42".into(), "SUM(H2:H41)".into(), "0".into())],
        ..Default::default()
    };
    let (input, _) = crate::xlsx::recalc::recalc_package(long_book(40, &extra)).unwrap();
    let mut rng = Rng(42);
    for _ in 0..25 {
        let n = 1 + rng.next() % 4;
        let cells: Vec<Value> = (0..n)
            .map(|_| {
                let r = 2 + rng.next() % 40;
                let c = ["C", "D", "E", "F", "G", "H", "I"][(rng.next() % 7) as usize];
                match rng.next() % 4 {
                    0 => json!({ "ref": format!("{c}{r}"), "value": (rng.next() % 1000) as f64 / 4.0 }),
                    1 => json!({ "ref": format!("{c}{r}"), "value": null }),
                    2 => json!({ "ref": format!("{c}{r}"), "formula": format!("C{}+1", 2 + rng.next() % 40) }),
                    _ => json!({ "ref": format!("{c}{r}"), "value": "t" }),
                }
            })
            .collect();
        let o = ops(json!([{ "op": "set_cells", "sheet": "Data", "cells": cells }]));
        match edit_cells_fast(&input, &o).unwrap() {
            // A formula reading its own dependents (a cycle) is the engine's.
            None => {}
            Some(_) => {
                same_as_engine(&input, &o);
            }
        }
    }
}

#[test]
fn the_calc_chain_goes_when_a_formula_is_written() {
    let extra = Extra {
        calc_chain: true,
        ..Default::default()
    };
    let input = long_book(10, &extra);
    let o = ops(
        json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "I3", "formula": "H3+1" }] }]),
    );
    let fast = same_as_engine(&input, &o);
    assert!(!parts(&fast.bytes).contains_key("xl/calcChain.xml"));
}

/// The splice writes a formula as it is given: one that is stored otherwise, or refused, is the engine's.
#[test]
fn a_formula_with_semicolons_between_its_arguments_goes_to_the_engine() {
    let input = long_book(10, &Extra::default());
    let spliced = |f: &str| {
        let set =
            json!({ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "I3", "formula": f }] });
        let fast = edit_cells_fast(&input, &ops(json!([set]))).unwrap();
        fast.is_some()
    };
    assert!(spliced("IF(H3>1,2,3)"));
    assert!(!spliced("IF(H3>1;2;3)"));
    assert!(!spliced("IF(H3;1,5;2)"));
}

#[test]
fn shapes_the_splice_does_not_cover_go_to_the_engine() {
    let fall = |input: &[u8], v: Value| {
        assert!(
            edit_cells_fast(input, &ops(v.clone())).unwrap().is_none(),
            "{v}"
        );
    };
    let set = |cells: Value| json!([{ "op": "set_cells", "sheet": "Data", "cells": cells }]);
    let plain = long_book(5, &Extra::default());
    fall(
        &plain,
        json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "C2", "value": 1 }], "style_from": "C3" }]),
    );
    fall(
        &plain,
        json!([{ "op": "clear_cells", "sheet": "Data", "range": "C2" }]),
    );
    fall(
        &plain,
        set(json!([{ "ref": "I2", "formula": "SUM(T[Qty])" }])),
    );
    let named = |f: &str| Extra {
        tail: vec![("C8".into(), f.into(), "0".into())],
        names: Some(r#"<definedName name="Rate">Data!$C$2</definedName>"#.into()),
        ..Default::default()
    };
    fall(
        &long_book(5, &named("Rate*2")),
        set(json!([{ "ref": "C2", "value": 1 }])),
    );
    fall(
        &long_book(5, &named("INDIRECT(\"C2\")")),
        set(json!([{ "ref": "C2", "value": 1 }])),
    );
    fall(
        &long_book(5, &named("TODAY()")),
        set(json!([{ "ref": "C2", "value": 1 }])),
    );
    let reads = Extra {
        other: Some(r#"<row r="1"><c r="A1"><f>Data!C2*2</f><v>0</v></c></row>"#.into()),
        ..Default::default()
    };
    fall(
        &long_book(5, &reads),
        set(json!([{ "ref": "C2", "value": 1 }])),
    );
    let uncached = Extra {
        other: Some(r#"<row r="1"><c r="A1"><f>1+1</f></c></row>"#.into()),
        ..Default::default()
    };
    fall(
        &long_book(5, &uncached),
        set(json!([{ "ref": "C2", "value": 1 }])),
    );
    // Another sheet that does not read this one does not stop the splice.
    let apart = Extra {
        other: Some(r#"<row r="1"><c r="A1"><f>1+1</f><v>2</v></c></row>"#.into()),
        ..Default::default()
    };
    let input = long_book(5, &apart);
    same_as_engine(&input, &ops(set(json!([{ "ref": "C2", "value": 1 }]))));
}

#[test]
fn shared_formula_members_recalculate_and_masters_go_to_the_engine() {
    let input = long_book(6, &Extra::default());
    let mut p = crate::verifier::package::Package::open(input).unwrap();
    let xml = p.read_str("xl/worksheets/sheet1.xml").unwrap();
    // H2:H7 as one shared group (the way Excel stores a filled-down formula).
    let mut x = xml.replacen(
        "<f>SUM(C2:G2)</f>",
        r#"<f t="shared" ref="H2:H7" si="0">SUM(C2:G2)</f>"#,
        1,
    );
    for r in 3..=7 {
        x = x.replace(
            &format!("<f>SUM(C{r}:G{r})</f>"),
            r#"<f t="shared" si="0"/>"#,
        );
    }
    p.write("xl/worksheets/sheet1.xml", x.into_bytes());
    let input = p.save().unwrap();
    let o = ops(
        json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "E5", "value": 7 }] }]),
    );
    let fast = same_as_engine(&input, &o);
    assert_eq!(fast.patch.recalculated, [(4, 7)]);
    let master = ops(
        json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "H2", "value": 7 }] }]),
    );
    assert!(edit_cells_fast(&input, &master).unwrap().is_none());
}

#[test]
fn the_number_of_a_row_is_that_of_the_formula_in_every_way_to_calculate() {
    let extra = Extra {
        tail: [
            ("I8", "ROW()*1000+COLUMN()+D7*0", "0"),
            ("J8", "ROW(J8)+COLUMN(J8)+D7*0", "0"),
        ]
        .map(|(at, f, v)| (at.into(), f.into(), v.into()))
        .to_vec(),
        ..Extra::default()
    };
    let input = long_book(6, &extra);
    let sheet = "xl/worksheets/sheet1.xml";
    let set = json!({ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "D7", "value": 5 }] });
    let out = edit_xlsx_bytes(&input, &ops(json!([set]))).unwrap();
    assert_eq!(saved_value(&out.bytes, sheet, "I8"), "8009");
    // Its own cell, without reading it.
    assert_eq!(saved_value(&out.bytes, sheet, "J8"), "18");
    if let Some(fast) = edit_cells_fast(&input, &ops(json!([set]))).unwrap() {
        assert_eq!(saved_value(&fast.bytes, sheet, "I8"), "8009");
        assert_eq!(saved_value(&fast.bytes, sheet, "J8"), "18");
    }
    let down = json!([{ "op": "insert_rows", "sheet": "Data", "before": 3, "count": 2 }]);
    let out = edit_xlsx_bytes(&out.bytes, &ops(down)).unwrap();
    assert_eq!(saved_value(&out.bytes, sheet, "I10"), "10009");
    assert_eq!(saved_value(&out.bytes, sheet, "J10"), "20");
}

/// The bench of the brief: a 200,000 × 8 sheet, one cell edited after the sheet is whole.
/// `cargo test -p amba-office --lib cell_patch::tests::bench -- --ignored --nocapture`
#[test]
#[ignore]
fn bench_one_cell_of_200k_rows() {
    let t = Instant::now();
    let input = long_book(200_000, &Extra::default());
    eprintln!(
        "fixture: {} bytes in {:.0} ms",
        input.len(),
        t.elapsed().as_secs_f64() * 1000.0
    );
    let o = ops(
        json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "C150001", "value": 4321 }] }]),
    );
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;

    let t = Instant::now();
    let fast = edit_cells_fast(&input, &o).unwrap().expect("fast path");
    let fast_edit = ms(t);
    let t = Instant::now();
    let gate = verify_cell_patch(
        &input,
        &fast.bytes,
        &fast.patch.part,
        &fast.patch.orig_xml,
        &fast.patch.xml,
        &o,
        &fast.patch.recalculated,
    );
    let fast_gate = ms(t);
    assert!(gate.ok, "{:?}", gate.problems);
    eprintln!("fast phases (ms): {:?}", fast.timings);
    eprintln!(
        "FAST edit {fast_edit:.0} ms + scoped gate {fast_gate:.0} ms = {:.0} ms (sheet {} bytes, recalculated {:?})",
        fast_edit + fast_gate,
        fast.patch.xml.len(),
        fast.patch.recalculated
    );

    let t = Instant::now();
    let full = edit_xlsx_bytes(&input, &o).unwrap();
    let full_edit = ms(t);
    let t = Instant::now();
    let fg = verify_xlsx_edit(&input, &full.bytes, &full.scope);
    let full_gate = ms(t);
    assert!(fg.ok);
    eprintln!(
        "ENGINE edit {full_edit:.0} ms + full gate {full_gate:.0} ms = {:.0} ms",
        full_edit + full_gate
    );
    let sheet = "xl/worksheets/sheet1.xml";
    assert_eq!(
        sheet_data(&part_text(&full.bytes, sheet)),
        sheet_data(&part_text(&fast.bytes, sheet))
    );
}

/// `Data` with a table over B1:G41 and formulas that read it, and `Other`, whose formulas read some of
/// the cells of `Data`: C, D, H20 and, through the table, F.
fn linked_book(marked: usize) -> Vec<u8> {
    let other: String = [
        "VLOOKUP(5,Data!$C$2:$D$41,2)",
        "SUMIF(Data!C:C,Data!C5,Data!D2)",
        "Data!H20+1",
        "SUM(Sales[Fee])",
        "A1+1",
    ]
    .iter()
    .enumerate()
    .map(|(i, f)| {
        let r = i + 1;
        format!(r#"<row r="{r}"><c r="A{r}"><f>{f}</f><v>0</v></c></row>"#)
    })
    .collect();
    let extra = Extra {
        other: Some(other),
        ..Default::default()
    };
    let headers: Vec<Value> = ["Code", "Qty", "Price", "Rate", "Fee", "Sum"]
        .iter()
        .zip(["B1", "C1", "D1", "E1", "F1", "G1"])
        .map(|(name, at)| json!({ "ref": at, "value": name }))
        .collect();
    let mut formulas: Vec<Value> = (2..=41)
        .map(|r| json!({ "ref": format!("J{r}"), "formula": "=Sales[[#This Row],[Rate]]*2+$E$3" }))
        .collect();
    formulas[0] = json!({ "ref": "J2", "formula": "=SUM(Sales[Sum])" });
    let set = |cells: Vec<Value>| json!({ "op": "set_cells", "sheet": "Data", "cells": cells });
    let table = json!({ "op": "add_table", "sheet": "Data", "range": "B1:G41", "name": "Sales" });
    let o = ops(json!([set(headers), table, set(formulas)]));
    let book = edit_xlsx_bytes(&long_book(40, &extra), &o).unwrap().bytes;
    let (book, _) = crate::xlsx::recalc::recalc_package(book).unwrap();
    if marked == 0 {
        return book;
    }
    let mut p = crate::verifier::package::Package::open(book).unwrap();
    let part = "xl/worksheets/sheet1.xml";
    let xml = p
        .read_str(part)
        .unwrap()
        .replacen("<f>", r#"<f ca="1">"#, marked);
    p.write(part, xml.into_bytes());
    p.save().unwrap()
}

#[test]
fn an_edit_no_other_sheet_reads_is_spliced_and_leaves_no_old_value() {
    let input = linked_book(0);
    let set = |at: &str, v: Value| {
        ops(json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": at, "value": v }] }]))
    };
    // Beside the table, in a column nobody else reads, and one a formula of the row reads through it.
    for (at, formulas) in [("L7", 0), ("A9", 0), ("E9", 2), ("G9", 2)] {
        let fast = same_as_engine(&input, &set(at, json!(12.5)));
        let found = fast.patch.recalculated.len();
        assert!(found >= formulas, "{at}: {found}");
    }
    // Read by `Other`: the cell, a whole column, a column of the table, and a formula over the cell.
    for at in ["D9", "C9", "C60", "F9", "E20"] {
        let o = set(at, json!(12.5));
        assert!(edit_cells_fast(&input, &o).unwrap().is_none(), "{at}");
    }
}

#[test]
fn random_edits_of_linked_sheets_match_the_engine() {
    let input = linked_book(0);
    let mut rng = Rng(7);
    let (mut spliced, mut left) = (0, 0);
    for _ in 0..40 {
        let cells: Vec<Value> = (0..1 + rng.next() % 2)
            .map(|_| {
                let r = 2 + rng.next() % 40;
                let c = ["A", "C", "E", "G", "I", "L"][(rng.next() % 6) as usize];
                match rng.next() % 3 {
                    0 => json!({ "ref": format!("{c}{r}"), "value": null }),
                    1 => json!({ "ref": format!("{c}{r}"), "value": "t" }),
                    _ => json!({ "ref": format!("{c}{r}"), "value": (rng.next() % 1000) as f64 }),
                }
            })
            .collect();
        let o = ops(json!([{ "op": "set_cells", "sheet": "Data", "cells": cells }]));
        match edit_cells_fast(&input, &o).unwrap() {
            None => left += 1,
            Some(_) => {
                same_as_engine(&input, &o);
                spliced += 1;
            }
        }
    }
    assert!(spliced >= 10 && left >= 5, "{spliced} spliced, {left} left");
}

#[test]
fn a_book_with_many_formulas_to_calculate_goes_to_the_engine_once() {
    let o = ops(
        json!([{ "op": "set_cells", "sheet": "Data", "cells": [{ "ref": "L7", "value": 1 }] }]),
    );
    let few = edit_cells_fast(&linked_book(3), &o).unwrap();
    assert!(few.is_some());
    // The limit is for a whole workbook; this one is small.
    super::MAX_MARKED_HERE.set(10);
    let input = linked_book(40);
    assert!(edit_cells_fast(&input, &o).unwrap().is_none());
    let once = edit_xlsx_bytes(&input, &o).unwrap().bytes;
    assert!(edit_cells_fast(&once, &o).unwrap().is_some());
    super::MAX_MARKED_HERE.set(super::MAX_MARKED);
}
