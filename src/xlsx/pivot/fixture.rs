//! A synthetic workbook with one pivot table laid out as Excel saves it (tests, QA, eval):
//! `Data!A1:D6` (Region, Product, Quarter, Amount) and on `Pivot` a compact pivot at
//! A3:G11 with Region › Product on rows, Quarter › Values on columns, and Sum and Count
//! of Amount. `monthly_book` groups dates by year and month and `ranked_book` sorts by
//! value (X2P-P1G).

use rust_xlsxwriter::{Format, Workbook as Writer};

use super::super::cells::iso_date_serial;
use super::super::{Workbook, WORKBOOK};

const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const ROWS: [(&str, &str, &str, f64); 5] = [
    ("N", "A", "Q1", 10.0),
    ("N", "B", "Q2", 20.0),
    ("S", "A", "Q1", 30.0),
    ("S", "A", "Q2", 40.0),
    ("N", "A", "Q2", 5.0),
];

fn pivot_xml() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pivotTableDefinition xmlns="{NS}" name="PivotTable1" cacheId="1" applyNumberFormats="0" applyBorderFormats="0" applyFontFormats="0" applyPatternFormats="0" applyAlignmentFormats="0" applyWidthHeightFormats="1" dataCaption="Values" updatedVersion="8" minRefreshableVersion="3" useAutoFormatting="1" itemPrintTitles="1" createdVersion="8" indent="0" outline="1" outlineData="1" multipleFieldFilters="0"><location ref="A3:G11" firstHeaderRow="1" firstDataRow="3" firstDataCol="1"/><pivotFields count="4"><pivotField axis="axisRow" showAll="0"><items count="3"><item x="0"/><item x="1"/><item t="default"/></items></pivotField><pivotField axis="axisRow" showAll="0"><items count="3"><item x="0"/><item x="1"/><item t="default"/></items></pivotField><pivotField axis="axisCol" showAll="0"><items count="3"><item x="0"/><item x="1"/><item t="default"/></items></pivotField><pivotField dataField="1" showAll="0"/></pivotFields><rowFields count="2"><field x="0"/><field x="1"/></rowFields><rowItems count="6"><i><x/></i><i r="1"><x/></i><i r="1"><x v="1"/></i><i><x v="1"/></i><i r="1"><x/></i><i t="grand"><x/></i></rowItems><colFields count="2"><field x="2"/><field x="-2"/></colFields><colItems count="6"><i><x/><x/></i><i r="1" i="1"><x v="1"/></i><i><x v="1"/><x/></i><i r="1" i="1"><x v="1"/></i><i t="grand"><x/></i><i t="grand" i="1"><x v="1"/></i></colItems><dataFields count="2"><dataField name="Sum of Amount" fld="3" baseField="0" baseItem="0"/><dataField name="Count of Amount" fld="3" subtotal="count" baseField="0" baseItem="0"/></dataFields><pivotTableStyleInfo name="PivotStyleLight16" showRowHeaders="1" showColHeaders="1" showRowStripes="0" showColStripes="0" showLastColumn="1"/></pivotTableDefinition>"#
    )
}

fn cache_xml() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pivotCacheDefinition xmlns="{NS}" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rId1" refreshedBy="AMBA" refreshedDate="46000" createdVersion="8" refreshedVersion="8" minRefreshableVersion="3" recordCount="5"><cacheSource type="worksheet"><worksheetSource ref="A1:D6" sheet="Data"/></cacheSource><cacheFields count="4"><cacheField name="Region" numFmtId="0"><sharedItems count="2"><s v="N"/><s v="S"/></sharedItems></cacheField><cacheField name="Product" numFmtId="0"><sharedItems count="2"><s v="A"/><s v="B"/></sharedItems></cacheField><cacheField name="Quarter" numFmtId="0"><sharedItems count="2"><s v="Q1"/><s v="Q2"/></sharedItems></cacheField><cacheField name="Amount" numFmtId="0"><sharedItems containsSemiMixedTypes="0" containsString="0" containsNumber="1" containsInteger="1" minValue="5" maxValue="40"/></cacheField></cacheFields></pivotCacheDefinition>"#
    )
}

