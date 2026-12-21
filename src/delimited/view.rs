//! [`DelimitedView`]: a delimited file in a canvas grid, with the layout and text tiles of a
//! worksheet.

use std::ops::Range;

use super::scan::Scan;
use super::typed::{TypedValue, Typing};
use super::{
    decode, decode_1258, delim_byte, delimiter_for, ext_of, general_align, sniff_encoding, Decoded,
    Records, TextEncoding,
};
use crate::numfmt::AlignHint;
use crate::xlsx::autofit::text_len;
use crate::xlsx::tile_text::{encode_typed_text_tile, TextCell, TextGridSize, TextValue};
use crate::xlsx::view::{
    col_width_px, AxisRun, HeadLayout, SheetLayout, DEFAULT_COL_WIDTH, DEFAULT_ROW_HEIGHT,
    MAX_DIGIT_WIDTH_PX,
};

/// Records between two marks of the view's index.
pub const INDEX_STRIDE: usize = 64;
/// Records read to size the columns.
pub const AUTO_WIDTH_ROWS: usize = 200;
/// Widest automatic column, characters.
const MAX_AUTO_WIDTH: f64 = 45.0;
/// The one sheet's name.
pub const SHEET_NAME: &str = "Sheet 1";
/// Bytes a head read decodes first; doubled until it holds the rows asked.
const HEAD_FIRST_BYTES: usize = 64 << 10;

/// How a [`DelimitedView`] reads its file.
#[non_exhaustive]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewOptions {
    /// The file name or extension (`report.tsv`, `tsv`): `.tsv` and `.tab` are tab-delimited.
    pub name: Option<String>,
    /// The delimiter, instead of the one the name and first line suggest.
    pub delimiter: Option<char>,
    /// Read numbers, percentages, booleans and dates as values ([`Typing`]). Default off:
    /// every field is text.
    pub typing: Option<Typing>,
}

impl ViewOptions {
    /// Options for a file named `name`.
    pub fn named(name: &str) -> ViewOptions {
        ViewOptions {
            name: Some(name.to_string()),
            ..ViewOptions::default()
        }
    }

    /// Sets [`ViewOptions::delimiter`].
    pub fn with_delimiter(mut self, delimiter: char) -> ViewOptions {
        self.delimiter = Some(delimiter);
        self
    }

    /// Sets [`ViewOptions::typing`].
    pub fn with_typing(mut self, typing: Typing) -> ViewOptions {
        self.typing = Some(typing);
        self
    }

    fn delimiter_of(&self, text: &str) -> char {
        self.delimiter
            .unwrap_or_else(|| delimiter_for(&ext_of(self.name.as_deref().unwrap_or("")), text))
    }
}

/// A delimited file ready for a canvas grid: the decoded text and a sparse index (the offset
/// of every [`INDEX_STRIDE`]th record), so a tile parses only its own rows. Memory is the
/// text plus 8 bytes per [`INDEX_STRIDE`] records, whatever the number of cells.
///
/// The grid is one sheet ([`SHEET_NAME`]) with default row heights, the first columns sized
/// to their text, gridlines, nothing frozen; rows run to the last record with a value and
/// columns to the widest such record.
#[derive(Clone, Debug)]
pub struct DelimitedView {
    text: String,
    encoding: TextEncoding,
    bom: bool,
    delim: char,
    typing: Option<Typing>,
    /// Byte offset of records 0, [`INDEX_STRIDE`], 2 × [`INDEX_STRIDE`], …
    marks: Vec<usize>,
    /// Records in the text (blank ones counted).
    records: usize,
    /// Records up to the last one with a value.
    rows: u32,
    cols: u32,
    /// Column widths (characters) of the first columns; the rest have the default.
    widths: Vec<f64>,
    /// Rows read of a head ([`DelimitedView::head`]); `None` when the whole file is read.
    rows_read: Option<u32>,
}

