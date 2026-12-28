//! OPC package I/O that preserves untouched parts byte-for-byte.
//!
//! Untouched entries are copied with `raw_copy_file` (compressed bytes, CRC and
//! local header data carried over verbatim); only modified or new parts are re-deflated.

use std::collections::{BTreeMap, HashSet};
use std::io::{Cursor, Write};
use std::sync::Arc;

use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::zip_limits::{self, Limits};

/// The bytes a package was opened from: its own, or shared with the caller (a preview). A clone
/// is the same bytes.
#[derive(Clone)]
enum Original {
    Owned(Arc<Vec<u8>>),
    Shared(Arc<[u8]>),
}

impl AsRef<[u8]> for Original {
    fn as_ref(&self) -> &[u8] {
        match self {
            Original::Owned(b) => b,
            Original::Shared(b) => b,
        }
    }
}

pub struct Package {
    /// The original with its directory, which is read once: a deck has thousands of parts.
    original: ZipArchive<Cursor<Original>>,
    /// Entry names in original order.
    order: Vec<String>,
    /// The same names, to look one up.
    entries: HashSet<String>,
    /// Lazily read part contents.
    cache: BTreeMap<String, Vec<u8>>,
    modified: BTreeMap<String, Vec<u8>>,
    removed: Vec<String>,
    added_order: Vec<String>,
    limits: Limits,
    /// Bytes inflated from the original so far, against `limits`.
    inflated: u64,
    /// Declared uncompressed size of each compressed original entry.
    sizes: BTreeMap<String, u64>,
    /// Modified entries deflated at level 1 on save (a large spliced sheet).
    fast: std::collections::BTreeSet<String>,
    /// Entries replaced by data compressed by the caller: a zip archive of that one entry,
    /// raw-copied on save.
    deflated: BTreeMap<String, crate::zip_write::Segments>,
}

impl Package {
    /// Opens a package within the default [`Limits`].
    pub fn open(bytes: Vec<u8>) -> Result<Self, String> {
        Self::open_with_limits(bytes, &Limits::default())
    }

    /// Opens a package; its entry count, declared total and declared ratios are checked now,
    /// each part's own size cap and the bytes it really inflates to when it is read. A part
    /// that is never read is copied raw on save (never inflated), so a part over the
    /// per-part cap does not stop edits of other parts or of the core properties.
    pub fn open_with_limits(bytes: Vec<u8>, limits: &Limits) -> Result<Self, String> {
        Self::open_original(Original::Owned(Arc::new(bytes)), limits)
    }

    /// [`Package::open_with_limits`] over bytes shared with the caller (no copy).
    pub(crate) fn open_shared(bytes: Arc<[u8]>, limits: &Limits) -> Result<Self, String> {
        Self::open_original(Original::Shared(bytes), limits)
    }

    fn open_original(bytes: Original, limits: &Limits) -> Result<Self, String> {
        let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
        zip_limits::check_declared(&mut zip, limits)?;
        let mut order = Vec::new();
        let mut sizes = BTreeMap::new();
        for i in 0..zip.len() {
            let f = zip.by_index_raw(i).map_err(|e| e.to_string())?;
            let name = f.name().map_err(|e| e.to_string())?.to_string();
            if f.compression() != CompressionMethod::Stored {
                sizes.insert(name.clone(), f.size());
            }
            order.push(name);
        }
        Ok(Self {
            original: zip,
            entries: order.iter().cloned().collect(),
            order,
            cache: BTreeMap::new(),
            modified: BTreeMap::new(),
            removed: vec![],
            added_order: vec![],
            limits: *limits,
            inflated: 0,
            sizes,
            fast: Default::default(),
            deflated: BTreeMap::new(),
        })
    }

