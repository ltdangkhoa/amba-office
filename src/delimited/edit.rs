//! [`DelimitedDoc`]: cell, row and column edits on a delimited file, saved by splicing.
//!
//! The document keeps the file's bytes and an index of every [`INDEX_STRIDE`]th record. Rows
//! are runs of original records and runs of new rows; an edited record is parsed once and
//! kept with each field's original text. A save copies every untouched stretch of records as
//! its original bytes in one piece and writes only the edited records, so a one-cell edit of a
//! million-row file parses one record. Column inserts and deletes touch every record and
//! rewrite each one (its untouched fields keep their original text and quotes).

use std::collections::HashMap;
use std::fmt;

use super::encoding::sniff;
use super::scan::{field, value, After, Rec, Scan, Span, Split};
use super::view::{ViewOptions, INDEX_STRIDE, MAX_FIELD_BYTES};
use super::{delim_byte, detect, sep_line, TextEncoding};

/// The line end of a record.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineEnding {
    /// `\n`.
    Lf,
    /// `\r\n`.
    CrLf,
    /// A lone `\r`.
    Cr,
}

impl LineEnding {
    /// The characters.
    pub fn as_str(self) -> &'static str {
        match self {
            LineEnding::Lf => "\n",
            LineEnding::CrLf => "\r\n",
            LineEnding::Cr => "\r",
        }
    }

    fn of(bytes: &[u8]) -> Option<LineEnding> {
        match bytes {
            b"\n" => Some(LineEnding::Lf),
            b"\r\n" => Some(LineEnding::CrLf),
            b"\r" => Some(LineEnding::Cr),
            _ => None,
        }
    }
}

/// The start of a saved file that is looked at for the delimiter it suggests.
const HEAD_BYTES: usize = 64 * 1024;

/// Why an edit or a save failed.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditError {
    /// A character the target encoding cannot write. `row` and `col` locate it
    /// when it is in an edited field. Save as UTF-8 instead ([`SaveOptions::utf8_bom`]).
    Unencodable {
        /// The character.
        ch: char,
        /// Its row, when known.
        row: Option<u32>,
        /// Its column, when known.
        col: Option<u32>,
    },
    /// A row or column past what the operation allows.
    OutOfRange,
    /// The field holds more than [`MAX_FIELD_BYTES`]: a grid shows its start only, so what is
    /// typed over it would lose the rest.
    TooLong,
}

impl EditError {
    /// Stable key for a localized message.
    pub fn code(&self) -> &'static str {
        match self {
            EditError::Unencodable { .. } => "delimited_unencodable",
            EditError::OutOfRange => "delimited_out_of_range",
            EditError::TooLong => "delimited_too_long",
        }
    }
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EditError::Unencodable { ch, .. } => {
                write!(f, "the encoding cannot write {ch:?} (U+{:04X})", *ch as u32)
            }
            EditError::OutOfRange => f.write_str("the row or column is out of range"),
            EditError::TooLong => f.write_str("the field is too long to be replaced"),
        }
    }
}

impl std::error::Error for EditError {}

/// How [`DelimitedDoc::save_with`] writes the file. Default: as it was read.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SaveOptions {
    /// The encoding; `None` keeps the file's.
    pub encoding: Option<TextEncoding>,
    /// Write a byte order mark; `None` keeps the file's choice.
    pub bom: Option<bool>,
}

impl SaveOptions {
    /// UTF-8 with a BOM: every character can be written, and Excel reads it as UTF-8.
    pub fn utf8_bom() -> SaveOptions {
        SaveOptions {
            encoding: Some(TextEncoding::Utf8),
            bom: Some(true),
        }
    }

    /// Sets [`SaveOptions::encoding`].
    pub fn with_encoding(mut self, encoding: TextEncoding) -> SaveOptions {
        self.encoding = Some(encoding);
        self
    }

    /// Sets [`SaveOptions::bom`].
    pub fn with_bom(mut self, bom: bool) -> SaveOptions {
        self.bom = Some(bom);
        self
    }
}

/// One field of an edited record: its value, and its original text while unchanged.
#[derive(Clone, Debug, PartialEq)]
struct Field {
    value: String,
    /// The bytes of the field in the file (quotes and spaces included); `None` once set.
    raw: Option<Vec<u8>>,
    /// The original field was quoted (a new value keeps the quotes).
    quoted: bool,
}

