//! Writing a sheet's print settings (TASK-864, [`super::ops::Op::SetPageSetup`]): `sheetPr/
//! pageSetUpPr fitToPage`, `printOptions`, `pageMargins`, `pageSetup` and the sheet's
//! `_xlnm.Print_Area` / `_xlnm.Print_Titles` defined names, as Excel stores them and as
//! [`super::view::PageSetup::parse`] and `xlsx::print` read them back. Attributes the spec
//! does not name (a printer `r:id`, page order, header and footer, breaks) are kept.

use crate::verifier::xml::{El, Node};

use super::objects::AFTER_CF;
use super::ops::PageSetupSpec;
use super::view::CellRange;
use super::{fmt_num, EResult, Workbook, WORKBOOK};
use crate::a1::{col_idx_to_letters, parse_col_ref};

const PRINT_AREA: &str = "_xlnm.Print_Area";
const PRINT_TITLES: &str = "_xlnm.Print_Titles";

/// `'Sheet'` as a formula prefix (quotes doubled).
fn quoted(sheet: &str) -> String {
    format!("'{}'", sheet.replace('\'', "''"))
}

/// `A1:H40` (several separated by commas) as `'S'!$A$1:$H$40`.
pub(super) fn area_formula(sheet: &str, area: &str) -> EResult<String> {
    let mut parts = Vec::new();
    for r in area.split(',').map(str::trim).filter(|r| !r.is_empty()) {
        let local = r.replace('$', "").to_ascii_uppercase();
        let c = CellRange::parse(&local)
            .ok_or_else(|| format!("print area '{r}' is not a cell range"))?;
        let cell =
            |row: u32, col: u32| format!("${}${}", col_idx_to_letters(col as usize + 1), row + 1);
        parts.push(format!(
            "{}!{}:{}",
            quoted(sheet),
            cell(c.first_row, c.first_col),
            cell(c.last_row, c.last_col)
        ));
    }
    if parts.is_empty() {
        return Err(format!("print area '{area}' is empty"));
    }
    Ok(parts.join(","))
}

/// `1:3` as `$1:$3` (rows) or `A:B` as `$A:$B` (columns).
fn band(v: &str, rows: bool) -> EResult<String> {
    let local = v.trim().replace('$', "");
    let (a, b) = local.split_once(':').unwrap_or((&local, &local));
    let (a, b) = (a.trim(), b.trim());
    if rows {
        let (x, y) = (a.parse::<u32>().ok(), b.parse::<u32>().ok());
        match (x, y) {
            (Some(x), Some(y)) if x >= 1 && y >= 1 && x.max(y) <= 1_048_576 => {
                Ok(format!("${}:${}", x.min(y), x.max(y)))
            }
            _ => Err(format!("title rows '{v}' are not rows like 1:3")),
        }
    } else {
        match (parse_col_ref(a), parse_col_ref(b)) {
            (Some(x), Some(y)) if x >= 1 && y >= 1 && x.max(y) <= 16_384 => Ok(format!(
                "${}:${}",
                col_idx_to_letters(x.min(y)),
                col_idx_to_letters(x.max(y))
            )),
            _ => Err(format!("title columns '{v}' are not columns like A:B")),
        }
    }
}

/// The rows and columns parts of a stored `Print_Titles` value (sheet prefix kept off).
fn split_titles(value: &str) -> (Option<String>, Option<String>) {
    let (mut rows, mut cols) = (None, None);
    for r in value.split(',') {
        let (_, local) = crate::a1::split_sheet_prefix(r.trim());
        let local = local.replace('$', "");
        let first = local.split(':').next().unwrap_or("");
        if !first.is_empty() && first.bytes().all(|c| c.is_ascii_digit()) {
            rows = Some(local);
        } else if !first.is_empty() && first.bytes().all(|c| c.is_ascii_alphabetic()) {
            cols = Some(local);
        }
    }
    (rows, cols)
}

fn flag(e: &mut El, key: &str, on: bool) {
    if on {
        e.set(key, "1");
    } else {
        e.remove(key);
    }
}

/// The worksheet child `name`, created in schema order when missing.
fn child_in_order<'a>(root: &'a mut El, name: &str) -> &'a mut El {
    if root.child(name).is_none() {
        let at = AFTER_CF
            .iter()
            .position(|n| *n == name)
            .map_or(AFTER_CF.len(), |i| i + 1);
        super::insert_ordered(root, El::new(name), &AFTER_CF[at..]);
    }
    root.child_mut(name).expect("inserted")
}

