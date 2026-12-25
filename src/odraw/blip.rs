//! The BLIP store and its pictures ([MS-ODRAW] 2.2.20–2.2.32 and 2.2.45–2.2.46).

use std::io::Read;

use super::records::{self, types, Record};
use crate::metafile;

use super::{u16_at, u32_at, Limits, OdrawError};

/// The format of a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlipKind {
    /// Enhanced metafile.
    Emf,
    /// Windows metafile.
    Wmf,
    /// Macintosh PICT.
    Pict,
    /// JPEG (RGB or CMYK).
    Jpeg,
    /// PNG.
    Png,
    /// Device-independent bitmap, returned as a BMP file.
    Dib,
    /// TIFF.
    Tiff,
}

impl BlipKind {
    /// The kind of a BLIP record type (`0xF01A`..`0xF02A`).
    pub fn from_record_type(t: u16) -> Option<BlipKind> {
        Some(match t {
            0xF01A => BlipKind::Emf,
            0xF01B => BlipKind::Wmf,
            0xF01C => BlipKind::Pict,
            0xF01D | 0xF02A => BlipKind::Jpeg,
            0xF01E => BlipKind::Png,
            0xF01F => BlipKind::Dib,
            0xF029 => BlipKind::Tiff,
            _ => return None,
        })
    }

    /// File extension of the picture bytes [`Blip::data`] holds.
    pub fn extension(self) -> &'static str {
        match self {
            BlipKind::Emf => "emf",
            BlipKind::Wmf => "wmf",
            BlipKind::Pict => "pict",
            BlipKind::Jpeg => "jpeg",
            BlipKind::Png => "png",
            BlipKind::Dib => "bmp",
            BlipKind::Tiff => "tiff",
        }
    }

    /// MIME type of [`Blip::data`].
    pub fn mime(self) -> &'static str {
        match self {
            BlipKind::Emf => "image/x-emf",
            BlipKind::Wmf => "image/x-wmf",
            BlipKind::Pict => "image/pict",
            BlipKind::Jpeg => "image/jpeg",
            BlipKind::Png => "image/png",
            BlipKind::Dib => "image/bmp",
            BlipKind::Tiff => "image/tiff",
        }
    }

    /// Whether the picture is a vector metafile (EMF, WMF, PICT).
    pub fn is_metafile(self) -> bool {
        matches!(self, BlipKind::Emf | BlipKind::Wmf | BlipKind::Pict)
    }
}

/// A decoded picture: its format and the bytes of a standalone file of that format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blip {
    /// The format.
    pub kind: BlipKind,
    /// The picture file (a metafile inflated, a DIB with a BMP file header in front).
    pub data: Vec<u8>,
}

/// Reads one BLIP record into a picture.
pub fn read_blip(rec: &Record<'_>, limits: &Limits) -> Result<Blip, OdrawError> {
    let kind = BlipKind::from_record_type(rec.rec_type)
        .ok_or_else(|| OdrawError::Corrupt(format!("not a picture record: {:#x}", rec.rec_type)))?;
    let body = rec.body();
    // Instances with the low bit set carry a second 16-byte id.
    let uids = if rec.instance & 1 == 1 { 32 } else { 16 };
    let data = if kind.is_metafile() {
        // OfficeArtMetafileHeader: cbSize, rcBounds, ptSize, cbSave, compression, filter.
        let header = body
            .get(uids..uids + 34)
            .ok_or_else(|| OdrawError::Corrupt("metafile header past the end".into()))?;
        let raw_size = u32_at(header, 0) as usize;
        let payload = body.get(uids + 34..).unwrap_or(&[]);
        if header[32] == 0 {
            inflate(payload, raw_size, limits)?
        } else {
            payload.to_vec()
        }
    } else {
        // Bitmaps: the ids, a 1-byte tag, then the file.
        let file = body
            .get(uids + 1..)
            .ok_or_else(|| OdrawError::Corrupt("picture header past the end".into()))?;
        if kind == BlipKind::Dib {
            dib_to_bmp(file)
        } else {
            file.to_vec()
        }
    };
    Ok(Blip { kind, data })
}

