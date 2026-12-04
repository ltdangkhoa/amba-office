//! The File Information Block ([MS-DOC] 2.5.1) at the start of the `WordDocument` stream:
//! the version, flags, story lengths and the `fc/lcb` pairs that locate every table-stream
//! structure. All versions from Word 97 on share this layout; later versions only append.

use super::plc::{u16_at, u32_at};
use super::DocError;

/// Indexes into `FibRgFcLcb97` (pairs of `fc`, `lcb`).
#[allow(dead_code)]
pub(super) mod pair {
    pub const STSHF_ORIG: usize = 0;
    pub const STSHF: usize = 1;
    pub const PLCFFND_REF: usize = 2;
    pub const PLCFFND_TXT: usize = 3;
    pub const PLCFAND_REF: usize = 4;
    pub const PLCFAND_TXT: usize = 5;
    pub const PLCF_SED: usize = 6;
    pub const PLCF_HDD: usize = 11;
    pub const PLCF_BTE_CHPX: usize = 12;
    pub const PLCF_BTE_PAPX: usize = 13;
    pub const STTBF_FFN: usize = 15;
    pub const PLCF_FLD_MOM: usize = 16;
    pub const PLCF_FLD_HDR: usize = 17;
    pub const PLCF_FLD_FTN: usize = 18;
    pub const PLCF_FLD_ATN: usize = 19;
    pub const STTBF_BKMK: usize = 21;
    pub const PLCF_BKF: usize = 22;
    pub const PLCF_BKL: usize = 23;
    pub const DOP: usize = 31;
    pub const CLX: usize = 33;
    pub const GRP_XST_ATN_OWNERS: usize = 36;
    pub const STTBF_ATN_BKMK: usize = 37;
    pub const PLC_SPA_MOM: usize = 40;
    pub const PLC_SPA_HDR: usize = 41;
    pub const PLCF_ATN_BKF: usize = 42;
    pub const PLCF_ATN_BKL: usize = 43;
    pub const PLCFEND_REF: usize = 46;
    pub const PLCFEND_TXT: usize = 47;
    pub const PLCF_FLD_EDN: usize = 48;
    pub const DGG_INFO: usize = 50;
    pub const STTBF_RMARK: usize = 51;
    pub const PLCF_TXBX_TXT: usize = 56;
    pub const PLCF_HDR_TXBX_TXT: usize = 58;
    pub const PLF_LST: usize = 73;
    pub const PLF_LFO: usize = 74;
}

/// Story lengths in characters, in CP order ([MS-DOC] 2.5.4 `FibRgLw97`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StoryLengths {
    /// Main document.
    pub text: u32,
    /// Footnotes.
    pub footnotes: u32,
    /// Headers and footers.
    pub headers: u32,
    /// Comments.
    pub comments: u32,
    /// Endnotes.
    pub endnotes: u32,
    /// Text boxes of the main document.
    pub textboxes: u32,
    /// Text boxes of headers and footers.
    pub header_textboxes: u32,
}

#[derive(Debug, Clone)]
pub(super) struct Fib {
    pub n_fib: u16,
    pub complex: bool,
    pub encrypted: bool,
    /// `1Table` when set, otherwise `0Table`.
    pub table_1: bool,
    pub ccp: StoryLengths,
    pairs: Vec<(u32, u32)>,
    /// Where the parts of the FIB are, for the writer (`save`).
    pub layout: Layout,
}

/// Byte offsets of the variable parts of a FIB in `WordDocument`.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Layout {
    /// `FibRgLw97` and its count of 32-bit values.
    pub lw: usize,
    pub cslw: usize,
    /// `FibRgFcLcb`.
    pub pairs: usize,
    /// `FibRgCswNew` (its `cswNew` count first), and the end of the FIB.
    pub csw_new: usize,
    pub end: usize,
}

/// Word 97 writes nFib 0x00C1; some builds write 0x00C0 or 0x00C2. Word 6/95 use 0x0065–0x0068.
const MIN_NFIB: u16 = 0x00C0;

impl Fib {
    pub fn parse(wd: &[u8]) -> Result<Fib, DocError> {
        if u16_at(wd, 0) != Some(0xA5EC) {
            return Err(DocError::NotDoc);
        }
        let base_nfib = u16_at(wd, 2).unwrap_or(0);
        let flags = u16_at(wd, 10).unwrap_or(0);
        let encrypted = flags & 0x0100 != 0;
        let mut o = 32;
        let csw = u16_at(wd, o).ok_or(DocError::NotDoc)? as usize;
        o += 2 + csw * 2;
        let cslw = u16_at(wd, o).ok_or(DocError::NotDoc)? as usize;
        let lw = o + 2;
        o = lw + cslw * 4;
        let lw_at = |i: usize| {
            if i < cslw {
                u32_at(wd, lw + i * 4).unwrap_or(0)
            } else {
                0
            }
        };
        let cb_pairs = u16_at(wd, o).ok_or(DocError::NotDoc)? as usize;
        o += 2;
        let pairs_at = o;
        let pairs: Vec<(u32, u32)> = (0..cb_pairs)
            .map_while(|i| Some((u32_at(wd, o + i * 8)?, u32_at(wd, o + i * 8 + 4)?)))
            .collect();
        o += cb_pairs * 8;
        // FibRgCswNew starts with nFibNew when present (Word 2000 and later).
        let csw_new = u16_at(wd, o).unwrap_or(0);
        let layout = Layout {
            lw,
            cslw,
            pairs: pairs_at,
            csw_new: o,
            end: (o + 2 + csw_new as usize * 2).min(wd.len()),
        };
        let n_fib = if csw_new > 0 {
            u16_at(wd, o + 2).unwrap_or(base_nfib)
        } else {
            base_nfib
        };
        if base_nfib < MIN_NFIB && n_fib < MIN_NFIB {
            return Err(DocError::TooOld);
        }
        Ok(Fib {
            n_fib,
            complex: flags & 0x0004 != 0,
            encrypted,
            table_1: flags & 0x0200 != 0,
            ccp: StoryLengths {
                text: lw_at(3),
                footnotes: lw_at(4),
                headers: lw_at(5),
                comments: lw_at(7),
                endnotes: lw_at(8),
                textboxes: lw_at(9),
                header_textboxes: lw_at(10),
            },
            pairs,
            layout,
        })
    }

    /// The `(fc, lcb)` pair at `index`, `(0, 0)` when the FIB is shorter.
    pub fn pair(&self, index: usize) -> (u32, u32) {
        self.pairs.get(index).copied().unwrap_or((0, 0))
    }

    /// Every `(fc, lcb)` pair.
    pub fn pairs(&self) -> &[(u32, u32)] {
        &self.pairs
    }
}