impl Workbook {
    /// Writes `spec` to sheet `sheet` (see the module docs).
    pub(crate) fn set_page_setup(&mut self, sheet: &str, spec: &PageSetupSpec) -> EResult<()> {
        let part = self.sheet_part(sheet)?;
        if let Some(o) = &spec.orientation {
            if o != "portrait" && o != "landscape" {
                return Err(format!("orientation '{o}' is not portrait or landscape"));
            }
        }
        if let Some(m) = &spec.margins {
            if m.iter()
                .any(|v| !v.is_finite() || !(0.0..=49.0).contains(v))
            {
                return Err("margins must be 0–49 inches".into());
            }
        }
        // Defined names are checked before anything is written.
        let area = match spec.print_area.as_deref().map(str::trim) {
            Some("") => Some(None),
            Some(a) => Some(Some(area_formula(sheet, a)?)),
            None => None,
        };
        let rows = match spec.title_rows.as_deref().map(str::trim) {
            Some("") => Some(None),
            Some(v) => Some(Some(band(v, true)?)),
            None => None,
        };
        let cols = match spec.title_cols.as_deref().map(str::trim) {
            Some("") => Some(None),
            Some(v) => Some(Some(band(v, false)?)),
            None => None,
        };

        let fit = spec.fit_to_width.is_some() || spec.fit_to_height.is_some();
        let d = self.doc(&part)?;
        let root = &mut d.root;
        if fit || spec.scale.is_some() {
            if root.child("sheetPr").is_none() {
                root.children.insert(0, Node::El(El::new("sheetPr")));
            }
            let pr = root.child_mut("sheetPr").expect("sheetPr");
            if pr.child("pageSetUpPr").is_none() {
                pr.children.push(Node::El(El::new("pageSetUpPr")));
            }
            flag(
                pr.child_mut("pageSetUpPr").expect("pageSetUpPr"),
                "fitToPage",
                fit,
            );
        }
        if spec.grid_lines.is_some()
            || spec.headings.is_some()
            || spec.center_horizontally.is_some()
            || spec.center_vertically.is_some()
        {
            let p = child_in_order(root, "printOptions");
            for (key, v) in [
                ("gridLines", spec.grid_lines),
                ("headings", spec.headings),
                ("horizontalCentered", spec.center_horizontally),
                ("verticalCentered", spec.center_vertically),
            ] {
                if let Some(v) = v {
                    flag(p, key, v);
                }
            }
            if p.attrs.is_empty() {
                root.children
                    .retain(|n| !matches!(n, Node::El(e) if e.local() == "printOptions"));
            }
        }
        if let Some(m) = spec.margins {
            let e = child_in_order(root, "pageMargins");
            for (key, v) in ["left", "right", "top", "bottom", "header", "footer"]
                .into_iter()
                .zip(m)
            {
                e.set(key, &fmt_num(v));
            }
        }
        if spec.orientation.is_some() || spec.paper_size.is_some() || spec.scale.is_some() || fit {
            let e = child_in_order(root, "pageSetup");
            if let Some(v) = spec.paper_size {
                e.set("paperSize", &v.to_string());
            }
            if let Some(o) = &spec.orientation {
                e.set("orientation", o);
            }
            if let Some(v) = spec.scale {
                e.set("scale", &v.clamp(10, 400).to_string());
            }
            if let Some(v) = spec.fit_to_width {
                e.set("fitToWidth", &v.to_string());
            }
            if let Some(v) = spec.fit_to_height {
                e.set("fitToHeight", &v.to_string());
            }
        }
        self.touch(&part);

        if let Some(a) = area {
            self.put_sheet_name(sheet, PRINT_AREA, a)?;
        }
        if rows.is_some() || cols.is_some() {
            let stored = self.sheet_name_text(sheet, PRINT_TITLES)?;
            let (old_rows, old_cols) = stored.as_deref().map(split_titles).unwrap_or((None, None));
            let keep = |new: Option<Option<String>>, old: Option<String>, rows: bool| match new {
                Some(v) => Ok(v),
                None => old.map(|o| band(&o, rows)).transpose(),
            };
            let r = keep(rows, old_rows, true)?;
            let c = keep(cols, old_cols, false)?;
            let value: Vec<String> = [r, c]
                .into_iter()
                .flatten()
                .map(|b| format!("{}!{b}", quoted(sheet)))
                .collect();
            self.put_sheet_name(
                sheet,
                PRINT_TITLES,
                (!value.is_empty()).then(|| value.join(",")),
            )?;
        }
        Ok(())
    }

    /// The text of sheet-local name `name` of `sheet`, if any.
    fn sheet_name_text(&mut self, sheet: &str, name: &str) -> EResult<Option<String>> {
        let local = self
            .sheets()?
            .iter()
            .position(|x| x.name == sheet)
            .map(|i| i.to_string());
        let d = self.doc(WORKBOOK)?;
        Ok(d.root.child("definedNames").and_then(|dn| {
            dn.els()
                .find(|e| {
                    e.get("name").is_some_and(|n| n.eq_ignore_ascii_case(name))
                        && e.get("localSheetId") == local.as_deref()
                })
                .map(|e| e.text())
        }))
    }

    /// Sets (`Some`) or removes (`None`, no error when absent) sheet-local name `name`.
    fn put_sheet_name(&mut self, sheet: &str, name: &str, value: Option<String>) -> EResult<()> {
        match value {
            Some(v) => self.set_defined_name(name, &v, Some(sheet)),
            None if self.sheet_name_text(sheet, name)?.is_some() => {
                self.delete_defined_name(name, Some(sheet))
            }
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_become_absolute_and_quoted() {
        assert_eq!(
            area_formula("Bảng 1", "a2:h40").unwrap(),
            "'Bảng 1'!$A$2:$H$40"
        );
        assert_eq!(area_formula("It's", "B2").unwrap(), "'It''s'!$B$2:$B$2");
        assert!(area_formula("S", "zz").is_err());
        assert_eq!(band("3:1", true).unwrap(), "$1:$3");
        assert_eq!(band("$A:$B", false).unwrap(), "$A:$B");
        assert!(band("A:B", true).is_err());
        assert_eq!(
            split_titles("'S'!$1:$2,'S'!$A:$A"),
            (Some("1:2".into()), Some("A:A".into()))
        );
    }
}