impl Field {
    fn new(value: String) -> Field {
        Field {
            value,
            raw: None,
            quoted: false,
        }
    }
}

/// A column insert or delete, applied to original records at save.
#[derive(Clone, Copy, Debug)]
enum ColOp {
    Insert { at: u32, n: u32 },
    Delete { at: u32, n: u32 },
}

fn apply_col_op(fields: &mut Vec<Field>, op: ColOp) {
    match op {
        ColOp::Insert { at, n } => {
            let at = at as usize;
            if at < fields.len() {
                fields.splice(at..at, (0..n).map(|_| Field::new(String::new())));
            }
        }
        ColOp::Delete { at, n } => {
            let at = (at as usize).min(fields.len());
            let end = (at + n as usize).min(fields.len());
            fields.drain(at..end);
        }
    }
}

/// Rows of the document in order.
#[derive(Clone, Debug)]
enum Run {
    /// Original records `first..first + len`.
    Orig { first: u32, len: u32 },
    /// New rows.
    New(Vec<Vec<Field>>),
}

impl Run {
    fn len(&self) -> u32 {
        match self {
            Run::Orig { len, .. } => *len,
            Run::New(rows) => rows.len() as u32,
        }
    }
}

/// A delimited file open for editing: set cells, insert and delete rows and columns, save in
/// the file's encoding, BOM, delimiter and line ending. Rows are records (blank lines
/// counted), as [`super::DelimitedView`] numbers them.
///
/// ```
/// use amba_office::delimited::{DelimitedDoc, ViewOptions};
///
/// let mut doc = DelimitedDoc::open(b"id;name\r\n1;\"An\"\r\n2;B\r\n".to_vec(), &ViewOptions::default());
/// doc.set_cell(1, 1, "Ân; Bình").unwrap();
/// doc.insert_rows(3, 1).unwrap();
/// doc.set_cell(3, 0, "3").unwrap();
/// let out = String::from_utf8(doc.save().unwrap()).unwrap();
/// assert_eq!(out, "id;name\r\n1;\"Ân; Bình\"\r\n2;B\r\n3\r\n");
/// ```
#[derive(Clone, Debug)]
pub struct DelimitedDoc {
    /// The body after the BOM, ASCII-compatible: the file's own bytes (UTF-8 or a code page),
    /// or the UTF-8 text of a UTF-16 file.
    raw: Vec<u8>,
    /// What `raw` is in: `encoding`, or UTF-8.
    raw_in: TextEncoding,
    keep_spaces: bool,
    encoding: TextEncoding,
    bom: bool,
    delim: char,
    line_ending: LineEnding,
    /// Byte offset of original records 0, [`INDEX_STRIDE`], …
    marks: Vec<usize>,
    /// Where the first record starts, after a line that names the delimiter.
    first: usize,
    records: u32,
    /// The original file ends with a line end (or is empty).
    trailing_eol: bool,
    /// The last field has a quote that is never closed: whatever is written after it needs it closed.
    unclosed: bool,
    runs: Vec<Run>,
    /// Original records edited, parsed with every column op so far applied.
    edited: HashMap<u32, Vec<Field>>,
    col_ops: Vec<ColOp>,
    modified: bool,
    /// The delimiter is the one the first lines suggest, not one that was named.
    found: bool,
}

