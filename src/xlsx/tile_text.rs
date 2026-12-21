//! Tiles of a plain text grid: a delimited text file (CSV, TSV) shown in the same
//! canvas viewer as a worksheet. The bytes are [`super::tile_codec`] version 1, so the viewer
//! needs no second decoder: one sheet (index 0), gridlines on, no frozen pane or merges, every
//! row at the default height, one default style record (Calibri 11, General alignment), and
//! every non-empty cell a text cell whose display text is the field as read. The caller
//! decides the General alignment of each cell (numbers right, text left, as Excel shows them).

use std::ops::Range;

use crate::numfmt::AlignHint;
use crate::xlsx::style_table::CellStyle;
use crate::xlsx::tile_codec::{
    push_bits, style_record, Strings, CELL_TRUE, FLAG_GRIDLINES, HEADER_LEN, KIND_BOOL,
    KIND_NUMBER, KIND_TEXT, MAGIC, MAX_TILE_COLS, MAX_TILE_ROWS, VERSION,
};

/// One non-empty cell of a text grid, 0-based sheet coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct TextCell {
    /// Sheet row.
    pub row: u32,
    /// Sheet column.
    pub col: u32,
    /// The field as shown (no number format is applied).
    pub text: String,
    /// General alignment: [`AlignHint::Right`] for numbers, [`AlignHint::Left`] for text.
    pub align: AlignHint,
}

/// Geometry of a text grid: the default row height (points) and column widths (characters).
pub struct TextGridSize<'a> {
    /// Height of every row, points.
    pub row_height: f64,
    /// The sheet's default column width, characters.
    pub default_col_width: f64,
    /// Width of column `c`, characters.
    pub col_width: &'a dyn Fn(u32) -> f64,
}

/// The value a text grid cell carries beside its shown text ([`encode_typed_text_tile`]).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextValue {
    /// The text itself (what [`encode_text_tile`] writes for every cell).
    Text,
    /// A number (a typed field: numbers, percentages as fractions, dates as serials).
    Number(f64),
    /// A boolean.
    Bool(bool),
}

/// Encodes the window `rows` × `cols` of a text grid. `cells` must be in row-major order and
/// inside the window; others are skipped. Windows larger than [`MAX_TILE_ROWS`] ×
/// [`MAX_TILE_COLS`] are cut.
pub fn encode_text_tile(
    cells: impl IntoIterator<Item = TextCell>,
    size: &TextGridSize<'_>,
    rows: Range<u32>,
    cols: Range<u32>,
) -> Vec<u8> {
    encode_typed_text_tile(
        cells.into_iter().map(|c| (c, TextValue::Text)),
        size,
        rows,
        cols,
    )
}

