//! What a viewer paints for one cell: the formatted text and the effective style, with the
//! sheet's conditional formats applied.
//!
//! Built on [`crate::xlsx::view`] (values and style indexes), [`StyleTable`] (styles and
//! number formats) and [`crate::xlsx::cond_format`] (rules). Both the JSON viewport of the
//! host application and the binary tile ([`crate::xlsx::tile_codec`]) use it, so they show
//! the same text and colours.
//!
//! How to paint a [`PaintedCell`]:
//! - text: [`Formatted::text`]; colour: [`Formatted::color`] if set, else the style's font
//!   colour, else automatic (black);
//! - horizontal alignment: the style's, or for `General` the value's [`Formatted::align`]
//!   (text left, numbers right, booleans and errors centred);
//! - fill: [`crate::xlsx::style_table::Fill::color`] (patterns approximated by one colour);
//! - a cell in a styled table or pivot table gets the table style beneath its own format
//!   ([`crate::xlsx::table_style`]);
//! - a colour scale fills the cell unless a matching differential format sets a fill; a data
//!   bar or icon is [`PaintedCell::graphic`] ([`crate::xlsx::cf_graphics`]);
//! - borders: per side, width from [`crate::xlsx::style_table::BorderStyle::width`].

use std::borrow::Cow;
use std::cell::OnceCell;

use crate::numfmt::{Formatted, Value};
use crate::xlsx::cf_graphics::{cell_match, CellMatch};
use crate::xlsx::style_table::{CellStyle, DiffStyle, Fill, Pattern, StyleTable};
use crate::xlsx::table_style::under;
use crate::xlsx::tile_extras::Graphic;
use crate::xlsx::view::{text_width_px, CellValue, TileCell, ViewSheet};

/// Excel's cell padding in pixels (2 on each side and the gridline).
const PADDING_PX: f64 = 5.0;
/// Pixels per indent level, as the grid draws it.
const INDENT_PX: f64 = 9.0;

/// The paint data of one cell.
#[derive(Clone, Debug, PartialEq)]
pub struct PaintedCell<'t> {
    /// `None` for an empty (styled) cell.
    pub formatted: Option<Formatted>,
    /// The cell style, with the matching conditional formats layered on top.
    pub style: Cow<'t, CellStyle>,
    /// Differential formats applied, highest priority first (empty when none matched).
    pub dxfs: Vec<u32>,
    /// A table or pivot style lies beneath the cell's format.
    pub area: bool,
    /// A colour scale chose the fill (the style is resolved for this cell alone).
    pub scaled: bool,
    /// A data bar or icon of a conditional format; the icon when the cell has both.
    pub graphic: Option<Graphic>,
    /// The data bar under the icon of `graphic`.
    pub bar: Option<Graphic>,
}

/// A view cell value as a number-format input.
pub fn format_value<'a>(v: CellValue<'a>) -> Value<'a> {
    match v {
        CellValue::Empty => Value::Empty,
        CellValue::Number(n) => Value::Number(n),
        CellValue::Text(t) => Value::Text(t),
        CellValue::Bool(b) => Value::Bool(b),
        CellValue::Error(e) => Value::Error(e),
    }
}

/// Text and effective style of `cell` of `sheet`. A number in `General` is shortened to the
/// width of its column (or merged range), as Excel shows it.
pub fn paint_cell<'t>(
    table: &'t StyleTable,
    sheet: &ViewSheet,
    cell: &TileCell<'_>,
) -> PaintedCell<'t> {
    let mut p = paint_own(table, sheet, cell);
    let layer = sheet
        .style_areas()
        .iter()
        .rev()
        .find_map(|a| a.layer(table, cell.row, cell.col));
    if let Some(layer) = layer {
        p.style = Cow::Owned(under(&p.style, &layer, table.normal_font().color));
        p.area = true;
    }
    p
}

