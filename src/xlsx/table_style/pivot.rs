//! Pivot table areas for [`super::StyleArea`]: where a `pivotTableDefinition`'s header rows,
//! row headers, grand totals, subtotals and outer items sit on the sheet.

use crate::verifier::xml::parse;

use super::{range_of, truthy, StyleArea};

/// The styled area of a pivot table part (`xl/pivotTables/pivotTableN.xml`), or `None`
/// without a location or a `pivotTableStyleInfo` name.
pub fn parse_pivot_area(xml: &[u8]) -> Option<StyleArea> {
    let doc = parse(xml).ok()?;
    let p = &doc.root;
    let info = p.child("pivotTableStyleInfo")?;
    let style = info.get("name")?.to_string();
    let loc = p.child("location")?;
    let range = range_of(loc.get("ref")?)?;
    let num = |a: &str| loc.get(a).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
    let flag = |a: &str| info.get(a).is_some_and(truthy);
    let on = |a: &str| p.get(a).is_none_or(truthy);
    let [r0, c0, r1, c1] = range;
    let data0 = r0 + num("firstDataRow");
    let row_items: Vec<_> = p
        .child("rowItems")
        .map(|r| r.els().filter(|e| e.local() == "i").collect())
        .unwrap_or_default();
    let col_grand = p
        .child("colItems")
        .and_then(|c| c.els().filter(|e| e.local() == "i").last())
        .is_some_and(|i| i.get("t") == Some("grand"));
    let row_fields = p
        .child("rowFields")
        .map_or(0, |f| f.els().filter(|e| e.local() == "field").count());
    let mut area = StyleArea {
        style,
        range,
        header_rows: if flag("showColHeaders") {
            num("firstDataRow")
        } else {
            0
        },
        first_cols: num("firstDataCol").max(1),
        first_column: flag("showRowHeaders"),
        last_column: on("colGrandTotals") && col_grand && c1 > c0,
        row_stripes: flag("showRowStripes"),
        col_stripes: flag("showColStripes"),
        ..Default::default()
    };
    for (i, item) in row_items.iter().enumerate() {
        let row = data0 + i as u32;
        if row > r1 {
            break;
        }
        match item.get("t") {
            Some("grand") if on("rowGrandTotals") => area.total_rows = r1 + 1 - row,
            Some("default" | "sum" | "count" | "avg" | "max" | "min") => {
                area.subtotal_rows.push(row)
            }
            None if row_fields > 1 && item.get("r").is_none_or(|r| r == "0") => {
                area.subheading_rows.push(row)
            }
            _ => {}
        }
    }
    Some(area)
}
