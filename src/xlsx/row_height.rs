//! Row heights (the owner resizing rows in the viewer): `<row ht customHeight>`,
//! `hidden` for a zero height, and clearing the height so Excel sizes the row again. A row
//! that grows for a line break typed into a cell gets an automatic `ht` without
//! `customHeight`, as Excel writes after Alt+Enter.

use crate::verifier::xml::{El, Node};

use super::{el_index, fmt_num, insert_ordered, EResult, Workbook};

/// Excel's tallest row, points.
pub const MAX_ROW_HEIGHT: f64 = 409.0;

impl Workbook {
    /// Sets the height of 0-based row `row` on worksheet part `part`: `Some(pt)` (0–409) is a
    /// custom height and 0 hides the row, as dragging it shut in Excel; `None` removes the
    /// height so the row is sized automatically. Cells and the row format are kept.
    pub fn set_row_height(&mut self, part: &str, row: u32, height: Option<f64>) -> EResult<()> {
        if let Some(h) = height {
            if !(0.0..=MAX_ROW_HEIGHT).contains(&h) {
                return Err(format!("row height {h} out of range 0–{MAX_ROW_HEIGHT}"));
            }
        }
        if row >= 1_048_576 {
            return Err(format!("row {} out of range 1–1048576", row + 1));
        }
        let d = self.doc(part)?;
        let sd = d
            .root
            .child_mut("sheetData")
            .ok_or("worksheet has no sheetData")?;
        let rnum = (row + 1).to_string();
        let pos = sd.els().position(|r| {
            r.get("r")
                .and_then(|v| v.parse::<u32>().ok())
                .is_some_and(|n| n > row)
        });
        let exists =
            pos.is_some_and(|i| sd.els().nth(i).and_then(|r| r.get("r")) == Some(rnum.as_str()));
        let idx = if exists {
            el_index(sd, pos.unwrap_or(0)).ok_or("row index")?
        } else {
            if height.is_none() {
                return Ok(()); // no <row>: already automatic
            }
            let at = pos
                .and_then(|p| el_index(sd, p))
                .unwrap_or(sd.children.len());
            sd.children
                .insert(at, Node::El(El::new("row").with_attr("r", &rnum)));
            at
        };
        let Node::El(r) = &mut sd.children[idx] else {
            return Err("row node".into());
        };
        match height {
            Some(0.0) => {
                r.set("hidden", "1");
                r.set("customHeight", "1");
            }
            Some(h) => {
                r.set("ht", &fmt_num(h));
                r.set("customHeight", "1");
                r.remove("hidden");
            }
            None => {
                r.remove("ht");
                r.remove("customHeight");
                r.remove("hidden");
            }
        }
        // A row left with nothing but its number is dropped.
        let bare =
            r.attrs.iter().all(|(k, _)| k == "r" || k == "spans") && r.els().next().is_none();
        if bare {
            sd.children.remove(idx);
        }
        self.touch(part);
        Ok(())
    }