/// [`paint_cell`] without table styles.
pub(crate) fn paint_own<'t>(
    table: &'t StyleTable,
    sheet: &ViewSheet,
    cell: &TileCell<'_>,
) -> PaintedCell<'t> {
    let formats = sheet.conditional_formats();
    let m = if formats.is_empty() {
        CellMatch::default()
    } else {
        let stats = sheet.cf_stats();
        cell_match(
            formats,
            stats,
            &table.theme,
            cell.row + 1,
            cell.col + 1,
            sheet,
        )
    };
    let mut p = paint_dxfs(table, sheet, cell, m.dxfs);
    if let Some(color) = m.fill {
        if !p.dxfs[..m.before_fill]
            .iter()
            .any(|&d| diff(table, sheet, d).is_some_and(|x| x.fill.is_some()))
        {
            let mut style = p.style.into_owned();
            style.fill = Fill {
                pattern: Pattern::Solid,
                fg: Some(color),
                bg: None,
                color: Some(color),
            };
            p.style = Cow::Owned(style);
            p.scaled = true;
        }
    }
    if m.hide_value {
        if let Some(f) = p.formatted.as_mut() {
            f.text.clear();
            f.fill = None;
            f.pads.clear();
        }
    }
    p.graphic = m.graphic;
    p.bar = m.bar;
    p
}

/// The differential format `id`, of the workbook or of a rule of the sheet.
fn diff<'t>(table: &'t StyleTable, sheet: &'t ViewSheet, id: u32) -> Option<&'t DiffStyle> {
    let of_workbook = table.dxfs.get(id as usize);
    of_workbook.or_else(|| sheet.rule_format(table, id))
}

/// The cell's own style with the differential formats `dxfs` on top.
fn paint_dxfs<'t>(
    table: &'t StyleTable,
    sheet: &ViewSheet,
    cell: &TileCell<'_>,
    dxfs: Vec<u32>,
) -> PaintedCell<'t> {
    let value = format_value(cell.value);
    let font = &table.style(cell.style).font;
    let room = OnceCell::new();
    let fits = |s: &str| match *room.get_or_init(|| text_room(table, sheet, cell)) {
        Some(px) => text_width_px(s, font) <= px,
        None => true,
    };
    if dxfs.is_empty() {
        let formatted =
            (!cell.value.is_empty()).then(|| table.format_cell_fit(cell.style, value, &fits));
        return PaintedCell {
            formatted,
            style: Cow::Borrowed(table.style(cell.style)),
            dxfs,
            area: false,
            scaled: false,
            graphic: None,
            bar: None,
        };
    }
    let diffs: Vec<_> = dxfs.iter().filter_map(|d| diff(table, sheet, *d)).collect();
    let (formatted, style) = table.format_cell_with_diffs(cell.style, value, &diffs, &fits);
    PaintedCell {
        formatted: (!cell.value.is_empty()).then_some(formatted),
        style: Cow::Owned(style),
        dxfs,
        area: false,
        scaled: false,
        graphic: None,
        bar: None,
    }
}

/// Room for a cell's text in pixels: the column (or merged range) less Excel's padding and
/// the indent. `None` when Excel does not shorten the text there (a hidden column, rotated or
/// shrunk text).
fn text_room(table: &StyleTable, sheet: &ViewSheet, cell: &TileCell<'_>) -> Option<f64> {
    let last = sheet
        .merges()
        .iter()
        .find(|m| m.first_row == cell.row && m.first_col == cell.col)
        .map_or(cell.col, |m| m.last_col);
    text_room_to(table, sheet, cell.style, cell.col, last)
}

/// [`text_room`] of a cell with style `style` in column `col` whose text may run to column
/// `last` (the last column of the merged range it starts, else `col`).
pub(crate) fn text_room_to(
    table: &StyleTable,
    sheet: &ViewSheet,
    style: u32,
    col: u32,
    last: u32,
) -> Option<f64> {
    let al = &table.style(style).alignment;
    if al.rotation != 0 || al.shrink_to_fit || sheet.col_hidden(col) {
        return None;
    }
    let px: u32 = (col..=last.min(col + 255))
        .filter(|&c| !sheet.col_hidden(c))
        .map(|c| sheet.col_width_px(c))
        .sum();
    let indent = f64::from(al.indent) * INDENT_PX;
    Some(px as f64 - PADDING_PX - indent)
}
