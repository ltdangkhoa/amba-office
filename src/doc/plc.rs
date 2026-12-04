//! Little-endian reads that never panic, and the generic PLC ([MS-DOC] 2.2.2): `n + 1`
//! positions followed by `n` fixed-size data elements, where `n` is derived from the byte
//! length (never trusted from a count field).

use super::DocError;

pub(super) fn u8_at(b: &[u8], o: usize) -> Option<u8> {
    b.get(o).copied()
}

pub(super) fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        b.get(o..o.checked_add(2)?)?.try_into().ok()?,
    ))
}

pub(super) fn i16_at(b: &[u8], o: usize) -> Option<i16> {
    u16_at(b, o).map(|v| v as i16)
}

pub(super) fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(o..o.checked_add(4)?)?.try_into().ok()?,
    ))
}

pub(super) fn i32_at(b: &[u8], o: usize) -> Option<i32> {
    u32_at(b, o).map(|v| v as i32)
}

/// `len` bytes at `o`, or a `Corrupt` error naming `what`.
pub(super) fn slice<'a>(
    b: &'a [u8],
    o: usize,
    len: usize,
    what: &str,
) -> Result<&'a [u8], DocError> {
    o.checked_add(len)
        .and_then(|end| b.get(o..end))
        .ok_or_else(|| DocError::Corrupt(format!("{what} is outside its stream")))
}

/// A PLC read from `table[fc..fc + lcb]` with `cb_data`-byte elements.
pub(super) struct Plc<'a> {
    pub cps: Vec<u32>,
    data: &'a [u8],
    cb_data: usize,
}

impl<'a> Plc<'a> {
    /// An empty PLC when `lcb` is 0; an error when the bytes are outside the stream.
    pub fn read(
        table: &'a [u8],
        fc: u32,
        lcb: u32,
        cb_data: usize,
        what: &str,
    ) -> Result<Self, DocError> {
        if lcb == 0 {
            return Ok(Plc {
                cps: Vec::new(),
                data: &[],
                cb_data,
            });
        }
        let bytes = slice(table, fc as usize, lcb as usize, what)?;
        if bytes.len() < 4 {
            return Err(DocError::Corrupt(format!("{what} is too short")));
        }
        let n = (bytes.len() - 4) / (4 + cb_data);
        let cps: Vec<u32> = (0..=n).filter_map(|i| u32_at(bytes, i * 4)).collect();
        let data = &bytes[(n + 1) * 4..];
        Ok(Plc { cps, data, cb_data })
    }

    /// Number of data elements.
    pub fn len(&self) -> usize {
        self.cps.len().saturating_sub(1)
    }

    /// The `i`-th data element.
    pub fn data(&self, i: usize) -> &'a [u8] {
        let start = i * self.cb_data;
        self.data.get(start..start + self.cb_data).unwrap_or(&[])
    }
}
