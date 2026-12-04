//! BIFF12 record framing ([MS-XLSB] 2.1.4): a record is a type (1–2 bytes, seven bits each,
//! high bit = more), a size (1–4 bytes, same scheme) and a body. [`Records`] walks a part and
//! checks the BEGIN/END nesting; [`put_record`] writes one record back, so a part can be
//! re-encoded record by record. [`Rd`] reads the little-endian fields of a body.

use std::ops::Range;

use super::XlsbError;

/// Deepest BEGIN/END nesting accepted.
pub(crate) const MAX_DEPTH: usize = 64;
/// Most records read from one part.
pub(crate) const MAX_RECORDS: usize = 20_000_000;
/// Largest record type (two 7-bit groups).
pub(crate) const MAX_TYPE: u16 = 0x3FFF;
/// Largest body size (four 7-bit groups).
pub(crate) const MAX_SIZE: usize = (1 << 28) - 1;

/// Record types read by name in this module and the converter.
#[allow(missing_docs)]
pub(crate) mod rt {
    pub const ROW_HDR: u16 = 0x0000;
    pub const CELL_BLANK: u16 = 0x0001;
    pub const CELL_RK: u16 = 0x0002;
    pub const CELL_ERROR: u16 = 0x0003;
    pub const CELL_BOOL: u16 = 0x0004;
    pub const CELL_REAL: u16 = 0x0005;
    pub const CELL_ST: u16 = 0x0006;
    pub const CELL_ISST: u16 = 0x0007;
    pub const FMLA_STRING: u16 = 0x0008;
    pub const FMLA_NUM: u16 = 0x0009;
    pub const FMLA_BOOL: u16 = 0x000A;
    pub const FMLA_ERROR: u16 = 0x000B;
    pub const SHORT_BLANK: u16 = 0x000C;
    pub const SHORT_RK: u16 = 0x000D;
    pub const SHORT_ERROR: u16 = 0x000E;
    pub const SHORT_BOOL: u16 = 0x000F;
    pub const SHORT_REAL: u16 = 0x0010;
    pub const SHORT_ST: u16 = 0x0011;
    pub const SHORT_ISST: u16 = 0x0012;
    pub const SST_ITEM: u16 = 0x0013;
    pub const NAME: u16 = 0x0027;
    pub const FONT: u16 = 0x002B;
    pub const FMT: u16 = 0x002C;
    pub const FILL: u16 = 0x002D;
    pub const BORDER: u16 = 0x002E;
    pub const XF: u16 = 0x002F;
    pub const STYLE: u16 = 0x0030;
    pub const COL_INFO: u16 = 0x003C;
    pub const CELL_RSTRING: u16 = 0x003E;
    pub const BEGIN_SHEET: u16 = 0x0081;
    pub const END_SHEET: u16 = 0x0082;
    pub const BEGIN_BOOK: u16 = 0x0083;
    pub const END_BOOK: u16 = 0x0084;
    pub const BEGIN_WS_VIEWS: u16 = 0x0085;
    pub const END_WS_VIEWS: u16 = 0x0086;
    pub const BEGIN_BOOK_VIEWS: u16 = 0x0087;
    pub const END_BOOK_VIEWS: u16 = 0x0088;
    pub const BEGIN_WS_VIEW: u16 = 0x0089;
    pub const END_WS_VIEW: u16 = 0x008A;
    pub const BEGIN_BUNDLE_SHS: u16 = 0x008F;
    pub const END_BUNDLE_SHS: u16 = 0x0090;
    pub const BEGIN_SHEET_DATA: u16 = 0x0091;
    pub const END_SHEET_DATA: u16 = 0x0092;
    pub const WS_PROP: u16 = 0x0093;
    pub const WS_DIM: u16 = 0x0094;
    pub const PANE: u16 = 0x0097;
    pub const SEL: u16 = 0x0098;
    pub const WB_PROP: u16 = 0x0099;
    pub const BUNDLE_SH: u16 = 0x009C;
    pub const CALC_PROP: u16 = 0x009D;
    pub const BOOK_VIEW: u16 = 0x009E;
    pub const BEGIN_SST: u16 = 0x009F;
    pub const END_SST: u16 = 0x00A0;
    pub const MERGE_CELL: u16 = 0x00B0;
    pub const BEGIN_MERGE_CELLS: u16 = 0x00B1;
    pub const END_MERGE_CELLS: u16 = 0x00B2;
    pub const BEGIN_STYLE_SHEET: u16 = 0x0116;
    pub const END_STYLE_SHEET: u16 = 0x0117;
    pub const BEGIN_EXTERNALS: u16 = 0x0161;
    pub const END_EXTERNALS: u16 = 0x0162;
    pub const SUP_SELF: u16 = 0x0165;
    pub const SUP_SAME: u16 = 0x0166;
    pub const BEGIN_SUP_BOOK: u16 = 0x0168;
    pub const EXTERN_SHEET: u16 = 0x016A;
    pub const BEGIN_COL_INFOS: u16 = 0x0186;
    pub const END_COL_INFOS: u16 = 0x0187;
    pub const ARR_FMLA: u16 = 0x01AA;
    pub const SHR_FMLA: u16 = 0x01AB;
    pub const BEGIN_COLOR_PALETTE: u16 = 0x01D9;
    pub const END_COLOR_PALETTE: u16 = 0x01DA;
    pub const INDEXED_COLOR: u16 = 0x01DB;
    pub const WS_FMT_INFO: u16 = 0x01E5;
    pub const HLINK: u16 = 0x01EE;
    pub const BEGIN_FILLS: u16 = 0x025B;
    pub const END_FILLS: u16 = 0x025C;
    pub const BEGIN_FONTS: u16 = 0x0263;
    pub const END_FONTS: u16 = 0x0264;
    pub const BEGIN_BORDERS: u16 = 0x0265;
    pub const END_BORDERS: u16 = 0x0266;
    pub const BEGIN_FMTS: u16 = 0x0267;
    pub const END_FMTS: u16 = 0x0268;
    pub const BEGIN_CELL_XFS: u16 = 0x0269;
    pub const END_CELL_XFS: u16 = 0x026A;
    pub const BEGIN_STYLES: u16 = 0x026B;
    pub const END_STYLES: u16 = 0x026C;
    pub const BEGIN_CELL_STYLE_XFS: u16 = 0x0272;
    pub const END_CELL_STYLE_XFS: u16 = 0x0273;
}