    /// Whether reading `name` would be refused because its declared size is over the
    /// per-part cap of this package's limits (a part written in this session never is).
    pub(crate) fn over_part_cap(&self, name: &str) -> bool {
        !self.modified.contains_key(name)
            && !self.cache.contains_key(name)
            && self
                .sizes
                .get(name)
                .is_some_and(|&n| self.limits.over_part_cap(name, n))
    }

    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .order
            .iter()
            .filter(|n| !self.removed.contains(n))
            .cloned()
            .collect();
        v.extend(self.added_order.iter().cloned());
        v
    }

    pub fn has(&self, name: &str) -> bool {
        (self.entries.contains(name) && !self.removed.iter().any(|n| n == name))
            || self.added_order.iter().any(|n| n == name)
    }

    pub fn read(&mut self, name: &str) -> Result<Vec<u8>, String> {
        if self.deflated.contains_key(name) {
            return Err(format!("{name}: written precompressed, not readable"));
        }
        if let Some(m) = self.modified.get(name) {
            return Ok(m.clone());
        }
        if let Some(c) = self.cache.get(name) {
            return Ok(c.clone());
        }
        let mut f = self
            .original
            .by_name(name)
            .map_err(|e| format!("{name}: {e}"))?;
        let buf = zip_limits::read_entry_limited(&mut f, &self.limits, &mut self.inflated)?;
        self.cache.insert(name.to_string(), buf.clone());
        Ok(buf)
    }

    /// [`Package::read`] that does not keep the bytes it inflates (a caller that parses
    /// them once and keeps the tree).
    pub(crate) fn read_uncached(&mut self, name: &str) -> Result<Vec<u8>, String> {
        if self.modified.contains_key(name) || self.cache.contains_key(name) {
            return self.read(name);
        }
        let mut f = self
            .original
            .by_name(name)
            .map_err(|e| format!("{name}: {e}"))?;
        zip_limits::read_entry_limited(&mut f, &self.limits, &mut self.inflated)
            .map_err(|e| e.to_string())
    }

    pub fn read_str(&mut self, name: &str) -> Result<String, String> {
        String::from_utf8(self.read(name)?).map_err(|e| e.to_string())
    }

    pub fn write(&mut self, name: &str, data: Vec<u8>) {
        self.deflated.remove(name);
        self.removed.retain(|n| n != name);
        if !self.order.iter().any(|n| n == name) && !self.added_order.iter().any(|n| n == name) {
            self.added_order.push(name.to_string());
        }
        self.modified.insert(name.to_string(), data);
    }

    /// [`Package::write`] for an entry deflated at level 1 on save: a spliced worksheet of
    /// tens of megabytes is compressed in a fraction of the default level's time.
    pub(crate) fn write_fast(&mut self, name: &str, data: Vec<u8>) {
        self.fast.insert(name.to_string());
        self.write(name, data);
    }

    /// Replaces original entry `name` by a raw deflate stream of `size` bytes with CRC-32
    /// `crc` that the caller compressed (a worksheet spliced as a stream), given in pieces
    /// joined in order. It keeps the original entry's time and is copied into the saved
    /// package as it is.
    pub(crate) fn write_deflated(
        &mut self,
        name: &str,
        pieces: Vec<Vec<u8>>,
        crc: u32,
        size: u64,
    ) -> Result<(), String> {
        if !self.order.iter().any(|n| n == name) || self.removed.iter().any(|n| n == name) {
            return Err(format!("{name}: not an entry of the package"));
        }
        let time = {
            let f = self.original.by_name(name);
            let f = f.map_err(|e| format!("{name}: {e}"))?;
            f.last_modified()
        };
        let one = crate::zip_write::one_entry_zip_pieces(name, pieces, crc, size, time)
            .ok_or_else(|| format!("{name}: too large for a precompressed entry"))?;
        self.modified.remove(name);
        self.cache.remove(name);
        self.fast.remove(name);
        self.deflated.insert(name.to_string(), one);
        Ok(())
    }

    /// Only records a modification if bytes really changed (keeps raw copy otherwise).
    pub fn write_if_changed(&mut self, name: &str, data: Vec<u8>) -> Result<bool, String> {
        if self.has(name) && self.read(name)? == data {
            return Ok(false);
        }
        self.write(name, data);
        Ok(true)
    }

    /// Drop a part from the package (relationships and content types are the caller's job).
    pub fn remove(&mut self, name: &str) {
        self.deflated.remove(name);
        self.modified.remove(name);
        self.cache.remove(name);
        if let Some(i) = self.added_order.iter().position(|n| n == name) {
            self.added_order.remove(i);
        } else if self.order.iter().any(|n| n == name) && !self.removed.iter().any(|n| n == name) {
            self.removed.push(name.to_string());
        }
    }

    pub fn modified_parts(&self) -> Vec<String> {
        self.modified.keys().cloned().collect()
    }

    pub fn save(&self) -> Result<Vec<u8>, String> {
        let mut src = self.original.clone();
        // The output is allocated at about its size up front, not grown by doubling from
        // nothing: entries copied raw keep their size, a precompressed entry takes its own,
        // a rewritten one is guessed at its old compressed size (it grows from there).
        let mut room = 1024;
        for i in 0..src.len() {
            let raw = src.by_index_raw(i).map_err(|e| e.to_string())?;
            let name = raw.name().map_err(|e| e.to_string())?.to_string();
            let name = name.as_str();
            room += 2 * (name.len() + 64)
                + match self.deflated.get(name) {
                    _ if self.removed.iter().any(|n| n == name) => 0,
                    Some(one) => one.len() as usize,
                    None => raw.compressed_size() as usize,
                };
        }
        let mut w = ZipWriter::new(Cursor::new(Vec::with_capacity(room)));
        let opts = crate::zip_write::options(CompressionMethod::Deflated);
        for i in 0..src.len() {
            let raw = src.by_index_raw(i).map_err(|e| e.to_string())?;
            let name = raw.name().map_err(|e| e.to_string())?.to_string();
            if self.removed.contains(&name) {
                continue;
            }
            if let Some(one) = self.deflated.get(&name) {
                drop(raw);
                let mut a = ZipArchive::new(one.reader()).map_err(|e| e.to_string())?;
                let f = a.by_index_raw(0).map_err(|e| e.to_string())?;
                w.raw_copy_file(f).map_err(|e| e.to_string())?;
            } else if let Some(data) = self.modified.get(&name) {
                // An entry keeps its stamp: the write time would make the same content differ
                // between two writes (an undo must give back the same bytes).
                let mut entry_opts = match raw.last_modified() {
                    Some(t) => opts.last_modified_time(t),
                    None => opts,
                };
                if self.fast.contains(&name) {
                    entry_opts = entry_opts
                        .compression_level(Some(1))
                        .large_file(data.len() as u64 >= u32::MAX as u64);
                }
                let time = raw.last_modified();
                drop(raw);
                let one = self
                    .fast
                    .contains(&name)
                    .then(|| crate::zip_write::deflate_parallel(data))
                    .transpose()?
                    .and_then(|(z, crc)| {
                        crate::zip_write::one_entry_zip(&name, &z, crc, data.len() as u64, time)
                    });
                match one {
                    Some(one) => {
                        let mut a = ZipArchive::new(Cursor::new(one)).map_err(|e| e.to_string())?;
                        let f = a.by_index_raw(0).map_err(|e| e.to_string())?;
                        w.raw_copy_file(f).map_err(|e| e.to_string())?;
                    }
                    None => {
                        w.start_file(name.as_str(), entry_opts)
                            .map_err(|e| e.to_string())?;
                        w.write_all(data).map_err(|e| e.to_string())?;
                    }
                }
            } else {
                w.raw_copy_file(raw).map_err(|e| e.to_string())?;
            }
        }
        for name in &self.added_order {
            w.start_file(name.as_str(), opts)
                .map_err(|e| e.to_string())?;
            w.write_all(&self.modified[name])
                .map_err(|e| e.to_string())?;
        }
        Ok(w.finish().map_err(|e| e.to_string())?.into_inner())
    }
}