impl DelimitedDoc {
    /// Opens a file's bytes. The delimiter comes from [`ViewOptions::delimiter`], else the
    /// name and first line, as [`super::DelimitedView`] reads it.
    pub fn open(bytes: Vec<u8>, opts: &ViewOptions) -> DelimitedDoc {
        let (encoding, bom_len) = sniff(&bytes, opts.encoding, opts.legacy_encoding);
        let (raw, raw_in) = if encoding.is_utf16() {
            let text = encoding.decode(&bytes[bom_len..]).0;
            (text.into_bytes(), TextEncoding::Utf8)
        } else {
            let mut bytes = bytes;
            bytes.drain(..bom_len);
            (bytes, encoding)
        };
        let (delim, first) = opts.begin(&raw_in.ascii_view(&raw));
        let found = opts.finds_delimiter() && first == 0;
        let by = Split {
            delim: delim_byte(delim),
            pair: raw_in.pair(),
        };
        let mut marks = Vec::new();
        let mut n = 0u32;
        let mut line_ending = None;
        let mut last: Option<Rec> = None;
        let mut scan = Scan::new(&raw, first, by);
        loop {
            if (n as usize).is_multiple_of(INDEX_STRIDE) {
                marks.push(scan.position());
            }
            let Some(rec) = scan.next() else { break };
            if line_ending.is_none() {
                line_ending = LineEnding::of(&raw[rec.end..rec.next]);
            }
            last = Some(rec);
            n += 1;
        }
        // A file that is only a line `sep=;` has its line end there.
        let line_ending = line_ending.or_else(|| {
            let sep = &raw[..first];
            let text = sep.iter().rposition(|b| !matches!(b, b'\r' | b'\n'))?;
            LineEnding::of(&sep[text + 1..])
        });
        let trailing_eol = last.is_none_or(|r| r.next > r.end);
        let unclosed = last.is_some_and(|r| {
            let mut at = r.start;
            loop {
                let (s, after) = field(&raw, at, by);
                match after {
                    After::Delim => at = s.end + 1,
                    _ => return never_closed(&s),
                }
            }
        });
        DelimitedDoc {
            raw,
            raw_in,
            keep_spaces: opts.keep_spaces,
            encoding,
            bom: bom_len > 0,
            delim,
            line_ending: line_ending.unwrap_or(LineEnding::CrLf),
            marks,
            first,
            records: n,
            trailing_eol,
            unclosed,
            runs: if n > 0 {
                vec![Run::Orig { first: 0, len: n }]
            } else {
                Vec::new()
            },
            edited: HashMap::new(),
            col_ops: Vec::new(),
            modified: false,
            found,
        }
    }

    /// The delimiter.
    pub fn delimiter(&self) -> char {
        self.delim
    }

    /// The encoding the file was read in (and is saved in by default).
    pub fn encoding(&self) -> TextEncoding {
        self.encoding
    }

    /// The file starts with a BOM.
    pub fn bom(&self) -> bool {
        self.bom
    }

    /// The line end of the file's first record (CRLF when it has none): new records use it.
    pub fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    /// Rows (records, blank ones counted).
    pub fn row_count(&self) -> u32 {
        self.runs.iter().map(Run::len).sum()
    }

    /// Original records parsed and kept (tests).
    #[cfg(test)]
    pub(super) fn edited_len(&self) -> usize {
        self.edited.len()
    }

    /// Something was changed since the file was opened.
    pub fn is_modified(&self) -> bool {
        self.modified
    }

    /// The run holding row `row` and the row's offset in it.
    fn locate(&self, row: u32) -> Option<(usize, u32)> {
        let mut at = row;
        for (i, run) in self.runs.iter().enumerate() {
            if at < run.len() {
                return Some((i, at));
            }
            at -= run.len();
        }
        None
    }

    fn split(&self) -> Split {
        Split {
            delim: delim_byte(self.delim),
            pair: self.raw_in.pair(),
        }
    }

    /// Byte range of original record `k`: start, end of fields, next record.
    fn record(&self, k: u32) -> Option<Rec> {
        let mark = k as usize / INDEX_STRIDE;
        let pos = *self.marks.get(mark)?;
        Scan::new(&self.raw, pos, self.split()).nth(k as usize - mark * INDEX_STRIDE)
    }

    /// Byte offset where original record `k` starts (the end for `k` = record count).
    fn offset(&self, k: u32) -> usize {
        if k >= self.records {
            return self.raw.len();
        }
        self.record(k).map_or(self.raw.len(), |r| r.start)
    }

    /// The text of raw bytes.
    fn text_of(&self, bytes: &[u8]) -> String {
        self.raw_in.decode(bytes).0
    }

    /// Original record `k` parsed, with the column ops so far.
    fn parse(&self, k: u32) -> Vec<Field> {
        let Some(r) = self.record(k) else {
            return Vec::new();
        };
        let mut fields = self.split_fields(&self.raw[r.start..r.end]);
        for &op in &self.col_ops {
            apply_col_op(&mut fields, op);
        }
        fields
    }

    /// The fields of row `row` (as it reads now).
    fn fields(&self, row: u32) -> Option<Vec<Field>> {
        let (i, off) = self.locate(row)?;
        Some(match &self.runs[i] {
            Run::New(rows) => rows[off as usize].clone(),
            Run::Orig { first, .. } => {
                let k = first + off;
                match self.edited.get(&k) {
                    Some(f) => f.clone(),
                    None => self.parse(k),
                }
            }
        })
    }

