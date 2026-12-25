//! `.ppt`: the `CryptSession10Container` and encrypted persist objects (MS-PPT 2.3.7).
//!
//! The newest `UserEditAtom` names the crypt session's persist id. Every other live persist
//! object is encrypted from its record header on with a fresh RC4 key of block = persist id;
//! `UserEditAtom` and `PersistDirectoryAtom` records stay plain. Each `Pictures` record is
//! encrypted the same way with block 0.

use std::collections::{HashMap, HashSet};

use super::cipher::{Header, Rc4, Secret};
use super::{Cipher, CryptoError, Direction, Format, Found, Key, Lock, Method};

const USER_EDIT: u16 = 0x0FF5;
const PERSIST_DIRECTORY: u16 = 0x1772;
const CRYPT_SESSION: u16 = 0x2F14;
const PLAIN_TOKEN: u32 = 0xE391_C05F;
const ENCRYPTED_TOKEN: u32 = 0xF3D1_C4DF;
const MAX_EDITS: usize = 4096;
const MAX_ID: u32 = 1 << 20;

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        b.get(at..at.checked_add(2)?)?.try_into().ok()?,
    ))
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}
fn corrupt(why: impl Into<String>) -> CryptoError {
    CryptoError::Corrupt(why.into())
}

/// The edit chain: user edit offsets (newest first), live persist offsets, and the crypt
/// session id named by the newest edit that has the field (0 when none).
struct Chain {
    edits: Vec<usize>,
    offsets: HashMap<u32, usize>,
    session: u32,
}

fn chain(stream: &[u8], user: &[u8]) -> Result<Chain, CryptoError> {
    let mut at = u32_at(user, 16).ok_or_else(|| corrupt("short Current User"))? as usize;
    let (mut edits, mut offsets, mut seen, mut session) =
        (Vec::new(), HashMap::new(), HashSet::new(), 0);
    while seen.insert(at) {
        if seen.len() > MAX_EDITS {
            return Err(CryptoError::Limit(format!(
                "more than {MAX_EDITS} user edits"
            )));
        }
        let len = u32_at(stream, at + 4).ok_or_else(|| corrupt("user edit past the end"))? as usize;
        if u16_at(stream, at + 2) != Some(USER_EDIT) || len < 28 || at + 8 + len > stream.len() {
            return Err(corrupt(format!("no UserEditAtom at {at}")));
        }
        let body = &stream[at + 8..at + 8 + len];
        if len >= 32 && session == 0 {
            session = u32_at(body, 28).unwrap_or(0);
        }
        edits.push(at);
        let dir = u32_at(body, 12).unwrap_or(0) as usize;
        let dlen = u32_at(stream, dir + 4)
            .ok_or_else(|| corrupt("persist directory past the end"))? as usize;
        if u16_at(stream, dir + 2) != Some(PERSIST_DIRECTORY) || dir + 8 + dlen > stream.len() {
            return Err(corrupt(format!("no persist directory at {dir}")));
        }
        let d = &stream[dir + 8..dir + 8 + dlen];
        let mut i = 0;
        while i + 4 <= d.len() {
            let head = u32_at(d, i).unwrap_or(0);
            i += 4;
            for k in 0..(head >> 20) {
                let id = (head & 0xF_FFFF) + k;
                let off = u32_at(d, i).ok_or_else(|| corrupt("persist entry past the end"))?;
                if id >= MAX_ID {
                    return Err(CryptoError::Limit("persist id over 2^20".into()));
                }
                offsets.entry(id).or_insert(off as usize);
                i += 4;
            }
        }
        match u32_at(body, 8).unwrap_or(0) {
            0 => break,
            last => at = last as usize,
        }
    }
    Ok(Chain {
        edits,
        offsets,
        session,
    })
}

fn streams(file: &crate::cfb::Compound<'_>) -> Result<(Vec<u8>, Vec<u8>), CryptoError> {
    let doc = file
        .stream("PowerPoint Document")
        .map_err(|e| corrupt(e.to_string()))?;
    let user = file
        .stream("Current User")
        .map_err(|e| corrupt(e.to_string()))?;
    Ok((doc, user))
}

/// The body of the record at `at` with type `t`.
fn body(stream: &[u8], at: usize, t: u16) -> Option<&[u8]> {
    let len = u32_at(stream, at + 4)? as usize;
    (u16_at(stream, at + 2)? == t).then_some(())?;
    stream.get(at + 8..at.checked_add(8)?.checked_add(len)?)
}

/// Whether the file has the mark of an encrypted one, or names a crypt session.
pub(super) fn says_encrypted(file: &crate::cfb::Compound<'_>) -> bool {
    let Ok((doc, user)) = streams(file) else {
        return false;
    };
    u32_at(&user, 12) == Some(ENCRYPTED_TOKEN) || chain(&doc, &user).is_ok_and(|c| c.session != 0)
}

