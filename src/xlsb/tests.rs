use super::test_writer::*;
use super::*;
use crate::xlsx::read::{Formulas, Value as V, Workbook};

fn open(bytes: &[u8]) -> (Workbook, Report) {
    let c = convert(bytes).expect("convert");
    (Workbook::from_bytes(c.xlsx).expect("xlsx opens"), c.report)
}

fn part(bytes: &[u8], name: &str) -> String {
    let xlsx = to_xlsx(bytes).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(xlsx)).unwrap();
    let mut s = String::new();
    std::io::Read::read_to_string(&mut zip.by_name(name).unwrap(), &mut s).unwrap();
    s
}

/// A one-sheet book with these cell records and the sample styles.
fn book_with(data: Vec<Vec<u8>>, names: Vec<Vec<u8>>) -> Vec<u8> {
    let book = BookSpec {
        sheets: vec![("S".into(), 0)],
        xti: vec![(0, 0, 0)],
        names,
        ..BookSpec::default()
    };
    let sheet = SheetSpec {
        dim: (0, 9, 0, 9),
        grid: true,
        data,
        ..SheetSpec::default()
    };
    package(
        &workbook_part(&book),
        &styles_part(&sample_styles()),
        Some(&sst_part(&SAMPLE_STRINGS)),
        &[sheet_part(&sheet)],
    )
}

