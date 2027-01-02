//! Caches of a new chart's references (`c:numCache`, `c:strCache`) filled from the stored
//! cells, so every reader (Excel, LibreOffice, AMBA's renderer, viewers that never open the
//! sheets) shows the data without recalculating. Formulas are not evaluated: a formula cell
//! contributes its stored result, an empty cell no point.

use std::collections::HashMap;

use crate::verifier::xml::{El, Node};

use super::cells::find_cell;
use super::{fmt_num, parse_range, EResult, Workbook};

/// Most cells cached for one reference (a larger range keeps no cache).
const MAX_CACHE_CELLS: u64 = 100_000;

/// The stored values of a range, and the number format of its first number.
#[derive(Default)]
struct Cells {
    values: Vec<Stored>,
    format: Option<String>,
}

/// A stored cell value.
enum Stored {
    Number(f64),
    Text(String),
    Empty,
}

/// Splits `'My Sheet'!$A$1:$B$2` into the sheet name and the range.
fn split_ref(reference: &str) -> Option<(String, &str)> {
    let (sheet, range) = reference.rsplit_once('!')?;
    let s = sheet.trim();
    let name = match s.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        Some(q) => q.replace("''", "'"),
        None => s.to_string(),
    };
    Some((name, range))
}

impl Workbook {
    /// The stored values of a sheet-qualified range, row-major; `None` when it cannot be read.
    fn stored_cells(&mut self, reference: &str, sst: &[String]) -> Option<Cells> {
        let (sheet, range) = split_ref(reference)?;
        let (a, b) = parse_range(range).ok()?;
        if u64::from(b.row - a.row + 1) * u64::from(b.col - a.col + 1) > MAX_CACHE_CELLS {
            return None;
        }
        let part = self.sheet_part(&sheet).ok()?;
        let root = &self.doc(&part).ok()?.root;
        let mut out = Vec::new();
        let mut style: Option<u32> = None;
        for r in a.row..=b.row {
            for c in a.col..=b.col {
                let Some(cell) = find_cell(root, r, c) else {
                    out.push(Stored::Empty);
                    continue;
                };
                let v = cell.child("v").map(|v| v.text());
                out.push(match (cell.get("t"), v) {
                    (Some("inlineStr"), _) => Stored::Text(
                        cell.find_all("t")
                            .iter()
                            .map(|t| t.text())
                            .collect::<String>(),
                    ),
                    (_, None) => Stored::Empty,
                    (Some("s"), Some(v)) => v
                        .trim()
                        .parse::<usize>()
                        .ok()
                        .and_then(|i| sst.get(i).cloned())
                        .map_or(Stored::Empty, Stored::Text),
                    (Some("b"), Some(v)) => {
                        Stored::Text(if v.trim() == "1" { "TRUE" } else { "FALSE" }.into())
                    }
                    (Some("str" | "e"), Some(v)) => Stored::Text(v),
                    (_, Some(v)) => match v.trim().parse::<f64>() {
                        Ok(n) if n.is_finite() => {
                            style.get_or_insert_with(|| {
                                cell.get("s").and_then(|s| s.parse().ok()).unwrap_or(0)
                            });
                            Stored::Number(n)
                        }
                        _ => Stored::Text(v),
                    },
                });
            }
        }
        let format = style.filter(|s| *s > 0);
        let format = format.and_then(|s| self.num_format_of(s).ok());
        Some(Cells {
            values: out,
            // A built-in format without a code of its own.
            format: format.filter(|f| !f.starts_with("builtin")),
        })
    }

    /// Gives every `c:numRef` / `c:strRef` of a chart part without a cache one built from the
    /// stored cells. A category `c:numRef` over text cells becomes a `c:strRef`.
    pub(super) fn fill_chart_caches(&mut self, root: &mut El) -> EResult<()> {
        let mut refs = Vec::new();
        root.walk(&mut |e| {
            if matches!(e.local(), "numRef" | "strRef")
                && !e.els().any(|c| c.local().ends_with("Cache"))
            {
                if let Some(f) = e.child("f") {
                    refs.push(f.text().trim().to_string());
                }
            }
        });
        if refs.is_empty() {
            return Ok(());
        }
        let sst = super::recalc::sst_texts(self)?;
        let mut cells: HashMap<String, Cells> = HashMap::new();
        for f in refs {
            if let std::collections::hash_map::Entry::Vacant(slot) = cells.entry(f) {
                let v = self.stored_cells(slot.key(), &sst).unwrap_or_default();
                slot.insert(v);
            }
        }
        root.walk_mut(&mut |ser| {
            if ser.local() != "ser" {
                return;
            }
            for src in ser.els_mut() {
                let role = src.local().to_string();
                if !matches!(role.as_str(), "tx" | "cat" | "val") {
                    continue;
                }
                for e in src.els_mut() {
                    if !matches!(e.local(), "numRef" | "strRef")
                        || e.els().any(|c| c.local().ends_with("Cache"))
                    {
                        continue;
                    }
                    let Some(found) = e.child("f").and_then(|f| cells.get(f.text().trim())) else {
                        continue;
                    };
                    let vals = &found.values;
                    let prefix = e
                        .name
                        .split_once(':')
                        .map(|(p, _)| format!("{p}:"))
                        .unwrap_or_default();
                    // Values stay numeric (text cells are no point); categories over text
                    // become a string reference.
                    let numeric = role == "val"
                        || (e.local() == "numRef"
                            && !vals.iter().any(|v| matches!(v, Stored::Text(_))));
                    if e.local() == "numRef" && !numeric {
                        e.name = format!("{prefix}strRef");
                    }
                    e.children.push(Node::El(cache(&prefix, found, numeric)));
                }
            }
        });
        Ok(())
    }
}

/// A `c:numCache` (`numeric`) or `c:strCache` of `vals`.
fn cache(prefix: &str, cells: &Cells, numeric: bool) -> El {
    let vals = &cells.values;
    let format = cells.format.as_deref().unwrap_or("General");
    let mut c = El::new(&format!(
        "{prefix}{}",
        if numeric { "numCache" } else { "strCache" }
    ));
    if numeric {
        c = c.with_child(El::new(&format!("{prefix}formatCode")).with_text(format));
    }
    c = c
        .with_child(El::new(&format!("{prefix}ptCount")).with_attr("val", &vals.len().to_string()));
    for (i, v) in vals.iter().enumerate() {
        let text = match v {
            Stored::Number(n) => fmt_num(*n),
            Stored::Text(t) if !numeric => t.clone(),
            _ => continue,
        };
        c = c.with_child(
            El::new(&format!("{prefix}pt"))
                .with_attr("idx", &i.to_string())
                .with_child(El::new(&format!("{prefix}v")).with_text(&text)),
        );
    }
    c
}
