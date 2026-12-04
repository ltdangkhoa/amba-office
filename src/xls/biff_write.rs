//! BIFF8 record encoders for the save path ([MS-XLS] 2.4): cell records, ROW, DBCELL, INDEX,
//! DIMENSIONS, and strings appended to the shared string table with CONTINUE splits and a
//! regenerated EXTSST.

/// Largest record body BIFF8 allows.
pub const MAX_BODY: usize = 8224;

pub const ROW: u16 = 0x0208;
pub const DBCELL: u16 = 0x00D7;
pub const INDEX: u16 = 0x020B;
pub const DIMENSIONS: u16 = 0x0200;
pub const SST: u16 = 0x00FC;
pub const EXTSST: u16 = 0x00FF;
pub const CONTINUE: u16 = 0x003C;
pub const LABELSST: u16 = 0x00FD;
pub const FORMULA: u16 = 0x0006;
pub const STRING: u16 = 0x0207;

/// A record with its header.
pub fn rec(id: u16, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 4);
    out.extend(id.to_le_bytes());
    out.extend((body.len() as u16).to_le_bytes());
    out.extend_from_slice(body);
    out
}

fn head(row: u16, col: u16, xf: u16) -> Vec<u8> {
    [row.to_le_bytes(), col.to_le_bytes(), xf.to_le_bytes()].concat()
}

/// The cached result of a written formula.
#[derive(Debug, Clone, PartialEq)]
pub enum Cached {
    Number(f64),
    Text(String),
    Bool(bool),
    Error(u8),
    Empty,
}

/// What an edited cell becomes.
#[derive(Debug, Clone, PartialEq)]
pub enum CellOut {
    Number(f64),
    /// Index into the shared string table.
    Sst(u32),
    Bool(bool),
    Error(u8),
    Blank,
    Formula(Vec<u8>, Cached),
}

/// RK form of `v` when it is exact ([MS-XLS] 2.5.217).
fn rk(v: f64) -> Option<u32> {
    for (scale, flag) in [(1.0, 0u32), (100.0, 1u32)] {
        let x = v * scale;
        if x.fract() == 0.0 && (-(1i64 << 29) as f64..(1i64 << 29) as f64).contains(&x) {
            let back = (x as i32) as f64 / scale;
            if back == v {
                return Some(((x as i32 as u32) << 2) | 2 | flag);
            }
        }
    }
    let bits = v.to_bits();
    if bits & 0x3_FFFF_FFFF == 0 {
        return Some((bits >> 32) as u32);
    }
    None
}

/// The record(s) for one cell: a FORMULA with a text result is followed by its STRING.
pub fn cell(row: u16, col: u16, xf: u16, value: &CellOut) -> Vec<u8> {
    let h = head(row, col, xf);
    match value {
        CellOut::Number(v) => match rk(*v) {
            Some(r) => rec(0x027E, &[h, r.to_le_bytes().to_vec()].concat()),
            None => rec(0x0203, &[h, v.to_le_bytes().to_vec()].concat()),
        },
        CellOut::Sst(i) => rec(LABELSST, &[h, i.to_le_bytes().to_vec()].concat()),
        CellOut::Bool(b) => rec(0x0205, &[h, vec![*b as u8, 0]].concat()),
        CellOut::Error(e) => rec(0x0205, &[h, vec![*e, 1]].concat()),
        CellOut::Blank => rec(0x0201, &h),
        CellOut::Formula(rgce, cached) => {
            let mut body = h;
            body.extend(cached_value(cached));
            body.extend(1u16.to_le_bytes()); // fAlwaysCalc: Excel recomputes on load.
            body.extend(0u32.to_le_bytes());
            body.extend((rgce.len() as u16).to_le_bytes());
            body.extend_from_slice(rgce);
            let mut out = rec(FORMULA, &body);
            if let Cached::Text(s) = cached {
                if !s.is_empty() {
                    out.extend(string_record(s));
                }
            }
            out
        }
    }
}