fn inflate(data: &[u8], expected: usize, limits: &Limits) -> Result<Vec<u8>, OdrawError> {
    let cap = limits.max_inflated;
    let mut out = Vec::with_capacity(expected.min(cap));
    let mut z = flate2::read::ZlibDecoder::new(data).take(cap as u64 + 1);
    z.read_to_end(&mut out)
        .map_err(|e| OdrawError::Corrupt(format!("compressed metafile: {e}")))?;
    if out.len() > cap {
        return Err(OdrawError::Limit(format!(
            "metafile larger than {cap} bytes"
        )));
    }
    Ok(out)
}

/// A DIB (BITMAPINFOHEADER, palette, pixels) with the 14-byte BMP file header in front.
fn dib_to_bmp(dib: &[u8]) -> Vec<u8> {
    let header = u32_at(dib, 0);
    let bits = u16_at(dib, 14);
    let used = u32_at(dib, 32);
    let colors = if bits <= 8 {
        if used == 0 {
            1u32 << bits
        } else {
            used.min(256)
        }
    } else {
        // BI_BITFIELDS keeps three masks after a 40-byte header.
        if u32_at(dib, 16) == 3 && header == 40 {
            3
        } else {
            0
        }
    };
    let offset = 14 + header.saturating_add(colors * 4);
    let mut out = Vec::with_capacity(dib.len() + 14);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&((dib.len() + 14) as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&offset.to_le_bytes());
    out.extend_from_slice(dib);
    out
}

/// One BLIP store entry (`OfficeArtFBSE`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlipEntry<'a> {
    /// The format named by the entry (`btWin32`); `None` for an empty or unknown entry.
    pub kind: Option<BlipKind>,
    /// Size of the BLIP record in the delay stream.
    pub size: u32,
    /// Offset of the BLIP record in the delay stream (`foDelay`).
    pub delay_offset: u32,
    /// Reference count; 0 means the slot is free.
    pub refs: u32,
    /// The BLIP record when the entry embeds it (`.xls`).
    pub embedded: Option<Record<'a>>,
    /// The `OfficeArtFBSE` record, unchanged.
    pub raw: &'a [u8],
}

/// The BLIP store of a drawing group. Shapes refer to pictures by a 1-based index (`pib`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BlipStore<'a> {
    /// The entries, in store order (index 0 is `pib` 1).
    pub entries: Vec<BlipEntry<'a>>,
}