/// BEGIN/END pairs whose nesting is checked. Every other record is flat.
const PAIRS: [(u16, u16); 24] = [
    (0x0023, 0x0024), // FRT
    (0x0025, 0x0026), // AC
    (rt::BEGIN_SHEET, rt::END_SHEET),
    (rt::BEGIN_BOOK, rt::END_BOOK),
    (rt::BEGIN_WS_VIEWS, rt::END_WS_VIEWS),
    (rt::BEGIN_BOOK_VIEWS, rt::END_BOOK_VIEWS),
    (rt::BEGIN_WS_VIEW, rt::END_WS_VIEW),
    (0x008B, 0x008C), // chart sheet views
    (0x008D, 0x008E), // chart sheet view
    (rt::BEGIN_BUNDLE_SHS, rt::END_BUNDLE_SHS),
    (rt::BEGIN_SHEET_DATA, rt::END_SHEET_DATA),
    (rt::BEGIN_SST, rt::END_SST),
    (rt::BEGIN_MERGE_CELLS, rt::END_MERGE_CELLS),
    (rt::BEGIN_STYLE_SHEET, rt::END_STYLE_SHEET),
    (rt::BEGIN_EXTERNALS, rt::END_EXTERNALS),
    (rt::BEGIN_COL_INFOS, rt::END_COL_INFOS),
    (rt::BEGIN_COLOR_PALETTE, rt::END_COLOR_PALETTE),
    (rt::BEGIN_FILLS, rt::END_FILLS),
    (rt::BEGIN_FONTS, rt::END_FONTS),
    (rt::BEGIN_BORDERS, rt::END_BORDERS),
    (rt::BEGIN_FMTS, rt::END_FMTS),
    (rt::BEGIN_CELL_XFS, rt::END_CELL_XFS),
    (rt::BEGIN_STYLES, rt::END_STYLES),
    (rt::BEGIN_CELL_STYLE_XFS, rt::END_CELL_STYLE_XFS),
];