/// The 8-byte FormulaValue of a FORMULA record ([MS-XLS] 2.5.133); a non-empty text result
/// goes in a STRING record after it.
pub fn cached_value(cached: &Cached) -> [u8; 8] {
    let special = |kind: u8, v: u8| [kind, 0, v, 0, 0, 0, 0xFF, 0xFF];
    match cached {
        Cached::Number(v) => v.to_le_bytes(),
        Cached::Text(s) if s.is_empty() => special(3, 0),
        Cached::Text(_) => special(0, 0),
        Cached::Bool(b) => special(1, *b as u8),
        Cached::Error(e) => special(2, *e),
        Cached::Empty => special(3, 0),
    }
}

fn units(s: &str) -> (Vec<u16>, bool) {
    let u: Vec<u16> = s.encode_utf16().collect();
    let wide = u.iter().any(|&c| c > 0xFF);
    (u, wide)
}

fn push_units(out: &mut Vec<u8>, u: &[u16], wide: bool) {
    for &c in u {
        if wide {
            out.extend(c.to_le_bytes());
        } else {
            out.push(c as u8);
        }
    }
}

/// STRING record: a formula's text result (at most 255 characters are kept, as in Excel).
pub fn string_record(s: &str) -> Vec<u8> {
    let (mut u, _) = units(s);
    u.truncate(255);
    let wide = u.iter().any(|&c| c > 0xFF);
    let mut body = (u.len() as u16).to_le_bytes().to_vec();
    body.push(wide as u8);
    push_units(&mut body, &u, wide);
    rec(STRING, &body)
}

/// ROW record for a row with no explicit height (`colMac` is one past the last column).
/// `height` is the sheet's default row height (DEFAULTROWHEIGHT `miyRw`, in twips): a ROW
/// with any other height reads as a custom-sized row.
pub fn row(rw: u16, col_mic: u16, col_mac: u16, height: u16) -> Vec<u8> {
    let mut b = Vec::with_capacity(16);
    for v in [rw, col_mic, col_mac, height, 0, 0, 0x0100, 0x000F] {
        b.extend(v.to_le_bytes());
    }
    rec(ROW, &b)
}

/// ROW with its `colMic`/`colMac` replaced.
pub fn row_with_cols(raw: &[u8], col_mic: u16, col_mac: u16) -> Vec<u8> {
    let mut out = raw.to_vec();
    if out.len() >= 10 {
        out[6..8].copy_from_slice(&col_mic.to_le_bytes());
        out[8..10].copy_from_slice(&col_mac.to_le_bytes());
    }
    out
}

pub fn dbcell(first_row_back: u32, offsets: &[u16]) -> Vec<u8> {
    let mut b = first_row_back.to_le_bytes().to_vec();
    for o in offsets {
        b.extend(o.to_le_bytes());
    }
    rec(DBCELL, &b)
}

pub fn index(rw_mic: u32, rw_mac: u32, ib_xf: u32, dbcells: &[u32]) -> Vec<u8> {
    let mut b = vec![0u8; 4];
    for v in [rw_mic, rw_mac, ib_xf] {
        b.extend(v.to_le_bytes());
    }
    for d in dbcells {
        b.extend(d.to_le_bytes());
    }
    rec(INDEX, &b)
}

pub fn dimensions(range: Option<(u32, u32, u16, u16)>) -> Vec<u8> {
    let (r1, r2, c1, c2) = range.map_or((0, 0, 0, 0), |(r1, r2, c1, c2)| (r1, r2 + 1, c1, c2 + 1));
    let mut b = Vec::with_capacity(14);
    b.extend(r1.to_le_bytes());
    b.extend(r2.to_le_bytes());
    b.extend(c1.to_le_bytes());
    b.extend(c2.to_le_bytes());
    b.extend(0u16.to_le_bytes());
    rec(DIMENSIONS, &b)
}

