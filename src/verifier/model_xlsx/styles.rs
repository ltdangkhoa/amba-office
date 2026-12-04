use std::collections::BTreeMap;

use crate::verifier::xml::{self, El};

fn builtin_numfmt(id: u32) -> &'static str {
    match id {
        0 => "General",
        1 => "0",
        2 => "0.00",
        3 => "#,##0",
        4 => "#,##0.00",
        9 => "0%",
        10 => "0.00%",
        11 => "0.00E+00",
        12 => "# ?/?",
        13 => "# ??/??",
        14 => "mm-dd-yy",
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 => "h:mm",
        21 => "h:mm:ss",
        22 => "m/d/yy h:mm",
        37 => "#,##0 ;(#,##0)",
        38 => "#,##0 ;[Red](#,##0)",
        39 => "#,##0.00;(#,##0.00)",
        40 => "#,##0.00;[Red](#,##0.00)",
        49 => "@",
        _ => "?",
    }
}

/// Normalise a style sub-element: boolean `val="1"` dropped, empty children dropped,
/// children sorted (order is schema-fixed but some writers differ).
pub fn norm_style_el(e: &El) -> String {
    let mut attrs: Vec<(String, String)> = e
        .attrs
        .iter()
        .filter(|(k, _)| !k.starts_with("xmlns"))
        .cloned()
        .collect();
    match e.local() {
        "b" | "i" | "strike" | "outline" | "shadow" | "condense" | "extend" => {
            attrs.retain(|(k, v)| !(k == "val" && (v == "1" || v == "true")))
        }
        "u" => attrs.retain(|(k, v)| !(k == "val" && v == "single")),
        "patternFill" if !attrs.iter().any(|(k, _)| k == "patternType") => {
            attrs.push(("patternType".into(), "none".into()));
        }
        _ => {}
    }
    attrs.sort();
    let mut kids: Vec<String> = e
        .els()
        .filter(|c| {
            // <color auto="1"/> is the automatic (default) colour: same as no colour.
            if c.local() == "color" && c.attrs.len() == 1 && c.get("auto") == Some("1") {
                return false;
            }
            // A border side with no style is the same as an absent side.
            !(c.attrs.is_empty()
                && c.els().next().is_none()
                && matches!(
                    c.local(),
                    "left"
                        | "right"
                        | "top"
                        | "bottom"
                        | "diagonal"
                        | "start"
                        | "end"
                        | "vertical"
                        | "horizontal"
                ))
        })
        .map(norm_style_el)
        .collect();
    kids.sort();
    format!("{}{:?}[{}]", e.local(), attrs, kids.join(","))
}

pub struct Styles {
    pub xf_keys: Vec<String>,
    pub dxf_keys: Vec<String>,
}

pub fn parse_styles(bytes: Option<&Vec<u8>>) -> Styles {
    let Some(bytes) = bytes else {
        return Styles {
            xf_keys: vec!["default".into()],
            dxf_keys: vec![],
        };
    };
    let doc = xml::parse(bytes).expect("styles.xml");
    let r = &doc.root;
    let mut numfmts: BTreeMap<u32, String> = BTreeMap::new();
    if let Some(n) = r.child("numFmts") {
        for f in n.els() {
            numfmts.insert(
                f.get("numFmtId").unwrap_or("0").parse().unwrap_or(0),
                f.get("formatCode").unwrap_or("").to_string(),
            );
        }
    }
    let list = |l: &str| -> Vec<String> {
        r.child(l)
            .map(|x| x.els().map(norm_style_el).collect())
            .unwrap_or_default()
    };
    let fonts = list("fonts");
    let fills = list("fills");
    let borders = list("borders");
    let mut xf_keys = Vec::new();
    if let Some(xfs) = r.child("cellXfs") {
        for xf in xfs.els() {
            let id = |k: &str| xf.get(k).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
            let nf = id("numFmtId") as u32;
            let code = numfmts
                .get(&nf)
                .cloned()
                .unwrap_or_else(|| builtin_numfmt(nf).to_string());
            let align = xf.child("alignment").map(norm_style_el).unwrap_or_default();
            let prot = xf
                .child("protection")
                .map(norm_style_el)
                .unwrap_or_default();
            let qp = xf.get("quotePrefix").unwrap_or("0");
            xf_keys.push(format!(
                "fmt={code}§font={}§fill={}§border={}§align={align}§prot={prot}§qp={qp}",
                fonts.get(id("fontId")).cloned().unwrap_or_default(),
                fills.get(id("fillId")).cloned().unwrap_or_default(),
                borders.get(id("borderId")).cloned().unwrap_or_default(),
            ));
        }
    }
    let dxf_keys = list("dxfs");
    Styles { xf_keys, dxf_keys }
}