    /// The fields of row `row`, as [`super::Records`] reads them.
    pub fn row(&self, row: u32) -> Option<Vec<String>> {
        Some(self.fields(row)?.into_iter().map(|f| f.value).collect())
    }

    /// The field at (`row`, `col`); `None` past the rows or the record's fields.
    pub fn cell(&self, row: u32, col: u32) -> Option<String> {
        self.fields(row)?
            .into_iter()
            .nth(col as usize)
            .map(|f| f.value)
    }

    /// The editable fields of row `row`.
    fn fields_mut(&mut self, row: u32) -> Option<&mut Vec<Field>> {
        let (i, off) = self.locate(row)?;
        let k = match self.runs[i] {
            Run::Orig { first, .. } => first + off,
            Run::New(_) => {
                return match &mut self.runs[i] {
                    Run::New(rows) => rows.get_mut(off as usize),
                    Run::Orig { .. } => None,
                };
            }
        };
        if !self.edited.contains_key(&k) {
            let fields = self.parse(k);
            self.edited.insert(k, fields);
        }
        self.edited.get_mut(&k)
    }

    /// Sets the field at (`row`, `col`) to `value` (trimmed, unless spaces are kept). A row
    /// past the last one adds rows; a column past the record's last field adds empty fields.
    /// Rows and columns stop at 2^20 past the end ([`EditError::OutOfRange`]).
    /// A field longer than [`MAX_FIELD_BYTES`] is not replaced ([`EditError::TooLong`]).
    pub fn set_cell(&mut self, row: u32, col: u32, value: &str) -> Result<(), EditError> {
        if col >= 1 << 20 {
            return Err(EditError::OutOfRange);
        }
        let count = self.row_count();
        if row >= count {
            if row - count >= 1 << 20 {
                return Err(EditError::OutOfRange);
            }
            self.insert_rows(count, row - count + 1)?;
        }
        let keep_spaces = self.keep_spaces;
        let fields = self.fields_mut(row).ok_or(EditError::OutOfRange)?;
        while fields.len() <= col as usize {
            fields.push(Field::new(String::new()));
        }
        let f = &mut fields[col as usize];
        let value = if keep_spaces { value } else { value.trim() };
        if f.value != value && f.value.len() > MAX_FIELD_BYTES {
            return Err(EditError::TooLong);
        }
        if f.value != value {
            f.value = value.to_string();
            f.raw = None;
        }
        self.modified = true;
        Ok(())
    }

    /// Inserts `n` empty rows before row `at` (`at` = row count appends).
    pub fn insert_rows(&mut self, at: u32, n: u32) -> Result<(), EditError> {
        let count = self.row_count();
        if at > count {
            return Err(EditError::OutOfRange);
        }
        if n == 0 {
            return Ok(());
        }
        let new = Run::New((0..n).map(|_| Vec::new()).collect());
        match self.locate(at) {
            None => match self.runs.last_mut() {
                Some(Run::New(rows)) => rows.extend((0..n).map(|_| Vec::new())),
                _ => self.runs.push(new),
            },
            Some((i, 0)) => self.runs.insert(i, new),
            Some((i, off)) => {
                let tail = self.split_run(i, off);
                self.runs.splice(i + 1..i + 1, [new, tail]);
            }
        }
        self.modified = true;
        Ok(())
    }

    /// Cuts run `i` at offset `off`: the run keeps `..off`, the rest is returned.
    fn split_run(&mut self, i: usize, off: u32) -> Run {
        match &mut self.runs[i] {
            Run::Orig { first, len } => {
                let tail = Run::Orig {
                    first: *first + off,
                    len: *len - off,
                };
                *len = off;
                tail
            }
            Run::New(rows) => Run::New(rows.split_off(off as usize)),
        }
    }