fn records_xml() -> String {
    let ix = |v: &str, a: &str| if v == a { 0 } else { 1 };
    let recs: String = ROWS
        .iter()
        .map(|(r, p, q, n)| {
            format!(
                r#"<r><x v="{}"/><x v="{}"/><x v="{}"/><n v="{n}"/></r>"#,
                ix(r, "N"),
                ix(p, "A"),
                ix(q, "Q1")
            )
        })
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pivotCacheRecords xmlns="{NS}" count="5">{recs}</pivotCacheRecords>"#
    )
}

/// The pivot's cells as Excel shows them: (row, col, text or number).
fn pivot_cells() -> Vec<(u32, u16, Result<f64, &'static str>)> {
    let mut v: Vec<(u32, u16, Result<f64, &'static str>)> = vec![
        (2, 1, Err("Column Labels")),
        (3, 1, Err("Q1")),
        (3, 3, Err("Q2")),
        (3, 5, Err("Total Sum of Amount")),
        (3, 6, Err("Total Count of Amount")),
        (4, 0, Err("Row Labels")),
        (4, 1, Err("Sum of Amount")),
        (4, 2, Err("Count of Amount")),
        (4, 3, Err("Sum of Amount")),
        (4, 4, Err("Count of Amount")),
    ];
    let body: [(&str, [Option<f64>; 6]); 6] = [
        (
            "N",
            [
                Some(10.0),
                Some(1.0),
                Some(25.0),
                Some(2.0),
                Some(35.0),
                Some(3.0),
            ],
        ),
        (
            "A",
            [
                Some(10.0),
                Some(1.0),
                Some(5.0),
                Some(1.0),
                Some(15.0),
                Some(2.0),
            ],
        ),
        (
            "B",
            [None, None, Some(20.0), Some(1.0), Some(20.0), Some(1.0)],
        ),
        (
            "S",
            [
                Some(30.0),
                Some(1.0),
                Some(40.0),
                Some(1.0),
                Some(70.0),
                Some(2.0),
            ],
        ),
        (
            "A",
            [
                Some(30.0),
                Some(1.0),
                Some(40.0),
                Some(1.0),
                Some(70.0),
                Some(2.0),
            ],
        ),
        (
            "Grand Total",
            [
                Some(40.0),
                Some(2.0),
                Some(65.0),
                Some(3.0),
                Some(105.0),
                Some(5.0),
            ],
        ),
    ];
    for (i, (label, vals)) in body.iter().enumerate() {
        let r = 5 + i as u32;
        v.push((r, 0, Err(label)));
        for (c, x) in vals.iter().enumerate() {
            if let Some(x) = x {
                v.push((r, 1 + c as u16, Ok(*x)));
            }
        }
    }
    v
}

