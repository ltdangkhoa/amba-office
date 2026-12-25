//! `.xls`: FILEPASS and the record-stream encryption of MS-XLS 2.2.10.
//!
//! Record headers are never encrypted, nor are the bodies of BOF, FILEPASS, UsrExcl,
//! FileLock, InterfaceHdr, RRDInfo and RRDHead, nor the `lbPlyPos` field of BoundSheet8.
//! RC4 keys change every 1,024 stream bytes; XOR uses array entry `(p + record length) % 16`.

use super::cipher::{self, Header, Secret};
use super::{Cipher, CryptoError, Direction, Format, Found, Key, Lock, Method};

const BOF: u16 = 0x0809;
const EOF: u16 = 0x000A;
const FILEPASS: u16 = 0x002F;
const BOUNDSHEET: u16 = 0x0085;
const INDEX: u16 = 0x020B;
const EXTSST: u16 = 0x00FF;
const PLAIN: [u16; 7] = [BOF, FILEPASS, 0x0194, 0x0195, 0x00E1, 0x0196, 0x0138];
const BLOCK: usize = 1024;

/// `(offset, type, body length)` of every record.
fn records(stream: &[u8]) -> Result<Vec<(usize, u16, usize)>, CryptoError> {
    let mut out = Vec::new();
    let mut at = 0;
    while at + 4 <= stream.len() {
        let t = u16::from_le_bytes([stream[at], stream[at + 1]]);
        let len = u16::from_le_bytes([stream[at + 2], stream[at + 3]]) as usize;
        if at + 4 + len > stream.len() {
            return Err(CryptoError::Corrupt(format!("record at {at} past the end")));
        }
        out.push((at, t, len));
        at += 4 + len;
    }
    Ok(out)
}

/// Index (in `records`) of the globals FILEPASS, if any.
fn filepass(recs: &[(usize, u16, usize)]) -> Option<usize> {
    for (i, &(_, t, _)) in recs.iter().enumerate() {
        match t {
            FILEPASS => return Some(i),
            EOF => return None,
            _ => {}
        }
    }
    None
}

/// Whether the stream `name` has a FILEPASS in its globals. Reads no further than that.
pub(super) fn says_encrypted(file: &crate::cfb::Compound<'_>, name: &str) -> bool {
    let Ok(stream) = file.stream(name) else {
        return false;
    };
    let mut at = 0;
    while let Some(head) = stream.get(at..at + 4) {
        match u16::from_le_bytes([head[0], head[1]]) {
            FILEPASS => return true,
            EOF => return false,
            t if at == 0 && t != BOF => return false,
            _ => at += 4 + u16::from_le_bytes([head[2], head[3]]) as usize,
        }
    }
    false
}

pub(super) fn find(file: &crate::cfb::Compound<'_>) -> Result<Found, CryptoError> {
    let stream = file
        .stream("Workbook")
        .map_err(|e| CryptoError::Corrupt(e.to_string()))?;
    let recs = records(&stream)?;
    if recs.first().map(|r| r.1) != Some(BOF) {
        return Err(CryptoError::NotEncrypted);
    }
    let i = filepass(&recs).ok_or(CryptoError::NotEncrypted)?;
    let (at, _, len) = recs[i];
    let body = stream[at + 4..at + 4 + len].to_vec();
    let bad = || CryptoError::Corrupt("short FILEPASS".into());
    let kind = u16::from_le_bytes([
        *body.first().ok_or_else(bad)?,
        *body.get(1).ok_or_else(bad)?,
    ]);
    let (method, cipher) = match kind {
        0 => {
            let v = body.get(4..6).ok_or_else(bad)?;
            (
                Method::Xor,
                Cipher::Xor {
                    verifier: u16::from_le_bytes([v[0], v[1]]),
                },
            )
        }
        1 => {
            let (h, _) = Header::parse(&body[2..])?;
            let m = if matches!(h, Header::Rc4 { .. }) {
                Method::Rc4
            } else {
                Method::CryptoApi
            };
            (m, Cipher::Rc4(h))
        }
        k => return Err(CryptoError::Unsupported(format!("FILEPASS type {k}"))),
    };
    Ok(Found {
        lock: Lock {
            format: Format::Xls,
            method,
        },
        header: body,
        extra: i as u32,
        cipher,
    })
}