    /// Deletes rows `at..at + n` (cut to the rows there are).
    pub fn delete_rows(&mut self, at: u32, n: u32) -> Result<(), EditError> {
        let count = self.row_count();
        if at >= count {
            return Err(EditError::OutOfRange);
        }
        let end = at.saturating_add(n).min(count);
        let mut out = Vec::with_capacity(self.runs.len() + 1);
        let mut row = 0u32;
        for run in std::mem::take(&mut self.runs) {
            let len = run.len();
            let (a, b) = (at.max(row), end.min(row + len));
            if a >= b {
                out.push(run);
            } else {
                let (keep_head, keep_tail) = (a - row, row + len - b);
                match run {
                    Run::Orig { first, .. } => {
                        for k in first + keep_head..first + len - keep_tail {
                            self.edited.remove(&k);
                        }
                        if keep_head > 0 {
                            out.push(Run::Orig {
                                first,
                                len: keep_head,
                            });
                        }
                        if keep_tail > 0 {
                            out.push(Run::Orig {
                                first: first + len - keep_tail,
                                len: keep_tail,
                            });
                        }
                    }
                    Run::New(mut rows) => {
                        rows.drain(keep_head as usize..(len - keep_tail) as usize);
                        if !rows.is_empty() {
                            out.push(Run::New(rows));
                        }
                    }
                }
            }
            row += len;
        }
        self.runs = out;
        self.modified = true;
        Ok(())
    }

    /// Inserts `n` empty columns before column `at` in every record that reaches it.
    pub fn insert_cols(&mut self, at: u32, n: u32) -> Result<(), EditError> {
        self.col_op(ColOp::Insert { at, n })
    }

    /// Deletes columns `at..at + n` of every record.
    pub fn delete_cols(&mut self, at: u32, n: u32) -> Result<(), EditError> {
        self.col_op(ColOp::Delete { at, n })
    }

    fn col_op(&mut self, op: ColOp) -> Result<(), EditError> {
        let (ColOp::Insert { at, n } | ColOp::Delete { at, n }) = op;
        if at >= 1 << 20 || n >= 1 << 20 {
            return Err(EditError::OutOfRange);
        }
        if n == 0 {
            return Ok(());
        }
        for fields in self.edited.values_mut() {
            apply_col_op(fields, op);
        }
        for run in &mut self.runs {
            if let Run::New(rows) = run {
                for fields in rows {
                    apply_col_op(fields, op);
                }
            }
        }
        self.col_ops.push(op);
        self.modified = true;
        Ok(())
    }

    /// The file's bytes with the edits, in the encoding, BOM, delimiter and line ending it
    /// was read with. [`EditError::Unencodable`] when an edited field holds a character
    /// Windows-1258 cannot write; nothing is replaced silently.
    pub fn save(&self) -> Result<Vec<u8>, EditError> {
        self.save_with(&SaveOptions::default())
    }

    /// [`DelimitedDoc::save`] in another encoding or BOM choice. Untouched records are
    /// copied as they are when the encoding stays, transcoded otherwise.
    ///
    /// An edited document keeps its delimiter when it is read again. Where a typed field would
    /// suggest another one, the fields typed with a comma, a semicolon or a tab get quotes. Where
    /// the first row has become `sep=;`, a line that names the real delimiter goes before it.
    pub fn save_with(&self, opts: &SaveOptions) -> Result<Vec<u8>, EditError> {
        let (mut out, start) = self.write(opts, false)?;
        if !self.modified || self.first > 0 {
            return Ok(out);
        }
        let target = opts.encoding.unwrap_or(self.encoding);
        let begins = |out: &[u8]| {
            let body = &out[start..];
            target.decode(&body[..body.len().min(HEAD_BYTES)]).0
        };
        if self.found && detect(begins(&out).as_bytes()) != self.delim {
            out = self.write(opts, true)?.0;
        }
        if sep_line(begins(&out).as_bytes()).is_some() {
            let mut line = Writer {
                out: Vec::new(),
                target,
                raw_in: self.raw_in,
                cr: false,
                quote: false,
            };
            let eol = self.line_ending.as_str();
            line.text(&format!("sep={}{eol}", self.delim), None)?;
            out.splice(start..start, line.out);
        }
        Ok(out)
    }

