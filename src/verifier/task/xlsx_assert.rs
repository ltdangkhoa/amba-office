use std::collections::BTreeMap;

use calamine::{Reader, Xlsx};
use serde_json::Value;

use super::xlsx::parse_ref;
use super::TaskResult;
use crate::verifier::model_xlsx;

/// Assertions that do not alter the expected model: final sheet order, object counts,
/// pivot cache count.
pub(super) fn generic_assertions(ex: &Value, a: &model_xlsx::Workbook, r: &mut TaskResult) {
    if let Some(names) = ex["sheet_names"].as_array() {
        let want: Vec<&str> = names.iter().filter_map(|v| v.as_str()).collect();
        let got: Vec<&str> = a.sheets.iter().map(|s| s.name.as_str()).collect();
        if want != got {
            r.expectation_failures
                .push(format!("sheet names: expected {want:?} got {got:?}"));
        }
    }
    if let Some(objs) = ex["objects"].as_object() {
        for (sheet, counts) in objs {
            let Some(s) = a.sheet(sheet) else {
                r.expectation_failures
                    .push(format!("objects: sheet {sheet} missing"));
                continue;
            };
            for (kind, n) in counts.as_object().into_iter().flatten() {
                let want = n.as_u64().unwrap_or(0) as usize;
                let got = match kind.as_str() {
                    "charts" => s.charts.len(),
                    "pictures" => s.anchors.iter().filter(|x| x.kind == "picture").count(),
                    "shapes" => s.anchors.iter().filter(|x| x.kind == "shape").count(),
                    "tables" => s.tables.len(),
                    "comments" => s.comments.len(),
                    "pivots" => s.pivots.len(),
                    "conditional_formats" => s
                        .cond_formats
                        .iter()
                        .filter(|c| !c.starts_with("ext:"))
                        .count(),
                    "data_validations" => s.validations.len(),
                    "merges" => s.merges.len(),
                    other => {
                        r.notes.push(format!("objects: unknown kind {other}"));
                        continue;
                    }
                };
                if got != want {
                    r.expectation_failures
                        .push(format!("{sheet}: expected {want} {kind}, got {got}"));
                }
            }
        }
    }
    if let Some(n) = ex["pivot_caches"].as_u64() {
        if a.pivot_caches.len() as u64 != n || a.pivot_caches.iter().any(|c| c.contains("missing"))
        {
            r.expectation_failures.push(format!(
                "pivot caches: expected {n} intact, got {:?}",
                a.pivot_caches
            ));
        }
    }
    if let Some(tables) = ex["tables"].as_object() {
        for (sheet, list) in tables {
            for want in list
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str())
            {
                if !a
                    .sheet(sheet)
                    .map(|s| s.tables.iter().any(|t| t.starts_with(want)))
                    .unwrap_or(false)
                {
                    r.expectation_failures.push(format!(
                        "{sheet}: no table matching '{want}' (got {:?})",
                        a.sheet(sheet).map(|s| &s.tables)
                    ));
                }
            }
        }
    }
}

