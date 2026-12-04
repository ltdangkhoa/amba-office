use super::*;

const SHEET: &str = r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><dimension ref="A1:XFB2"/><sheetData><row r="1" spans="1:16382"><c r="A1" s="1"><v>1</v></c><c r="B1" s="2"/><c r="C1" s="5"/><c r="XFB1" s="5"/></row><row r="2"><c r="A2" t="inlineStr"><is><t>&lt;c r="Z9"/&gt;</t></is></c><c r="AA2" s="5"/></row></sheetData><mergeCells count="0"/></worksheet>"#;

#[test]
fn removes_only_what_the_rule_allows_and_sets_the_dimension() {
    // Rule: empty style-5 cells right of column B.
    let t = tidy_sheet_xml(SHEET.as_bytes(), |_, c, s| s == 5 && c > 1)
        .unwrap()
        .unwrap();
    let out = std::str::from_utf8(&t.xml).unwrap();
    assert_eq!(t.removed, [(0, 2), (0, 16381), (1, 26)]);
    assert_eq!(t.dimension.as_deref(), Some("A1:B2"));
    assert!(out.contains(r#"<dimension ref="A1:B2"/>"#), "{out}");
    assert!(
        out.contains(
            r#"<row r="1" spans="1:16382"><c r="A1" s="1"><v>1</v></c><c r="B1" s="2"/></row>"#
        ),
        "{out}"
    );
    // Text that looks like a cell is kept.
    assert!(
        out.contains(r#"&lt;c r="Z9"/&gt;</t></is></c></row></sheetData><mergeCells count="0"/>"#),
        "{out}"
    );
    // Nothing allowed: nothing written.
    assert!(tidy_sheet_xml(SHEET.as_bytes(), |_, _, _| false)
        .unwrap()
        .is_none());
}

const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><cellStyleXfs count="5"><xf numFmtId="0" fontId="0"/><xf numFmtId="1" fontId="0"/><xf numFmtId="2" fontId="0"/><xf numFmtId="3" fontId="0"/><xf numFmtId="4" fontId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" xfId="0"/><xf numFmtId="0" xfId="3"/></cellXfs><cellStyles count="4"><cellStyle name="Normal" xfId="0" builtinId="0"/><cellStyle name="Old 1" xfId="1"/><cellStyle name="Good" xfId="2" builtinId="26"/><cellStyle name="Used" xfId="3"/></cellStyles></styleSheet>"#;

#[test]
fn unused_named_styles_go_and_references_follow() {
    assert_eq!(named_style_counts(STYLES.as_bytes()).unwrap(), (5, 4, 1));
    let t = tidy_styles_xml(STYLES.as_bytes()).unwrap().unwrap();
    assert_eq!((t.removed_xfs, t.removed_styles), (2, 1));
    let out = std::str::from_utf8(&t.xml).unwrap();
    // Kept: 0 (Normal), 2 (built-in Good), 3 (used by cellXfs 1) → 0, 1, 2.
    assert!(out.contains(r#"<cellStyleXfs count="3"><xf numFmtId="0" fontId="0"/><xf numFmtId="2" fontId="0"/><xf numFmtId="3" fontId="0"/></cellStyleXfs>"#), "{out}");
    assert!(
        out.contains(
            r#"<cellXfs count="2"><xf numFmtId="0" xfId="0"/><xf numFmtId="0" xfId="2"/></cellXfs>"#
        ),
        "{out}"
    );
    assert!(out.contains(r#"<cellStyles count="3"><cellStyle name="Normal" xfId="0" builtinId="0"/><cellStyle name="Good" xfId="1" builtinId="26"/><cellStyle name="Used" xfId="2"/></cellStyles>"#), "{out}");
    assert!(
        tidy_styles_xml(&t.xml).unwrap().is_none(),
        "a second pass finds nothing"
    );
}