impl<'a> BlipStore<'a> {
    /// Reads an `OfficeArtBStoreContainer` (`0xF001`); entries that are not `FBSE` records
    /// are skipped. The container of a drawing group (`0xF000`) is accepted too.
    pub fn read(rec: &Record<'a>) -> BlipStore<'a> {
        let store = if rec.rec_type == types::DGG_CONTAINER {
            match rec.child(types::BSTORE_CONTAINER) {
                Some(s) => s,
                None => return BlipStore::default(),
            }
        } else {
            rec
        };
        let entries = store.children_of(types::FBSE).map(fbse).collect();
        BlipStore { entries }
    }

    /// A store made of loose records: `OfficeArtFBSE` entries or bare BLIPs, as `.doc`
    /// inline pictures list them after their shape (`rgfb`). A bare BLIP is an entry that
    /// embeds its picture; other records are skipped.
    pub fn from_records(recs: &[Record<'a>]) -> BlipStore<'a> {
        let mut entries = Vec::new();
        for r in recs {
            if r.rec_type == types::FBSE {
                entries.push(fbse(r));
            } else if let Some(kind) = BlipKind::from_record_type(r.rec_type) {
                entries.push(BlipEntry {
                    kind: Some(kind),
                    size: r.body().len() as u32,
                    delay_offset: 0,
                    refs: 1,
                    embedded: Some(r.clone()),
                    raw: r.raw,
                });
            }
        }
        BlipStore { entries }
    }

    /// The picture of `pib` (1-based). An entry that does not embed its BLIP is read from
    /// `delay` at its offset; `None` when the slot is empty, out of range or unreadable.
    pub fn picture(&self, pib: u32, delay: Option<&[u8]>, limits: &Limits) -> Option<Blip> {
        self.with_record(pib, delay, limits, |rec| read_blip(rec, limits).ok())?
    }

    /// Runs `f` over the BLIP record of `pib`.
    fn with_record<R>(
        &self,
        pib: u32,
        delay: Option<&[u8]>,
        limits: &Limits,
        f: impl FnOnce(&Record<'_>) -> R,
    ) -> Option<R> {
        let e = self.entries.get((pib as usize).checked_sub(1)?)?;
        if let Some(rec) = &e.embedded {
            return Some(f(rec));
        }
        let at = e.delay_offset as usize;
        let rec = records::parse_one(delay?.get(at..)?, at, limits).ok()?;
        Some(f(&rec))
    }
}

/// Most bytes the pictures of one file have together once they are decoded (small in tests).
const MAX_PICTURES: usize = if cfg!(test) { 4 << 20 } else { 256 << 20 };
/// Most metafiles that are decoded in vain.
const MAX_FAILED: usize = 64;
const PICT_WHY: &str = "PICT is not drawn";
const TOO_LARGE: &str = "the pictures of this file are too large";

/// Why a picture of a file is not shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Lost {
    /// Its data is missing or unreadable.
    Missing,
    /// A labelled box stands for it: its type and the reason.
    Stand(&'static str, String),
}

/// Decodes the pictures of one file, which are bounded together.
pub(crate) struct Decoder {
    left: usize,
    failed: usize,
}

impl Default for Decoder {
    fn default() -> Self {
        Decoder::new(0)
    }
}

impl Decoder {
    /// For a file with `stored` bytes of pictures. They may have twice as many when that is more
    /// than the bound, so that no sound bitmap is refused.
    pub fn new(stored: usize) -> Decoder {
        Decoder {
            left: MAX_PICTURES.max(stored.saturating_mul(2)),
            failed: 0,
        }
    }

    /// The picture `pib` of `store`, when it can be drawn.
    pub fn picture(
        &mut self,
        store: &BlipStore<'_>,
        pib: u32,
        delay: Option<&[u8]>,
    ) -> Result<Blip, Lost> {
        let entry = (pib as usize)
            .checked_sub(1)
            .and_then(|i| store.entries.get(i));
        if entry.is_some_and(|e| e.kind == Some(BlipKind::Pict)) {
            return Err(Lost::Stand("pict", PICT_WHY.into()));
        }
        let mut limits = Limits::default();
        limits.max_inflated = limits.max_inflated.min(self.left);
        store
            .with_record(pib, delay, &limits, |rec| self.decode(rec, &limits))
            .unwrap_or(Err(Lost::Missing))
    }

    fn decode(&mut self, rec: &Record<'_>, limits: &Limits) -> Result<Blip, Lost> {
        let kind = BlipKind::from_record_type(rec.rec_type).ok_or(Lost::Missing)?;
        let stand = |why: String| Err(Lost::Stand(kind.extension(), why));
        if kind == BlipKind::Pict {
            return stand(PICT_WHY.into());
        }
        if rec.body().len() > self.left || kind.is_metafile() && self.failed >= MAX_FAILED {
            return stand(TOO_LARGE.into());
        }
        let blip = match read_blip(rec, limits) {
            Ok(b) if b.data.len() <= self.left => b,
            Ok(_) => return stand(TOO_LARGE.into()),
            Err(e) => {
                self.failed += usize::from(kind.is_metafile());
                return match e {
                    OdrawError::Limit(_) => stand(TOO_LARGE.into()),
                    _ => Err(Lost::Missing),
                };
            }
        };
        self.left -= blip.data.len();
        if kind.is_metafile() {
            if let Err(e) = metafile::check(&blip.data, &metafile::Limits::default()) {
                return stand(e.to_string());
            }
        }
        Ok(blip)
    }
}

/// One `OfficeArtFBSE` record as a store entry.
fn fbse<'a>(c: &Record<'a>) -> BlipEntry<'a> {
    let b = c.body();
    let name_len = b.get(33).copied().unwrap_or(0) as usize;
    let embedded = b
        .get(36 + name_len..)
        .filter(|rest| rest.len() >= 8)
        .and_then(|rest| records::parse_one(rest, 0, &Limits::default()).ok());
    BlipEntry {
        kind: b.first().and_then(|&t| kind_of_bt(t)),
        size: u32_at(b, 20),
        refs: u32_at(b, 24),
        delay_offset: u32_at(b, 28),
        embedded,
        raw: c.raw,
    }
}

/// `MSOBLIPTYPE` to a format.
fn kind_of_bt(t: u8) -> Option<BlipKind> {
    Some(match t {
        2 => BlipKind::Emf,
        3 => BlipKind::Wmf,
        4 => BlipKind::Pict,
        5 | 0x12 => BlipKind::Jpeg,
        6 => BlipKind::Png,
        7 => BlipKind::Dib,
        0x11 => BlipKind::Tiff,
        _ => return None,
    })
}