impl DelimitedView {
    /// The view of a file's bytes: decoded ([`super::decode`]) and indexed in one pass. A host
    /// caps the size it opens (for example with a [`crate::preview::Limits`] value).
    pub fn open(bytes: Vec<u8>, opts: &ViewOptions) -> DelimitedView {
        DelimitedView::from_decoded(decode(bytes), opts)
    }

    /// The view of text already decoded.
    pub fn from_decoded(d: Decoded, opts: &ViewOptions) -> DelimitedView {
        let delim = opts.delimiter_of(&d.text);
        let mut v = DelimitedView::index(d.text, delim);
        v.encoding = d.encoding;
        v.bom = d.bom;
        v.typing = opts.typing;
        v
    }

    /// The view of `text` from a file with extension `ext` (no dot), every field text.
    pub fn from_text(text: String, ext: &str) -> DelimitedView {
        let delim = delimiter_for(ext, &text);
        DelimitedView::index(text, delim)
    }

    /// The first rows of a file, for a grid's first screen while the whole file is read on
    /// another thread ([`DelimitedView::open`]): at least `rows` records and at least
    /// [`AUTO_WIDTH_ROWS`] (fewer when the file has fewer), decoded from the start of `bytes` only. [`DelimitedView::complete`] is false
    /// unless the head is the whole file; its [`DelimitedView::head_layout`] is marked
    /// partial, and its tiles of rows below [`DelimitedView::rows_read`] equal the whole
    /// file's (the encoding is checked over all of `bytes` first, a fast pass).
    pub fn head(bytes: &[u8], opts: &ViewOptions, rows: u32) -> DelimitedView {
        // At least the rows that size the columns, so the head's widths are the file's.
        let rows = rows.max(AUTO_WIDTH_ROWS as u32);
        let (encoding, bom_len) = sniff_encoding(bytes);
        let body = &bytes[bom_len..];
        let mut take = HEAD_FIRST_BYTES.min(body.len());
        loop {
            let whole = take >= body.len();
            let text = prefix_text(body, take, encoding, whole);
            let delim = opts.delimiter_of(&text);
            let mut v = if whole {
                DelimitedView::index(text, delim)
            } else {
                // The last record of a cut prefix may be cut too: it is left out.
                let mut scan = Scan::new(text.as_bytes(), 0, delim_byte(delim));
                let mut starts = Vec::new();
                for r in scan.by_ref() {
                    starts.push(r.start);
                }
                if starts.len() <= rows as usize {
                    take = take.saturating_mul(2).min(body.len());
                    continue;
                }
                let keep = starts.len() - 1;
                let mut text = text;
                text.truncate(starts[keep]);
                let mut v = DelimitedView::index(text, delim);
                v.rows_read = Some(keep as u32);
                v
            };
            v.encoding = encoding;
            v.bom = bom_len > 0;
            v.typing = opts.typing;
            return v;
        }
    }

    /// Indexes `text` split at `delim`.
    fn index(text: String, delim: char) -> DelimitedView {
        let mut marks = Vec::new();
        let (mut rows, mut cols) = (0u32, 0u32);
        let mut n = 0usize;
        let mut scan = Scan::new(text.as_bytes(), 0, delim_byte(delim)).values();
        loop {
            if n.is_multiple_of(INDEX_STRIDE) {
                marks.push(scan.position());
            }
            let Some(rec) = scan.next() else { break };
            n += 1;
            if rec.has_value {
                rows = n.min(u32::MAX as usize) as u32;
                cols = cols.max(rec.fields);
            }
        }
        let mut lens: Vec<usize> = Vec::new();
        for rec in Records::new(&text, delim).take(AUTO_WIDTH_ROWS) {
            lens.resize(lens.len().max(rec.len()), 0);
            for (l, f) in lens.iter_mut().zip(&rec) {
                *l = (*l).max(text_len(f));
            }
        }
        let widths = lens
            .into_iter()
            .map(|l| ((l + 2) as f64).clamp(DEFAULT_COL_WIDTH, MAX_AUTO_WIDTH))
            .collect();
        DelimitedView {
            text,
            encoding: TextEncoding::Utf8,
            bom: false,
            delim,
            typing: None,
            marks,
            records: n,
            rows,
            cols,
            widths,
            rows_read: None,
        }
    }

