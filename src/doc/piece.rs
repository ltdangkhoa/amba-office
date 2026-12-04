//! The piece table ([MS-DOC] 2.9.38 `Clx`): which bytes of the `WordDocument` stream hold
//! each range of character positions (CPs), as UTF-16 or as 8-bit (compressed) text, plus
//! the property modifiers (`Prm`) of fast-saved files.

use std::borrow::Cow;

use super::plc::{i16_at, u16_at, u32_at, u8_at, Plc};
use super::DocError;

/// At most this many pieces ([`super`] module doc, limits).
pub const MAX_PIECES: usize = 1 << 20;

#[derive(Debug, Clone)]
pub(super) struct Piece {
    pub cp: u32,
    pub cp_end: u32,
    /// Byte offset of the first character in `WordDocument`.
    pub fc: u32,
    pub compressed: bool,
    pub prm: u16,
}

impl Piece {
    pub fn char_size(&self) -> u32 {
        if self.compressed {
            1
        } else {
            2
        }
    }
}

pub(super) struct Clx {
    /// `grpprl`s of the `Prc` array, indexed by a complex `Prm`.
    pub prcs: Vec<Vec<u8>>,
    pub pieces: Vec<Piece>,
}

impl Clx {
    pub fn parse(table: &[u8], fc: u32, lcb: u32) -> Result<Clx, DocError> {
        let clx = super::plc::slice(table, fc as usize, lcb as usize, "the piece table")?;
        let mut o = 0;
        let mut prcs = Vec::new();
        while u8_at(clx, o) == Some(0x01) {
            let cb = i16_at(clx, o + 1)
                .ok_or_else(|| corrupt("a Prc is truncated"))?
                .max(0) as usize;
            let grpprl = clx
                .get(o + 3..o + 3 + cb)
                .ok_or_else(|| corrupt("a Prc is truncated"))?;
            prcs.push(grpprl.to_vec());
            o += 3 + cb;
            if prcs.len() > MAX_PIECES {
                return Err(DocError::Limit("more than 2^20 Prc entries".into()));
            }
        }
        if u8_at(clx, o) != Some(0x02) {
            return Err(corrupt("no Pcdt in the piece table"));
        }
        let lcb_pcd = u32_at(clx, o + 1).ok_or_else(|| corrupt("the Pcdt is truncated"))?;
        let plc = Plc::read(clx, (o + 5) as u32, lcb_pcd, 8, "the PlcPcd")?;
        if plc.len() > MAX_PIECES {
            return Err(DocError::Limit("more than 2^20 pieces".into()));
        }
        let mut pieces = Vec::with_capacity(plc.len());
        for i in 0..plc.len() {
            let (cp, cp_end) = (plc.cps[i], plc.cps[i + 1]);
            if cp_end < cp {
                return Err(corrupt("piece CPs are not increasing"));
            }
            let pcd = plc.data(i);
            let raw = u32_at(pcd, 2).unwrap_or(0);
            let compressed = raw & 0x4000_0000 != 0;
            let fc = raw & 0x3FFF_FFFF;
            pieces.push(Piece {
                cp,
                cp_end,
                fc: if compressed { fc / 2 } else { fc },
                compressed,
                prm: u16_at(pcd, 6).unwrap_or(0),
            });
        }
        Ok(Clx { prcs, pieces })
    }

    /// The `grpprl` a piece's `Prm` adds: the `Prc` of a complex `Prm1`, or the one sprm of
    /// a `Prm0` (only the sprms of [`prm0_sprm`]; other indexes add nothing).
    pub fn prm_grpprl(&self, prm: u16) -> Cow<'_, [u8]> {
        if prm & 1 == 1 {
            return Cow::Borrowed(
                self.prcs
                    .get((prm >> 1) as usize)
                    .map(|v| v.as_slice())
                    .unwrap_or(&[]),
            );
        }
        match prm0_sprm(((prm >> 1) & 0x7F) as u8) {
            Some(op) if prm != 0 => {
                let [lo, hi] = op.to_le_bytes();
                Cow::Owned(vec![lo, hi, (prm >> 8) as u8])
            }
            _ => Cow::Borrowed(&[]),
        }
    }
}

