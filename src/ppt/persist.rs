//! The user edit chain and the persist directory ([MS-PPT] 2.1.2, 2.3.3–2.3.5).

use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};

use super::PptError;
use crate::odraw::records::{parse_one_counted, Clamp, Record};
use crate::odraw::{u32_at, Limits};

/// Record types of the `PowerPoint Document` stream ([MS-PPT] 2.13.24).
pub(crate) mod rt {
    pub const DOCUMENT: u16 = 0x03E8;
    pub const DOCUMENT_ATOM: u16 = 0x03E9;
    pub const SLIDE: u16 = 0x03EE;
    pub const SLIDE_ATOM: u16 = 0x03EF;
    pub const NOTES: u16 = 0x03F0;
    pub const NOTES_ATOM: u16 = 0x03F1;
    pub const ENVIRONMENT: u16 = 0x03F2;
    pub const SLIDE_PERSIST_ATOM: u16 = 0x03F3;
    pub const MAIN_MASTER: u16 = 0x03F8;
    pub const EX_OBJ_LIST: u16 = 0x0409;
    pub const PP_DRAWING_GROUP: u16 = 0x040B;
    pub const DRAWING: u16 = 0x040C;
    pub const FONT_COLLECTION: u16 = 0x07D5;
    pub const COLOR_SCHEME: u16 = 0x07F0;
    pub const OE_PLACEHOLDER: u16 = 0x0BC3;
    pub const OUTLINE_TEXT_REF: u16 = 0x0F9E;
    pub const TEXT_HEADER: u16 = 0x0F9F;
    pub const TEXT_CHARS: u16 = 0x0FA0;
    pub const STYLE_TEXT_PROP: u16 = 0x0FA1;
    pub const TX_MASTER_STYLE: u16 = 0x0FA3;
    pub const TEXT_BYTES: u16 = 0x0FA8;
    pub const MASTER_TEXT_PROP: u16 = 0x0FA2;
    pub const TEXT_BOOKMARK: u16 = 0x0FA7;
    pub const TEXT_SPECIAL_INFO: u16 = 0x0FAA;
    pub const FONT_ENTITY: u16 = 0x0FB7;
    pub const CSTRING: u16 = 0x0FBA;
    pub const EX_HYPERLINK_ATOM: u16 = 0x0FD3;
    pub const EX_HYPERLINK: u16 = 0x0FD7;
    pub const TX_INTERACTIVE_INFO: u16 = 0x0FDF;
    pub const SLIDE_LIST_WITH_TEXT: u16 = 0x0FF0;
    pub const INTERACTIVE_INFO: u16 = 0x0FF2;
    pub const INTERACTIVE_INFO_ATOM: u16 = 0x0FF3;
    pub const USER_EDIT: u16 = 0x0FF5;
    pub const CURRENT_USER: u16 = 0x0FF6;
    pub const PERSIST_DIRECTORY: u16 = 0x1772;
    pub const CRYPT_SESSION: u16 = 0x2F14;
}

/// `headerToken` of an encrypted file's `CurrentUserAtom`.
const ENCRYPTED_TOKEN: u32 = 0xF3D1_C4DF;
/// Most user edits followed.
const MAX_EDITS: usize = 4096;

/// Most record headers [`repair`] patches in one stream.
const MAX_CLAMPS: usize = 10_000;

/// Persist directories, and the records of persist objects, are together at most this many times
/// as large as the stream. Those of a sound file share nothing, so they are smaller than it; in
/// a damaged one some do.
const MAX_SHARED: usize = 4;

fn shared(what: &str) -> PptError {
    PptError::Limit(format!("the {what} share their bytes"))
}

/// The live persist objects of a presentation: persist id to stream offset.
pub(crate) struct Persist<'a> {
    pub stream: &'a [u8],
    pub offsets: HashMap<u32, usize>,
    /// Persist id of the `DocumentContainer`.
    pub document: u32,
    /// Offset of the newest `UserEditAtom`; `None` when the edits are lost and the persist
    /// directories were found by scanning the stream.
    pub edit: Option<usize>,
    /// What the read had to work around (a broken edit chain); empty for a sound file.
    pub repairs: Vec<&'static str>,
}

