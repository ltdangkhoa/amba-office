//! Delimited text files (CSV, TSV) read, shown, searched, edited and saved like a one-sheet
//! workbook.
//!
//! - Text ([`decode`]): a UTF-8 BOM is dropped; a UTF-16 BOM (LE or BE) decodes as UTF-16;
//!   other valid UTF-8 is used as is; anything else is Vietnamese Windows-1258, decoded and
//!   composed (NFC) so its combining tone marks read and search like typed text. The
//!   [`Decoded`] text says which encoding and BOM were found, so a save writes them back.
//! - Delimiter ([`delimiter_for`]): tab for `.tsv` and `.tab`; otherwise whichever of `,` `;`
//!   and tab is most frequent on the first line, comma on a tie. A host may override it.
//! - Records ([`Records`]): RFC 4180 quotes (`""` is a quote; delimiters and line breaks
//!   inside quotes are text), lines end at `\n`, `\r\n` or a lone `\r`, fields are trimmed.
//!   Record `n` (0-based, blank lines counted) is sheet row `n`.
//!
//! [`DelimitedView`] shows a file in a canvas grid with the same [`SheetLayout`] and text
//! tiles as a worksheet; [`crate::preview::ViewFinder::delimited_find_page`] and
//! [`DelimitedView::stats`] search and sum it. [`DelimitedDoc`] edits cells, rows and columns
//! and saves by splicing the untouched bytes. [`Typing`] (opt-in) reads numbers, percentages,
//! booleans and dates as typed values. [`to_xlsx`] and [`sheet_to_csv`] convert both ways.
//!
//! ```
//! use amba_office::delimited::{DelimitedView, ViewOptions};
//!
//! let bytes = "Tên;Số\nAn;1,5\n".as_bytes().to_vec();
//! let view = DelimitedView::open(bytes, &ViewOptions::named("bảng.csv"));
//! assert_eq!(view.delimiter(), ';');
//! assert_eq!(view.layout().last_row, Some(1));
//! assert_eq!(view.cell(1, 1).as_deref(), Some("1,5"));
//! ```
//!
//! [`SheetLayout`]: crate::xlsx::view::SheetLayout

mod convert;
mod edit;
mod scan;
mod typed;
mod view;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_edit;
#[cfg(test)]
mod tests_typed;
#[cfg(test)]
mod tests_view;

use unicode_normalization::UnicodeNormalization;

use crate::numfmt::AlignHint;

pub use convert::{sheet_to_csv, to_xlsx, CsvExport};
pub use edit::{DelimitedDoc, EditError, LineEnding, SaveOptions};
pub use typed::{DateOrder, TypedValue, Typing};
pub use view::{DelimitedView, ViewOptions, AUTO_WIDTH_ROWS, INDEX_STRIDE, SHEET_NAME};

/// The text encoding a delimited file was read in (and is written back in).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextEncoding {
    /// UTF-8 (with or without a BOM).
    Utf8,
    /// UTF-16 little-endian (read only with its BOM).
    Utf16Le,
    /// UTF-16 big-endian (read only with its BOM).
    Utf16Be,
    /// Vietnamese Windows-1258: the reading of any file that is not valid UTF-8.
    Windows1258,
}

/// The text of a delimited file's bytes and how it was stored ([`decode`]).
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoded {
    /// The text, without its BOM.
    pub text: String,
    /// The encoding found.
    pub encoding: TextEncoding,
    /// The file starts with a byte order mark.
    pub bom: bool,
    /// Some bytes did not decode and were replaced with U+FFFD (a file with a BOM whose
    /// bytes do not follow it).
    pub lossy: bool,
}

/// The text of a delimited file's bytes (see the module docs) and the encoding and BOM found.
///
/// ```
/// use amba_office::delimited::{decode, TextEncoding};
///
/// // "Tiếng Việt" in Windows-1258, tone marks as combining characters.
/// let d = decode(b"Ti\xEA\xECng Vi\xEA\xF2t".to_vec());
/// assert_eq!((d.text.as_str(), d.encoding, d.bom), ("Tiếng Việt", TextEncoding::Windows1258, false));
/// ```
pub fn decode(bytes: Vec<u8>) -> Decoded {
    if let Some((enc, _)) = encoding_rs::Encoding::for_bom(&bytes) {
        let encoding = if enc == encoding_rs::UTF_16LE {
            TextEncoding::Utf16Le
        } else if enc == encoding_rs::UTF_16BE {
            TextEncoding::Utf16Be
        } else {
            TextEncoding::Utf8
        };
        let (text, _, lossy) = encoding_rs::UTF_8.decode(&bytes);
        return Decoded {
            text: text.into_owned(),
            encoding,
            bom: true,
            lossy,
        };
    }
    match String::from_utf8(bytes) {
        Ok(text) => Decoded {
            text,
            encoding: TextEncoding::Utf8,
            bom: false,
            lossy: false,
        },
        Err(e) => Decoded {
            text: decode_1258(e.as_bytes()),
            encoding: TextEncoding::Windows1258,
            bom: false,
            lossy: false,
        },
    }
}