    /// Sets the default row height (`Some(pt)`, above 0 and at most 409) and/or the default
    /// column width (`Some(chars)`, above 0 and at most 255) of worksheet part `part`, as
    /// Excel does when every row or column is resized at once: `sheetFormatPr` gets
    /// `defaultRowHeight` with `customHeight="1"` (`defaultColWidth`), rows drop their own
    /// height and columns with a width take the new one. Hidden rows and columns stay
    /// hidden; cells, row and column formats are kept.
    pub fn set_default_size(
        &mut self,
        part: &str,
        row_height: Option<f64>,
        col_width: Option<f64>,
    ) -> EResult<()> {
        if let Some(h) = row_height {
            if !(h > 0.0 && h <= MAX_ROW_HEIGHT) {
                return Err(format!(
                    "default row height {h} out of range (above 0, at most {MAX_ROW_HEIGHT})"
                ));
            }
        }
        if let Some(w) = col_width {
            if !(w > 0.0 && w <= 255.0) {
                return Err(format!(
                    "default column width {w} out of range (above 0, at most 255)"
                ));
            }
        }
        if row_height.is_none() && col_width.is_none() {
            return Err("set_default_size needs row_height or col_width".into());
        }
        let d = self.doc(part)?;
        if d.root.child("sheetFormatPr").is_none() {
            insert_ordered(
                &mut d.root,
                El::new("sheetFormatPr").with_attr("defaultRowHeight", "15"),
                &["cols", "sheetData"],
            );
        }
        let pr = d
            .root
            .child_mut("sheetFormatPr")
            .ok_or("worksheet has no sheetFormatPr")?;
        if let Some(h) = row_height {
            pr.set("defaultRowHeight", &fmt_num(h));
            pr.set("customHeight", "1");
        }
        if let Some(w) = col_width {
            pr.set("defaultColWidth", &fmt_num(w));
        }
        if row_height.is_some() {
            if let Some(sd) = d.root.child_mut("sheetData") {
                for r in sd.els_mut() {
                    r.remove("ht");
                    if !r.get("hidden").is_some_and(|v| v == "1" || v == "true") {
                        r.remove("customHeight");
                    }
                }
                // A row left with nothing but its number is dropped.
                sd.children.retain(|n| match n {
                    Node::El(r) => {
                        !(r.attrs.iter().all(|(k, _)| k == "r" || k == "spans")
                            && r.els().next().is_none())
                    }
                    _ => true,
                });
            }
        }
        if let Some(w) = col_width {
            let mut cols = super::cells::read_cols(&d.root);
            for (_, _, e) in cols.iter_mut() {
                if e.get("width").is_some() {
                    e.set("width", &fmt_num(w));
                    e.set("customWidth", "1");
                }
            }
            super::cells::write_spans(&mut d.root, cols);
        }
        self.touch(part);
        Ok(())
    }

    /// Grows 0-based row `row` on worksheet part `part` to at least `height` points as an
    /// automatic height (`ht` without `customHeight`, as Excel writes after Alt+Enter). A row
    /// with a custom height, a hidden row and a row already as tall are left alone, like
    /// Excel. Returns whether the row changed.
    pub fn grow_row_height(&mut self, part: &str, row: u32, height: f64) -> EResult<bool> {
        if !height.is_finite() || height <= 0.0 {
            return Err(format!("row height {height} out of range"));
        }
        if row >= 1_048_576 {
            return Err(format!("row {} out of range 1–1048576", row + 1));
        }
        let height = height.min(MAX_ROW_HEIGHT);
        let d = self.doc(part)?;
        let sd = d
            .root
            .child_mut("sheetData")
            .ok_or("worksheet has no sheetData")?;
        let rnum = (row + 1).to_string();
        let pos = sd.els().position(|r| {
            r.get("r")
                .and_then(|v| v.parse::<u32>().ok())
                .is_some_and(|n| n > row)
        });
        let exists =
            pos.is_some_and(|i| sd.els().nth(i).and_then(|r| r.get("r")) == Some(rnum.as_str()));
        let idx = if exists {
            el_index(sd, pos.unwrap_or(0)).ok_or("row index")?
        } else {
            let at = pos
                .and_then(|p| el_index(sd, p))
                .unwrap_or(sd.children.len());
            sd.children
                .insert(at, Node::El(El::new("row").with_attr("r", &rnum)));
            at
        };
        let Node::El(r) = &mut sd.children[idx] else {
            return Err("row node".into());
        };
        let on = |v: Option<&str>| matches!(v, Some("1" | "true"));
        let ht: Option<f64> = r.get("ht").and_then(|v| v.parse().ok());
        if on(r.get("customHeight")) || on(r.get("hidden")) || ht.is_some_and(|h| h >= height) {
            return Ok(false);
        }
        r.set("ht", &fmt_num(height));
        self.touch(part);
        Ok(true)
    }
}

#[cfg(test)]
#[path = "default_size_tests.rs"]
mod default_size_tests;