impl<'a> Persist<'a> {
    /// Walks the edit chain from `Current User` (or, when that stream is missing or damaged,
    /// from the last `UserEditAtom` in the stream). Like Apache POI's lenient mode, an older
    /// edit that is damaged ends the chain, and a file without a usable edit is read from the
    /// persist directories found in the stream; both are noted in [`Persist::repairs`].
    pub fn read(stream: &'a [u8], current_user: &[u8]) -> Result<Persist<'a>, PptError> {
        if stream.is_empty() {
            return Err(PptError::Corrupt(
                "the PowerPoint Document stream is empty".into(),
            ));
        }
        let start = match current_edit(current_user)? {
            Some(at) if is_user_edit(stream, at) => Some(at),
            _ => last_user_edit(stream),
        };
        let Some(start) = start else {
            return scan(stream);
        };
        let mut offsets = HashMap::new();
        let mut seen = HashSet::new();
        let mut document = None;
        let mut repairs = Vec::new();
        let mut at = start;
        let mut directories = 0usize;
        while seen.insert(at) {
            if seen.len() > MAX_EDITS {
                return Err(PptError::Limit(format!("more than {MAX_EDITS} user edits")));
            }
            if !is_user_edit(stream, at) {
                repairs.push("user edit chain broken");
                break;
            }
            let body = &stream[at + 8..];
            let rec_len = u32_at(stream, at + 4);
            if rec_len >= 32 && u32_at(body, 28) != 0 {
                return Err(PptError::Encrypted);
            }
            let mut found = HashMap::new();
            let directory = u32_at(body, 12) as usize;
            // Counted only as far as it can be read.
            let len = u32_at(stream, directory.saturating_add(4)) as usize;
            directories = directories.saturating_add(len.min(stream.len()));
            if directories > MAX_SHARED * stream.len() {
                return Err(shared("persist directories"));
            }
            match read_directory(stream, directory, &mut found) {
                Ok(()) => {}
                Err(PptError::Corrupt(_)) if at == start => return scan(stream),
                Err(PptError::Corrupt(_)) => {
                    repairs.push("user edit chain broken");
                    break;
                }
                Err(e) => return Err(e),
            }
            for (id, off) in found {
                offsets.entry(id).or_insert(off);
            }
            document.get_or_insert(u32_at(body, 16));
            let last = u32_at(body, 8) as usize;
            if last == 0 {
                break;
            }
            at = last;
        }
        let document = document.ok_or_else(|| PptError::Corrupt("no document reference".into()))?;
        Ok(Persist {
            stream,
            offsets,
            document,
            edit: Some(start),
            repairs,
        })
    }

    /// Whether `ids`, the slides of a list, name the same objects again and again.
    pub fn check_repeats(&self, ids: impl Iterator<Item = u32>) -> Result<(), PptError> {
        let mut seen = HashSet::new();
        let mut again = 0usize;
        for id in ids {
            let Some(&at) = self.offsets.get(&id) else {
                continue;
            };
            if !seen.insert(at) {
                let len = u32_at(self.stream, at.saturating_add(4)) as usize;
                again = again.saturating_add(len.min(self.stream.len()));
            }
        }
        if again > MAX_SHARED * self.stream.len() {
            return Err(shared("slides"));
        }
        Ok(())
    }

    /// The record of persist object `id`, parsed with its children.
    pub fn object(&self, id: u32, limits: &Limits) -> Result<Record<'a>, PptError> {
        let at = *self
            .offsets
            .get(&id)
            .ok_or_else(|| PptError::Corrupt(format!("persist object {id} missing")))?;
        let bytes = self
            .stream
            .get(at..)
            .ok_or_else(|| PptError::Corrupt(format!("persist object {id} past the end")))?;
        record_at(bytes, at, limits)
    }
}

