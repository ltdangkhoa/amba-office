//! What the content of a version was when the session read or wrote it.
//!
//! A [`Version`] is the time and the size of a file. Another program can leave both as they were:
//! it saves twice within one step of the file system's clock, or sets the time itself. A write
//! reads the file again anyway, and compares what it reads with the note taken here.
//!
//! A package lists its parts at its end, each with its size and checksum, so for a package that
//! list stands for the content: a few kilobytes are hashed, however large the file is. Of any
//! other file all bytes are.

use std::collections::HashMap;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard};

use crate::held::there;
use crate::{Hash, Version};

/// The files a process keeps notes of. Without its note a file is known by its version alone.
const MAX_NOTES: usize = 1024;
/// The end record of a package without its comment, and with the longest one.
const END: usize = 22;
const LONGEST_END: u64 = END as u64 + u16::MAX as u64;

/// By canonical path. One table for the process, like the locks: the sessions of an app may read
/// through one and write through another.
fn table() -> MutexGuard<'static, HashMap<PathBuf, (Version, Hash)>> {
    static SEEN: LazyLock<Mutex<HashMap<PathBuf, (Version, Hash)>>> =
        LazyLock::new(Default::default);
    SEEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads the file at `path` for a view, and notes its content.
pub(crate) fn read(path: &Path) -> std::io::Result<Vec<u8>> {
    let version = Version::of_file(path).ok();
    let bytes = there(|| std::fs::read(path))?;
    if let Some(version) = version.filter(|v| is_at(path, v)) {
        note(path, &version, sign(&mut Cursor::new(&bytes)).ok());
    }
    Ok(bytes)
}

/// Notes the content of the package at `path` before it is read part by part. Another file is
/// not noted: that would read all of it.
pub(crate) fn note_package(path: &Path) {
    let Ok(version) = Version::of_file(path) else {
        return;
    };
    let sign = || -> std::io::Result<Option<Hash>> {
        let mut file = there(|| std::fs::File::open(path))?;
        let size = file.seek(SeekFrom::End(0))?;
        match parts_at(&mut file, size)? {
            Some(from) => hash_from(&mut file, from).map(Some),
            None => Ok(None),
        }
    };
    let sign = sign().ok().flatten();
    if is_at(path, &version) {
        note(path, &version, sign);
    }
}

fn is_at(path: &Path, version: &Version) -> bool {
    Version::of_file(path).is_ok_and(|now| now == *version)
}

/// The first note of a version stays: a view made from it may still be on a screen when the file
/// is read once more.
fn note(path: &Path, version: &Version, sign: Option<Hash>) {
    let (Ok(file), Some(sign)) = (there(|| path.canonicalize()), sign) else {
        return;
    };
    let mut table = table();
    if table.get(&file).is_some_and(|(v, _)| v == version) {
        return;
    }
    if table.len() >= MAX_NOTES && !table.contains_key(&file) {
        table.clear();
    }
    table.insert(file, (version.clone(), sign));
}

/// Notes that a session wrote `bytes` to `file` (canonical), which gave it `version`.
pub(crate) fn wrote(file: &Path, version: &Version, bytes: &[u8]) {
    forget(file);
    note(file, version, sign(&mut Cursor::new(bytes)).ok());
}

/// Drops the note of `file` (canonical).
pub(crate) fn forget(file: &Path) {
    table().remove(file);
}

/// Whether the file at `file` (canonical) is known to have had another content than `bytes` at
/// `version`.
pub(crate) fn differs(file: &Path, version: &Version, bytes: &[u8]) -> bool {
    let known = match table().get(file) {
        Some((v, known)) if v == version => *known,
        _ => return false,
    };
    sign(&mut Cursor::new(bytes)).is_ok_and(|now| now != known)
}

/// What stands for the content of `file`.
fn sign(file: &mut (impl Read + Seek)) -> std::io::Result<Hash> {
    let size = file.seek(SeekFrom::End(0))?;
    let from = parts_at(file, size)?.unwrap_or(0);
    hash_from(file, from)
}

fn hash_from(file: &mut (impl Read + Seek), from: u64) -> std::io::Result<Hash> {
    file.seek(SeekFrom::Start(from))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(Hash::of(&bytes))
}

/// Where the list of parts of a package starts; `None` when `file` is not a plain package.
fn parts_at(file: &mut (impl Read + Seek), size: u64) -> std::io::Result<Option<u64>> {
    let tail = size.saturating_sub(LONGEST_END);
    file.seek(SeekFrom::Start(tail))?;
    let mut end = Vec::new();
    file.read_to_end(&mut end)?;
    let Some(at) = end.windows(END).rposition(|w| w.starts_with(b"PK\x05\x06")) else {
        return Ok(None);
    };
    let number = |i: usize| u32::from_le_bytes([end[i], end[i + 1], end[i + 2], end[i + 3]]);
    let (length, start) = (u64::from(number(at + 12)), u64::from(number(at + 16)));
    if length == 0 || start + length != tail + at as u64 {
        return Ok(None);
    }
    file.seek(SeekFrom::Start(start))?;
    let mut first = [0; 4];
    file.read_exact(&mut first)?;
    Ok((first == *b"PK\x01\x02").then_some(start))
}

#[cfg(test)]
#[path = "seen_tests.rs"]
mod tests;