/// `values`: cached results as an independent reader (calamine) sees them, so a formula the
/// engine wrote also shows the right number before Excel recalculates.
/// `[{sheet, ref, approx, tol?}]` for numbers (default tolerance 1e-6 relative, 1e-9 absolute)
/// or `[{sheet, ref, text}]` for strings.
pub(super) fn cached_value_assertions<RS: std::io::Read + std::io::Seek>(
    ex: &Value,
    cal: &mut Xlsx<RS>,
    r: &mut TaskResult,
) {
    let Some(list) = ex["values"].as_array() else {
        return;
    };
    let mut ranges: BTreeMap<String, Option<calamine::Range<calamine::Data>>> = BTreeMap::new();
    for v in list {
        let sheet = v["sheet"].as_str().unwrap_or_default();
        let at = v["ref"].as_str().unwrap_or_default();
        let range = ranges
            .entry(sheet.to_string())
            .or_insert_with(|| cal.worksheet_range(sheet).ok());
        let Some(range) = range else {
            r.expectation_failures
                .push(format!("values: sheet {sheet} not readable"));
            continue;
        };
        let (row, col) = parse_ref(at);
        let got = range
            .get_value((row, col))
            .cloned()
            .unwrap_or(calamine::Data::Empty);
        let ok = match (
            v.get("approx").and_then(|x| x.as_f64()),
            v.get("text").and_then(|x| x.as_str()),
        ) {
            (Some(want), _) => {
                let tol = v["tol"]
                    .as_f64()
                    .unwrap_or_else(|| (want.abs() * 1e-6).max(1e-9));
                match got {
                    calamine::Data::Float(f) => (f - want).abs() <= tol,
                    calamine::Data::Int(i) => (i as f64 - want).abs() <= tol,
                    _ => false,
                }
            }
            (None, Some(want)) => matches!(&got, calamine::Data::String(s) if s == want),
            _ => true,
        };
        if !ok {
            r.expectation_failures.push(format!(
                "{sheet}!{at}: cached value expected {} got {got:?}",
                v.get("approx").or(v.get("text")).unwrap_or(&Value::Null)
            ));
        }
    }
}

/// A `cf_added` prefix with its numeric operands in canonical form (`f=["22.00"]` →
/// `f=["22"]`), matching [`model_xlsx::norm_operand`] on the model side.
/// `style_from_match: "font_fill"`: the same font and fill, and the same number format or a
/// numeric one (a code with `0` or `#`) where the source has a numeric one or none.
pub(super) fn same_font_fill(want: &str, got: &str) -> bool {
    let part = |s: &str, k: &str| {
        s.split('§')
            .find(|p| p.starts_with(k))
            .unwrap_or("")
            .to_string()
    };
    let numeric = |f: &str| f.contains(['0', '#']);
    let (wf, gf) = (part(want, "fmt="), part(got, "fmt="));
    let fmt_ok = wf == gf || (numeric(&gf) && (numeric(&wf) || wf == "fmt=General"));
    part(want, "font=") == part(got, "font=") && part(want, "fill=") == part(got, "fill=") && fmt_ok
}

pub(super) fn norm_cf_prefix(want: &str) -> String {
    let Some(i) = want.find(" f=[") else {
        return want.to_string();
    };
    let start = i + 4;
    let Some(len) = want[start..].find(']') else {
        return want.to_string();
    };
    let inner = &want[start..start + len];
    let Ok(items) = serde_json::from_str::<Vec<String>>(&format!("[{inner}]")) else {
        return want.to_string();
    };
    let items: Vec<String> = items.iter().map(|x| model_xlsx::norm_operand(x)).collect();
    format!("{} f={:?}{}", &want[..i], items, &want[start + len + 1..])
}

#[cfg(test)]
mod norm_tests {
    use super::*;
    #[test]
    fn numeric_operands_and_widths_compare_by_value() {
        assert_eq!(
            norm_cf_prefix(r#"E2:E21 type=cellIs op=lessThan f=["-0.050"] dxf"#),
            r#"E2:E21 type=cellIs op=lessThan f=["-0.05"] dxf"#
        );
        assert_eq!(
            norm_cf_prefix(r#"A1 type=expression op= f=["$F2<-200000.00", "22.00"]"#),
            r#"A1 type=expression op= f=["$F2<-200000.00", "22"]"#
        );
        assert_eq!(norm_cf_prefix("A1 type=colorScale"), "A1 type=colorScale");
        assert_eq!(model_xlsx::norm_width("22"), "22.00");
        assert_eq!(model_xlsx::norm_width("9.5 hidden"), "9.50 hidden");
        assert_eq!(model_xlsx::norm_operand("1E3"), "1000");
        assert_eq!(model_xlsx::norm_operand("A1"), "A1");
    }
}