    /// The delimiter.
    pub fn delimiter(&self) -> char {
        self.delim
    }

    /// The encoding the file was read in.
    pub fn encoding(&self) -> TextEncoding {
        self.encoding
    }

    /// The file starts with a byte order mark.
    pub fn bom(&self) -> bool {
        self.bom
    }

    /// The typing of fields, if on.
    pub fn typing(&self) -> Option<Typing> {
        self.typing
    }

    /// The decoded text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Records in the text, blank ones counted (rows past the last value included).
    pub fn record_count(&self) -> usize {
        self.records
    }

    /// The whole file is read (not a [`DelimitedView::head`] that stopped early).
    pub fn complete(&self) -> bool {
        self.rows_read.is_none()
    }

    /// Rows read of a partial head (exclusive end); `None` when complete.
    pub fn rows_read(&self) -> Option<u32> {
        self.rows_read
    }

    /// Marks in the index (tests).
    #[cfg(test)]
    pub(crate) fn index_len(&self) -> usize {
        self.marks.len()
    }

    /// Rows with a value up to the last one (the grid's row count).
    pub fn row_count(&self) -> u32 {
        self.rows
    }

    /// Columns of the widest record with a value.
    pub fn col_count(&self) -> u32 {
        self.cols
    }

    fn col_width(&self, col: u32) -> f64 {
        self.widths
            .get(col as usize)
            .copied()
            .unwrap_or(DEFAULT_COL_WIDTH)
    }

    /// Byte offset of the record of sheet row `row` and the records to skip after it.
    fn seek(&self, row: u32) -> (usize, usize) {
        let mark = row as usize / INDEX_STRIDE;
        let pos = self.marks.get(mark).copied().unwrap_or(self.text.len());
        (pos, row as usize - mark * INDEX_STRIDE)
    }