/// The persist object at the start of `bytes` (stream offset `at`), parsed with its children.
/// A container holding opaque data is a leaf ([`parse_one_lenient`](crate::odraw::records::parse_one_lenient)); a record whose length
/// runs past its container is an error here: [`repair`] fixes those first.
pub(crate) fn record_at<'a>(
    bytes: &'a [u8],
    at: usize,
    limits: &Limits,
) -> Result<Record<'a>, PptError> {
    let mut clamps = Vec::new();
    let rec = lenient_record_at(bytes, at, limits, &mut clamps, &mut 0)?;
    match clamps.first() {
        None => Ok(rec),
        Some((off, _)) => Err(PptError::Corrupt(format!(
            "record length at {off} past the end"
        ))),
    }
}

/// [`record_at`] noting each record cut at its container's end in `clamps`. The
/// `CryptSession10Container` a decrypted deck keeps holds an encryption header, not records,
/// so it is returned as a leaf.
fn lenient_record_at<'a>(
    bytes: &'a [u8],
    at: usize,
    limits: &Limits,
    clamps: &mut Vec<Clamp>,
    count: &mut usize,
) -> Result<Record<'a>, PptError> {
    if bytes.len() >= 8 && u16::from_le_bytes([bytes[2], bytes[3]]) == rt::CRYPT_SESSION {
        let end = (u32_at(bytes, 4) as usize)
            .checked_add(8)
            .filter(|&e| e <= bytes.len())
            .ok_or_else(|| PptError::Corrupt(format!("crypt session at {at} past the end")))?;
        return Ok(Record {
            ver: (bytes[0] & 0xF),
            instance: u16::from_le_bytes([bytes[0], bytes[1]]) >> 4,
            rec_type: rt::CRYPT_SESSION,
            offset: at,
            raw: &bytes[..end],
            children: Vec::new(),
        });
    }
    Ok(parse_one_counted(bytes, at, limits, clamps, count)?)
}

/// The `PowerPoint Document` stream with its damage repaired, and what was repaired (empty
/// for a sound file, which is returned unchanged).
///
/// Each record whose length runs past its container (or past the stream) gets the length
/// that fits, as Apache POI reads it: only the length fields change, so every offset stays
/// valid. Records are reached from every live persist object; at most [`MAX_CLAMPS`] headers
/// are patched, in at most four passes (a patch can expose another record when two persist
/// offsets overlap). A broken edit chain is read leniently by [`Persist::read`] and noted too.
pub(crate) fn repair<'s>(
    stream: &'s [u8],
    current_user: &[u8],
) -> Result<(Cow<'s, [u8]>, Vec<&'static str>), PptError> {
    let persist = Persist::read(stream, current_user)?;
    let mut repairs = persist.repairs.clone();
    let offsets: BTreeSet<usize> = persist.offsets.values().copied().collect();
    let limits = Limits::default();
    let mut fixed = Cow::Borrowed(stream);
    let mut patched = 0usize;
    for _ in 0..4 {
        let mut clamps = Vec::new();
        let mut records = 0usize;
        for &at in &offsets {
            if let Some(bytes) = fixed.get(at..) {
                // A persist object that does not parse at all is skipped by the readers.
                let mut count = 0;
                let _ = lenient_record_at(bytes, at, &limits, &mut clamps, &mut count);
                records += count;
            }
            // A record has a header of 8 bytes; one of no object is counted too.
            if records > MAX_SHARED * (stream.len() / 8) + offsets.len() {
                return Err(shared("persist objects"));
            }
        }
        if clamps.is_empty() {
            break;
        }
        patched += clamps.len();
        if patched > MAX_CLAMPS {
            return Err(PptError::Limit(format!(
                "more than {MAX_CLAMPS} damaged records"
            )));
        }
        let bytes = fixed.to_mut();
        for (at, len) in clamps {
            bytes[at + 4..at + 8].copy_from_slice(&len.to_le_bytes());
        }
    }
    if patched > 0 {
        repairs.push("record length past its container");
    }
    Ok((fixed, repairs))
}

