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

#[test]
fn values_of_every_cell_record() {
    let mut g = standard_globals();
    g.push(sst(&["xin chào", "two"]));
    let rk_int = 7u32 << 2 | 2;
    let rk_cents = (1234u32 << 2) | 3;
    let cells = vec![
        number(0, 0, 15, 1.5),
        rec(0x027E, &B::new().u16(0).u16(1).u16(15).u32(rk_int).0),
        rec(
            0x00BD,
            &B::new()
                .u16(1)
                .u16(0)
                .u16(15)
                .u32(rk_cents)
                .u16(15)
                .u32(rk_int)
                .u16(1)
                .0,
        ),
        label_sst(2, 0, 15, 0),
        rec(0x0204, &B::new().u16(2).u16(1).u16(15).str16("inline").0),
        rec(0x0205, &B::new().u16(3).u16(0).u16(15).u8(1).u8(0).0),
        rec(0x0205, &B::new().u16(3).u16(1).u16(15).u8(0x07).u8(1).0),
        rec(0x00BE, &B::new().u16(4).u16(0).u16(16).u16(16).u16(1).0),
    ];
    let (wb, report) = open(&xls(&g, &[sheet("Sổ 1", cells)]));
    assert_eq!(report, Report::default());
    assert_eq!(wb.sheet_names(), vec!["Sổ 1"]);
    let s = wb.sheet_at(0, Formulas::Cached).unwrap();
    let v = |r, c| s.cell(r, c).map(|c| c.value);
    assert_eq!(v(0, 0), Some(V::Number(1.5)));
    assert_eq!(v(0, 1), Some(V::Number(7.0)));
    assert_eq!(v(1, 0), Some(V::Number(12.34)));
    assert_eq!(v(1, 1), Some(V::Number(7.0)));
    assert_eq!(v(2, 0), Some(V::Text("xin chào")));
    assert_eq!(v(2, 1), Some(V::Text("inline")));
    assert_eq!(v(3, 0), Some(V::Bool(true)));
    assert_eq!(v(3, 1), Some(V::Error("#DIV/0!")));
    assert_eq!(v(4, 1), Some(V::Empty));
    assert_eq!(s.cell(4, 1).unwrap().style, 16);
}

#[test]
fn shared_strings_split_by_continue_switch_width() {
    // "abcdef": the first record holds "abc" compressed, the CONTINUE restarts wide.
    let mut body = B::new().u32(2).u32(2).u16(6).u8(0).raw(b"abc").0;
    let first = rec(0x00FC, &body);
    body = B::new()
        .u8(1)
        .raw(&[b'd', 0, b'e', 0, b'f', 0])
        .u16(2)
        .u8(0)
        .raw(b"zz")
        .0;
    let cont = rec(0x003C, &body);
    let mut g = standard_globals();
    g.push([first, cont].concat());
    let cells = vec![label_sst(0, 0, 15, 0), label_sst(0, 1, 15, 1)];
    let (wb, _) = open(&xls(&g, &[sheet("S", cells)]));
    let s = wb.sheet_at(0, Formulas::Cached).unwrap();
    assert_eq!(s.cell(0, 0).unwrap().value, V::Text("abcdef"));
    assert_eq!(s.cell(0, 1).unwrap().value, V::Text("zz"));
}