#[test]
fn sample_values_and_formulas() {
    let (wb, report) = open(&sample());
    assert_eq!(report, Report::default());
    assert_eq!(wb.sheet_names(), vec!["Doanh thu", "Chi tiết"]);
    let s = wb.sheet_at(0, Formulas::Cached).unwrap();
    let v = |r, c| s.cell(r, c).map(|c| c.value);
    let f = |r, c| s.cell(r, c).and_then(|c| c.formula.map(|f| f.to_string()));
    assert_eq!(v(0, 0), Some(V::Text("Doanh thu tháng 1")));
    assert_eq!(v(1, 0), Some(V::Text("Tháng")));
    assert_eq!(v(1, 1), Some(V::Number(1500.5)));
    assert_eq!(v(2, 1), Some(V::Number(200.0)));
    assert_eq!(v(3, 1), Some(V::Number(-3.25)));
    assert_eq!(v(3, 3), Some(V::Bool(true)));
    assert_eq!(v(3, 4), Some(V::Error("#DIV/0!")));
    assert_eq!(v(4, 0), Some(V::Text("Tổng cộng")));
    assert_eq!(v(4, 1), Some(V::Number(1697.25)));
    assert_eq!(f(1, 2).as_deref(), Some("B2*2"));
    assert_eq!(f(2, 2).as_deref(), Some("B3*2"));
    assert_eq!(f(3, 2).as_deref(), Some("B4*2"));
    assert_eq!(v(3, 2), Some(V::Number(-6.5)));
    assert_eq!(f(4, 1).as_deref(), Some("SUM($B$2:$B$4)"));
    assert_eq!(f(4, 2).as_deref(), Some("SUM(B2:B4*2)"));
    assert_eq!(f(4, 3).as_deref(), Some("'Chi tiết'!$A$1+1"));
    assert_eq!(f(4, 4).as_deref(), Some("SUM(TongDoanhThu)"));
    assert_eq!(f(4, 5).as_deref(), Some("A5&\"!\""));
    assert_eq!(v(4, 5), Some(V::Text("Tổng cộng!")));
    let s2 = wb.sheet_at(1, Formulas::Cached).unwrap();
    assert_eq!(s2.cell(0, 0).unwrap().value, V::Number(7.0));
    assert_eq!(s2.cell(1, 0).unwrap().value, V::Text("Ghi chú"));
    let sheet = part(&sample(), "xl/worksheets/sheet1.xml");
    assert!(
        sheet.contains(r#"<f t="array" ref="C5:C5">SUM(B2:B4*2)</f>"#),
        "{sheet}"
    );
}

#[test]
fn sample_styles_layout_and_names() {
    let bytes = sample();
    let (wb, _) = open(&bytes);
    let s = wb.sheet_at(0, Formulas::Cached).unwrap();
    let m = s.merges()[0];
    assert_eq!(
        (m.first_row, m.first_col, m.last_row, m.last_col),
        (0, 0, 0, 2)
    );
    assert_eq!(s.cell(0, 0).unwrap().style, 1);
    assert_eq!(s.cell(1, 1).unwrap().style, 2);
    let styles = part(&bytes, "xl/styles.xml");
    for want in [
        r##"<numFmt numFmtId="164" formatCode="#,##0.00 &quot;đ&quot;"/>"##,
        r#"<b/>"#,
        r#"<color rgb="FFFF0000"/>"#,
        r#"<patternFill patternType="solid"><fgColor rgb="FFFFFF00"/>"#,
        r#"<bottom style="thin"><color rgb="FF0000FF"/></bottom>"#,
        r#"<alignment horizontal="center"/>"#,
        r#"<xf numFmtId="164" fontId="0""#,
    ] {
        assert!(styles.contains(want), "{want} in {styles}");
    }
    let xml = part(&bytes, "xl/worksheets/sheet1.xml");
    for want in [
        r#"<col min="1" max="1" width="25" style="0" customWidth="1"/>"#,
        r#"<col min="6" max="6" width="9" style="0" customWidth="1" hidden="1"/>"#,
        r#"<row r="1" ht="30" customHeight="1">"#,
        r#"<row r="6" ht="15" customHeight="1" hidden="1">"#,
        r#"<pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/>"#,
        r#"defaultRowHeight="15""#,
    ] {
        assert!(xml.contains(want), "{want} in {xml}");
    }
    assert!(part(&bytes, "xl/worksheets/sheet2.xml").contains(r#"showGridLines="0""#));
    let book = part(&bytes, "xl/workbook.xml");
    assert!(
        book.contains(r#"<definedName name="TongDoanhThu">'Doanh thu'!$B$2:$B$4</definedName>"#),
        "{book}"
    );
    // The independent model reader sees the same workbook.
    let parts = crate::verifier::package::read_all(&to_xlsx(&bytes).unwrap()).unwrap();
    let model = crate::verifier::model_xlsx::load(&parts).unwrap();
    assert_eq!(model.sheets.len(), 2);
    assert!(model.defined_names.contains_key("TongDoanhThu"));
    assert_eq!(model.formula_cells, 8);
    assert!(
        model.sheets[0].pane.contains("frozen"),
        "{}",
        model.sheets[0].pane
    );
}

#[test]
fn calamine_reads_the_writer_the_same_way() {
    use calamine::Reader;
    let bytes = sample();
    let mut cal = calamine::Xlsb::new(std::io::Cursor::new(bytes.clone())).expect("calamine");
    let (wb, _) = open(&bytes);
    let norm = |s: &str| s.replace(['$', '\''], "");
    for (i, name) in ["Doanh thu", "Chi tiết"].iter().enumerate() {
        let ours = wb.sheet_at(i, Formulas::Cached).unwrap();
        let range = cal.worksheet_range(name).expect("calamine range");
        let mut seen = 0;
        for (r, c, d) in range.used_cells() {
            let (r, c) = (
                r as u32 + range.start().unwrap().0,
                c as u32 + range.start().unwrap().1,
            );
            let cell = ours.cell(r, c).expect("cell");
            match (d, cell.value) {
                (calamine::Data::Float(a), V::Number(b)) => assert_eq!(*a, b, "{r},{c}"),
                (calamine::Data::Int(a), V::Number(b)) => assert_eq!(*a as f64, b),
                (calamine::Data::String(a), V::Text(b)) => assert_eq!(a, b),
                (calamine::Data::Bool(a), V::Bool(b)) => assert_eq!(*a, b),
                (calamine::Data::Error(_), V::Error(_)) => {}
                (a, b) => panic!("{r},{c}: calamine {a:?}, ours {b:?}"),
            }
            seen += 1;
        }
        assert!(seen > 0);
        let formulas = cal.worksheet_formula(name).expect("calamine formulas");
        for (r, c, f) in formulas.used_cells() {
            if f.is_empty() {
                continue;
            }
            let (r, c) = (
                r as u32 + formulas.start().unwrap().0,
                c as u32 + formulas.start().unwrap().1,
            );
            let ours = ours
                .cell(r, c)
                .and_then(|c| c.formula)
                .expect("our formula");
            assert_eq!(norm(f), norm(&ours), "{r},{c}");
        }
    }
}

#[test]
fn shared_strings_rich_text_and_inline_kinds() {
    let rich = rec(0x0013, &B::new().u8(1).wide("abcd").u32(1).u16(2).u16(1).0);
    let sst = [rec(0x009F, &B::new().u32(1).u32(1).0), rich, mark(0x00A0)].concat();
    let sheet = SheetSpec {
        data: vec![
            row_hdr(0, 300, false, false),
            isst(0, 0, 0),
            // Short cells take the column after the previous one.
            rec(0x0010, &B::new().u32(0).f64(2.5).0),
            rec(0x000D, &B::new().u32(0).u32(9 << 2 | 2).0),
            rec(0x003E, &B::new().cell(4, 0).u8(0).wide("rich inline").0),
        ],
        ..SheetSpec::default()
    };
    let bytes = package(
        &workbook_part(&BookSpec {
            sheets: vec![("S".into(), 0)],
            ..BookSpec::default()
        }),
        &styles_part(&sample_styles()),
        Some(&sst),
        &[sheet_part(&sheet)],
    );
    let (wb, _) = open(&bytes);
    let s = wb.sheet_at(0, Formulas::Cached).unwrap();
    assert_eq!(s.cell(0, 0).unwrap().value, V::Text("abcd"));
    assert_eq!(s.cell(0, 1).unwrap().value, V::Number(2.5));
    assert_eq!(s.cell(0, 2).unwrap().value, V::Number(9.0));
    assert_eq!(s.cell(0, 4).unwrap().value, V::Text("rich inline"));
    let strings = part(&bytes, "xl/sharedStrings.xml");
    assert!(strings.contains("<b/>"), "{strings}");
}

#[test]
fn workbook_flags_visibility_and_active_sheet() {
    let book = BookSpec {
        sheets: vec![("A".into(), 0), ("B".into(), 1), ("C".into(), 2)],
        date1904: true,
        active: Some(2),
        ..BookSpec::default()
    };
    let s = sheet_part(&SheetSpec::default());
    let bytes = package(
        &workbook_part(&book),
        &styles_part(&sample_styles()),
        None,
        &[s.clone(), s.clone(), s],
    );
    let (wb, _) = open(&bytes);
    assert!(wb.date1904());
    let xml = part(&bytes, "xl/workbook.xml");
    assert!(xml.contains(r#"activeTab="2""#), "{xml}");
    assert!(
        xml.contains(r#"name="B" sheetId="2" state="hidden""#),
        "{xml}"
    );
    assert!(xml.contains(r#"state="veryHidden""#), "{xml}");
}

#[test]
fn more_tokens_decode() {
    use ptg::*;
    let cases: Vec<(Vec<u8>, Vec<u8>, &str)> = vec![
        // {1,2;"a",TRUE}
        (
            [vec![0x60], vec![0; 14], func_var(1, 4)].concat(),
            B::new()
                .u32(2)
                .u32(2)
                .u8(0)
                .f64(1.0)
                .u8(0)
                .f64(2.0)
                .u8(1)
                .u16(1)
                .u16(b'a' as u16)
                .u8(2)
                .u8(1)
                .0,
            "SUM({1,2;\"a\",TRUE})",
        ),
        // Whole columns and rows.
        (
            [area(0, 1_048_575, 0, 0, false), func_var(1, 4)].concat(),
            vec![],
            "SUM($A:$A)",
        ),
        (
            [area(0, 0, 0, 16_383, true), func_var(1, 4)].concat(),
            vec![],
            "SUM(1:1)",
        ),
        // COUNTIFS (BIFF12-only index) and IFERROR (fixed 2 arguments).
        (
            [area(0, 2, 0, 0, true), str(">0"), func_var(2, 481)].concat(),
            vec![],
            "COUNTIFS(A1:A3,\">0\")",
        ),
        (
            [cell(0, 0, true), int(0), func(480)].concat(),
            vec![],
            "IFERROR(A1,0)",
        ),
        // -A1%, a percent of a negation, and a quoted string.
        (
            [cell(0, 0, false), vec![0x13, 0x14]].concat(),
            vec![],
            "-$A$1%",
        ),
        (str("b\"q"), vec![], "\"b\"\"q\""),
        ([num(0.5), int(3), vec![0x07]].concat(), vec![], "0.5^3"),
    ];
    let mut data = vec![row_hdr(0, 300, false, false)];
    for (i, (rgce, rgcb, _)) in cases.iter().enumerate() {
        data.push(fmla_num(i as u32 + 1, 0, 0.0, rgce, rgcb));
    }
    let (wb, report) = open(&book_with(data, vec![]));
    assert_eq!(report.unsupported, vec![]);
    let s = wb.sheet_at(0, Formulas::Cached).unwrap();
    for (i, (_, _, want)) in cases.iter().enumerate() {
        let got = s
            .cell(0, i as u32 + 1)
            .and_then(|c| c.formula.map(|f| f.to_string()));
        assert_eq!(got.as_deref(), Some(*want));
    }
}

#[test]
fn future_functions_go_through_hidden_names() {
    use ptg::*;
    let future = name_rec("_xlfn.CONCAT", None, 0x0002_004B, &[0x1C, 0x1D]);
    let rgce = [name(1), str("a"), str("b"), func_var(3, 255)].concat();
    let data = vec![
        row_hdr(0, 300, false, false),
        fmla_str(0, 0, "ab", &rgce, &[]),
    ];
    let bytes = book_with(data, vec![future]);
    let (wb, _) = open(&bytes);
    let s = wb.sheet_at(0, Formulas::Cached).unwrap();
    let f = s.cell(0, 0).and_then(|c| c.formula.map(|f| f.to_string()));
    assert_eq!(f.as_deref(), Some("CONCAT(\"a\",\"b\")"));
    let xml = part(&bytes, "xl/worksheets/sheet1.xml");
    assert!(
        xml.contains("<f>_xlfn.CONCAT(&quot;a&quot;,&quot;b&quot;)</f>")
            || xml.contains("<f>_xlfn.CONCAT(\"a\",\"b\")</f>"),
        "{xml}"
    );
    // The function name is not written as a defined name.
    assert!(!part(&bytes, "xl/workbook.xml").contains("definedName"));
}

#[test]
fn unknown_tokens_keep_the_cached_value() {
    let data = vec![
        row_hdr(0, 300, false, false),
        // ptgList (structured reference) is not decoded.
        fmla_num(
            0,
            0,
            42.0,
            &[0x18, 0x19, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            &[],
        ),
        // A ptgExp with no shared formula.
        fmla_num(1, 0, 1.0, &ptg::exp(5), &ptg::exp_extra(5)),
    ];
    let (wb, report) = open(&book_with(data, vec![]));
    let s = wb.sheet_at(0, Formulas::Cached).unwrap();
    assert_eq!(s.cell(0, 0).unwrap().value, V::Number(42.0));
    assert!(s.cell(0, 0).unwrap().formula.is_none());
    let tokens: Vec<&str> = report
        .unsupported
        .iter()
        .map(|u| u.token.as_str())
        .collect();
    assert_eq!(
        tokens,
        vec!["ptg18:19", "ptgExp without BrtShrFmla/BrtArrFmla"]
    );
    assert_eq!(report.unsupported[0].cell, "A1");
}

#[test]
fn theme_colours_resolve_with_tint() {
    let mut st = sample_styles();
    st.fonts[0] = font(220, false, B::new().theme(4, 0.0), "Calibri");
    st.fills[2] = fill(1, B::new().theme(4, 0.4));
    let bytes = package(
        &workbook_part(&sample_book()),
        &styles_part(&st),
        Some(&sst_part(&SAMPLE_STRINGS)),
        &[sheet_part(&sample_sheet1()), sheet_part(&sample_sheet2())],
    );
    let styles = part(&bytes, "xl/styles.xml");
    // Accent 1 of the Office theme, and lightened by 40 %.
    assert!(styles.contains(r#"<color rgb="FF4472C4"/>"#), "{styles}");
    assert!(styles.contains(r#"<fgColor rgb="FF8FAADC"/>"#), "{styles}");
}

#[test]
fn ledger_counts_opaque_records() {
    let mut sheet = sample_sheet2();
    sheet.tail = vec![
        rec(0x0200, &[1, 2, 3]),
        rec(0x0200, &[1, 2, 3]),
        rec(0x0201, &[]),
    ];
    let data = sheet_part(&sheet);
    let l = ledger("xl/worksheets/sheet2.bin", &data).unwrap();
    assert_eq!(l.len(), 2);
    let counts: Vec<usize> = l.values().map(Vec::len).collect();
    assert_eq!(counts, vec![2, 1]);
    assert!(ledger("x", &sheet_part(&sample_sheet1()))
        .unwrap()
        .is_empty());
    let bytes = package(
        &workbook_part(&sample_book()),
        &styles_part(&sample_styles()),
        Some(&sst_part(&SAMPLE_STRINGS)),
        &[sheet_part(&sample_sheet1()), data],
    );
    assert_eq!(convert(&bytes).unwrap().report.opaque_records, 3);
}

#[test]
fn records_round_trip_through_the_encoder() {
    let data = sheet_part(&sample_sheet1());
    let mut again = Vec::new();
    for r in records::all(&data).unwrap() {
        records::put_record(&mut again, r.rt, &data[r.body.clone()]);
    }
    assert_eq!(again, data);
    // Two-byte types and multi-byte sizes.
    let big = rec(0x3FFF, &vec![7; 20_000]);
    let r = records::all(&big).unwrap();
    assert_eq!(
        (r[0].rt, r[0].body.len(), r[0].header.len()),
        (0x3FFF, 20_000, 5)
    );
}

/// Converts the file named by `AMBA_XLSB_FILE` and prints the report and sheet 1 (a manual
/// check against workbooks from other writers; never committed).
#[test]
#[ignore]
fn convert_file_from_env() {
    let Some(path) = std::env::var_os("AMBA_XLSB_FILE") else {
        return;
    };
    let bytes = std::fs::read(path).unwrap();
    let c = convert(&bytes).expect("convert");
    println!("{:?}", c.report);
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(c.xlsx)).unwrap();
    for name in [
        "xl/workbook.xml",
        "xl/worksheets/sheet1.xml",
        "xl/worksheets/sheet2.xml",
    ] {
        let mut s = String::new();
        std::io::Read::read_to_string(&mut zip.by_name(name).unwrap(), &mut s).unwrap();
        println!("== {name}\n{s}");
    }
}
