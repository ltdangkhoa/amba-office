//! Row heights (TASK-793, the owner resizing rows in the viewer): `<row ht customHeight>`,
//! `hidden` for a zero height, and clearing the height so Excel sizes the row again. A row
//! that grows for a line break typed into a cell (TASK-841) gets an automatic `ht` without
//! `customHeight`, as Excel writes after Alt+Enter.

use crate::verifier::xml::{El, Node};

use super::{el_index, fmt_num, EResult, Workbook};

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