    /// The file and where its text starts, after the BOM. `quote`: typed fields with any character
    /// that could be a delimiter are in quotes.
    fn write(&self, opts: &SaveOptions, quote: bool) -> Result<(Vec<u8>, usize), EditError> {
        let target = opts.encoding.unwrap_or(self.encoding);
        let bom = opts.bom.unwrap_or(self.bom);
        let mut w = Writer {
            out: Vec::with_capacity(self.raw.len() + 4),
            target,
            raw_in: self.raw_in,
            cr: false,
            quote,
        };
        if bom {
            match target {
                TextEncoding::Utf8 => w.out.extend_from_slice(b"\xEF\xBB\xBF"),
                TextEncoding::Utf16Le => w.out.extend_from_slice(&[0xFF, 0xFE]),
                TextEncoding::Utf16Be => w.out.extend_from_slice(&[0xFE, 0xFF]),
                _ => {}
            }
        }
        let start = w.out.len();
        w.raw(&self.raw[..self.first])?;
        self.splice(&mut w)?;
        Ok((w.out, start))
    }

    /// The records with the edits into `w`: untouched stretches as their original bytes,
    /// edited and new records as text.
    fn splice(&self, w: &mut Writer) -> Result<(), EditError> {
        let eol = self.line_ending.as_str();
        let mut row = 0u32;
        // The last thing written was a record, or the `sep=` line, without a line end.
        let sep = self.raw[..self.first].last();
        let mut open = sep.is_some_and(|b| !matches!(b, b'\n' | b'\r'));
        w.cr = sep == Some(&b'\r');
        // The last record written is a new row, its line end not written yet.
        let mut new_pending = false;
        let rewrite_all = !self.col_ops.is_empty();
        for (i, run) in self.runs.iter().enumerate() {
            match run {
                Run::New(rows) => {
                    for fields in rows {
                        if open || new_pending {
                            w.line_end(eol)?;
                        }
                        w.begin(is_blank(fields) && eol == "\n")?;
                        self.write_fields(w, row, fields)?;
                        open = false;
                        new_pending = true;
                        row += 1;
                    }
                }
                Run::Orig { first, len } => {
                    if new_pending {
                        w.line_end(eol)?;
                        new_pending = false;
                    }
                    let (first, end) = (*first, first + len);
                    let mut k = first;
                    while k < end {
                        // The untouched stretch k..stop is copied in one piece.
                        let mut stop = k;
                        if !rewrite_all {
                            while stop < end && !self.edited.contains_key(&stop) {
                                stop += 1;
                            }
                        }
                        if open {
                            w.line_end(eol)?;
                        }
                        if stop > k {
                            let chunk = &self.raw[self.offset(k)..self.offset(stop)];
                            w.begin(chunk.first() == Some(&b'\n'))?;
                            w.raw(chunk)?;
                            w.cr = chunk.last() == Some(&b'\r');
                            open = !matches!(chunk.last(), Some(b'\n' | b'\r'));
                            let more = self.runs[i + 1..].iter().any(|run| run.len() > 0);
                            if self.unclosed && stop == self.records && more {
                                w.text("\"", None)?;
                                w.cr = false;
                                open = true;
                            }
                            row += stop - k;
                            k = stop;
                            continue;
                        }
                        let Some(r) = self.record(k) else { break };
                        let fields = match self.edited.get(&k) {
                            Some(f) => f.clone(),
                            None => self.parse(k),
                        };
                        let end = &self.raw[r.end..r.next];
                        w.begin(is_blank(&fields) && end == b"\n")?;
                        self.write_fields(w, row, &fields)?;
                        w.raw(end)?;
                        w.cr = end == b"\r";
                        open = r.next == r.end;
                        row += 1;
                        k += 1;
                    }
                }
            }
        }
        // New rows at the end of a file that ended with a line end (or was empty) end with
        // one too; after a file that ended without, they end the same way.
        if new_pending && self.trailing_eol {
            w.text(eol, None)?;
        }
        Ok(())
    }