    /// Records of sheet rows `range` (0-based, cut to the grid's rows), each with its row.
    pub fn rows(&self, range: Range<u32>) -> impl Iterator<Item = (u32, Vec<String>)> + '_ {
        let range = range.start.min(self.rows)..range.end.min(self.rows);
        let (pos, skip) = self.seek(range.start);
        Records::at(&self.text, pos, self.delim)
            .skip(skip)
            .take(range.len())
            .zip(range)
            .map(|(rec, row)| (row, rec))
    }

    /// The field at (`row`, `col`), 0-based; `None` past the grid or the record.
    pub fn cell(&self, row: u32, col: u32) -> Option<String> {
        self.rows(row..row.saturating_add(1))
            .next()
            .and_then(|(_, mut rec)| {
                (col < rec.len() as u32).then(|| rec.swap_remove(col as usize))
            })
    }

    /// The typed value of a field under the view's typing ([`TypedValue::Text`] when off).
    pub fn value_of(&self, field: &str) -> TypedValue {
        match &self.typing {
            Some(t) => t.type_field(field),
            None => TypedValue::Text,
        }
    }

    /// The grid's geometry: default rows, auto-sized first columns, gridlines, nothing frozen.
    pub fn layout(&self) -> SheetLayout {
        let mut cols: Vec<AxisRun> = Vec::new();
        for (c, &w) in self.widths.iter().enumerate() {
            if w == DEFAULT_COL_WIDTH {
                continue;
            }
            match cols.last_mut() {
                Some(r) if r.last + 1 == c as u32 && r.size == w => r.last = c as u32,
                _ => cols.push(AxisRun {
                    first: c as u32,
                    last: c as u32,
                    size: w,
                    hidden: false,
                }),
            }
        }
        SheetLayout {
            last_row: self.rows.checked_sub(1),
            last_col: self.cols.checked_sub(1),
            default_row_height: DEFAULT_ROW_HEIGHT,
            default_col_width: DEFAULT_COL_WIDTH,
            default_col_width_px: col_width_px(DEFAULT_COL_WIDTH, MAX_DIGIT_WIDTH_PX),
            max_digit_width: MAX_DIGIT_WIDTH_PX,
            rows_hidden_by_default: false,
            rows: Vec::new(),
            cols,
            frozen: None,
            show_grid_lines: true,
            zoom: None,
            merges: Vec::new(),
        }
    }

    /// [`DelimitedView::layout`] marked complete or partial, as a worksheet head's
    /// ([`crate::xlsx::view::SheetHead::layout`]): the same JSON for a grid.
    pub fn head_layout(&self) -> HeadLayout {
        HeadLayout {
            complete: self.complete(),
            rows_read: self.rows_read,
            layout: self.layout(),
        }
    }

    /// The text tile of `rows` × `cols` ([`crate::xlsx::tile_text`]): every non-empty field
    /// a text cell aligned as Excel's General aligns it; with [`ViewOptions::typing`], typed
    /// fields are number or boolean cells (numbers right, booleans centred) that still show
    /// the field as written.
    pub fn tile(&self, rows: Range<u32>, cols: Range<u32>) -> Vec<u8> {
        let want = cols.clone();
        let cells = self.rows(rows.clone()).flat_map(move |(row, rec)| {
            let cols = want.clone();
            rec.into_iter().enumerate().filter_map(move |(c, text)| {
                let col = c as u32;
                if !cols.contains(&col) || text.is_empty() {
                    return None;
                }
                let (align, value) = self.align_value(&text);
                Some((
                    TextCell {
                        row,
                        col,
                        align,
                        text,
                    },
                    value,
                ))
            })
        });
        let width = |c: u32| self.col_width(c);
        let size = TextGridSize {
            row_height: DEFAULT_ROW_HEIGHT,
            default_col_width: DEFAULT_COL_WIDTH,
            col_width: &width,
        };
        encode_typed_text_tile(cells, &size, rows, cols)
    }

    /// The alignment and tile value of a non-empty field.
    fn align_value(&self, text: &str) -> (AlignHint, TextValue) {
        let Some(t) = &self.typing else {
            return (general_align(text), TextValue::Text);
        };
        match t.type_field(text) {
            TypedValue::Bool(b) => (AlignHint::Center, TextValue::Bool(b)),
            v => match v.number() {
                Some(n) => (AlignHint::Right, TextValue::Number(n)),
                None => (AlignHint::Left, TextValue::Text),
            },
        }
    }
}

/// The text of the first `take` bytes of `body` (after the BOM) in `encoding`, cut at a
/// character boundary unless `whole`.
fn prefix_text(body: &[u8], take: usize, encoding: TextEncoding, whole: bool) -> String {
    let take = if whole { body.len() } else { take };
    match encoding {
        TextEncoding::Utf8 => {
            let part = &body[..take];
            // A character cut at the end falls in the last record, which a cut head drops.
            String::from_utf8_lossy(part).into_owned()
        }
        TextEncoding::Windows1258 => decode_1258(&body[..take]),
        TextEncoding::Utf16Le | TextEncoding::Utf16Be => {
            let le = encoding == TextEncoding::Utf16Le;
            if whole {
                let enc = if le {
                    encoding_rs::UTF_16LE
                } else {
                    encoding_rs::UTF_16BE
                };
                return enc.decode_without_bom_handling(body).0.into_owned();
            }
            let mut units: Vec<u16> = body[..take & !1]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| {
                    if le {
                        u16::from_le_bytes([p[0], p[1]])
                    } else {
                        u16::from_be_bytes([p[0], p[1]])
                    }
                })
                .collect();
            if units.last().is_some_and(|u| (0xD800..0xDC00).contains(u)) {
                units.pop();
            }
            String::from_utf16_lossy(&units)
        }
    }
}