/// [`encode_text_tile`] with a value per cell: a [`TextValue::Number`] or
/// [`TextValue::Bool`] cell is a number or boolean cell of the tile whose shown text is still
/// [`TextCell::text`], so a viewer sums and sorts it as a value and shows the field as written.
pub fn encode_typed_text_tile(
    cells: impl IntoIterator<Item = (TextCell, TextValue)>,
    size: &TextGridSize<'_>,
    rows: Range<u32>,
    cols: Range<u32>,
) -> Vec<u8> {
    let rows = rows.start
        ..rows
            .end
            .max(rows.start)
            .min(rows.start.saturating_add(MAX_TILE_ROWS));
    let cols = cols.start
        ..cols
            .end
            .max(cols.start)
            .min(cols.start.saturating_add(MAX_TILE_COLS));
    let mut strings = Strings::default();
    let style = style_record(&CellStyle::default(), &mut strings);
    let mut body = Vec::with_capacity(16 * 1024);
    let mut count = 0u32;
    let mut prev_row = rows.start;
    for (c, value) in cells {
        if !rows.contains(&c.row) || !cols.contains(&c.col) || c.row < prev_row || c.text.is_empty()
        {
            continue;
        }
        let mut flags: u8 = match c.align {
            AlignHint::Left => 0,
            AlignHint::Right => 1,
            AlignHint::Center => 2,
        };
        let id = strings.id(&c.text);
        body.extend_from_slice(&((c.row - prev_row) as u16).to_le_bytes());
        body.extend_from_slice(&((c.col - cols.start) as u16).to_le_bytes());
        match value {
            TextValue::Number(n) => {
                body.push(KIND_NUMBER);
                body.push(flags);
                body.extend_from_slice(&0u16.to_le_bytes());
                body.extend_from_slice(&n.to_le_bytes());
            }
            TextValue::Bool(b) => {
                if b {
                    flags |= CELL_TRUE;
                }
                body.push(KIND_BOOL);
                body.push(flags);
                body.extend_from_slice(&0u16.to_le_bytes());
            }
            TextValue::Text => {
                body.push(KIND_TEXT);
                body.push(flags);
                body.extend_from_slice(&0u16.to_le_bytes());
                body.extend_from_slice(&id.to_le_bytes()); // value
            }
        }
        body.extend_from_slice(&id.to_le_bytes()); // display text
        prev_row = c.row;
        count += 1;
    }

    let mut out = Vec::with_capacity(HEADER_LEN + strings.bytes.len() + body.len() + 1024);
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&FLAG_GRIDLINES.to_le_bytes());
    for v in [
        0,
        rows.start,
        cols.start,
        rows.len() as u32,
        cols.len() as u32,
        0,
        0,
    ] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&(size.row_height as f32).to_le_bytes());
    out.extend_from_slice(&(size.default_col_width as f32).to_le_bytes());
    out.extend_from_slice(&strings.count.to_le_bytes());
    out.extend_from_slice(&strings.bytes);
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&style);
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&body);
    out.extend_from_slice(&0u32.to_le_bytes()); // merges
    for _ in rows.clone() {
        out.extend_from_slice(&(size.row_height as f32).to_le_bytes());
    }
    push_bits(&mut out, rows.map(|_| false));
    for c in cols.clone() {
        out.extend_from_slice(&((size.col_width)(c) as f32).to_le_bytes());
    }
    push_bits(&mut out, cols.map(|_| false));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xlsx::tile_codec::{decode_tile, DecodedValue};

    #[test]
    fn text_tiles_decode_with_the_worksheet_decoder() {
        let wide = |c: u32| if c == 1 { 20.0 } else { 9.140625 };
        let size = TextGridSize {
            row_height: 15.0,
            default_col_width: 9.140625,
            col_width: &wide,
        };
        let cells = vec![
            TextCell {
                row: 0,
                col: 0,
                text: "Tên".into(),
                align: AlignHint::Left,
            },
            TextCell {
                row: 0,
                col: 1,
                text: "1.50".into(),
                align: AlignHint::Right,
            },
            TextCell {
                row: 3,
                col: 1,
                text: "dòng\nhai".into(),
                align: AlignHint::Left,
            },
            TextCell {
                row: 9,
                col: 9,
                text: "outside".into(),
                align: AlignHint::Left,
            },
        ];
        let t = decode_tile(&encode_text_tile(cells, &size, 0..5, 0..3)).unwrap();
        assert_eq!(
            (t.row0, t.col0, t.row_count, t.col_count, t.flags),
            (0, 0, 5, 3, FLAG_GRIDLINES)
        );
        assert_eq!(t.cells.len(), 3);
        assert_eq!(t.cells[1].value, DecodedValue::Text("1.50".into()));
        assert_eq!(t.cells[1].text.as_deref(), Some("1.50"));
        assert_eq!(t.cells[1].flags & 0b11, 1);
        assert_eq!((t.cells[2].row, t.cells[2].col), (3, 1));
        assert_eq!(t.col_widths, vec![9.140625, 20.0, 9.140625]);
        assert_eq!(t.row_heights, vec![15.0; 5]);
        assert_eq!(t.styles.len(), 1);
    }
}
