use super::test_writer::{
    content, encrypted_manifest, ods, package, sample_book, settings, styles,
};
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

/// A one-sheet workbook of `rows` (inside `table:table`), with automatic styles.
fn one_sheet(auto: &str, rows: &str) -> Vec<u8> {
    ods(&content(
        auto,
        &format!(r#"<table:table table:name="S">{rows}</table:table>"#),
    ))
}

fn cell_text(wb: &Workbook, row: u32, col: u32) -> String {
    let s = wb.sheet_at(0, Formulas::Cached).unwrap();
    s.cell(row, col)
        .map(|c| s.display_text(&c))
        .unwrap_or_default()
}

fn first_cell(rows: &str) -> String {
    let (wb, _) = open(&one_sheet("", rows));
    cell_text(&wb, 0, 0)
}

#[test]
fn sample_book_opens() {
    let (wb, report) = open(&sample_book());
    assert_eq!(wb.sheet_names(), ["Sổ", "Data"]);
    assert_eq!(report, Report::default());
    let s = wb.sheet_at(0, Formulas::Cached).unwrap();
    assert_eq!(s.cell(0, 0).unwrap().value, V::Text("xin chào"));
    assert_eq!(s.cell(1, 1).unwrap().value, V::Number(6.0));
    assert_eq!(s.cell(1, 1).unwrap().formula.as_deref(), Some("A2*2"));
}

#[test]
fn values_of_every_type() {
    let rows = r#"<table:table-row>
        <table:table-cell office:value-type="float" office:value="1.5"><text:p>1.5</text:p></table:table-cell>
        <table:table-cell office:value-type="percentage" office:value="0.25"><text:p>25%</text:p></table:table-cell>
        <table:table-cell office:value-type="currency" office:value="9.5" office:currency="EUR"><text:p>9.50</text:p></table:table-cell>
        <table:table-cell office:value-type="date" office:date-value="2024-03-05"><text:p>x</text:p></table:table-cell>
        <table:table-cell office:value-type="time" office:time-value="PT12H30M00S"><text:p>x</text:p></table:table-cell>
        <table:table-cell office:value-type="boolean" office:boolean-value="true"><text:p>TRUE</text:p></table:table-cell>
        <table:table-cell office:value-type="string" office:string-value="from attr"><text:p>shown</text:p></table:table-cell>
        <table:table-cell office:value-type="string" calcext:value-type="error"><text:p>#DIV/0!</text:p></table:table-cell>
        <table:table-cell office:value-type="date" office:date-value="2024-03-05T06:00:00"><text:p>x</text:p></table:table-cell>
    </table:table-row>"#;
    let (wb, _) = open(&one_sheet("", rows));
    let s = wb.sheet_at(0, Formulas::Cached).unwrap();
    let v = |c| s.cell(0, c).unwrap().value;
    assert_eq!(v(0), V::Number(1.5));
    assert_eq!(v(1), V::Number(0.25));
    assert_eq!(v(2), V::Number(9.5));
    assert!(matches!(v(3), V::DateTime(d) if d.serial == 45356.0));
    assert!(matches!(v(4), V::DateTime(d) if (d.serial - 0.520_833_333).abs() < 1e-6));
    assert_eq!(v(5), V::Bool(true));
    assert_eq!(v(6), V::Text("from attr"));
    assert_eq!(v(7), V::Error("#DIV/0!"));
    assert!(matches!(v(8), V::DateTime(d) if d.serial == 45356.25));
    assert_eq!(s.display_text(&s.cell(0, 1).unwrap()), "25%");
    assert_eq!(s.display_text(&s.cell(0, 3).unwrap()), "2024-03-05");
}

#[test]
fn text_keeps_spans_spaces_breaks_and_paragraphs() {
    let cell = |inner: &str| {
        first_cell(&format!(
            r#"<table:table-row><table:table-cell office:value-type="string">{inner}</table:table-cell></table:table-row>"#
        ))
    };
    assert_eq!(
        cell(
            r#"<text:p>a <text:span text:style-name="T1">b</text:span><text:s text:c="3"/>c</text:p>"#
        ),
        "a b   c"
    );
    assert_eq!(
        cell(r#"<text:p>one<text:line-break/>two<text:tab/>x</text:p>"#),
        "one\ntwo\tx"
    );
    assert_eq!(
        cell(r#"<text:p>first</text:p><text:p>second</text:p>"#),
        "first\nsecond"
    );
    assert_eq!(
        cell("<text:p>\n     indented   and   spaced \n   </text:p>"),
        "indented and spaced"
    );
    assert_eq!(
        cell(r#"<text:p>see <text:a xlink:href="http://x">link</text:a></text:p>"#),
        "see link"
    );
    assert_eq!(
        cell(r#"<text:p>tiếng Việt &amp; &lt;đồ&gt;</text:p>"#),
        "tiếng Việt & <đồ>"
    );
    let note = r#"<table:table-row><table:table-cell office:value-type="string"><office:annotation><text:p>comment</text:p></office:annotation><text:p>kept</text:p></table:table-cell></table:table-row>"#;
    assert_eq!(first_cell(note), "kept");
}

#[test]
fn repeats_are_kept_and_empty_repeats_are_bounded() {
    let rows = r#"<table:table-row><table:table-cell office:value-type="float" office:value="4" table:number-columns-repeated="3"/><table:table-cell table:number-columns-repeated="16380"/></table:table-row>
        <table:table-row table:number-rows-repeated="1048000"/>
        <table:table-row table:number-rows-repeated="2"><table:table-cell office:value-type="string"><text:p>r</text:p></table:table-cell></table:table-row>
        <table:table-row table:number-rows-repeated="500000"><table:table-cell table:number-columns-repeated="16384"/></table:table-row>"#;
    let started = std::time::Instant::now();
    let (wb, report) = open(&one_sheet("", rows));
    assert!(started.elapsed().as_secs() < 5);
    assert_eq!(report, Report::default());
    let s = wb.sheet_at(0, Formulas::Cached).unwrap();
    assert_eq!(s.cells().count(), 3 + 2);
    assert_eq!(s.cell(0, 2).unwrap().value, V::Number(4.0));
    assert!(s.cell(0, 3).is_none());
    // The empty repeat of 1,048,000 rows moved the next row down.
    assert_eq!(s.cell(1_048_001, 0).unwrap().value, V::Text("r"));
    assert_eq!(s.cell(1_048_002, 0).unwrap().value, V::Text("r"));
}

#[test]
fn spanned_cells_become_merges() {
    let rows = r#"<table:table-row><table:table-cell table:number-columns-spanned="2" table:number-rows-spanned="2" office:value-type="string"><text:p>m</text:p></table:table-cell><table:covered-table-cell/><table:table-cell office:value-type="float" office:value="1"/></table:table-row>
        <table:table-row><table:covered-table-cell table:number-columns-repeated="2"/><table:table-cell office:value-type="float" office:value="2"/></table:table-row>"#;
    let (wb, _) = open(&one_sheet("", rows));
    let s = wb.sheet_at(0, Formulas::Cached).unwrap();
    let merges: Vec<_> = s
        .merges()
        .iter()
        .map(|m| (m.first_row, m.first_col, m.last_row, m.last_col))
        .collect();
    assert_eq!(merges, [(0, 0, 1, 1)]);
    assert_eq!(s.cell(0, 2).unwrap().value, V::Number(1.0));
    assert_eq!(s.cell(1, 2).unwrap().value, V::Number(2.0));
    assert_eq!(s.cells().count(), 3);
}

#[test]
fn layout_widths_heights_and_hidden() {
    let auto = r#"<style:style style:name="co1" style:family="table-column"><style:table-column-properties style:column-width="2.54cm"/></style:style>
        <style:style style:name="ro1" style:family="table-row"><style:table-row-properties style:row-height="1cm" style:use-optimal-row-height="false"/></style:style>
        <style:style style:name="ro2" style:family="table-row"><style:table-row-properties style:row-height="0.45cm" style:use-optimal-row-height="true"/></style:style>"#;
    let rows = r#"<table:table-column table:style-name="co1" table:number-columns-repeated="2"/><table:table-column table:visibility="collapse"/>
        <table:table-row table:style-name="ro1"><table:table-cell office:value-type="float" office:value="1"/></table:table-row>
        <table:table-row table:style-name="ro2" table:visibility="collapse"><table:table-cell office:value-type="float" office:value="2"/></table:table-row>"#;
    let xml = part(&one_sheet(auto, rows), "xl/worksheets/sheet1.xml");
    // 2.54 cm = 72 pt = 96 px = (96 - 5) / 7 characters.
    assert!(xml.contains(r#"<col min="1" max="2" width="13""#), "{xml}");
    assert!(
        xml.contains(r#"<col min="3" max="3""#) && xml.contains(r#"hidden="1"/>"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<row r="1" ht="28.35" customHeight="1">"#),
        "{xml}"
    );
    assert!(
        xml.contains(r#"<row r="2" ht="12.76" hidden="1">"#),
        "{xml}"
    );
}

#[test]
fn cell_styles_become_fonts_fills_borders_alignment_and_formats() {
    let named = r#"<style:default-style style:family="table-cell"><style:text-properties style:font-name="Liberation Sans" fo:font-size="10pt"/></style:default-style>
        <style:style style:name="Default" style:family="table-cell"/>
        <style:style style:name="Head" style:family="table-cell" style:parent-style-name="Default"><style:text-properties fo:font-weight="bold"/></style:style>
        <style:font-face style:name="Liberation Sans" svg:font-family="&apos;Liberation Sans&apos;"/>"#;
    let auto = r##"<number:number-style style:name="N2"><number:number number:decimal-places="2" number:min-integer-digits="1" number:grouping="true"/></number:number-style>
        <number:percentage-style style:name="P1"><number:number number:decimal-places="1"/><number:text>%</number:text></number:percentage-style>
        <number:date-style style:name="D1"><number:day number:style="long"/><number:text>/</number:text><number:month number:style="long"/><number:text>/</number:text><number:year number:style="long"/></number:date-style>
        <number:time-style style:name="T1"><number:hours number:style="long"/><number:text>:</number:text><number:minutes number:style="long"/></number:time-style>
        <number:number-style style:name="NegRed"><style:text-properties fo:color="#ff0000"/><number:text>-</number:text><number:number number:decimal-places="0" number:min-integer-digits="1"/><style:map style:condition="value()&gt;=0" style:apply-style-name="NegRedP0"/></number:number-style>
        <number:number-style style:name="NegRedP0"><number:number number:decimal-places="0" number:min-integer-digits="1"/></number:number-style>
        <number:currency-style style:name="C1"><number:number number:decimal-places="2" number:min-integer-digits="1" number:grouping="true"/><number:text> </number:text><number:currency-symbol>€</number:currency-symbol></number:currency-style>
        <style:style style:name="ce1" style:family="table-cell" style:parent-style-name="Head" style:data-style-name="N2">
          <style:table-cell-properties fo:background-color="#ffff00" fo:border="0.74pt solid #000000" fo:border-bottom="none" style:vertical-align="middle" fo:wrap-option="wrap"/>
          <style:paragraph-properties fo:text-align="center"/>
          <style:text-properties fo:font-style="italic" style:text-underline-style="solid" fo:color="#0000ff" fo:font-size="12pt"/>
        </style:style>
        <style:style style:name="ce2" style:family="table-cell" style:data-style-name="P1"/>
        <style:style style:name="ce3" style:family="table-cell" style:data-style-name="D1"/>
        <style:style style:name="ce4" style:family="table-cell" style:data-style-name="T1"/>
        <style:style style:name="ce5" style:family="table-cell" style:data-style-name="NegRed"/>
        <style:style style:name="ce6" style:family="table-cell" style:data-style-name="C1"/>""##;
    let cells: String = ["ce1", "ce2", "ce3", "ce4", "ce5", "ce6"]
        .iter()
        .map(|s| format!(r#"<table:table-cell table:style-name="{s}" office:value-type="float" office:value="1234.5"/>"#))
        .collect();
    let bytes = ods(&content(
        auto,
        &format!(
            r#"<table:table table:name="S"><table:table-row>{cells}</table:table-row></table:table>"#
        ),
    ));
    let bytes = package(&[
        ("mimetype", "application/vnd.oasis.opendocument.spreadsheet"),
        ("styles.xml", &styles(named)),
        (
            "content.xml",
            &String::from_utf8_lossy(&unzip(&bytes, "content.xml")),
        ),
    ]);
    let xml = part(&bytes, "xl/styles.xml");
    for want in [
        r#"formatCode="#,
        r##"#,##0.00"##,
        "0.0%",
        "dd/mm/yyyy",
        "hh:mm",
        "[Red]-0",
        "&quot;€&quot;",
        "<b/>",
        "<i/>",
        "<u/>",
        r#"<sz val="12"/>"#,
        r#"<color rgb="FF0000FF"/>"#,
        r#"<fgColor rgb="FFFFFF00"/>"#,
        r#"<left style="thin"><color rgb="FF000000"/></left>"#,
        r#"<bottom/>"#,
        r#"horizontal="center""#,
        r#"vertical="center""#,
        r#"wrapText="1""#,
        r#"<name val="Liberation Sans"/>"#,
    ] {
        assert!(xml.contains(want), "styles.xml lacks {want}\n{xml}");
    }
    let (wb, _) = open(&bytes);
    assert_eq!(cell_text(&wb, 0, 0), "1,234.50");
    assert_eq!(cell_text(&wb, 0, 1), "123450.0%");
    // The negative map: a positive value uses the applied style's section.
    assert_eq!(cell_text(&wb, 0, 4), "1235");
}

fn unzip(bytes: &[u8], name: &str) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut out = Vec::new();
    std::io::Read::read_to_end(&mut zip.by_name(name).unwrap(), &mut out).unwrap();
    out
}

#[test]
fn a_value_type_without_a_data_style_still_shows_as_a_date_or_percentage() {
    let rows = r#"<table:table-row><table:table-cell office:value-type="date" office:date-value="2024-03-05"/><table:table-cell office:value-type="percentage" office:value="0.5"/><table:table-cell office:value-type="time" office:time-value="PT36H"/></table:table-row>"#;
    let (wb, _) = open(&one_sheet("", rows));
    assert_eq!(cell_text(&wb, 0, 0), "2024-03-05");
    assert_eq!(cell_text(&wb, 0, 1), "50%");
}

#[test]
fn dates_before_march_1900_follow_excels_leap_day_bug_and_1904_books_are_flagged() {
    let date = |d: &str| {
        let rows = format!(
            r#"<table:table-row><table:table-cell office:value-type="date" office:date-value="{d}"/></table:table-row>"#
        );
        let (wb, _) = open(&one_sheet("", &rows));
        let s = wb.sheet_at(0, Formulas::Cached).unwrap();
        match s.cell(0, 0).unwrap().value {
            V::DateTime(t) => t.serial,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(date("1900-01-01"), 1.0);
    assert_eq!(date("1900-03-01"), 61.0);
    assert_eq!(date("1970-01-01"), 25569.0);

    let body = r#"<table:calculation-settings><table:null-date table:value-type="date" table:date-value="1904-01-01"/></table:calculation-settings><table:table table:name="S"><table:table-row><table:table-cell office:value-type="date" office:date-value="1904-01-02"/></table:table-row></table:table>"#;
    let (wb, _) = open(&ods(&content("", body)));
    assert!(wb.date1904());
    let s = wb.sheet_at(0, Formulas::Cached).unwrap();
    assert!(matches!(s.cell(0, 0).unwrap().value, V::DateTime(t) if t.serial_1900() > 0.0));
}

#[test]
fn formulas_translate_and_keep_the_cached_value() {
    let f = |of: &str| formula::to_a1(of).unwrap();
    assert_eq!(f("of:=SUM([.A1:.B3])"), "SUM(A1:B3)");
    assert_eq!(f("of:=[.A1]+[$Sheet2.A1]*2"), "A1+Sheet2!A1*2");
    assert_eq!(
        f("of:=IF([.A1]>0;\"a;b\";\"c\"\"d\")"),
        "IF(A1>0,\"a;b\",\"c\"\"d\")"
    );
    assert_eq!(
        f("of:=SUM([$'My Sheet'.$A$1:.$B$2])"),
        "SUM('My Sheet'!$A$1:$B$2)"
    );
    assert_eq!(f("of:=SUM([.A:.A])+SUM([.1:.1])"), "SUM(A:A)+SUM(1:1)");
    assert_eq!(f("of:=[.A1]/100%"), "A1/100%");
    assert_eq!(f("of:=COM.MICROSOFT.CEILING([.A1];2)"), "CEILING(A1,2)");
    assert_eq!(
        f("of:=VLOOKUP([.A1];[.$D$1:.$E$9];2;0)"),
        "VLOOKUP(A1,$D$1:$E$9,2,0)"
    );
    assert_eq!(f("of:=SUM({1;2|3;4})"), "SUM({1,2;3,4})");
    assert_eq!(f("of:=Total*1.5E3"), "Total*1.5E3");
    assert_eq!(f("of:=SUM([.A1:.A3]) + 1"), "SUM(A1:A3) + 1");
    for (of, why) in [
        ("oooc:=SUM([.A1])", "namespace oooc"),
        (
            "of:=ORG.OPENOFFICE.EASTERSUNDAY(2024)",
            "function ORG.OPENOFFICE.EASTERSUNDAY",
        ),
        ("of:=CEILING([.A1];2;1)", "function CEILING"),
        ("of:=[.A1]![.B1]", "intersection or union operator"),
        ("of:=[.#REF!]", "reference #REF!"),
        ("of:=SUM([Sheet1.A1:Sheet2.A1])", "range across two sheets"),
        ("of:=FOO([.A1])", "function FOO"),
    ] {
        assert_eq!(formula::to_a1(of).unwrap_err(), why, "{of}");
    }

    let rows = r#"<table:table-row>
        <table:table-cell office:value-type="float" office:value="2"/>
        <table:table-cell table:formula="of:=[.A1]*3" office:value-type="float" office:value="6"/>
        <table:table-cell table:formula="of:=ORG.OPENOFFICE.EASTERSUNDAY([.A1])" office:value-type="float" office:value="45000"/>
        <table:table-cell table:formula="of:=[.A1]&amp;&quot;x&quot;" office:value-type="string" office:string-value="2x"><text:p>2x</text:p></table:table-cell>
        <table:table-cell table:formula="of:=1/0" office:value-type="string" calcext:value-type="error"><text:p>#DIV/0!</text:p></table:table-cell>
    </table:table-row>"#;
    let (wb, report) = open(&one_sheet("", rows));
    let s = wb.sheet_at(0, Formulas::Cached).unwrap();
    assert_eq!(s.cell(0, 1).unwrap().formula.as_deref(), Some("A1*3"));
    assert_eq!(s.cell(0, 1).unwrap().value, V::Number(6.0));
    assert_eq!(s.cell(0, 2).unwrap().formula, None);
    assert_eq!(s.cell(0, 2).unwrap().value, V::Number(45000.0));
    assert_eq!(s.cell(0, 3).unwrap().formula.as_deref(), Some("A1&\"x\""));
    assert_eq!(s.cell(0, 3).unwrap().value, V::Text("2x"));
    assert_eq!(s.cell(0, 4).unwrap().value, V::Error("#DIV/0!"));
    assert_eq!(
        report.unsupported,
        [Unsupported {
            sheet: "S".into(),
            cell: "C1".into(),
            token: "function ORG.OPENOFFICE.EASTERSUNDAY".into()
        }]
    );
}

#[test]
fn array_formulas_keep_their_range() {
    let rows = r#"<table:table-row><table:table-cell table:formula="of:=MMULT([.A3:.B4];[.A3:.B4])" table:number-matrix-columns-spanned="2" table:number-matrix-rows-spanned="2" office:value-type="float" office:value="1"/><table:covered-table-cell office:value-type="float" office:value="2"/></table:table-row>
        <table:table-row><table:covered-table-cell office:value-type="float" office:value="3"/><table:covered-table-cell office:value-type="float" office:value="4"/></table:table-row>"#;
    let (wb, report) = open(&one_sheet("", rows));
    // MMULT is outside the common set: the four cached values stay as constants.
    assert_eq!(report.unsupported.len(), 1);
    let s = wb.sheet_at(0, Formulas::Cached).unwrap();
    assert_eq!(s.cell(1, 1).unwrap().value, V::Number(4.0));
    assert!(s.merges().is_empty());

    let rows = rows.replace("MMULT", "SUMPRODUCT");
    let xml = part(&one_sheet("", &rows), "xl/worksheets/sheet1.xml");
    assert!(
        xml.contains(r#"<f t="array" ref="A1:B2">SUMPRODUCT(A3:B4,A3:B4)</f>"#),
        "{xml}"
    );
}

#[test]
fn sheets_have_visibility_active_tab_freeze_names_and_grid() {
    let auto = r#"<style:style style:name="ta_hidden" style:family="table"><style:table-properties table:display="false"/></style:style>"#;
    let tables = r#"<table:table table:name="One"><table:table-row><table:table-cell office:value-type="float" office:value="1"/></table:table-row></table:table>
        <table:table table:name="Two words" table:style-name="ta_hidden"/>
        <table:table table:name="Three"/>
        <table:named-expressions><table:named-range table:name="Rate" table:cell-range-address="$One.$A$1:.$B$2"/></table:named-expressions>"#;
    let bytes = package(&[
        ("mimetype", "application/vnd.oasis.opendocument.spreadsheet"),
        ("content.xml", &content(auto, tables)),
        (
            "settings.xml",
            &settings("Three", &[("One", 1, 2), ("Three", 0, 1)]),
        ),
    ]);
    let (wb, _) = open(&bytes);
    assert_eq!(wb.sheet_names(), ["One", "Two words", "Three"]);
    let book = part(&bytes, "xl/workbook.xml");
    assert!(book.contains(r#"<workbookView activeTab="2"/>"#), "{book}");
    assert!(
        book.contains(r#"name="Two words" sheetId="2" state="hidden""#),
        "{book}"
    );
    assert!(
        book.contains(r#"<definedName name="Rate">One!$A$1:$B$2</definedName>"#),
        "{book}"
    );
    let one = part(&bytes, "xl/worksheets/sheet1.xml");
    assert!(one.contains(r#"<pane xSplit="1" ySplit="2" topLeftCell="B3" activePane="bottomRight" state="frozen"/>"#), "{one}");
    let three = part(&bytes, "xl/worksheets/sheet3.xml");
    assert!(
        three.contains(
            r#"<pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/>"#
        ),
        "{three}"
    );
}

#[test]
fn refusals_are_specific() {
    let book = sample_book();
    assert_eq!(convert(b"not a zip").err(), Some(OdsError::NotOds));
    assert_eq!(
        convert(b"<?xml version=\"1.0\"?><office:document/>")
            .err()
            .map(|e| e.code()),
        Some("ods_flat_xml")
    );
    assert_eq!(
        convert(&book[..book.len() / 2]).err().map(|e| e.code()),
        Some("ods_corrupt")
    );

    let mime = ("mimetype", "application/vnd.oasis.opendocument.spreadsheet");
    let no_content = package(&[mime, ("styles.xml", &styles(""))]);
    assert_eq!(convert(&no_content).err(), Some(OdsError::NoContent));

    let text_doc = package(&[
        ("mimetype", "application/vnd.oasis.opendocument.text"),
        ("content.xml", &content("", "")),
    ]);
    assert_eq!(
        convert(&text_doc).err().map(|e| e.code()),
        Some("ods_not_spreadsheet")
    );

    let manifest = encrypted_manifest();
    let locked = package(&[
        mime,
        ("META-INF/manifest.xml", &manifest),
        ("content.xml", &content("", "")),
    ]);
    let err = convert(&locked).err().unwrap();
    assert_eq!(err, OdsError::Encrypted);
    assert_eq!(err.code(), "ods_encrypted");
    assert!(err.to_string().contains("password"));

    let broken = ods("<office:document-content><office:body><office:spreadsheet><table:table table:name=\"S\"></office:spreadsheet>");
    assert!(matches!(
        convert(&broken),
        Err(OdsError::Corrupt(_)) | Ok(_)
    ));
    let empty = ods(&content("", ""));
    assert_eq!(convert(&empty).err().map(|e| e.code()), Some("ods_corrupt"));
}

#[test]
fn xml_special_characters_survive_the_round_trip() {
    let rows = r#"<table:table-row><table:table-cell office:value-type="string"><text:p>a &lt; b &amp; "c" _x0041_ &#x1;</text:p></table:table-cell></table:table-row>"#;
    let (wb, _) = open(&ods(&content(
        "",
        &format!(r#"<table:table table:name="A &amp; B">{rows}</table:table>"#),
    )));
    assert_eq!(wb.sheet_names(), ["A & B"]);
    assert!(cell_text(&wb, 0, 0).starts_with("a < b & \"c\" "));
}

#[test]
fn column_default_style_applies_to_cells_without_one() {
    let auto = r##"<style:style style:name="ce9" style:family="table-cell"><style:table-cell-properties fo:background-color="#00ff00"/></style:style>""##;
    let rows = r#"<table:table-column table:default-cell-style-name="ce9"/><table:table-row><table:table-cell office:value-type="float" office:value="1"/></table:table-row>"#;
    let bytes = one_sheet(auto, rows);
    assert!(part(&bytes, "xl/styles.xml").contains("FF00FF00"));
    assert!(part(&bytes, "xl/worksheets/sheet1.xml")
        .contains(r#"<col min="1" max="1" width="11.47" style="1""#));
}

#[test]
fn a_huge_styled_empty_run_is_not_expanded() {
    let auto = r##"<style:style style:name="ce9" style:family="table-cell"><style:table-cell-properties fo:background-color="#00ff00"/></style:style>""##;
    let rows = r#"<table:table-row><table:table-cell table:style-name="ce9" office:value-type="float" office:value="1"/><table:table-cell table:style-name="ce9" table:number-columns-repeated="3"/><table:table-cell table:style-name="ce9" table:number-columns-repeated="16000"/></table:table-row>"#;
    // The value and the run of 3 are cells; the run of 16,000 is left to the column.
    let xml = part(&one_sheet(auto, rows), "xl/worksheets/sheet1.xml");
    assert_eq!(xml.matches("<c r=").count(), 4, "{xml}");
}

/// Writes the synthetic books to `$AMBA_ODS_CORPUS` for `pnpm run ods:diff`, which compares
/// them with calamine.
#[test]
#[ignore]
fn corpus_dump() {
    let Ok(dir) = std::env::var("AMBA_ODS_CORPUS") else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    for (name, bytes) in super::test_writer::corpus() {
        std::fs::write(std::path::Path::new(&dir).join(name), bytes).unwrap();
    }
}

/// Three empty cells with a format, then a text; and a second sheet with a text.
fn formats_before_texts() -> Vec<u8> {
    let auto = r##"<style:style style:name="f" style:family="table-cell"><style:table-cell-properties fo:background-color="#ff0000"/></style:style>"##;
    let row = r#"<table:table-row><table:table-cell table:style-name="f" table:number-columns-repeated="3"/><table:table-cell office:value-type="string"><text:p>one</text:p></table:table-cell></table:table-row>"#;
    let two = r#"<table:table-row><table:table-cell office:value-type="string"><text:p>two</text:p></table:table-cell></table:table-row>"#;
    let tables = format!(
        r#"<table:table table:name="A">{row}</table:table><table:table table:name="B">{two}</table:table>"#
    );
    ods(&content(auto, &tables))
}

#[test]
fn empty_cells_with_a_format_never_take_the_place_of_a_text() {
    let read = |max: usize| {
        let by = zip::CompressionMethod::Stored;
        let (c, cut) = convert_by(&formats_before_texts(), by, &Default::default(), max).unwrap();
        assert_eq!(cut, max < 3);
        let wb = Workbook::from_bytes(c.xlsx).unwrap();
        let text = |sheet: usize, col: u32| {
            let s = wb.sheet_at(sheet, Formulas::Cached).unwrap();
            s.cell(0, col)
                .map(|c| s.display_text(&c))
                .unwrap_or_default()
        };
        (text(0, 3), text(1, 0), c.report.truncated)
    };
    assert_eq!(read(5), ("one".into(), "two".into(), false));
    // The formats do not fit, the texts do.
    assert_eq!(read(2), ("one".into(), "two".into(), false));
    // A text does not fit, and that is said.
    assert_eq!(read(1), ("one".into(), String::new(), true));
}