/// The text of `bytes` (see [`decode`]), without the encoding found.
pub fn decode_text(bytes: Vec<u8>) -> String {
    decode(bytes).text
}

/// Windows-1258 bytes as NFC text.
pub(crate) fn decode_1258(bytes: &[u8]) -> String {
    let (text, _) = encoding_rs::WINDOWS_1258.decode_without_bom_handling(bytes);
    text.nfc().collect()
}

/// The encoding [`decode`] would find for `bytes`, without decoding them: a BOM, else a UTF-8
/// check of the whole input (fast), else Windows-1258. Also the BOM's length.
pub(crate) fn sniff_encoding(bytes: &[u8]) -> (TextEncoding, usize) {
    if let Some((enc, len)) = encoding_rs::Encoding::for_bom(bytes) {
        let e = if enc == encoding_rs::UTF_16LE {
            TextEncoding::Utf16Le
        } else if enc == encoding_rs::UTF_16BE {
            TextEncoding::Utf16Be
        } else {
            TextEncoding::Utf8
        };
        return (e, len);
    }
    if std::str::from_utf8(bytes).is_ok() {
        (TextEncoding::Utf8, 0)
    } else {
        (TextEncoding::Windows1258, 0)
    }
}

/// The delimiter of a file whose first line is in `text`: whichever of `,` `;` and tab is
/// most frequent on the first line (lines end at `\n`; a `\r` before it is ignored), comma
/// on a tie or when none appears.
pub fn detect_delimiter(text: &str) -> char {
    let first = text.lines().next().unwrap_or("");
    let count = |d: char| first.chars().filter(|&c| c == d).count();
    let (comma, semi, tab) = (count(','), count(';'), count('\t'));
    if semi > comma && semi > tab {
        ';'
    } else if tab > comma && tab > semi {
        '\t'
    } else {
        ','
    }
}

/// The delimiter of a file with extension `ext` (any case, no dot) and text `text`: tab for
/// `tsv` and `tab`, else [`detect_delimiter`].
pub fn delimiter_for(ext: &str, text: &str) -> char {
    if ext.eq_ignore_ascii_case("tsv") || ext.eq_ignore_ascii_case("tab") {
        '\t'
    } else {
        detect_delimiter(text)
    }
}

/// The lowercase extension of a file name (`""` when none).
pub(crate) fn ext_of(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    match base.rsplit_once('.') {
        Some((_, e)) => e.to_ascii_lowercase(),
        None => String::new(),
    }
}

/// The delimiter as a byte (a non-ASCII delimiter reads as a comma).
pub(crate) fn delim_byte(delim: char) -> u8 {
    if delim.is_ascii() {
        delim as u8
    } else {
        b','
    }
}

/// The records of `text` from byte offset `pos` (a record start), each its trimmed fields.
///
/// ```
/// use amba_office::delimited::Records;
///
/// let recs: Vec<Vec<String>> = Records::new("a; \"b;\"\"c\"\"\"\r\n\rd", ';').collect();
/// assert_eq!(recs, vec![vec!["a".to_string(), "b;\"c\"".into()], vec!["".into()], vec!["d".into()]]);
/// ```
pub struct Records<'a> {
    text: &'a str,
    pos: usize,
    delim: u8,
}

impl<'a> Records<'a> {
    /// The records of `text`, split at `delim`.
    pub fn new(text: &'a str, delim: char) -> Self {
        Self::at(text, 0, delim)
    }

    /// The records from byte offset `pos` on (a record start, or the end).
    pub fn at(text: &'a str, pos: usize, delim: char) -> Self {
        Self {
            text,
            pos: pos.min(text.len()),
            delim: delim_byte(delim),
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

/// Excel's General alignment of a field read as text: numbers (and percentages) right, the
/// rest left. `1,5` is text here: no locale is applied.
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