/// Reads a stream whose edits are lost from the persist directories it still holds: every
/// whole `PersistDirectoryAtom` in the stream, a later one winning for the same persist id,
/// and the newest `DocumentContainer` they reach as the document.
fn scan(stream: &[u8]) -> Result<Persist<'_>, PptError> {
    let mut offsets = HashMap::new();
    let mut directories = 0usize;
    for at in (0..stream.len().saturating_sub(8)).rev() {
        let len = u32_at(stream, at + 4) as usize;
        let whole = u16::from_le_bytes([stream[at], stream[at + 1]]) == 0
            && u16::from_le_bytes([stream[at + 2], stream[at + 3]]) == rt::PERSIST_DIRECTORY
            && len >= 8
            && len.is_multiple_of(4)
            && at + 8 + len <= stream.len();
        if whole {
            directories += len;
            if directories > MAX_SHARED * stream.len() {
                return Err(shared("persist directories"));
            }
        }
        let mut found = HashMap::new();
        if !whole || read_directory(stream, at, &mut found).is_err() {
            continue;
        }
        let inside = |off: &usize| off.checked_add(8).is_some_and(|e| e <= stream.len());
        if found.values().all(inside) {
            for (id, off) in found {
                offsets.entry(id).or_insert(off);
            }
        }
    }
    let document = offsets
        .iter()
        .filter(|(_, &at)| {
            stream[at] & 0xF == 0xF
                && u16::from_le_bytes([stream[at + 2], stream[at + 3]]) == rt::DOCUMENT
        })
        .max_by_key(|(_, &at)| at)
        .map(|(&id, _)| id)
        .ok_or_else(|| PptError::Corrupt("no UserEditAtom".into()))?;
    Ok(Persist {
        stream,
        offsets,
        document,
        edit: None,
        repairs: vec!["user edits lost"],
    })
}

/// `offsetToCurrentEdit` of the `CurrentUserAtom`; `None` when the stream is not usable.
fn current_edit(user: &[u8]) -> Result<Option<usize>, PptError> {
    if user.len() < 20 || u16::from_le_bytes([user[2], user[3]]) != rt::CURRENT_USER {
        return Ok(None);
    }
    if u32_at(user, 12) == ENCRYPTED_TOKEN {
        return Err(PptError::Encrypted);
    }
    Ok(Some(u32_at(user, 16) as usize))
}

fn is_user_edit(stream: &[u8], at: usize) -> bool {
    let len = u32_at(stream, at.wrapping_add(4)) as usize;
    stream.len() >= at.saturating_add(8)
        && u16::from_le_bytes([stream[at + 2], stream[at + 3]]) == rt::USER_EDIT
        && len >= 28
        && at + 8 + len <= stream.len()
}

/// The last `UserEditAtom` in the stream, for files whose `Current User` is lost.
fn last_user_edit(stream: &[u8]) -> Option<usize> {
    (0..stream.len().saturating_sub(8))
        .rev()
        .find(|&at| stream[at] == 0 && stream[at + 1] == 0 && is_user_edit(stream, at))
}

/// Merges one `PersistDirectoryAtom`: ids already known (from a newer edit) are kept.
fn read_directory(stream: &[u8], at: usize, out: &mut HashMap<u32, usize>) -> Result<(), PptError> {
    let rec = stream
        .get(at..)
        .filter(|b| b.len() >= 8 && u16::from_le_bytes([b[2], b[3]]) == rt::PERSIST_DIRECTORY)
        .ok_or_else(|| PptError::Corrupt(format!("no persist directory at {at}")))?;
    let len = u32_at(rec, 4) as usize;
    let body = rec
        .get(8..8usize.saturating_add(len))
        .ok_or_else(|| PptError::Corrupt("persist directory past the end".into()))?;
    let mut i = 0;
    while i + 4 <= body.len() {
        let head = u32_at(body, i);
        let (first, count) = (head & 0x000F_FFFF, (head >> 20) as usize);
        i += 4;
        for k in 0..count {
            if i + 4 > body.len() {
                return Err(PptError::Corrupt(
                    "persist directory entry past the end".into(),
                ));
            }
            let id = first + k as u32;
            if id >= 1 << 20 {
                return Err(PptError::Limit("persist id over 2^20".into()));
            }
            out.entry(id).or_insert(u32_at(body, i) as usize);
            i += 4;
        }
    }
    Ok(())
}
