//! `XLOOKUP` / `XMATCH` / `IFNA` in a workbook as Excel 365 saves it (F-xlookup): the
//! formulas carry the `_xlfn.` prefix and the cached `<v>` values Excel computed (texts as
//! `t="str"`, a miss as `t="e"` `#N/A`). The recalculation must agree with every one of them.

use crate::verifier::package::Package;

use super::recalc_package;
use crate::xlsx::test_support::part_text;

/// `(cell, formula, Excel's cached value, its type)`: `None` for a number, `str`, `e`.
const EXCEL: &[(&str, &str, &str, Option<&str>)] = &[
    (
        "B1",
        "_xlfn.XLOOKUP(A1,CDKT!$A$2:$A$6,CDKT!$C$2:$C$6)",
        "320.5",
        None,
    ),
    (
        "B2",
        "_xlfn.XLOOKUP(A2,CDKT!$A$2:$A$6,CDKT!$C$2:$C$6,\"Không có\")",
        "Không có",
        Some("str"),
    ),
    (
        "B3",
        "_xlfn.XLOOKUP(A3,CDKT!$A$2:$A$6,CDKT!$B$2:$B$6)",
        "Phải trả người bán",
        Some("str"),
    ),
    ("B4", "_xlfn.XMATCH(A1,CDKT!$A$2:$A$6)", "2", None),
    (
        "B5",
        "_xlfn.XLOOKUP(300,CDKT!$C$2:$C$6,CDKT!$A$2:$A$6,\"-\",-1)",
        "331",
        Some("str"),
    ),
    (
        "B6",
        "_xlfn.IFNA(_xlfn.XLOOKUP(A2,CDKT!$A$2:$A$6,CDKT!$C$2:$C$6),0)",
        "0",
        None,
    ),
    (
        "B7",
        "_xlfn.XLOOKUP(A2,CDKT!$A$2:$A$6,CDKT!$C$2:$C$6)",
        "#N/A",
        Some("e"),
    ),
    (
        "B8",
        "_xlfn.XLOOKUP(\"13*\",CDKT!$A$2:$A$6,CDKT!$C$2:$C$6,0,2,-1)",
        "48",
        None,
    ),
    (
        "B9",
        "_xlfn.XLOOKUP(\"200\",CDKT!$A$2:$A$6,CDKT!$C$2:$C$6,0,1,2)",
        "275",
        None,
    ),
    ("B10", "SUM(B1,B8,B9)", "643.5", None),
    ("B11", "_xlfn.XLOOKUP(A1,CDKT!A:A,CDKT!C:C)", "320.5", None),
    (
        "B12",
        "INDEX(CDKT!$C$2:$C$6,_xlfn.XMATCH(\"411\",CDKT!$A$2:$A$6))-B1",
        "1679.5",
        None,
    ),
];

/// `CDKT` (codes, items, closing balances) and `BCTC`, whose cells are the Excel ones above
/// with their cached values (`cached`) or without any (`<v/>`, as openpyxl leaves them).
fn book(cached: bool) -> Vec<u8> {
    let mut wb = rust_xlsxwriter::Workbook::new();
    let s = wb.add_worksheet().set_name("CDKT").unwrap();
    s.write_string(0, 0, "Mã").unwrap();
    s.write_string(0, 1, "Chỉ tiêu").unwrap();
    s.write_string(0, 2, "Số cuối kỳ").unwrap();
    for (i, (code, item, v)) in [
        ("110", "Tiền", 1500.0),
        ("131", "Phải thu khách hàng", 320.5),
        ("133", "Thuế GTGT được khấu trừ", 48.0),
        ("331", "Phải trả người bán", 275.0),
        ("411", "Vốn góp của chủ sở hữu", 2000.0),
    ]
    .iter()
    .enumerate()
    {
        let r = i as u32 + 1;
        s.write_string(r, 0, *code).unwrap();
        s.write_string(r, 1, *item).unwrap();
        s.write_number(r, 2, *v).unwrap();
    }
    wb.add_worksheet().set_name("BCTC").unwrap();
    let mut p = Package::open(wb.save_to_buffer().unwrap()).unwrap();
    let mut rows = String::new();
    for (i, (cell, f, v, t)) in EXCEL.iter().enumerate() {
        let r = i + 1;
        let a = match r {
            1 => r#"<c r="A1" t="inlineStr"><is><t>131</t></is></c>"#,
            2 => r#"<c r="A2" t="inlineStr"><is><t>999</t></is></c>"#,
            3 => r#"<c r="A3" t="inlineStr"><is><t>331</t></is></c>"#,
            _ => "",
        };
        let f = f.replace('"', "&quot;");
        let c = match (cached, t) {
            (true, Some(t)) => format!(r#"<c r="{cell}" t="{t}"><f>{f}</f><v>{v}</v></c>"#),
            (true, None) => format!(r#"<c r="{cell}"><f>{f}</f><v>{v}</v></c>"#),
            (false, _) => format!(r#"<c r="{cell}"><f>{f}</f><v/></c>"#),
        };
        rows += &format!(r#"<row r="{r}">{a}{c}</row>"#);
    }
    p.write(
        "xl/worksheets/sheet2.xml",
        format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{rows}</sheetData></worksheet>"#).into_bytes(),
    );
    p.save().unwrap()
}

/// The `t` attribute and `<v>` text of a cell of the sheet XML.
fn cached(xml: &str, cell: &str) -> (Option<String>, String) {
    let at = xml
        .find(&format!(r#"<c r="{cell}""#))
        .unwrap_or_else(|| panic!("{cell}"));
    let c = &xml[at..at + xml[at..].find("</c>").unwrap()];
    let head = &c[..c.find('>').unwrap()];
    let t = head
        .split(" t=\"")
        .nth(1)
        .map(|s| s[..s.find('"').unwrap()].to_string());
    let v = c
        .split("<v>")
        .nth(1)
        .map(|s| s[..s.find("</v>").unwrap()].to_string())
        .unwrap_or_default();
    (t, v)
}

#[test]
fn excel_cached_values_are_reproduced_exactly() {
    let input = book(true);
    let (out, stats) = recalc_package(input.clone()).unwrap();
    assert_eq!(stats.updated, 0, "every value agrees with Excel: {stats:?}");
    assert!(stats.changed_sheets.is_empty(), "{stats:?}");
    assert_eq!(
        part_text(&input, "xl/worksheets/sheet2.xml"),
        part_text(&out, "xl/worksheets/sheet2.xml")
    );
    // The only formula without a value is Excel's own #N/A.
    assert_eq!(stats.unresolved_total, 1, "{stats:?}");
    assert_eq!(stats.unresolved_cells[0].cell, "BCTC!B7");
    assert_eq!(stats.unresolved_cells[0].reason, "#N/A: XLOOKUP: no match");
    assert!(stats.unsupported.is_empty(), "{stats:?}");
}

#[test]
fn uncached_formulas_get_the_values_excel_computed() {
    let (out, stats) = recalc_package(book(false)).unwrap();
    assert_eq!(stats.updated, EXCEL.len() - 1, "{stats:?}");
    assert_eq!(stats.changed_sheets, vec!["BCTC".to_string()]);
    let xml = part_text(&out, "xl/worksheets/sheet2.xml");
    for (cell, _, v, t) in EXCEL {
        if *t == Some("e") {
            // No value is cached for an error; Excel computes it on open.
            assert_eq!(cached(&xml, cell), (None, String::new()), "{cell}");
            continue;
        }
        assert_eq!(
            cached(&xml, cell),
            (t.map(String::from), v.to_string()),
            "{cell}"
        );
    }
}
