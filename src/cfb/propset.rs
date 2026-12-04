//! The `\u{5}SummaryInformation` property set ([MS-OLEPS]): the document properties that
//! `.xls`, `.doc` and `.ppt` files keep in a stream of that name.
//!
//! [`read_summary`] reads title, subject, author, keywords, comments and last author, and the
//! codepage that byte strings use. [`write_summary`] writes them as one property set.
//!
//! Text is decoded for codepage 1200 (UTF-16), 65001 (UTF-8) and 1252 (Windows Latin-1); a
//! byte string in another codepage is read as UTF-8 when valid and as Latin-1 otherwise.
//! [`write_summary`] writes 1200, 65001 and 1252 (characters 1252 lacks become `?`) and refuses
//! other codepages.

use super::{u16_at, u32_at, CfbError};

/// The stream name of the summary information property set (`\u{5}SummaryInformation`).
pub const SUMMARY_STREAM: &str = "\u{5}SummaryInformation";

/// FMTID_SummaryInformation, F29F85E0-4FF9-1068-AB91-08002B27B3D9, as stored.
const FMTID_SUMMARY: [u8; 16] = [
    0xE0, 0x85, 0x9F, 0xF2, 0xF9, 0x4F, 0x68, 0x10, 0xAB, 0x91, 0x08, 0x00, 0x2B, 0x27, 0xB3, 0xD9,
];

const PID_CODEPAGE: u32 = 1;
const PID_TITLE: u32 = 2;
const PID_SUBJECT: u32 = 3;
const PID_AUTHOR: u32 = 4;
const PID_KEYWORDS: u32 = 5;
const PID_COMMENTS: u32 = 6;
const PID_LAST_AUTHOR: u32 = 8;

const VT_I2: u32 = 0x02;
const VT_LPSTR: u32 = 0x1E;
const VT_LPWSTR: u32 = 0x1F;

/// The text properties of a summary information stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    /// The codepage of byte strings: 1200 (UTF-16), 65001 (UTF-8), 1252, or another.
    pub codepage: u16,
    /// Title.
    pub title: Option<String>,
    /// Subject.
    pub subject: Option<String>,
    /// Author.
    pub author: Option<String>,
    /// Keywords.
    pub keywords: Option<String>,
    /// Comments.
    pub comments: Option<String>,
    /// Last saved by.
    pub last_author: Option<String>,
}

impl Default for Summary {
    /// No properties, codepage 1200.
    fn default() -> Self {
        Summary {
            codepage: 1200,
            title: None,
            subject: None,
            author: None,
            keywords: None,
            comments: None,
            last_author: None,
        }
    }
}

const CP1252_HIGH: [u16; 32] = [
    0x20AC, 0x81, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039,
    0x0152, 0x8D, 0x017D, 0x8F, 0x90, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014,
    0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x9D, 0x017E, 0x0178,
];

fn decode_1252(b: &[u8]) -> String {
    b.iter()
        .map(|&x| match x {
            0x80..=0x9F => char::from_u32(CP1252_HIGH[(x - 0x80) as usize] as u32).unwrap_or('?'),
            _ => x as char,
        })
        .collect()
}

fn encode_1252(s: &str) -> Vec<u8> {
    s.chars()
        .map(|c| {
            let u = c as u32;
            if u < 0x80 || (0xA0..=0xFF).contains(&u) {
                u as u8
            } else {
                CP1252_HIGH
                    .iter()
                    .position(|&h| h as u32 == u)
                    .map_or(b'?', |i| 0x80 + i as u8)
            }
        })
        .collect()
}

/// The text of a VT_LPSTR (`wide` false) or VT_LPWSTR value at `at`, up to the first NUL.
fn read_string(sect: &[u8], at: usize, wide: bool, codepage: u16) -> Option<String> {
    let count = u32_at(sect, at + 4) as usize;
    let start = at + 8;
    if wide {
        let bytes = sect.get(start..start.checked_add(count.checked_mul(2)?)?)?;
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|&u| u != 0)
            .collect();
        return Some(String::from_utf16_lossy(&units));
    }
    let bytes = sect.get(start..start.checked_add(count)?)?;
    let bytes = bytes.split(|&b| b == 0).next().unwrap_or(&[]);
    Some(match codepage {
        65001 => String::from_utf8_lossy(bytes).into_owned(),
        1252 => decode_1252(bytes),
        _ => match std::str::from_utf8(bytes) {
            Ok(s) => s.to_string(),
            Err(_) => bytes.iter().map(|&b| b as char).collect(),
        },
    })
}

