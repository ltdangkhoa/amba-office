//! CSV and TSV files as one read-only sheet: the decoder, the delimiter rule and the record
//! parser. An app that shows the same file another way can use the same parts, so both number
//! rows alike.
//!
//! - Text: a UTF-8 BOM is dropped; a UTF-16 BOM (LE/BE) decodes as UTF-16; other valid UTF-8
//!   is used as is; anything else is legacy Vietnamese Windows-1258, decoded and composed (NFC)
//!   so its combining tone marks read and search like typed text.
//! - Delimiter: tab for `.tsv`/`.tab`; otherwise whichever of `,` `;` tab is most frequent on
//!   the first line, comma on a tie.
//! - Records: RFC 4180 quotes (`""` is a quote, delimiters and line breaks inside quotes are
//!   text), lines end at `\n`, `\r\n` or a lone `\r`, fields are trimmed. Record `n` (0-based,
//!   blank lines counted) is sheet row `n`.
//!
//! [`CsvView`] keeps the decoded text with a sparse index (every [`INDEX_STRIDE`]th record's
//! offset), so a tile parses only its own rows.

use std::ops::Range;
use std::path::Path;

use amba_office::numfmt::AlignHint;
use amba_office::xlsx::autofit::text_len;
use amba_office::xlsx::tile_text::{encode_text_tile, TextCell, TextGridSize};
use amba_office::xlsx::view::{
    col_width_px, AxisRun, SheetLayout, DEFAULT_COL_WIDTH, DEFAULT_ROW_HEIGHT, MAX_DIGIT_WIDTH_PX,
};
use unicode_normalization::UnicodeNormalization;

use crate::error::read_error;
use crate::SessionError;

/// Records between two index marks.
pub const INDEX_STRIDE: usize = 64;
/// Records read to size the columns.
pub const AUTO_WIDTH_ROWS: usize = 200;
/// Widest automatic column, characters.
const MAX_AUTO_WIDTH: f64 = 45.0;
/// The name of the one sheet.
pub const CSV_SHEET_NAME: &str = "Sheet 1";

/// Text of a delimited file's bytes (see the module docs).
pub fn decode_text(bytes: Vec<u8>) -> String {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF])
        || bytes.starts_with(&[0xFF, 0xFE])
        || bytes.starts_with(&[0xFE, 0xFF])
    {
        let (text, _, _) = encoding_rs::UTF_8.decode(&bytes);
        return text.into_owned();
    }
    match String::from_utf8(bytes) {
        Ok(s) => s,
        Err(e) => {
            let (text, _) = encoding_rs::WINDOWS_1258.decode_without_bom_handling(e.as_bytes());
            text.nfc().collect()
        }
    }
}

/// The delimiter of a file with extension `ext` (lowercase) and text `text`.
pub fn delimiter_for(ext: &str, text: &str) -> char {
    if ext == "tsv" || ext == "tab" {
        '\t'
    } else {
        amba_office::delimited::detect_delimiter(text)
    }
}

/// The records of `text` from byte offset `pos` (a record start), each its trimmed fields.
pub struct Records<'a> {
    text: &'a str,
    pos: usize,
    delim: u8,
}

impl<'a> Records<'a> {
    /// The records of `text` from its start.
    pub fn new(text: &'a str, delim: char) -> Self {
        Self::at(text, 0, delim)
    }

    fn at(text: &'a str, pos: usize, delim: char) -> Self {
        Self {
            text,
            pos,
            delim: if delim.is_ascii() { delim as u8 } else { b',' },
        }
    }

    /// Byte offset of the next record.
    pub fn position(&self) -> usize {
        self.pos
    }
}

impl Iterator for Records<'_> {
    type Item = Vec<String>;

    fn next(&mut self) -> Option<Vec<String>> {
        let (text, b) = (self.text, self.text.as_bytes());
        if self.pos >= b.len() {
            return None;
        }
        let mut row = Vec::new();
        let mut field = String::new();
        let mut in_quotes = false;
        let (mut start, mut i) = (self.pos, self.pos);
        while i < b.len() {
            let c = b[i];
            if c == b'"' {
                field.push_str(&text[start..i]);
                if in_quotes && b.get(i + 1) == Some(&b'"') {
                    field.push('"');
                    i += 2;
                } else {
                    in_quotes = !in_quotes;
                    i += 1;
                }
                start = i;
            } else if in_quotes {
                i += 1;
            } else if c == self.delim {
                field.push_str(&text[start..i]);
                row.push(field.trim().to_string());
                field.clear();
                i += 1;
                start = i;
            } else if c == b'\n' || c == b'\r' {
                field.push_str(&text[start..i]);
                row.push(field.trim().to_string());
                self.pos = i + if c == b'\r' && b.get(i + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                };
                return Some(row);
            } else {
                i += 1;
            }
        }
        field.push_str(&text[start..i]);
        self.pos = b.len();
        if field.is_empty() && row.is_empty() {
            return None;
        }
        row.push(field.trim().to_string());
        Some(row)
    }
}

