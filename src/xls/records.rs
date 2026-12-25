//! BIFF8 record stream: records with their CONTINUE parts joined, and a byte cursor that
//! reads the string forms of [MS-XLS] 2.5.293–2.5.296 across those joins.

use super::XlsError;

pub const CONTINUE: u16 = 0x003C;

/// One record. `breaks` are the offsets in `data` where a CONTINUE record began; a string's
/// character array that crosses one restarts with a fresh option byte there.
pub struct Record<'a> {
    pub id: u16,
    pub data: std::borrow::Cow<'a, [u8]>,
    pub breaks: Vec<usize>,
}

impl Record<'_> {
    /// The record with its own copy of the bytes.
    pub fn into_owned(self) -> Record<'static> {
        Record {
            id: self.id,
            data: std::borrow::Cow::Owned(self.data.into_owned()),
            breaks: self.breaks,
        }
    }
}

/// Iterates the records of a stream from `start`, joining CONTINUE records onto the record
/// before them.
pub struct Records<'a> {
    stream: &'a [u8],
    pos: usize,
}

impl<'a> Records<'a> {
    pub fn new(stream: &'a [u8], start: usize) -> Self {
        Self { stream, pos: start }
    }

    fn header(&self, at: usize) -> Option<(u16, usize)> {
        let h = self.stream.get(at..at + 4)?;
        Some((
            u16::from_le_bytes([h[0], h[1]]),
            u16::from_le_bytes([h[2], h[3]]) as usize,
        ))
    }
}

impl<'a> Iterator for Records<'a> {
    type Item = Result<Record<'a>, XlsError>;

    fn next(&mut self) -> Option<Self::Item> {
        let pos = self.pos;
        let (id, len) = self.header(pos)?;
        let Some(body) = self.stream.get(pos + 4..pos + 4 + len) else {
            self.pos = self.stream.len();
            return Some(Err(XlsError::Corrupt(format!(
                "record 0x{id:04X} runs past the end"
            ))));
        };
        self.pos = pos + 4 + len;
        let mut data = std::borrow::Cow::Borrowed(body);
        let mut breaks = Vec::new();
        while let Some((CONTINUE, clen)) = self.header(self.pos) {
            let Some(more) = self.stream.get(self.pos + 4..self.pos + 4 + clen) else {
                break;
            };
            breaks.push(data.len());
            data.to_mut().extend_from_slice(more);
            self.pos += 4 + clen;
        }
        Some(Ok(Record { id, data, breaks }))
    }
}

/// Little-endian reader over a record body. Reads past the end yield zeros and set `short`,
/// so a truncated record decodes to defaults instead of panicking.
pub struct Cursor<'r> {
    pub data: &'r [u8],
    pub pos: usize,
    breaks: &'r [usize],
    pub short: bool,
}

impl<'r> Cursor<'r> {
    pub fn new(data: &'r [u8]) -> Self {
        Self {
            data,
            pos: 0,
            breaks: &[],
            short: false,
        }
    }

    pub fn of(rec: &'r Record<'_>) -> Self {
        Self {
            data: &rec.data,
            pos: 0,
            breaks: &rec.breaks,
            short: false,
        }
    }

    pub fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    pub fn bytes(&mut self, n: usize) -> &'r [u8] {
        let start = self.pos.min(self.data.len());
        let end = (self.pos + n).min(self.data.len());
        if end - start < n {
            self.short = true;
        }
        self.pos += n;
        &self.data[start..end]
    }

    pub fn skip(&mut self, n: usize) {
        self.pos += n;
        if self.pos > self.data.len() {
            self.short = true;
        }
    }

    fn array<const N: usize>(&mut self) -> [u8; N] {
        let mut out = [0u8; N];
        let b = self.bytes(N);
        out[..b.len()].copy_from_slice(b);
        out
    }

    pub fn u8(&mut self) -> u8 {
        self.array::<1>()[0]
    }
    pub fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.array())
    }
    pub fn i16(&mut self) -> i16 {
        i16::from_le_bytes(self.array())
    }
    pub fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.array())
    }
    pub fn i32(&mut self) -> i32 {
        i32::from_le_bytes(self.array())
    }
    pub fn f64(&mut self) -> f64 {
        f64::from_le_bytes(self.array())
    }

    /// ShortXLUnicodeString: 8-bit count, option byte, characters.
    pub fn short_string(&mut self) -> String {
        let cch = self.u8() as usize;
        let flags = self.u8();
        self.chars(cch, flags & 1 != 0)
    }

    /// XLUnicodeString: 16-bit count, option byte, characters.
    pub fn string16(&mut self) -> String {
        let cch = self.u16() as usize;
        let flags = self.u8();
        self.chars(cch, flags & 1 != 0)
    }

    /// XLUnicodeRichExtendedString (SST entries): text plus its formatting runs as
    /// (character index, BIFF font index) pairs. Phonetic data is skipped.
    pub fn rich_string(&mut self) -> (String, Vec<(u16, u16)>) {
        let cch = self.u16() as usize;
        let flags = self.u8();
        let runs = if flags & 0x08 != 0 {
            self.u16() as usize
        } else {
            0
        };
        let ext = if flags & 0x04 != 0 {
            self.i32().max(0) as usize
        } else {
            0
        };
        let text = self.chars(cch, flags & 1 != 0);
        let runs = (0..runs).map(|_| (self.u16(), self.u16())).collect();
        self.skip(ext);
        (text, runs)
    }

    /// `cch` characters, compressed (Latin-1) or UTF-16LE. A CONTINUE boundary inside the
    /// array restarts it with a new option byte that may switch the width.
    pub fn chars(&mut self, cch: usize, mut wide: bool) -> String {
        let mut units: Vec<u16> = Vec::with_capacity(cch);
        if cch > 0 && self.breaks.binary_search(&self.pos).is_ok() {
            wide = self.u8() & 1 != 0;
        }
        while units.len() < cch {
            if self.pos >= self.data.len() {
                self.short = true;
                break;
            }
            let limit = self
                .breaks
                .get(self.breaks.partition_point(|&b| b <= self.pos))
                .copied()
                .unwrap_or(self.data.len());
            let width = if wide { 2 } else { 1 };
            let fit = ((limit - self.pos) / width).min(cch - units.len());
            for _ in 0..fit {
                units.push(if wide { self.u16() } else { self.u8() as u16 });
            }
            if units.len() < cch && self.pos == limit && limit < self.data.len() {
                wide = self.u8() & 1 != 0;
            } else if fit == 0 {
                self.short = true;
                break;
            }
        }
        String::from_utf16_lossy(&units)
    }
}