pub(super) fn find(file: &crate::cfb::Compound<'_>) -> Result<Found, CryptoError> {
    let (doc, user) = streams(file)?;
    let c = chain(&doc, &user)?;
    if c.session == 0 {
        return Err(CryptoError::NotEncrypted);
    }
    let at = *c
        .offsets
        .get(&c.session)
        .ok_or_else(|| corrupt("crypt session missing"))?;
    let header =
        body(&doc, at, CRYPT_SESSION).ok_or_else(|| corrupt("no CryptSession10Container"))?;
    let (h, _) = Header::parse(header)?;
    let method = if matches!(h, Header::Rc4 { .. }) {
        Method::Rc4
    } else {
        Method::CryptoApi
    };
    Ok(Found {
        lock: Lock {
            format: Format::Ppt,
            method,
        },
        header: header.to_vec(),
        extra: c.session,
        cipher: Cipher::Rc4(h),
    })
}

/// Applies a fresh RC4 of `block` to the record at `at` (header included).
fn record(
    stream: &mut [u8],
    at: usize,
    secret: &Secret,
    block: u32,
    dir: Direction,
) -> Result<usize, CryptoError> {
    let mut head = stream
        .get(at..at + 8)
        .ok_or_else(|| corrupt(format!("record at {at} past the end")))?
        .to_vec();
    if dir == Direction::Decrypt {
        Rc4::new(&secret.block_key(block)).apply(&mut head);
    }
    let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    let end = at
        .checked_add(8 + len)
        .filter(|&e| e <= stream.len())
        .ok_or_else(|| corrupt(format!("record at {at} past the end")))?;
    Rc4::new(&secret.block_key(block)).apply(&mut stream[at..end]);
    Ok(end)
}

pub(super) fn transform(
    file: &crate::cfb::Compound<'_>,
    key: &Key,
    dir: Direction,
    out: &mut crate::cfb::Writer,
) -> Result<(), CryptoError> {
    let (mut doc, mut user) = streams(file)?;
    let c = chain(&doc, &user)?;
    for (&id, &at) in &c.offsets {
        if id != key.extra {
            record(&mut doc, at, &key.secret, id, dir)?;
        }
    }
    let (token, field) = match dir {
        Direction::Decrypt => (PLAIN_TOKEN, 0),
        Direction::Encrypt => (ENCRYPTED_TOKEN, key.extra),
    };
    for at in c.edits {
        if u32_at(&doc, at + 4).unwrap_or(0) >= 32 {
            doc[at + 36..at + 40].copy_from_slice(&field.to_le_bytes());
        }
    }
    if user.len() >= 16 {
        user[12..16].copy_from_slice(&token.to_le_bytes());
    }
    if file.contains("Pictures") {
        let mut pics = file
            .stream("Pictures")
            .map_err(|e| corrupt(e.to_string()))?;
        let mut at = 0;
        while at + 8 <= pics.len() {
            at = record(&mut pics, at, &key.secret, 0, dir)?;
        }
        out.replace("Pictures", pics);
    }
    out.replace("PowerPoint Document", doc);
    out.replace("Current User", user);
    Ok(())
}

/// Adds a crypt session (a new persist object, directory and user edit) to a plain
/// presentation and locks it (fixtures only).
#[cfg(any(test, feature = "test-support", debug_assertions))]
pub(super) fn lock_new(file: &crate::cfb::Compound<'_>, key: &Key) -> Result<Vec<u8>, CryptoError> {
    let (mut doc, mut user) = streams(file)?;
    let c = chain(&doc, &user)?;
    let newest = c.edits[0];
    let id = c.offsets.keys().max().copied().unwrap_or(0) + 1;
    let session_at = doc.len() as u32;
    doc.extend(0x000Fu16.to_le_bytes());
    doc.extend(CRYPT_SESSION.to_le_bytes());
    doc.extend((key.header.len() as u32).to_le_bytes());
    doc.extend(&key.header);
    let dir_at = doc.len() as u32;
    doc.extend([0, 0]);
    doc.extend(PERSIST_DIRECTORY.to_le_bytes());
    doc.extend(8u32.to_le_bytes());
    doc.extend((id | (1 << 20)).to_le_bytes());
    doc.extend(session_at.to_le_bytes());
    let mut e = doc[newest + 8..newest + 36].to_vec();
    e[8..12].copy_from_slice(&(newest as u32).to_le_bytes());
    e[12..16].copy_from_slice(&dir_at.to_le_bytes());
    let seed = u32::from_le_bytes([e[20], e[21], e[22], e[23]]).max(id);
    e[20..24].copy_from_slice(&seed.to_le_bytes());
    e.extend(0u32.to_le_bytes());
    let edit_at = doc.len() as u32;
    doc.extend([0, 0]);
    doc.extend(USER_EDIT.to_le_bytes());
    doc.extend(32u32.to_le_bytes());
    doc.extend(e);
    user[16..20].copy_from_slice(&edit_at.to_le_bytes());
    let mut staged = crate::cfb::Writer::copy_of(file).map_err(|e| corrupt(e.to_string()))?;
    staged
        .replace("PowerPoint Document", doc)
        .replace("Current User", user);
    let staged = staged.finish().map_err(|e| corrupt(e.to_string()))?;
    let mut key = key.clone();
    key.extra = id;
    super::relock(&staged, &key)
}
