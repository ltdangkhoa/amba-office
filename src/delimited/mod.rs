//! Delimited text files (CSV, TSV) read, shown, searched, edited and saved like a one-sheet
//! workbook.
//!
//! - Text ([`decode`]): a UTF-8 BOM is dropped; a UTF-16 BOM (LE or BE) decodes as UTF-16;
//!   other valid UTF-8 is used as is; anything else is Vietnamese Windows-1258, decoded and
//!   composed (NFC) so its combining tone marks read and search like typed text. The
//!   [`Decoded`] text says which encoding and BOM were found, so a save writes them back.
//!   [`ViewOptions`] names another encoding, or another one for what is not UTF-8.
//! - Delimiter ([`delimiter_for`]): that of a first line `sep=;`, as Excel writes it (the line is
//!   no row, and a save keeps it); else tab for `.tsv` and `.tab`; otherwise whichever of `,` `;`
//!   and tab is most frequent outside quotes in the first line that has any, comma on a tie. A
//!   host may override it.
//! - Records ([`Records`]): RFC 4180 quotes (`""` is a quote; delimiters and line breaks
//!   inside quotes are text), lines end at `\n`, `\r\n` or a lone `\r`, fields are trimmed unless
//!   [`ViewOptions::keep_spaces`] is set. A quote inside a field that does not start with one is
//!   a character like others. Record `n` (0-based, blank lines counted) is sheet row `n`.
//!
//! [`DelimitedView`] shows a file in a canvas grid with the same [`SheetLayout`] and text
//! tiles as a worksheet; [`crate::preview::ViewFinder::delimited_find_page`] and
//! [`DelimitedView::stats`] search and sum it. [`DelimitedDoc`] edits cells, rows and columns
//! and saves by splicing the untouched bytes. [`Typing`] (opt-in) reads numbers, percentages,
//! booleans and dates as typed values. [`to_xlsx`] and [`sheet_to_csv`] convert both ways, and
//! [`to_ods`] makes a new OpenDocument file.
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
mod encoding;
mod scan;
mod to_ods;
mod typed;
mod view;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_edit;
#[cfg(test)]
mod tests_read;
#[cfg(test)]
mod tests_typed;
#[cfg(test)]
mod tests_view;

use crate::numfmt::AlignHint;
use scan::{field, value, After, Split};

pub use convert::{sheet_to_csv, to_xlsx, to_xlsx_named, CsvExport};
pub use edit::{DelimitedDoc, EditError, LineEnding, SaveOptions};
pub use encoding::TextEncoding;
pub use to_ods::to_ods;
pub use typed::{DateOrder, TypedValue, Typing};
pub use view::{
    DelimitedView, ViewOptions, AUTO_WIDTH_ROWS, INDEX_STRIDE, MAX_COLS, MAX_FIELD_BYTES,
    SHEET_NAME,
};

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
    decode_as(bytes, None, None)
}

/// [`decode`] with the encoding `asked` for, or `legacy` for a file that is not UTF-8.
fn decode_as(bytes: Vec<u8>, asked: Option<TextEncoding>, legacy: Option<TextEncoding>) -> Decoded {
    let (encoding, bom) = encoding::sniff(&bytes, asked, legacy);
    let (text, lossy) = match (encoding, bom) {
        (TextEncoding::Utf8, 0) => match String::from_utf8(bytes) {
            Ok(text) => (text, false),
            Err(e) => encoding.decode(e.as_bytes()),
        },
        _ => encoding.decode(&bytes[bom..]),
    };
    Decoded {
        text,
        encoding,
        bom: bom > 0,
        lossy,
    }
}

/// The text of `bytes` (see [`decode`]), without the encoding found.
pub fn decode_text(bytes: Vec<u8>) -> String {
    decode(bytes).text
}

/// The lines looked at for a delimiter.
const DELIMITER_LINES: usize = 20;