/// The sprm a `Prm0` index stands for ([MS-DOC] 2.2.6 `Prm0`), for the one-byte-operand
/// character and paragraph sprms this reader applies.
pub(super) fn prm0_sprm(isprm: u8) -> Option<u16> {
    Some(match isprm {
        0x05 => 0x2403, // sprmPJc80
        0x07 => 0x2405, // sprmPFKeep
        0x08 => 0x2406, // sprmPFKeepFollow
        0x09 => 0x2407, // sprmPFPageBreakBefore
        0x0C => 0x260A, // sprmPIlvl
        0x18 => 0x2416, // sprmPFInTable
        0x19 => 0x2417, // sprmPFTtp
        0x33 => 0x2431, // sprmPFWidowControl
        0x41 => 0x0800, // sprmCFRMarkDel
        0x42 => 0x0801, // sprmCFRMarkIns
        0x4D => 0x2A0C, // sprmCHighlight
        0x53 => 0x2A33, // sprmCPlain
        0x55 => 0x0835, // sprmCFBold
        0x56 => 0x0836, // sprmCFItalic
        0x57 => 0x0837, // sprmCFStrike
        0x58 => 0x0838, // sprmCFOutline
        0x59 => 0x0839, // sprmCFShadow
        0x5A => 0x083A, // sprmCFSmallCaps
        0x5B => 0x083B, // sprmCFCaps
        0x5C => 0x083C, // sprmCFVanish
        0x5E => 0x2A3E, // sprmCKul
        0x62 => 0x2A42, // sprmCIco
        0x68 => 0x2A48, // sprmCIss
        0x73 => 0x2A53, // sprmCFDStrike
        0x75 => 0x0855, // sprmCFSpec
        _ => return None,
    })
}

/// The text of CPs `0..want` as UTF-16 units, with the stream offset (FC) of each and the
/// index of its piece. Errors when a piece is outside the stream or the pieces do not cover
/// the `need` characters of the main text; the later stories may be cut short.
pub(super) struct Text {
    pub units: Vec<u16>,
    pub fcs: Vec<u32>,
    pub piece: Vec<u32>,
}

pub(super) fn read_text(
    wd: &[u8],
    pieces: &[Piece],
    need: u32,
    want: u32,
) -> Result<Text, DocError> {
    // Valid files never overlap pieces, so the text is never longer than the stream.
    let len = want.max(need).min(wd.len() as u32);
    if need as usize > wd.len() {
        return Err(DocError::Limit(
            "the text is longer than the WordDocument stream".into(),
        ));
    }
    let mut t = Text {
        units: Vec::with_capacity(len as usize),
        fcs: Vec::with_capacity(len as usize),
        piece: Vec::new(),
    };
    t.piece.reserve(len as usize);
    for (pi, p) in pieces.iter().enumerate() {
        if t.units.len() as u32 >= len {
            break;
        }
        let past_main = p.cp >= need;
        if p.cp != t.units.len() as u32 {
            if past_main {
                break;
            }
            return Err(corrupt("the pieces leave a gap in the text"));
        }
        let n = (p.cp_end - p.cp).min(len - p.cp);
        let size = p.char_size();
        let bytes = match super::plc::slice(wd, p.fc as usize, (n * size) as usize, "a text piece")
        {
            Ok(b) => b,
            Err(_) if past_main => break,
            Err(e) => return Err(e),
        };
        for i in 0..n as usize {
            let unit = if p.compressed {
                cp1252(bytes[i])
            } else {
                u16::from_le_bytes([bytes[2 * i], bytes[2 * i + 1]])
            };
            t.units.push(unit);
            t.fcs.push(p.fc + i as u32 * size);
            t.piece.push(pi as u32);
        }
    }
    if (t.units.len() as u32) < need {
        return Err(corrupt("the pieces do not cover the main text"));
    }
    Ok(t)
}

/// Compressed text is Windows-1252 ([MS-DOC] 2.4.1): bytes 0x80–0x9F map to these.
pub(super) fn cp1252(b: u8) -> u16 {
    const HIGH: [u16; 32] = [
        0x20AC, 0x0081, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160,
        0x2039, 0x0152, 0x008D, 0x017D, 0x008F, 0x0090, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022,
        0x2013, 0x2014, 0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x009D, 0x017E, 0x0178,
    ];
    match b {
        0x80..=0x9F => HIGH[(b - 0x80) as usize],
        _ => b as u16,
    }
}

fn corrupt(m: &str) -> DocError {
    DocError::Corrupt(m.into())
}