/// Excel's General alignment of a field read from text: numbers right, the rest left.
pub fn general_align(s: &str) -> AlignHint {
    let t = s.strip_suffix('%').unwrap_or(s);
    let digits = t.trim_start_matches(['+', '-']);
    let numeric = !digits.is_empty()
        && digits.bytes().any(|b| b.is_ascii_digit())
        && digits
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'))
        && t.parse::<f64>().is_ok();
    if numeric {
        AlignHint::Right
    } else {
        AlignHint::Left
    }
}

/// A delimited file ready for the canvas grid.
pub struct CsvView {
    text: String,
    delim: char,
    /// Byte offset of records 0, [`INDEX_STRIDE`], 2 × [`INDEX_STRIDE`], …
    marks: Vec<usize>,
    /// Records up to the last one with a value.
    rows: u32,
    cols: u32,
    /// Column widths (characters) of the first columns; the rest have the default.
    widths: Vec<f64>,
}

impl CsvView {
    /// Reads `path`; a file over `max_bytes` is refused.
    pub fn open(path: &Path, max_bytes: u64) -> Result<Self, SessionError> {
        let size = std::fs::metadata(path).map_err(read_error)?.len();
        if size > max_bytes {
            return Err(SessionError::over(
                "too_large",
                format!("File too large to view: {size} bytes"),
                max_bytes,
                Some(size),
            ));
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        let text = decode_text(crate::seen::read(path).map_err(read_error)?);
        Ok(Self::from_text(text, &ext))
    }

    /// The view of `text`, from a file with extension `ext` (lowercase).
    pub fn from_text(text: String, ext: &str) -> Self {
        let delim = delimiter_for(ext, &text);
        let mut marks = Vec::new();
        let (mut rows, mut cols) = (0u32, 0u32);
        let mut lens: Vec<usize> = Vec::new();
        let mut records = Records::new(&text, delim);
        let mut n = 0usize;
        loop {
            if n.is_multiple_of(INDEX_STRIDE) {
                marks.push(records.position());
            }
            let Some(rec) = records.next() else { break };
            n += 1;
            if rec.iter().any(|f| !f.is_empty()) {
                rows = n as u32;
                cols = cols.max(rec.len() as u32);
            }
            if n <= AUTO_WIDTH_ROWS {
                lens.resize(lens.len().max(rec.len()), 0);
                for (l, f) in lens.iter_mut().zip(&rec) {
                    *l = (*l).max(text_len(f));
                }
            }
        }
        let widths = lens
            .into_iter()
            .map(|l| ((l + 2) as f64).clamp(DEFAULT_COL_WIDTH, MAX_AUTO_WIDTH))
            .collect();
        Self {
            text,
            delim,
            marks,
            rows,
            cols,
            widths,
        }
    }

    /// The delimiter found.
    pub fn delimiter(&self) -> char {
        self.delim
    }

    fn col_width(&self, col: u32) -> f64 {
        self.widths
            .get(col as usize)
            .copied()
            .unwrap_or(DEFAULT_COL_WIDTH)
    }

    /// Records `range` (0-based sheet rows), each with its row.
    pub fn rows(&self, range: Range<u32>) -> impl Iterator<Item = (u32, Vec<String>)> + '_ {
        let range = range.start.min(self.rows)..range.end.min(self.rows);
        let mark = range.start as usize / INDEX_STRIDE;
        let pos = self.marks.get(mark).copied().unwrap_or(self.text.len());
        Records::at(&self.text, pos, self.delim)
            .skip(range.start as usize - mark * INDEX_STRIDE)
            .take(range.len())
            .zip(range)
            .map(|(rec, row)| (row, rec))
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

    /// The tile of `rows` × `cols` (`amba_office::xlsx::tile_text`).
    pub fn tile(&self, rows: Range<u32>, cols: Range<u32>) -> Vec<u8> {
        let want = cols.clone();
        let cells = self.rows(rows.clone()).flat_map(move |(row, rec)| {
            let cols = want.clone();
            rec.into_iter().enumerate().filter_map(move |(c, text)| {
                let col = c as u32;
                (cols.contains(&col) && !text.is_empty()).then(|| TextCell {
                    row,
                    col,
                    align: general_align(&text),
                    text,
                })
            })
        });
        let width = |c: u32| self.col_width(c);
        let size = TextGridSize {
            row_height: DEFAULT_ROW_HEIGHT,
            default_col_width: DEFAULT_COL_WIDTH,
            col_width: &width,
        };
        encode_text_tile(cells, &size, rows, cols)
    }
}

#[cfg(test)]
#[path = "csv_view_tests.rs"]
mod tests;