/// The delimiter `text` seems to have: whichever of `,` `;` and tab is most frequent outside
/// quotes in the first line that has any (of the first 20), comma on a tie or when there is none.
pub fn detect_delimiter(text: &str) -> char {
    detect(text.as_bytes())
}

/// [`detect_delimiter`] of UTF-8 text or of a code page.
fn detect(b: &[u8]) -> char {
    let (mut comma, mut semi, mut tab, mut lines) = (0u32, 0u32, 0u32, 0);
    // A field starts here, so a quote would open it.
    let mut opens = true;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        i += 1;
        match c {
            b',' => comma += 1,
            b';' => semi += 1,
            b'\t' => tab += 1,
            b' ' => continue,
            b'\n' | b'\r' => {
                lines += 1;
                if comma + semi + tab > 0 || lines == DELIMITER_LINES {
                    break;
                }
            }
            b'"' if opens => {
                // To the closing quote; the second one of `""` opens again, which is the same.
                while i < b.len() && b[i] != b'"' {
                    i += 1;
                }
                i += 1;
                opens = b.get(i) == Some(&b'"');
                continue;
            }
            _ => {
                opens = false;
                continue;
            }
        }
        opens = true;
    }
    if semi > comma && semi > tab {
        ';'
    } else if tab > comma && tab > semi {
        '\t'
    } else {
        ','
    }
}

/// The delimiter a first line `sep=;` names and the length of the line with its end.
fn sep_line(b: &[u8]) -> Option<(char, usize)> {
    let line = b.iter().take(9).position(|c| matches!(c, b'\n' | b'\r'));
    let end = match line {
        Some(end) => end,
        None if b.len() <= 7 => b.len(),
        None => return None,
    };
    let bare = match &b[..end] {
        [b'"', inner @ .., b'"'] => inner,
        all => all,
    };
    let [s, e, p, b'=', d] = bare else {
        return None;
    };
    let named = [*s, *e, *p].eq_ignore_ascii_case(b"sep");
    let fits = matches!(*d, b'\t' | b'!'..=b'~') && !d.is_ascii_alphanumeric() && *d != b'"';
    let two = b.get(end) == Some(&b'\r') && b.get(end + 1) == Some(&b'\n');
    let next = (end + 1 + usize::from(two)).min(b.len());
    (named && fits).then_some((*d as char, next))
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

/// The delimiter as a byte. What cannot be one (a quote, a line end, not ASCII) reads as a comma.
pub(crate) fn delim_byte(delim: char) -> u8 {
    if delim.is_ascii() && !matches!(delim, '"' | '\n' | '\r') {
        delim as u8
    } else {
        b','
    }
}

/// The records of a text from a record start on, each its fields: trimmed, unless
/// [`Records::keep_spaces`] is asked for.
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
    keep_spaces: bool,
    /// Fields of a record that are given, and bytes of one.
    cols: usize,
    bytes: usize,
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
            keep_spaces: false,
            cols: usize::MAX,
            bytes: usize::MAX,
        }
    }

    /// The spaces around a field belong to it. Those outside its quotes never do.
    pub fn keep_spaces(mut self) -> Self {
        self.keep_spaces = true;
        self
    }

    /// At most the first `cols` fields of a record, and about the first `bytes` of each.
    pub fn at_most(mut self, cols: usize, bytes: usize) -> Self {
        self.cols = cols;
        self.bytes = bytes;
        self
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
        let by = Split::at(self.delim);
        let mut row = Vec::new();
        loop {
            let (s, after) = field(b, self.pos, by);
            if row.len() < self.cols {
                row.push(value(text, &s, self.keep_spaces, self.bytes));
            }
            match after {
                After::Delim => self.pos = s.end + 1,
                After::Line(next) => {
                    self.pos = next;
                    return Some(row);
                }
                After::Text => {
                    self.pos = b.len();
                    return Some(row);
                }
            }
        }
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