    /// `fields` as record `row` (no line end). Those that were not set keep their bytes, also bytes
    /// that are no character in the file's encoding.
    fn write_fields(&self, w: &mut Writer, row: u32, fields: &[Field]) -> Result<(), EditError> {
        let mut text = String::new();
        for (i, f) in fields.iter().enumerate() {
            if i > 0 {
                w.text(self.delim.encode_utf8(&mut [0; 4]), None)?;
            }
            let at = Some((row, i as u32));
            // Half a character at the end of a record: a delimiter behind it could be its other half.
            let joins = |raw: &[u8]| {
                let half = || {
                    w.raw_in
                        .decode(raw)
                        .0
                        .ends_with(char::REPLACEMENT_CHARACTER)
                };
                let last = raw.last().copied().unwrap_or(0);
                i + 1 < fields.len() && (w.raw_in.pair())(last, delim_byte(self.delim)) && half()
            };
            match &f.raw {
                Some(raw) if w.target == w.raw_in && joins(raw) => {
                    return Err(EditError::Unencodable {
                        ch: char::REPLACEMENT_CHARACTER,
                        row: Some(row),
                        col: Some(i as u32),
                    });
                }
                Some(raw) if w.target == w.raw_in => w.out.extend_from_slice(raw),
                Some(raw) => w.text(&w.raw_in.decode(raw).0, at)?,
                None if f.quoted
                    || needs_quotes(&f.value, self.delim)
                    || (w.quote && f.value.contains([',', ';', '\t'])) =>
                {
                    text.clear();
                    quote_into(&mut text, &f.value);
                    w.text(&text, at)?;
                }
                None => w.text(&f.value, at)?,
            }
        }
        Ok(())
    }

    /// The fields of one record (no line end), each with its original bytes.
    fn split_fields(&self, record: &[u8]) -> Vec<Field> {
        let by = Split::at(delim_byte(self.delim));
        let mut out = Vec::new();
        let mut at = 0;
        loop {
            let (s, after) = field(record, at, self.split());
            let raw = &record[s.start..s.end];
            let text = self.text_of(raw);
            let whole = field(text.as_bytes(), 0, by).0;
            let mut raw = raw.to_vec();
            if never_closed(&s) {
                raw.push(b'"');
            }
            out.push(Field {
                value: value(&text, &whole, self.keep_spaces, usize::MAX),
                raw: Some(raw),
                quoted: whole.inner.is_some(),
            });
            match after {
                After::Delim => at = s.end + 1,
                _ => return out,
            }
        }
    }
}

/// The output of a save in its target encoding.
struct Writer {
    out: Vec<u8>,
    target: TextEncoding,
    /// What the document's own bytes are in.
    raw_in: TextEncoding,
    /// See [`DelimitedDoc::write`].
    quote: bool,
    /// The record before ends with a lone `\r`.
    cr: bool,
}

impl Writer {
    /// Before a record; `lf`: nothing is in it, and a `\n` ends it. After a lone `\r` the two would be
    /// one line end, and the record would be gone.
    fn begin(&mut self, lf: bool) -> Result<(), EditError> {
        if std::mem::take(&mut self.cr) && lf {
            self.text("\n", None)?;
        }
        Ok(())
    }

    fn line_end(&mut self, eol: &str) -> Result<(), EditError> {
        self.cr = eol == "\r";
        self.text(eol, None)
    }

    /// Bytes of the document's own body (its raw encoding).
    fn raw(&mut self, bytes: &[u8]) -> Result<(), EditError> {
        if self.target == self.raw_in {
            self.out.extend_from_slice(bytes);
            return Ok(());
        }
        self.text(&self.raw_in.decode(bytes).0, None)
    }

    /// Text; `at` is the cell it comes from, to locate a character the target cannot write.
    fn text(&mut self, text: &str, at: Option<(u32, u32)>) -> Result<(), EditError> {
        self.target
            .encode_into(text, &mut self.out)
            .map_err(|ch| EditError::Unencodable {
                ch,
                row: at.map(|(row, _)| row),
                col: at.map(|(_, col)| col),
            })
    }
}

/// The record writes nothing but its line end.
fn is_blank(fields: &[Field]) -> bool {
    match fields {
        [] => true,
        [f] => f
            .raw
            .as_ref()
            .map_or(f.value.is_empty() && !f.quoted, Vec::is_empty),
        _ => false,
    }
}

/// The field starts with a quote, and the file ends before the next one.
fn never_closed(s: &Span) -> bool {
    s.inner.is_some_and(|(_, to)| to == s.end)
}

/// The field needs quotes to read back as written.
pub(crate) fn needs_quotes(value: &str, delim: char) -> bool {
    value.contains([delim, '"', '\r', '\n'])
}

/// `value` in quotes, its quotes doubled.
pub(crate) fn quote_into(out: &mut String, value: &str) {
    out.push('"');
    for ch in value.chars() {
        if ch == '"' {
            out.push('"');
        }
        out.push(ch);
    }
    out.push('"');
}
