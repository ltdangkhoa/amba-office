//! Lists ([MS-DOC] 2.9.147 `PlfLst`, 2.9.150 `PlfLfo`): list definitions with their levels,
//! and the list overrides that paragraphs point at (`sprmPIlfo`, 1-based).

use super::plc::{i32_at, u16_at, u8_at};

/// `w:numFmt` names by number format code (`nfc`), in MS-DOC's order; code 44 has no name
/// and is written as decimal.
const NFC_NAMES: [&str; 60] = [
    "decimal",
    "upperRoman",
    "lowerRoman",
    "upperLetter",
    "lowerLetter",
    "ordinal",
    "cardinalText",
    "ordinalText",
    "hex",
    "chicago",
    "ideographDigital",
    "japaneseCounting",
    "aiueo",
    "iroha",
    "decimalFullWidth",
    "decimalHalfWidth",
    "japaneseLegal",
    "japaneseDigitalTenThousand",
    "decimalEnclosedCircle",
    "decimalFullWidth2",
    "aiueoFullWidth",
    "irohaFullWidth",
    "decimalZero",
    "bullet",
    "ganada",
    "chosung",
    "decimalEnclosedFullstop",
    "decimalEnclosedParen",
    "decimalEnclosedCircleChinese",
    "ideographEnclosedCircle",
    "ideographTraditional",
    "ideographZodiac",
    "ideographZodiacTraditional",
    "taiwaneseCounting",
    "ideographLegalTraditional",
    "taiwaneseCountingThousand",
    "taiwaneseDigital",
    "chineseCounting",
    "chineseLegalSimplified",
    "chineseCountingThousand",
    "koreanDigital",
    "koreanCounting",
    "koreanLegal",
    "koreanDigital2",
    "decimal",
    "hebrew1",
    "arabicAlpha",
    "hebrew2",
    "arabicAbjad",
    "hindiVowels",
    "hindiConsonants",
    "hindiNumbers",
    "hindiCounting",
    "thaiLetters",
    "thaiNumbers",
    "thaiCounting",
    "vietnameseCounting",
    "numberInDash",
    "russianLower",
    "russianUpper",
];

/// The `w:numFmt` name of a number format code.
pub(super) fn nfc_name(nfc: u8) -> &'static str {
    match nfc {
        255 => "none",
        n => NFC_NAMES.get(n as usize).copied().unwrap_or("decimal"),
    }
}

/// The number format code of a `w:numFmt` name.
pub(super) fn nfc_code(name: &str) -> Option<u8> {
    if name == "none" {
        return Some(255);
    }
    NFC_NAMES.iter().position(|n| *n == name).map(|i| i as u8)
}

#[derive(Debug, Clone, Default)]
pub(super) struct Level {
    pub start: i32,
    /// Number format code (`nfc`): 0 decimal, 1/2 upper/lower roman, 3/4 upper/lower
    /// letter, 22 leading zero, 23 bullet, 255 none.
    pub nfc: u8,
    pub jc: u8,
    /// Level text; units below 9 are placeholders for the number of that level.
    pub text: Vec<u16>,
    /// 0 tab, 1 space, 2 nothing.
    pub follow: u8,
    pub papx: Vec<u8>,
    pub chpx: Vec<u8>,
}

#[derive(Debug, Clone)]
pub(super) struct List {
    pub lsid: i32,
    pub levels: Vec<Level>,
}

#[derive(Debug, Clone)]
pub(super) struct Lfo {
    pub lsid: i32,
    /// Start-at overrides: (level, start).
    pub starts: Vec<(u8, i32)>,
    /// Whole-level overrides (`LFOLVL.fFormatting`): (level, its definition).
    pub levels: Vec<(u8, Level)>,
}

const LVLF: usize = 28;
const MAX_LISTS: usize = 0x7FFF;

/// One `LVL` at `o`; returns it and the offset after it.
pub(super) fn level(b: &[u8], o: usize) -> Option<(Level, usize)> {
    let f = b.get(o..o + LVLF)?;
    let (cb_chpx, cb_papx) = (f[24] as usize, f[25] as usize);
    let mut at = o + LVLF;
    let papx = b.get(at..at + cb_papx)?.to_vec();
    at += cb_papx;
    let chpx = b.get(at..at + cb_chpx)?.to_vec();
    at += cb_chpx;
    let cch = u16_at(b, at)? as usize;
    let text = (0..cch)
        .map(|i| u16_at(b, at + 2 + i * 2))
        .collect::<Option<Vec<_>>>()?;
    at += 2 + cch * 2;
    let lvl = Level {
        start: i32_at(f, 0)?,
        nfc: f[4],
        jc: f[5] & 3,
        text,
        follow: f[15],
        papx,
        chpx,
    };
    Some((lvl, at))
}

pub(super) fn parse(
    table: &[u8],
    (fc_lst, lcb_lst): (u32, u32),
    (fc_lfo, lcb_lfo): (u32, u32),
) -> (Vec<List>, Vec<Lfo>) {
    let mut lists = Vec::new();
    if lcb_lst > 0 {
        let base = fc_lst as usize;
        let count = (u16_at(table, base).unwrap_or(0) as i16).max(0) as usize;
        // The LVLs follow the PlfLst (2 + 28 bytes per list), in list order.
        let mut at = base + 2 + count * 28;
        for i in 0..count.min(MAX_LISTS) {
            let o = base + 2 + i * 28;
            let (Some(lsid), Some(flags)) = (i32_at(table, o), u8_at(table, o + 26)) else {
                break;
            };
            let n = if flags & 1 != 0 { 1 } else { 9 };
            let mut levels = Vec::new();
            for _ in 0..n {
                let Some((l, next)) = level(table, at) else {
                    break;
                };
                levels.push(l);
                at = next;
            }
            lists.push(List { lsid, levels });
        }
    }
    let mut lfos = Vec::new();
    if lcb_lfo > 0 {
        let base = fc_lfo as usize;
        let count = i32_at(table, base).unwrap_or(0).clamp(0, MAX_LISTS as i32) as usize;
        let mut counts = Vec::new();
        for i in 0..count {
            let o = base + 4 + i * 16;
            let (Some(lsid), Some(clfolvl)) = (i32_at(table, o), u8_at(table, o + 12)) else {
                break;
            };
            lfos.push(Lfo {
                lsid,
                starts: Vec::new(),
                levels: Vec::new(),
            });
            counts.push(clfolvl.min(9));
        }
        // LFOData follow the LFOs: cp, then the LFOLVL overrides.
        let mut at = base + 4 + count * 16;
        'data: for (lfo, n) in lfos.iter_mut().zip(counts) {
            at += 4;
            for _ in 0..n {
                let (Some(start), Some(flags)) = (i32_at(table, at), u8_at(table, at + 4)) else {
                    break 'data;
                };
                at += 8;
                if flags & 0x20 != 0 {
                    let Some((l, next)) = level(table, at) else {
                        break 'data;
                    };
                    lfo.levels.push((flags & 0xF, l));
                    at = next;
                } else if flags & 0x10 != 0 {
                    lfo.starts.push((flags & 0xF, start));
                }
            }
        }
    }
    (lists, lfos)
}