fn end_of(begin: u16) -> Option<u16> {
    PAIRS.iter().find(|p| p.0 == begin).map(|p| p.1)
}

fn is_end(t: u16) -> bool {
    PAIRS.iter().any(|p| p.1 == t)
}

/// Whether the converter reads (or structurally understands) a record type. Every other
/// record is opaque: dropped by the conversion and counted in the ledger.
pub(crate) fn known(t: u16) -> bool {
    use rt::*;
    matches!(t, 0x0000..=0x0013)
        || PAIRS.iter().any(|p| p.0 == t || p.1 == t)
        || matches!(
            t,
            NAME | FONT
                | FMT
                | FILL
                | BORDER
                | XF
                | STYLE
                | COL_INFO
                | CELL_RSTRING
                | WS_PROP
                | WS_DIM
                | PANE
                | SEL
                | WB_PROP
                | BUNDLE_SH
                | CALC_PROP
                | BOOK_VIEW
                | MERGE_CELL
                | SUP_SELF
                | SUP_SAME
                | BEGIN_SUP_BOOK
                | EXTERN_SHEET
                | ARR_FMLA
                | SHR_FMLA
                | INDEXED_COLOR
                | WS_FMT_INFO
        )
}

/// One record of a part: its type, where its header and body sit in the part, how many
/// BEGIN records enclose it, and its position in the part.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Record {
    pub rt: u16,
    pub header: Range<usize>,
    pub body: Range<usize>,
    pub depth: usize,
    pub index: usize,
}

/// Iterates the records of a part. Yields an error (and then stops) on a truncated header
/// or body, a mismatched END, nesting deeper than [`MAX_DEPTH`], more than [`MAX_RECORDS`]
/// records, or BEGIN records left open at the end.
pub(crate) struct Records<'a> {
    data: &'a [u8],
    pos: usize,
    stack: Vec<u16>,
    index: usize,
    done: bool,
}

impl<'a> Records<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            stack: Vec::new(),
            index: 0,
            done: false,
        }
    }

    fn fail(&mut self, why: String) -> Option<Result<Record, XlsbError>> {
        self.done = true;
        Some(Err(XlsbError::Corrupt(why)))
    }

    fn byte(&mut self) -> Option<u8> {
        let b = *self.data.get(self.pos)?;
        self.pos += 1;
        Some(b)
    }
}

impl Iterator for Records<'_> {
    type Item = Result<Record, XlsbError>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let start = self.pos;
        if start >= self.data.len() {
            self.done = true;
            return match self.stack.last() {
                Some(open) => self.fail(format!("record 0x{open:04X} is never closed")),
                None => None,
            };
        }
        if self.index >= MAX_RECORDS {
            return self.fail("too many records".into());
        }
        let Some(b0) = self.byte() else {
            return self.fail("truncated record type".into());
        };
        let mut t = (b0 & 0x7F) as u16;
        if b0 & 0x80 != 0 {
            match self.byte() {
                Some(b1) if b1 & 0x80 == 0 => t |= (b1 as u16) << 7,
                _ => return self.fail(format!("bad record type at {start}")),
            }
        }
        let mut size = 0usize;
        for i in 0..4 {
            let Some(b) = self.byte() else {
                return self.fail(format!("truncated record size at {start}"));
            };
            size |= ((b & 0x7F) as usize) << (7 * i);
            if b & 0x80 == 0 {
                break;
            }
            if i == 3 {
                return self.fail(format!("bad record size at {start}"));
            }
        }
        let body_start = self.pos;
        let Some(body_end) = body_start
            .checked_add(size)
            .filter(|&e| e <= self.data.len())
        else {
            return self.fail(format!("record 0x{t:04X} runs past the end"));
        };
        self.pos = body_end;
        if is_end(t) {
            match self.stack.pop() {
                Some(open) if end_of(open) == Some(t) => {}
                _ => return self.fail(format!("unbalanced end record 0x{t:04X}")),
            }
        }
        let depth = self.stack.len();
        if end_of(t).is_some() {
            if self.stack.len() >= MAX_DEPTH {
                return self.fail("records nested too deep".into());
            }
            self.stack.push(t);
        }
        let index = self.index;
        self.index += 1;
        Some(Ok(Record {
            rt: t,
            header: start..body_start,
            body: body_start..body_end,
            depth,
            index,
        }))
    }
}

