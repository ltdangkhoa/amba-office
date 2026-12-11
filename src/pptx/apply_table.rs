//! The table ops of [`super::apply_ops`]: fill a table, insert and delete rows and columns,
//! and add a table.

use super::{locate, Run};
use crate::pptx::ops::Op;
use crate::pptx::{table, table_grid, EResult};
use crate::verifier::xml::El;

/// The frame's left edge and width (`p:xfrm`), EMU.
fn frame_x(frame: &El) -> (i64, i64) {
    let x = frame.child("xfrm");
    let n = |e: Option<&El>, k: &str| {
        e.and_then(|e| e.get(k))
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(0)
    };
    (
        n(x.and_then(|x| x.child("off")), "x"),
        n(x.and_then(|x| x.child("ext")), "cx"),
    )
}

impl Run<'_, '_> {
    pub(super) fn table_op(&mut self, op: &Op) -> EResult<String> {
        match op {
            Op::SetTable {
                slide,
                shape,
                table: nth,
                rows,
                start_row,
                start_col,
                copy_row,
            } => {
                let s = self.slide(*slide)?;
                let root = self.deck.doc(&s.part)?.root.clone();
                let found = locate(&root, shape, *nth, "table")?;
                let (sr, sc) = (
                    start_row.checked_sub(1).ok_or("start_row is 1-based")?,
                    start_col.checked_sub(1).ok_or("start_col is 1-based")?,
                );
                let added = self.on_shape(&s, &found, |e| {
                    let t = table::tbl_mut(e).ok_or("this shape is not a table")?;
                    let n = table::fill(t, sr, sc, rows, copy_row.map(|r| r.saturating_sub(1)))?;
                    table::fit_frame(e);
                    Ok(n)
                })?;
                Ok(format!(
                    "slide {slide}: table filled ({} row(s), {added} added)",
                    rows.len()
                ))
            }
            Op::AddTableRows {
                slide,
                shape,
                table: nth,
                rows,
                after,
                copy_row,
            } => {
                let s = self.slide(*slide)?;
                let root = self.deck.doc(&s.part)?.root.clone();
                let found = locate(&root, shape, *nth, "table")?;
                self.on_shape(&s, &found, |e| {
                    let t = table::tbl_mut(e).ok_or("this shape is not a table")?;
                    let copy = copy_row.map(|r| r.saturating_sub(1));
                    if *after == Some(0) {
                        let n = rows.len();
                        table_grid::insert_rows_at(t, 0, n, copy.or(Some(0)))?;
                        table::fill(t, 0, 0, rows, None)?;
                    } else {
                        table::insert_rows(t, after.map(|a| a - 1), rows, copy)?;
                    }
                    table::fit_frame(e);
                    Ok(())
                })?;
                Ok(format!("slide {slide}: {} table row(s) added", rows.len()))
            }
            Op::DeleteTableRows {
                slide,
                shape,
                table: nth,
                from,
                count,
            } => {
                let s = self.slide(*slide)?;
                let root = self.deck.doc(&s.part)?.root.clone();
                let found = locate(&root, shape, *nth, "table")?;
                let from0 = from.checked_sub(1).ok_or("'from' is 1-based")?;
                self.on_shape(&s, &found, |e| {
                    let t = table::tbl_mut(e).ok_or("this shape is not a table")?;
                    table::delete_rows(t, from0, *count)?;
                    table::fit_frame(e);
                    Ok(())
                })?;
                Ok(format!("slide {slide}: {count} table row(s) deleted"))
            }
            Op::AddTableColumns {
                slide,
                shape,
                table: nth,
                after,
                count,
            } => {
                let s = self.slide(*slide)?;
                let root = self.deck.doc(&s.part)?.root.clone();
                let found = locate(&root, shape, *nth, "table")?;
                let (sx, _) = self.deck.slide_size()?;
                self.on_shape(&s, &found, |e| {
                    let (x, cx) = frame_x(e);
                    let t = table::tbl_mut(e).ok_or("this shape is not a table")?;
                    let at = after.unwrap_or(table::grid_cols(t));
                    table_grid::insert_cols_at(t, at, *count, None)?;
                    table_grid::fit_width(e, Some(cx.max(sx - x)));
                    Ok(())
                })?;
                Ok(format!("slide {slide}: {count} table column(s) added"))
            }
            Op::DeleteTableColumns {
                slide,
                shape,
                table: nth,
                from,
                count,
            } => {
                let s = self.slide(*slide)?;
                let root = self.deck.doc(&s.part)?.root.clone();
                let found = locate(&root, shape, *nth, "table")?;
                let from0 = from.checked_sub(1).ok_or("'from' is 1-based")?;
                self.on_shape(&s, &found, |e| {
                    let t = table::tbl_mut(e).ok_or("this shape is not a table")?;
                    table_grid::delete_cols(t, from0, *count)?;
                    table_grid::fit_width(e, None);
                    Ok(())
                })?;
                Ok(format!("slide {slide}: {count} table column(s) deleted"))
            }
            Op::AddTable {
                slide,
                rows,
                geom,
                in_placeholder,
                style_id,
            } => {
                let s = self.slide(*slide)?;
                let mut g = self.frame(&s, geom, in_placeholder.as_deref())?;
                if geom.centered && in_placeholder.is_none() && geom.cy.is_none() {
                    // A table is as tall as its rows (0.4 in each), centred on the slide.
                    let (_, sy) = self.deck.slide_size()?;
                    g.3 = (rows.len() as i64 * 365_760).min(g.3);
                    g.1 = geom.y.unwrap_or((sy - g.3) / 2);
                }
                let style = match style_id {
                    Some(st) => st.clone(),
                    None => self.default_table_style()?,
                };
                let id = self.add_shape(&s, |id| table::new_frame(id, g, rows, &style))?;
                Ok(format!(
                    "slide {slide}: added a {}-row table (shape {id})",
                    rows.len()
                ))
            }
            _ => Err("not a table op".into()),
        }
    }
}