/// The workbook described in the module docs; `calc_field` adds a calculated field to the
/// cache (a pivot refresh refuses).
pub fn sales_book(calc_field: bool) -> Vec<u8> {
    let data: Vec<Vec<Src>> = ROWS
        .iter()
        .map(|(r, p, q, n)| vec![Src::T(r), Src::T(p), Src::T(q), Src::N(*n)])
        .collect();
    let (mut table, mut cache) = (pivot_xml(), cache_xml());
    if calc_field {
        table = table
            .replace(r#"<pivotFields count="4">"#, r#"<pivotFields count="5">"#)
            .replace(
                r#"<pivotField dataField="1" showAll="0"/></pivotFields>"#,
                r#"<pivotField dataField="1" showAll="0"/><pivotField dragToRow="0" dragToCol="0" dragToPage="0" showAll="0" defaultSubtotal="0"/></pivotFields>"#,
            );
        cache = cache
            .replace(r#"<cacheFields count="4">"#, r#"<cacheFields count="5">"#)
            .replace(
                "</cacheField></cacheFields>",
                r#"</cacheField><cacheField name="Double" numFmtId="0" formula="Amount*2" databaseField="0"/></cacheFields>"#,
            );
    }
    book(
        &["Region", "Product", "Quarter", "Amount"],
        &data,
        &pivot_cells(),
        &cache,
        &records_xml(),
        &table,
    )
}

/// One source cell of a synthetic book: text, number, or a date (`2024-01-15`).
enum Src {
    T(&'static str),
    N(f64),
    D(&'static str),
}

fn serial(date: &str) -> f64 {
    iso_date_serial(&format!("{date}T00:00:00")).unwrap()
}

const MONTHLY: [(&str, f64); 6] = [
    ("2024-01-15", 10.0),
    ("2024-01-20", 5.0),
    ("2024-02-03", 20.0),
    ("2024-11-30", 7.0),
    ("2025-01-10", 30.0),
    ("2025-03-05", 8.0),
];

/// Sales by month: `Data!A1:B7` (Date, Amount) and on `Pivot` a compact pivot at A3:B11
/// with the dates grouped by Years › Months on rows (Excel's automatic grouping: a `Years`
/// field outside the records) and Sum of Amount. 2024 › Jan = 15 (B5), grand total 80 (B11).
pub fn monthly_book() -> Vec<u8> {
    let data: Vec<Vec<Src>> = MONTHLY
        .iter()
        .map(|(d, n)| vec![Src::D(d), Src::N(*n)])
        .collect();
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let group = |by: &str, labels: &[&str]| {
        let items: String = std::iter::once("&lt;1/15/2024")
            .chain(labels.iter().copied())
            .chain(std::iter::once("&gt;3/5/2025"))
            .map(|l| format!(r#"<s v="{l}"/>"#))
            .collect();
        format!(
            r#"<rangePr groupBy="{by}" startDate="2024-01-15T00:00:00" endDate="2025-03-05T00:00:00"/><groupItems count="{}">{items}</groupItems>"#,
            labels.len() + 2
        )
    };
    let dates: String = MONTHLY
        .iter()
        .map(|(d, _)| format!(r#"<d v="{d}T00:00:00"/>"#))
        .collect();
    let cache = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pivotCacheDefinition xmlns="{NS}" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rId1" refreshedBy="AMBA" refreshedDate="46000" createdVersion="8" refreshedVersion="8" minRefreshableVersion="3" recordCount="6"><cacheSource type="worksheet"><worksheetSource ref="A1:B7" sheet="Data"/></cacheSource><cacheFields count="3"><cacheField name="Date" numFmtId="14"><sharedItems containsSemiMixedTypes="0" containsNonDate="0" containsDate="1" containsString="0" minDate="2024-01-15T00:00:00" maxDate="2025-03-05T00:00:00" count="6">{dates}</sharedItems><fieldGroup par="2" base="0">{}</fieldGroup></cacheField><cacheField name="Amount" numFmtId="0"><sharedItems containsSemiMixedTypes="0" containsString="0" containsNumber="1" containsInteger="1" minValue="5" maxValue="30"/></cacheField><cacheField name="Years" numFmtId="0" databaseField="0"><fieldGroup base="0">{}</fieldGroup></cacheField></cacheFields></pivotCacheDefinition>"#,
        group("months", &months),
        group("years", &["2024", "2025"]),
    );
    let recs: String = MONTHLY
        .iter()
        .enumerate()
        .map(|(i, (_, n))| format!(r#"<r><x v="{i}"/><n v="{n}"/></r>"#))
        .collect();
    let records = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pivotCacheRecords xmlns="{NS}" count="6">{recs}</pivotCacheRecords>"#
    );
    let month_items: String = (0..14).map(|x| format!(r#"<item x="{x}"/>"#)).collect();
    let table = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pivotTableDefinition xmlns="{NS}" name="PivotTable1" cacheId="1" applyNumberFormats="0" applyBorderFormats="0" applyFontFormats="0" applyPatternFormats="0" applyAlignmentFormats="0" applyWidthHeightFormats="1" dataCaption="Values" updatedVersion="8" minRefreshableVersion="3" useAutoFormatting="1" itemPrintTitles="1" createdVersion="8" indent="0" outline="1" outlineData="1" multipleFieldFilters="0"><location ref="A3:B11" firstHeaderRow="1" firstDataRow="1" firstDataCol="1"/><pivotFields count="3"><pivotField axis="axisRow" numFmtId="14" showAll="0"><items count="15">{month_items}<item t="default"/></items></pivotField><pivotField dataField="1" showAll="0"/><pivotField axis="axisRow" showAll="0" defaultSubtotal="0"><items count="4"><item x="0"/><item x="1"/><item x="2"/><item x="3"/></items></pivotField></pivotFields><rowFields count="2"><field x="2"/><field x="0"/></rowFields><rowItems count="8"><i><x v="1"/></i><i r="1"><x v="1"/></i><i r="1"><x v="2"/></i><i r="1"><x v="11"/></i><i><x v="2"/></i><i r="1"><x v="1"/></i><i r="1"><x v="3"/></i><i t="grand"><x/></i></rowItems><colItems count="1"><i/></colItems><dataFields count="1"><dataField name="Sum of Amount" fld="1" baseField="0" baseItem="0"/></dataFields><pivotTableStyleInfo name="PivotStyleLight16" showRowHeaders="1" showColHeaders="1" showRowStripes="0" showColStripes="0" showLastColumn="1"/></pivotTableDefinition>"#
    );
    let cells: Vec<(u32, u16, Result<f64, &str>)> = vec![
        (2, 0, Err("Row Labels")),
        (2, 1, Err("Sum of Amount")),
        (3, 0, Err("2024")),
        (4, 0, Err("Jan")),
        (4, 1, Ok(15.0)),
        (5, 0, Err("Feb")),
        (5, 1, Ok(20.0)),
        (6, 0, Err("Nov")),
        (6, 1, Ok(7.0)),
        (7, 0, Err("2025")),
        (8, 0, Err("Jan")),
        (8, 1, Ok(30.0)),
        (9, 0, Err("Mar")),
        (9, 1, Ok(8.0)),
        (10, 0, Err("Grand Total")),
        (10, 1, Ok(80.0)),
    ];
    book(&["Date", "Amount"], &data, &cells, &cache, &records, &table)
}

/// Products ranked by sales: `Data!A1:B5` (Product, Amount: A 10, B 30, C 20, A 5) and on
/// `Pivot` a compact pivot at A3:B7 with Product on rows sorted by Sum of Amount, largest
/// first: B 30, C 20, A 15, grand total 65.
pub fn ranked_book() -> Vec<u8> {
    let rows = [("A", 10.0), ("B", 30.0), ("C", 20.0), ("A", 5.0)];
    let data: Vec<Vec<Src>> = rows
        .iter()
        .map(|(p, n)| vec![Src::T(p), Src::N(*n)])
        .collect();
    let cache = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pivotCacheDefinition xmlns="{NS}" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rId1" refreshedBy="AMBA" refreshedDate="46000" createdVersion="8" refreshedVersion="8" minRefreshableVersion="3" recordCount="4"><cacheSource type="worksheet"><worksheetSource ref="A1:B5" sheet="Data"/></cacheSource><cacheFields count="2"><cacheField name="Product" numFmtId="0"><sharedItems count="3"><s v="A"/><s v="B"/><s v="C"/></sharedItems></cacheField><cacheField name="Amount" numFmtId="0"><sharedItems containsSemiMixedTypes="0" containsString="0" containsNumber="1" containsInteger="1" minValue="5" maxValue="30"/></cacheField></cacheFields></pivotCacheDefinition>"#
    );
    let records = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pivotCacheRecords xmlns="{NS}" count="4"><r><x/><n v="10"/></r><r><x v="1"/><n v="30"/></r><r><x v="2"/><n v="20"/></r><r><x/><n v="5"/></r></pivotCacheRecords>"#
    );
    let table = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pivotTableDefinition xmlns="{NS}" name="PivotTable1" cacheId="1" applyNumberFormats="0" applyBorderFormats="0" applyFontFormats="0" applyPatternFormats="0" applyAlignmentFormats="0" applyWidthHeightFormats="1" dataCaption="Values" updatedVersion="8" minRefreshableVersion="3" useAutoFormatting="1" itemPrintTitles="1" createdVersion="8" indent="0" outline="1" outlineData="1" multipleFieldFilters="0"><location ref="A3:B7" firstHeaderRow="1" firstDataRow="1" firstDataCol="1"/><pivotFields count="2"><pivotField axis="axisRow" showAll="0" sortType="descending"><items count="4"><item x="0"/><item x="1"/><item x="2"/><item t="default"/></items><autoSortScope><pivotArea dataOnly="0" outline="0" fieldPosition="0"><references count="1"><reference field="4294967294" count="1" selected="0"><x v="0"/></reference></references></pivotArea></autoSortScope></pivotField><pivotField dataField="1" showAll="0"/></pivotFields><rowFields count="1"><field x="0"/></rowFields><rowItems count="4"><i><x v="1"/></i><i><x v="2"/></i><i><x/></i><i t="grand"><x/></i></rowItems><colItems count="1"><i/></colItems><dataFields count="1"><dataField name="Sum of Amount" fld="1" baseField="0" baseItem="0"/></dataFields><pivotTableStyleInfo name="PivotStyleLight16" showRowHeaders="1" showColHeaders="1" showRowStripes="0" showColStripes="0" showLastColumn="1"/></pivotTableDefinition>"#
    );
    let cells: Vec<(u32, u16, Result<f64, &str>)> = vec![
        (2, 0, Err("Row Labels")),
        (2, 1, Err("Sum of Amount")),
        (3, 0, Err("B")),
        (3, 1, Ok(30.0)),
        (4, 0, Err("C")),
        (4, 1, Ok(20.0)),
        (5, 0, Err("A")),
        (5, 1, Ok(15.0)),
        (6, 0, Err("Grand Total")),
        (6, 1, Ok(65.0)),
    ];
    book(
        &["Product", "Amount"],
        &data,
        &cells,
        &cache,
        &records,
        &table,
    )
}

/// Amounts in bands of 10: `Data!A1:B6` (Product, Amount: 3, 12, 17, 25, 8) and on `Pivot`
/// a compact pivot at A3:B7 with Amount grouped from 3 to 25 by 10 on rows and Count of
/// Product: 3-12 = 3, 13-22 = 1, 23-32 = 1.
pub fn banded_book() -> Vec<u8> {
    let rows = [
        ("A", 3.0),
        ("B", 12.0),
        ("C", 17.0),
        ("A", 25.0),
        ("B", 8.0),
    ];
    let data: Vec<Vec<Src>> = rows
        .iter()
        .map(|(p, n)| vec![Src::T(p), Src::N(*n)])
        .collect();
    let cache = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pivotCacheDefinition xmlns="{NS}" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rId1" refreshedBy="AMBA" refreshedDate="46000" createdVersion="8" refreshedVersion="8" minRefreshableVersion="3" recordCount="5"><cacheSource type="worksheet"><worksheetSource ref="A1:B6" sheet="Data"/></cacheSource><cacheFields count="2"><cacheField name="Product" numFmtId="0"><sharedItems count="3"><s v="A"/><s v="B"/><s v="C"/></sharedItems></cacheField><cacheField name="Amount" numFmtId="0"><sharedItems containsSemiMixedTypes="0" containsString="0" containsNumber="1" containsInteger="1" minValue="3" maxValue="25" count="5"><n v="3"/><n v="12"/><n v="17"/><n v="25"/><n v="8"/></sharedItems><fieldGroup base="1"><rangePr startNum="3" endNum="25" groupInterval="10"/><groupItems count="5"><s v="&lt;3"/><s v="3-12"/><s v="13-22"/><s v="23-32"/><s v="&gt;33"/></groupItems></fieldGroup></cacheField></cacheFields></pivotCacheDefinition>"#
    );
    let records = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pivotCacheRecords xmlns="{NS}" count="5"><r><x/><x/></r><r><x v="1"/><x v="1"/></r><r><x v="2"/><x v="2"/></r><r><x/><x v="3"/></r><r><x v="1"/><x v="4"/></r></pivotCacheRecords>"#
    );
    let table = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pivotTableDefinition xmlns="{NS}" name="PivotTable1" cacheId="1" applyNumberFormats="0" applyBorderFormats="0" applyFontFormats="0" applyPatternFormats="0" applyAlignmentFormats="0" applyWidthHeightFormats="1" dataCaption="Values" updatedVersion="8" minRefreshableVersion="3" useAutoFormatting="1" itemPrintTitles="1" createdVersion="8" indent="0" outline="1" outlineData="1" multipleFieldFilters="0"><location ref="A3:B7" firstHeaderRow="1" firstDataRow="1" firstDataCol="1"/><pivotFields count="2"><pivotField dataField="1" showAll="0"/><pivotField axis="axisRow" showAll="0"><items count="6"><item x="0"/><item x="1"/><item x="2"/><item x="3"/><item x="4"/><item t="default"/></items></pivotField></pivotFields><rowFields count="1"><field x="1"/></rowFields><rowItems count="4"><i><x v="1"/></i><i><x v="2"/></i><i><x v="3"/></i><i t="grand"><x/></i></rowItems><colItems count="1"><i/></colItems><dataFields count="1"><dataField name="Count of Product" fld="0" subtotal="count" baseField="0" baseItem="0"/></dataFields><pivotTableStyleInfo name="PivotStyleLight16" showRowHeaders="1" showColHeaders="1" showRowStripes="0" showColStripes="0" showLastColumn="1"/></pivotTableDefinition>"#
    );
    let cells: Vec<(u32, u16, Result<f64, &str>)> = vec![
        (2, 0, Err("Row Labels")),
        (2, 1, Err("Count of Product")),
        (3, 0, Err("3-12")),
        (3, 1, Ok(3.0)),
        (4, 0, Err("13-22")),
        (4, 1, Ok(1.0)),
        (5, 0, Err("23-32")),
        (5, 1, Ok(1.0)),
        (6, 0, Err("Grand Total")),
        (6, 1, Ok(5.0)),
    ];
    book(
        &["Product", "Amount"],
        &data,
        &cells,
        &cache,
        &records,
        &table,
    )
}

/// A workbook with the source on `Data`, the pivot's cells on `Pivot` and the pivot parts.
fn book(
    header: &[&str],
    data: &[Vec<Src>],
    cells: &[(u32, u16, Result<f64, &str>)],
    cache_xml: &str,
    records_xml: &str,
    pivot_xml: &str,
) -> Vec<u8> {
    let mut w = Writer::new();
    let date = Format::new().set_num_format_index(14);
    let d = w.add_worksheet().set_name("Data").unwrap();
    for (c, h) in header.iter().enumerate() {
        d.write_string(0, c as u16, *h).unwrap();
    }
    for (i, row) in data.iter().enumerate() {
        for (c, v) in row.iter().enumerate() {
            let (r, c) = (i as u32 + 1, c as u16);
            match v {
                Src::T(t) => d.write_string(r, c, *t).unwrap(),
                Src::N(n) => d.write_number(r, c, *n).unwrap(),
                Src::D(s) => d.write_number_with_format(r, c, serial(s), &date).unwrap(),
            };
        }
    }
    let p = w.add_worksheet().set_name("Pivot").unwrap();
    for (r, c, v) in cells {
        match v {
            Ok(n) => p.write_number(*r, *c, *n).unwrap(),
            Err(t) => p.write_string(*r, *c, *t).unwrap(),
        };
    }
    let bytes = w.save_to_buffer().unwrap();
    let mut wb = Workbook::open(bytes).unwrap();
    let cache = "xl/pivotCache/pivotCacheDefinition1.xml";
    let table = "xl/pivotTables/pivotTable1.xml";
    let ct = "application/vnd.openxmlformats-officedocument.spreadsheetml.";
    wb.put_raw(cache, cache_xml.as_bytes().to_vec());
    wb.put_raw(
        "xl/pivotCache/pivotCacheRecords1.xml",
        records_xml.as_bytes().to_vec(),
    );
    wb.put_raw(table, pivot_xml.as_bytes().to_vec());
    wb.add_rel(cache, "pivotCacheRecords", "pivotCacheRecords1.xml")
        .unwrap();
    wb.add_rel(
        table,
        "pivotCacheDefinition",
        "../pivotCache/pivotCacheDefinition1.xml",
    )
    .unwrap();
    let sheet = wb.sheet_part("Pivot").unwrap();
    wb.add_rel(&sheet, "pivotTable", "../pivotTables/pivotTable1.xml")
        .unwrap();
    let rid = wb
        .add_rel(
            WORKBOOK,
            "pivotCacheDefinition",
            "pivotCache/pivotCacheDefinition1.xml",
        )
        .unwrap();
    wb.add_content_type(cache, &format!("{ct}pivotCacheDefinition+xml"))
        .unwrap();
    wb.add_content_type(
        "xl/pivotCache/pivotCacheRecords1.xml",
        &format!("{ct}pivotCacheRecords+xml"),
    )
    .unwrap();
    wb.add_content_type(table, &format!("{ct}pivotTable+xml"))
        .unwrap();
    let r = wb.r_prefix(WORKBOOK).unwrap();
    let root = &mut wb.doc(WORKBOOK).unwrap().root;
    let pc = crate::verifier::xml::El::new("pivotCaches").with_child(
        crate::verifier::xml::El::new("pivotCache")
            .with_attr("cacheId", "1")
            .with_attr(&format!("{r}:id"), &rid),
    );
    super::super::insert_ordered(
        root,
        pc,
        &[
            "smartTagPr",
            "smartTagTypes",
            "webPublishing",
            "fileRecoveryPr",
            "webPublishObjects",
            "extLst",
        ],
    );
    wb.touch(WORKBOOK);
    wb.save().unwrap()
}

/// Source rows of [`source_book`]: Region, Product, Date, Amount.
pub const SOURCE: [(&str, &str, &str, f64); 8] = [
    ("North", "Tea", "2024-01-15", 10.0),
    ("South", "Tea", "2024-01-20", 20.0),
    ("North", "Coffee", "2024-02-03", 30.0),
    ("East", "Coffee", "2024-02-28", 40.0),
    ("South", "Juice", "2024-03-05", 50.0),
    ("North", "Tea", "2024-03-09", 60.0),
    ("East", "Tea", "2024-11-30", 70.0),
    ("South", "Coffee", "2024-12-01", 80.0),
];

/// A workbook without pivots: `Data!A1:D9` holds [`SOURCE`] under the header Region,
/// Product, Date (date-formatted) and Amount; `Data!F1` holds a note.
pub fn source_book() -> Vec<u8> {
    let mut w = Writer::new();
    let date = Format::new().set_num_format_index(14);
    let d = w.add_worksheet().set_name("Data").unwrap();
    for (c, h) in ["Region", "Product", "Date", "Amount"].iter().enumerate() {
        d.write_string(0, c as u16, *h).unwrap();
    }
    for (i, (r, p, day, n)) in SOURCE.iter().enumerate() {
        let row = i as u32 + 1;
        d.write_string(row, 0, *r).unwrap();
        d.write_string(row, 1, *p).unwrap();
        d.write_number_with_format(row, 2, serial(day), &date)
            .unwrap();
        d.write_number(row, 3, *n).unwrap();
    }
    d.write_string(0, 5, "note").unwrap();
    w.save_to_buffer().unwrap()
}