/// Reads the summary information property set. A stream without the property set, or
/// with a damaged table, is an error; properties that are missing or have an unexpected
/// type are `None`.
pub fn read_summary(stream: &[u8]) -> Result<Summary, CfbError> {
    let bad = || CfbError::Corrupt("property set".into());
    if stream.len() < 48 || u16_at(stream, 0) != 0xFFFE {
        return Err(bad());
    }
    let sets = u32_at(stream, 24) as usize;
    let mut section = None;
    for i in 0..sets.min(16) {
        let at = 28 + 20 * i;
        if stream.get(at..at + 16) == Some(&FMTID_SUMMARY[..]) {
            section = Some(u32_at(stream, at + 16) as usize);
            break;
        }
    }
    let base = section.ok_or_else(bad)?;
    let sect = stream.get(base..).ok_or_else(bad)?;
    let count = (u32_at(sect, 4) as usize).min(256);
    let mut props: Vec<(u32, usize)> = Vec::new();
    for i in 0..count {
        let id = u32_at(sect, 8 + 8 * i);
        let off = u32_at(sect, 12 + 8 * i) as usize;
        if sect.get(off..off + 4).is_none() {
            return Err(bad());
        }
        props.push((id, off));
    }
    let find = |pid: u32| props.iter().find(|(id, _)| *id == pid).map(|&(_, o)| o);
    let codepage = find(PID_CODEPAGE)
        .filter(|&o| u32_at(sect, o) & 0xFFFF == VT_I2)
        .map(|o| u16_at(sect, o + 4))
        .unwrap_or(1252);
    let text = |pid: u32| {
        let o = find(pid)?;
        match u32_at(sect, o) & 0xFFFF {
            VT_LPSTR => read_string(sect, o, false, codepage),
            VT_LPWSTR => read_string(sect, o, true, codepage),
            _ => None,
        }
    };
    Ok(Summary {
        codepage,
        title: text(PID_TITLE),
        subject: text(PID_SUBJECT),
        author: text(PID_AUTHOR),
        keywords: text(PID_KEYWORDS),
        comments: text(PID_COMMENTS),
        last_author: text(PID_LAST_AUTHOR),
    })
}

fn pad4(v: &mut Vec<u8>) {
    while !v.len().is_multiple_of(4) {
        v.push(0);
    }
}

/// Writes the properties that are `Some` as a one-section property set, in `summary.codepage`.
pub fn write_summary(summary: &Summary) -> Result<Vec<u8>, CfbError> {
    let cp = summary.codepage;
    if !matches!(cp, 1200 | 65001 | 1252) {
        return Err(CfbError::Invalid(format!("cannot write codepage {cp}")));
    }
    let mut values: Vec<(u32, Vec<u8>)> = Vec::new();
    let mut codepage = VT_I2.to_le_bytes().to_vec();
    codepage.extend_from_slice(&cp.to_le_bytes());
    pad4(&mut codepage);
    values.push((PID_CODEPAGE, codepage));
    for (pid, text) in [
        (PID_TITLE, &summary.title),
        (PID_SUBJECT, &summary.subject),
        (PID_AUTHOR, &summary.author),
        (PID_KEYWORDS, &summary.keywords),
        (PID_COMMENTS, &summary.comments),
        (PID_LAST_AUTHOR, &summary.last_author),
    ] {
        let Some(text) = text else { continue };
        let mut v = Vec::new();
        if cp == 1200 {
            let units: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            v.extend_from_slice(&VT_LPWSTR.to_le_bytes());
            v.extend_from_slice(&(units.len() as u32).to_le_bytes());
            for u in units {
                v.extend_from_slice(&u.to_le_bytes());
            }
        } else {
            let mut bytes = if cp == 65001 {
                text.as_bytes().to_vec()
            } else {
                encode_1252(text)
            };
            bytes.push(0);
            v.extend_from_slice(&VT_LPSTR.to_le_bytes());
            v.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            v.extend_from_slice(&bytes);
        }
        pad4(&mut v);
        values.push((pid, v));
    }
    let table = 8 + 8 * values.len();
    let mut section = Vec::new();
    section.extend_from_slice(&[0; 4]); // size, patched below
    section.extend_from_slice(&(values.len() as u32).to_le_bytes());
    let mut offset = table;
    for (pid, v) in &values {
        section.extend_from_slice(&pid.to_le_bytes());
        section.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += v.len();
    }
    for (_, v) in &values {
        section.extend_from_slice(v);
    }
    let size = section.len() as u32;
    section[..4].copy_from_slice(&size.to_le_bytes());

    let mut out = Vec::new();
    out.extend_from_slice(&0xFFFEu16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // version
    out.extend_from_slice(&0x0002_0006u32.to_le_bytes()); // system identifier
    out.extend_from_slice(&[0; 16]); // CLSID
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&FMTID_SUMMARY);
    out.extend_from_slice(&48u32.to_le_bytes());
    out.extend_from_slice(&section);
    Ok(out)
}