/// Read every part of a package into memory (used by the verifier).
pub fn read_all(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    Ok(zip_limits::read_all_limited(bytes, &Limits::default())?
        .into_iter()
        .collect())
}

/// Relationship targets resolved relative to the source part.
pub fn resolve_target(source_part: &str, target: &str) -> String {
    if let Some(t) = target.strip_prefix('/') {
        return t.to_string();
    }
    let base: Vec<&str> = source_part.split('/').collect();
    let mut parts: Vec<&str> = base[..base.len().saturating_sub(1)].to_vec();
    for seg in target.split('/') {
        match seg {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            s => parts.push(s),
        }
    }
    parts.join("/")
}

pub fn rels_path(part: &str) -> String {
    match part.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{part}.rels"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zip_of(parts: &[(&str, &str)]) -> Vec<u8> {
        let mut w = ZipWriter::new(Cursor::new(Vec::new()));
        // The same creating system `save` writes, so the bytes match on every OS.
        let o = crate::zip_write::options(CompressionMethod::Deflated)
            .last_modified_time(zip::DateTime::from_date_and_time(2020, 1, 2, 4, 6, 8).unwrap());
        for (n, d) in parts {
            w.start_file(*n, o).unwrap();
            w.write_all(d.as_bytes()).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    #[test]
    fn rewriting_a_part_back_gives_the_same_bytes() {
        let orig = zip_of(&[("a.xml", "<a/>"), ("b.xml", "<b/>")]);
        let mut p = Package::open(orig.clone()).unwrap();
        p.write("a.xml", b"<a>changed</a>".to_vec());
        let edited = p.save().unwrap();
        let mut q = Package::open(edited).unwrap();
        q.write("a.xml", b"<a/>".to_vec());
        assert_eq!(q.save().unwrap(), orig);
    }
}