/// Every record of a part, or the first framing error.
// Read by the BIFF12 save gate (BIN13 step 2) and the tests.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn all(data: &[u8]) -> Result<Vec<Record>, XlsbError> {
    Records::new(data).collect()
}

/// Appends one record. Panics when `t` is over [`MAX_TYPE`] or `body` over [`MAX_SIZE`]
/// bytes (callers write their own records, never input-sized ones unchecked).
pub(crate) fn put_record(out: &mut Vec<u8>, t: u16, body: &[u8]) {
    assert!(t <= MAX_TYPE && body.len() <= MAX_SIZE, "record too large");
    if t < 0x80 {
        out.push(t as u8);
    } else {
        out.push((t & 0x7F) as u8 | 0x80);
        out.push((t >> 7) as u8);
    }
    let mut n = body.len();
    loop {
        let b = (n & 0x7F) as u8;
        n >>= 7;
        if n == 0 {
            out.push(b);
            break;
        }
        out.push(b | 0x80);
    }
    out.extend_from_slice(body);
}

/// Little-endian reader over a record body. Reading past the end yields zeros and sets
/// `short`, which callers check once after reading a record.
pub(crate) struct Rd<'a> {
    data: &'a [u8],
    pos: usize,
    pub short: bool,
}

impl<'a> Rd<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            short: false,
        }
    }

    pub(crate) fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    pub(crate) fn bytes(&mut self, n: usize) -> &'a [u8] {
        match self
            .pos
            .checked_add(n)
            .and_then(|e| self.data.get(self.pos..e))
        {
            Some(s) => {
                self.pos += n;
                s
            }
            None => {
                self.short = true;
                self.pos = self.data.len();
                &[]
            }
        }
    }

    fn arr<const N: usize>(&mut self) -> [u8; N] {
        let mut a = [0u8; N];
        let b = self.bytes(N);
        if b.len() == N {
            a.copy_from_slice(b);
        }
        a
    }

    pub(crate) fn skip(&mut self, n: usize) {
        self.bytes(n);
    }
    pub(crate) fn u8(&mut self) -> u8 {
        self.arr::<1>()[0]
    }
    pub(crate) fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.arr())
    }
    pub(crate) fn i16(&mut self) -> i16 {
        i16::from_le_bytes(self.arr())
    }
    pub(crate) fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.arr())
    }
    pub(crate) fn i32(&mut self) -> i32 {
        i32::from_le_bytes(self.arr())
    }
    pub(crate) fn f64(&mut self) -> f64 {
        f64::from_le_bytes(self.arr())
    }

    /// `cch` UTF-16 code units.
    pub(crate) fn utf16(&mut self, cch: usize) -> String {
        let raw = self.bytes(cch.saturating_mul(2));
        let units: Vec<u16> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| u16::from_le_bytes(*p))
            .collect();
        String::from_utf16_lossy(&units)
    }

    /// XLWideString: a 32-bit character count and UTF-16 text.
    pub(crate) fn wide(&mut self) -> String {
        let cch = self.u32() as usize;
        self.utf16(cch)
    }

    /// XLNullableWideString: `None` for the count 0xFFFFFFFF.
    pub(crate) fn nullable_wide(&mut self) -> Option<String> {
        let cch = self.u32();
        (cch != u32::MAX).then(|| self.utf16(cch as usize))
    }
}