/// CONTINUE records holding `strings` as XLUnicodeRichExtendedString without runs. Each
/// string starts in a record; a string that does not fit is split between its characters,
/// and the next record restarts with the option byte ([MS-XLS] 2.5.293).
pub fn sst_continues(strings: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut body: Vec<u8> = Vec::new();
    let flush = |body: &mut Vec<u8>, out: &mut Vec<u8>| {
        if !body.is_empty() {
            out.extend(rec(CONTINUE, body));
            body.clear();
        }
    };
    for s in strings {
        let (u, wide) = units(s);
        let width = if wide { 2 } else { 1 };
        if body.len() + 3 + width.min(u.len() * width) > MAX_BODY {
            flush(&mut body, &mut out);
        }
        body.extend((u.len() as u16).to_le_bytes());
        body.push(wide as u8);
        let mut rest = &u[..];
        loop {
            let fit = ((MAX_BODY - body.len()) / width).min(rest.len());
            push_units(&mut body, &rest[..fit], wide);
            rest = &rest[fit..];
            if rest.is_empty() {
                break;
            }
            flush(&mut body, &mut out);
            body.push(wide as u8);
        }
    }
    flush(&mut body, &mut out);
    out
}

/// String start positions of an SST run (the SST record and its CONTINUEs) at `at` in
/// `stream`: (stream offset of the string, offset inside its record). `None` when the run is
/// damaged.
pub fn sst_positions(stream: &[u8], at: usize, end: usize) -> Option<Vec<(u32, u16)>> {
    let mut segs: Vec<(usize, usize)> = Vec::new(); // (record start, body end)
    let mut p = at;
    while p + 4 <= end {
        let len = u16::from_le_bytes([stream[p + 2], stream[p + 3]]) as usize;
        segs.push((p, (p + 4 + len).min(end)));
        p += 4 + len;
    }
    let count = u32::from_le_bytes(stream.get(at + 8..at + 12)?.try_into().ok()?) as usize;
    let mut seg = 0;
    let mut pos = at + 12;
    let mut out = Vec::with_capacity(count);
    // Moves to the next record when `pos` reached the end of this one.
    let next = |seg: &mut usize, pos: &mut usize| -> Option<()> {
        while *pos >= segs.get(*seg)?.1 {
            *seg += 1;
            *pos = segs.get(*seg)?.0 + 4;
        }
        Some(())
    };
    let take = |seg: &mut usize, pos: &mut usize, mut n: usize| -> Option<()> {
        while n > 0 {
            next(seg, pos)?;
            let step = n.min(segs[*seg].1 - *pos);
            *pos += step;
            n -= step;
        }
        Some(())
    };
    for _ in 0..count {
        next(&mut seg, &mut pos)?;
        out.push((pos as u32, (pos - segs[seg].0) as u16));
        let b = stream.get(pos..pos + 3)?;
        let cch = u16::from_le_bytes([b[0], b[1]]) as usize;
        let mut wide = b[2] & 1 != 0;
        let flags = b[2];
        pos += 3;
        let mut runs = 0;
        let mut ext = 0;
        if flags & 0x08 != 0 {
            runs = u16::from_le_bytes(stream.get(pos..pos + 2)?.try_into().ok()?) as usize;
            pos += 2;
        }
        if flags & 0x04 != 0 {
            ext = u32::from_le_bytes(stream.get(pos..pos + 4)?.try_into().ok()?) as usize;
            pos += 4;
        }
        let mut left = cch;
        while left > 0 {
            if pos >= segs[seg].1 {
                next(&mut seg, &mut pos)?;
                wide = *stream.get(pos)? & 1 != 0;
                pos += 1;
            }
            let width = if wide { 2 } else { 1 };
            let fit = ((segs[seg].1 - pos) / width).min(left);
            if fit == 0 {
                return None;
            }
            pos += fit * width;
            left -= fit;
        }
        take(&mut seg, &mut pos, runs * 4 + ext)?;
    }
    Some(out)
}

/// EXTSST for `positions` ([MS-XLS] 2.4.107): one entry per bucket of `dsst` strings.
pub fn extsst(positions: &[(u32, u16)]) -> Vec<u8> {
    let dsst = (positions.len() / 128 + 1).max(8);
    let mut b = (dsst as u16).to_le_bytes().to_vec();
    for &(ib, cb) in positions.iter().step_by(dsst) {
        b.extend(ib.to_le_bytes());
        b.extend(cb.to_le_bytes());
        b.extend(0u16.to_le_bytes());
    }
    rec(EXTSST, &b)
}

/// Size of [`extsst`] for `n` strings.
pub fn extsst_len(n: usize) -> usize {
    let dsst = (n / 128 + 1).max(8);
    4 + 2 + n.div_ceil(dsst) * 8
}