#[test]
fn rich_text_runs_keep_their_fonts() {
    let mut g = standard_globals();
    // "Hi there": run at 0 font 0, run at 3 font 5 (the bold one).
    let body = B::new()
        .u32(1)
        .u32(1)
        .u16(8)
        .u8(0x08)
        .u16(2)
        .raw(b"Hi there")
        .u16(0)
        .u16(0)
        .u16(3)
        .u16(5)
        .0;
    g.push(rec(0x00FC, &body));
    let (wb, _) = open(&xls(&g, &[sheet("S", vec![label_sst(0, 0, 15, 0)])]));
    assert_eq!(
        wb.sheet_at(0, Formulas::Cached)
            .unwrap()
            .cell(0, 0)
            .unwrap()
            .value,
        V::Text("Hi there")
    );
    let sst = part(
        &xls(&g, &[sheet("S", vec![label_sst(0, 0, 15, 0)])]),
        "xl/sharedStrings.xml",
    );
    assert!(
        sst.contains(r#"<r><rPr><rFont val="Arial"/><b/><sz val="10"/></rPr><t>there</t></r>"#),
        "{sst}"
    );
}

#[test]
fn dates_follow_number_formats_and_the_1904_flag() {
    let mut g = standard_globals();
    g.push(rec(0x0022, &B::new().u16(1).0));
    let cells = vec![number(0, 0, 17, 100.0), number(0, 1, 18, 2.5)];
    let (wb, _) = open(&xls(&g, &[sheet("S", cells)]));
    assert!(wb.date1904());
    let s = wb.sheet_at(0, Formulas::Cached).unwrap();
    match s.cell(0, 0).unwrap().value {
        V::DateTime(d) => assert_eq!(d.serial_1900(), 100.0 + 1462.0),
        other => panic!("{other:?}"),
    }
    assert_eq!(s.display_text(&s.cell(0, 1).unwrap()), "2.500");
}

#[test]
fn styles_carry_fonts_fills_borders_and_alignment() {
    let mut g = standard_globals();
    // XF 19: centre + wrap, top; thin left border colour 10 (red); solid fill colour 13.
    let b1 = 1 | (10 << 16);
    let b2 = 1 << 26;
    g.push(xf_full(5, 0, 1, 0x02 | 0x08, b1, b2, 13 | (64 << 7)));
    let styles = part(
        &xls(&g, &[sheet("S", vec![number(0, 0, 19, 1.0)])]),
        "xl/styles.xml",
    );
    assert!(
        styles.contains(
            r#"<patternFill patternType="solid"><fgColor rgb="FFFFFF00"/><bgColor indexed="64"/>"#
        ),
        "{styles}"
    );
    assert!(
        styles.contains(r#"<left style="thin"><color rgb="FFFF0000"/></left>"#),
        "{styles}"
    );
    assert!(
        styles.contains(r#"fontId="4" fillId="2" borderId="1""#),
        "{styles}"
    );
    assert!(
        styles.contains(r#"<alignment horizontal="center" vertical="top" wrapText="1"/>"#),
        "{styles}"
    );
    assert!(styles.contains(r##"<numFmt numFmtId="164" formatCode="#,##0.000"/>"##));
}

#[test]
fn layout_merges_sizes_hidden_and_frozen_panes() {
    let g = standard_globals();
    let cells = vec![
        rec(0x0225, &B::new().u16(0).u16(300).0),
        rec(
            0x007D,
            &B::new().u16(1).u16(2).u16(20 * 256).u16(15).u16(1).u16(0).0,
        ),
        rec(
            0x0208,
            &B::new()
                .u16(3)
                .u16(0)
                .u16(1)
                .u16(600)
                .u16(0)
                .u16(0)
                .u32(0x40 | 0x20)
                .0,
        ),
        number(0, 0, 15, 1.0),
        rec(0x00E5, &B::new().u16(1).u16(0).u16(1).u16(0).u16(2).0),
        rec(0x023E, &B::new().u16(0x02 | 0x08).u16(0).u16(0).u32(0).0),
        rec(0x0041, &B::new().u16(1).u16(2).u16(2).u16(1).u8(0).0),
    ];
    let bytes = xls(&g, &[sheet("S", cells)]);
    let (wb, _) = open(&bytes);
    let s = wb.sheet_at(0, Formulas::Cached).unwrap();
    let m = s.merges()[0];
    assert_eq!(
        (m.first_row, m.first_col, m.last_row, m.last_col),
        (0, 0, 1, 2)
    );
    let xml = part(&bytes, "xl/worksheets/sheet1.xml");
    assert!(
        xml.contains(r#"<col min="2" max="3" width="20" style="15" customWidth="1" hidden="1"/>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<row r="4" ht="30" customHeight="1" hidden="1">"#),
        "{xml}"
    );
    assert!(xml.contains(r#"<pane xSplit="1" ySplit="2" topLeftCell="B3" activePane="bottomRight" state="frozen"/>"#), "{xml}");
    assert!(xml.contains(r#"defaultRowHeight="15""#));
}

#[test]
fn sheet_order_and_visibility_survive() {
    let g = standard_globals();
    let mut hidden = sheet("Ẩn", vec![]);
    hidden.state = 1;
    let mut very = sheet("Very", vec![]);
    very.state = 2;
    let mut chart = sheet("Chart1", vec![]);
    chart.kind = 2;
    let (wb, report) = open(&xls(&g, &[sheet("A", vec![]), hidden, very, chart]));
    let states: Vec<String> = wb
        .sheets()
        .iter()
        .map(|s| format!("{}:{:?}", s.name, s.state))
        .collect();
    assert_eq!(
        states,
        vec![
            "A:Visible",
            "Ẩn:Hidden",
            "Very:VeryHidden",
            "Chart1:Visible"
        ]
    );
    assert_eq!(report.emptied_sheets, vec!["Chart1"]);
}

#[test]
fn refusals_are_specific() {
    let mut g = standard_globals();
    g.insert(0, rec(0x002F, &[0, 0, 1, 0, 1, 0]));
    assert_eq!(
        convert(&xls(&g, &[sheet("S", vec![])])).err(),
        Some(XlsError::Encrypted)
    );

    let biff5 = [
        rec(0x0809, &B::new().u16(0x0500).u16(5).u32(0).0),
        rec(0x000A, &[]),
    ]
    .concat();
    assert_eq!(
        convert(&ole(&biff5, "Book", &[])).err(),
        Some(XlsError::TooOld)
    );
    assert_eq!(
        convert(&ole(&biff5, "Workbook", &[])).err(),
        Some(XlsError::TooOld)
    );
    assert_eq!(convert(&rec(0x0409, &[0; 6])).err(), Some(XlsError::TooOld));
    assert_eq!(convert(b"PK\x03\x04 not ole").err(), Some(XlsError::NotXls));
    for e in [XlsError::Encrypted, XlsError::TooOld, XlsError::NotXls] {
        assert!(e.code().starts_with("xls_") && !e.to_string().is_empty());
    }
}

#[test]
fn vba_projects_are_dropped_and_flagged() {
    let bytes = ole(
        &stream(
            &standard_globals(),
            &[sheet("S", vec![number(0, 0, 15, 2.0)])],
        ),
        "Workbook",
        &["_VBA_PROJECT_CUR"],
    );
    let (wb, report) = open(&bytes);
    assert!(report.macros_dropped);
    assert_eq!(
        wb.sheet_at(0, Formulas::Cached)
            .unwrap()
            .cell(0, 0)
            .unwrap()
            .value,
        V::Number(2.0)
    );
}

#[test]
fn truncated_records_do_not_panic() {
    let mut s = stream(
        &standard_globals(),
        &[sheet("S", vec![number(0, 0, 15, 2.0)])],
    );
    s.truncate(s.len() - 9);
    let _ = convert(&ole(&s, "Workbook", &[]));
}

#[test]
fn xml_escapes_control_characters_and_literal_escapes() {
    let mut g = standard_globals();
    g.push(sst(&["a\u{1}b _x0041_ <&>"]));
    let xml = part(
        &xls(&g, &[sheet("S", vec![label_sst(0, 0, 15, 0)])]),
        "xl/sharedStrings.xml",
    );
    assert!(
        xml.contains("a_x0001_b _x005F_x0041_ &lt;&amp;&gt;"),
        "{xml}"
    );
}

#[test]
fn streams_past_the_mini_stream_cutoff_read_through_the_fat() {
    let cells: Vec<Vec<u8>> = (0..800u16).map(|r| number(r, 0, 15, r as f64)).collect();
    let (wb, _) = open(&xls(&standard_globals(), &[sheet("S", cells)]));
    let s = wb.sheet_at(0, Formulas::Cached).unwrap();
    assert_eq!(s.cell(799, 0).unwrap().value, V::Number(799.0));
}

/// Writes the synthetic books of these tests to `$AMBA_XLS_CORPUS` for `pnpm run xls:diff`,
/// which compares them with calamine.
#[test]
#[ignore]
fn corpus_dump() {
    let Ok(dir) = std::env::var("AMBA_XLS_CORPUS") else {
        return;
    };
    let mut g = standard_globals();
    g.push(sst(&["xin chào", "two"]));
    g.push(rec(0x01AE, &B::new().u16(2).u16(0x0401).0));
    g.push(rec(0x0017, &B::new().u16(1).u16(0).u16(1).u16(1).0));
    let add = [
        B::new().u8(0x24).u16(0).u16(0xC000).0,
        vec![0x1E, 2, 0, 0x05],
    ]
    .concat();
    // Absolute area: calamine 0.26 ignores the relative flags of ptgArea.
    let sum = [
        B::new().u8(0x25).u16(0).u16(3).u16(0).u16(0).0,
        vec![0x19, 0x10, 0, 0],
    ]
    .concat();
    let d3 = B::new().u8(0x3A).u16(0).u16(0).u16(0).0;
    // Row-major, as Excel writes: calamine sizes its range from the first and last cell.
    let main = vec![
        number(0, 0, 15, 2.0),
        formula(0, 1, 15, 4.0, &add),
        number(1, 0, 17, 45000.0),
        formula(1, 1, 15, 45004.0, &sum),
        label_sst(2, 0, 15, 0),
        formula(2, 1, 15, 7.0, &d3),
        rec(0x0205, &B::new().u16(3).u16(0).u16(15).u8(1).u8(0).0),
        rec(0x00E5, &B::new().u16(1).u16(5).u16(6).u16(0).u16(1).0),
    ];
    let books = [(
        "values-formulas.xls",
        xls(
            &g,
            &[
                sheet("Main", main),
                sheet("Data", vec![number(0, 0, 15, 7.0)]),
            ],
        ),
    )];
    std::fs::create_dir_all(&dir).unwrap();
    for (name, bytes) in books {
        std::fs::write(std::path::Path::new(&dir).join(name), bytes).unwrap();
    }
}

#[test]
fn default_column_widths_reach_the_twin() {
    // DEFCOLWIDTH 8 (padding excluded) and STANDARDWIDTH 12.5 characters (padding included).
    let cells = vec![
        rec(0x0055, &B::new().u16(8).0),
        rec(0x0099, &B::new().u16(12 * 256 + 128).0),
        number(0, 0, 15, 1.0),
    ];
    let xml = part(
        &xls(&standard_globals(), &[sheet("S", cells)]),
        "xl/worksheets/sheet1.xml",
    );
    assert!(
        xml.contains(r#"<sheetFormatPr baseColWidth="8" defaultColWidth="12.5""#),
        "{xml}"
    );
}

/// Every sheet has its own records; a damaged file may name the same ones a few times.
#[test]
fn sheets_do_not_all_read_the_same_records() {
    use super::test_writer as w;
    let named = |count: usize| {
        let cells = (0..500).map(|r| w::number(r, 0, 15, 1.0)).collect();
        let mut sheets = vec![w::sheet("S0", cells)];
        sheets.extend((1..count).map(|i| w::sheet(&format!("S{i}"), Vec::new())));
        let mut s = w::stream(&w::standard_globals(), &sheets);
        let (mut at, mut first) = (0, None);
        while at + 4 <= s.len() {
            let id = u16::from_le_bytes([s[at], s[at + 1]]);
            let len = u16::from_le_bytes([s[at + 2], s[at + 3]]) as usize;
            if id == 0x0085 {
                let own: [u8; 4] = s[at + 4..at + 8].try_into().unwrap();
                let first = *first.get_or_insert(own);
                s[at + 4..at + 8].copy_from_slice(&first);
            }
            at += 4 + len;
        }
        w::ole(&s, "Workbook", &[])
    };
    assert!(convert(&named(2)).is_ok());
    assert!(matches!(convert(&named(100)), Err(XlsError::Corrupt(_))));
}

#[test]
fn strings_over_many_continue_records_are_read_in_time() {
    let count = 200_000;
    let rec = super::records::Record {
        id: 0x00FC,
        data: std::borrow::Cow::Owned([1u8, 0, 0, b'a'].repeat(count)),
        breaks: (1..count).map(|i| i * 4).collect(),
    };
    let mut c = super::records::Cursor::of(&rec);
    let started = std::time::Instant::now();
    for _ in 0..count {
        assert_eq!(c.rich_string().0, "a");
    }
    let took = started.elapsed();
    assert!(took < std::time::Duration::from_secs(3), "{took:?}");
}