/// Moves the absolute stream offsets that point at or past `from` by `delta`.
fn shift(stream: &mut [u8], from: usize, delta: i64) -> Result<(), CryptoError> {
    let fix = |stream: &mut [u8], at: usize| {
        let v = u32::from_le_bytes(stream[at..at + 4].try_into().expect("4 bytes"));
        if v as usize >= from {
            let n = (v as i64 + delta).clamp(0, u32::MAX as i64) as u32;
            stream[at..at + 4].copy_from_slice(&n.to_le_bytes());
        }
    };
    for (at, t, len) in records(stream)? {
        let body = at + 4;
        match t {
            BOUNDSHEET if len >= 4 => fix(stream, body),
            INDEX if len >= 16 => {
                let mut p = body + 16;
                while p + 4 <= body + len {
                    fix(stream, p);
                    p += 4;
                }
            }
            EXTSST if len >= 2 => {
                let mut p = body + 2;
                while p + 8 <= body + len {
                    fix(stream, p);
                    p += 8;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Applies the cipher to every encrypted byte of the records after FILEPASS (record `fp`).
fn apply(stream: &mut [u8], fp: usize, secret: &Secret, dir: Direction) -> Result<(), CryptoError> {
    let recs = records(stream)?;
    let mut ranges = Vec::new();
    for &(at, t, len) in recs.iter().skip(fp + 1) {
        if PLAIN.contains(&t) || len == 0 {
            continue;
        }
        let skip = if t == BOUNDSHEET { 4.min(len) } else { 0 };
        ranges.push((at + 4 + skip, at + 4 + len, len));
    }
    match secret {
        Secret::Xor(arr) => {
            for (start, end, len) in ranges {
                for p in start..end {
                    let k = arr[(p + len) % 16];
                    stream[p] = match dir {
                        Direction::Decrypt => cipher::xor_decrypt(stream[p], k),
                        Direction::Encrypt => cipher::xor_encrypt(stream[p], k),
                    };
                }
            }
        }
        _ => {
            let r: Vec<(usize, usize)> = ranges.iter().map(|&(s, e, _)| (s, e)).collect();
            cipher::rc4_positions(stream, &r, secret, BLOCK);
        }
    }
    Ok(())
}

pub(super) fn transform(
    file: &crate::cfb::Compound<'_>,
    key: &Key,
    dir: Direction,
    out: &mut crate::cfb::Writer,
) -> Result<(), CryptoError> {
    let mut stream = file
        .stream("Workbook")
        .map_err(|e| CryptoError::Corrupt(e.to_string()))?;
    match dir {
        Direction::Decrypt => {
            let recs = records(&stream)?;
            let i = filepass(&recs).ok_or(CryptoError::NotEncrypted)?;
            apply(&mut stream, i, &key.secret, dir)?;
            let (at, _, len) = recs[i];
            stream.drain(at..at + 4 + len);
            shift(&mut stream, at, -((4 + len) as i64))?;
        }
        Direction::Encrypt => {
            let recs = records(&stream)?;
            let n = key.extra as usize;
            if n == 0 || n > recs.len() {
                return Err(CryptoError::Corrupt("no BOF before FILEPASS".into()));
            }
            let at = recs[n - 1].0 + 4 + recs[n - 1].2;
            let len = key.header.len();
            if len > 8224 {
                return Err(CryptoError::Limit("FILEPASS over 8,224 bytes".into()));
            }
            shift(&mut stream, at, (4 + len) as i64)?;
            let mut rec = FILEPASS.to_le_bytes().to_vec();
            rec.extend((len as u16).to_le_bytes());
            rec.extend(&key.header);
            stream.splice(at..at, rec);
            apply(&mut stream, n, &key.secret, dir)?;
        }
    }
    out.replace("Workbook", stream);
    Ok(())
}

/// A FILEPASS body for a new password (fixtures only), inserted after the BOF.
#[cfg(any(test, feature = "test-support", debug_assertions))]
pub(super) fn new_header(method: Method, password: &str) -> (Vec<u8>, u32) {
    let mut body = Vec::new();
    match method {
        Method::Xor => {
            body.extend(0u16.to_le_bytes());
            body.extend(cipher::xor_key(password).to_le_bytes());
            body.extend(cipher::xor_verifier(password).to_le_bytes());
        }
        Method::Rc4 | Method::CryptoApi => {
            body.extend(1u16.to_le_bytes());
            body.extend(cipher::new_header(method == Method::CryptoApi, password));
        }
    }
    (body, 1)
}
