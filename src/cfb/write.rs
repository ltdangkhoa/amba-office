//! The compound file writer (version 3, 512-byte sectors).

use std::collections::HashMap;

use super::dir::{
    folded, link_tree, name_cmp, RawEntry, BLACK, TYPE_ROOT, TYPE_STORAGE, TYPE_STREAM,
};
use super::read::Compound;
use super::{CfbError, Kind, DIFAT_SECTOR, END_OF_CHAIN, FAT_SECTOR, FREE, MINI_CUTOFF};

const SECTOR: usize = 512;
const MINI_SECTOR: usize = 64;
const FAT_PER_SECTOR: usize = SECTOR / 4;
const MAX_ENTRIES: usize = 65_536;
/// Version 3 sizes are 32-bit, and Excel treats them as signed.
const MAX_STREAM: usize = i32::MAX as usize;

struct Node {
    name: Vec<u16>,
    parent: usize,
    storage: bool,
    data: Vec<u8>,
    clsid: [u8; 16],
    state_bits: u32,
    created: u64,
    modified: u64,
}

/// Builds a compound file in memory.
///
/// Paths use `/` between storages and the stream name; missing parent storages are created.
/// A request the format cannot hold (a name over 31 UTF-16 units, a name with `\`, `:` or
/// `!`, a duplicate stream) is remembered and returned by [`Writer::finish`].
pub struct Writer {
    nodes: Vec<Node>,
    /// The nodes by their parent and their name.
    index: HashMap<(usize, Vec<u16>), usize>,
    error: Option<CfbError>,
}

impl Default for Writer {
    fn default() -> Self {
        Self::new()
    }
}

impl Writer {
    /// An empty file: just the root storage.
    pub fn new() -> Self {
        Writer {
            nodes: vec![Node {
                name: "Root Entry".encode_utf16().collect(),
                parent: 0,
                storage: true,
                data: Vec::new(),
                clsid: [0; 16],
                state_bits: 0,
                created: 0,
                modified: 0,
            }],
            index: HashMap::new(),
            error: None,
        }
    }

    /// A writer holding every storage, stream, CLSID, state bit and timestamp of `source`,
    /// so a file can be re-containered (read, then written again) without losing any of them.
    ///
    /// Entries keep their original directory order. Readers that look a stream up by its
    /// bare name take the first entry with that name (calamine's VBA reader finds `dir` and
    /// the module streams that way), so a reordered directory could hand them a stream of
    /// the same name from another storage.
    pub fn copy_of(source: &Compound<'_>) -> Result<Self, CfbError> {
        let mut w = Writer::new();
        let mut listing: Vec<&(usize, super::Entry)> = source.listing.iter().collect();
        listing.sort_by_key(|(index, _)| *index);
        for (_, entry) in listing {
            let path = entry.path.as_str();
            match entry.kind {
                Kind::Root => {}
                Kind::Storage => {
                    w.storage(path);
                }
                Kind::Stream => {
                    w.stream(path, source.stream(path)?);
                }
            }
            w.attributes(
                path,
                entry.clsid,
                entry.state_bits,
                entry.created,
                entry.modified,
            );
        }
        match w.error.take() {
            Some(e) => Err(e),
            None => Ok(w),
        }
    }

    fn fail(&mut self, e: CfbError) {
        self.error.get_or_insert(e);
    }

    fn find_child(&self, parent: usize, name: &[u16]) -> Option<usize> {
        self.index.get(&(parent, folded(name))).copied()
    }

    /// The node at `path`, creating storages on the way when `create_dirs`; the last part is
    /// created as a storage or a stream by the caller.
    fn resolve_parent(&mut self, path: &str) -> Option<(usize, Vec<u16>)> {
        let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
        let (last, dirs) = parts.split_last()?;
        let mut cur = 0;
        for d in dirs {
            let name: Vec<u16> = d.encode_utf16().collect();
            cur = match self.find_child(cur, &name) {
                Some(i) if self.nodes[i].storage => i,
                Some(_) => {
                    self.fail(CfbError::Invalid(format!("{d} is a stream, not a storage")));
                    return None;
                }
                None => self.add(cur, name, true, Vec::new())?,
            };
        }
        Some((cur, last.encode_utf16().collect()))
    }

    fn add(
        &mut self,
        parent: usize,
        name: Vec<u16>,
        storage: bool,
        data: Vec<u8>,
    ) -> Option<usize> {
        let shown = String::from_utf16_lossy(&name);
        if name.is_empty() || name.len() > 31 {
            self.fail(CfbError::Invalid(format!(
                "name {shown:?} is not 1 to 31 UTF-16 units"
            )));
            return None;
        }
        if name.iter().any(|&u| matches!(u, 0x5C | 0x3A | 0x21 | 0)) {
            self.fail(CfbError::Invalid(format!(
                "name {shown:?} has a forbidden character"
            )));
            return None;
        }
        if self.nodes.len() >= MAX_ENTRIES {
            self.fail(CfbError::Limit("more than 65,536 directory entries".into()));
            return None;
        }
        let at = self.nodes.len();
        self.index.entry((parent, folded(&name))).or_insert(at);
        self.nodes.push(Node {
            name,
            parent,
            storage,
            data,
            clsid: [0; 16],
            state_bits: 0,
            created: 0,
            modified: 0,
        });
        Some(self.nodes.len() - 1)
    }

    /// Adds a storage (and its parents). Adding one that exists is not an error.
    pub fn storage(&mut self, path: &str) -> &mut Self {
        if let Some((parent, name)) = self.resolve_parent(path) {
            match self.find_child(parent, &name) {
                Some(i) if !self.nodes[i].storage => {
                    self.fail(CfbError::Invalid(format!("{path} is a stream")));
                }
                Some(_) => {}
                None => {
                    self.add(parent, name, true, Vec::new());
                }
            }
        }
        self
    }

    /// Adds a stream with its bytes (and its parent storages).
    pub fn stream(&mut self, path: &str, bytes: Vec<u8>) -> &mut Self {
        if bytes.len() > MAX_STREAM {
            self.fail(CfbError::Limit(format!("stream {path} is over 2 GB")));
            return self;
        }
        if let Some((parent, name)) = self.resolve_parent(path) {
            if self.find_child(parent, &name).is_some() {
                self.fail(CfbError::Invalid(format!("{path} exists twice")));
            } else {
                self.add(parent, name, false, bytes);
            }
        }
        self
    }

    /// Replaces the bytes of an existing stream, keeping its class id, state bits and times
    /// (a save over a [`Writer::copy_of`] copy); adds the stream when it does not exist.
    pub fn replace(&mut self, path: &str, bytes: Vec<u8>) -> &mut Self {
        match self.node_at(path) {
            Some(i) if i != 0 && !self.nodes[i].storage => {
                if bytes.len() > MAX_STREAM {
                    self.fail(CfbError::Limit(format!("stream {path} is over 2 GB")));
                } else {
                    self.nodes[i].data = bytes;
                }
                self
            }
            _ => self.stream(path, bytes),
        }
    }

    fn node_at(&mut self, path: &str) -> Option<usize> {
        let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
        let mut cur = 0;
        for p in parts {
            let name: Vec<u16> = p.encode_utf16().collect();
            cur = self.find_child(cur, &name)?;
        }
        Some(cur)
    }

    /// Sets the class id of a storage or stream (`/` is the root).
    pub fn clsid(&mut self, path: &str, clsid: [u8; 16]) -> &mut Self {
        if let Some(i) = self.node_at(path) {
            self.nodes[i].clsid = clsid;
        }
        self
    }

    /// Sets the class id, state bits and FILETIME timestamps of an existing entry.
    pub fn attributes(
        &mut self,
        path: &str,
        clsid: [u8; 16],
        state_bits: u32,
        created: u64,
        modified: u64,
    ) -> &mut Self {
        if let Some(i) = self.node_at(path) {
            let n = &mut self.nodes[i];
            n.clsid = clsid;
            n.state_bits = state_bits;
            n.created = created;
            n.modified = modified;
        }
        self
    }

    /// Lays out and returns the file. `Err` for the first request that could not be encoded.
    pub fn finish(&self) -> Result<Vec<u8>, CfbError> {
        if let Some(e) = &self.error {
            return Err(e.clone());
        }
        let n = self.nodes.len();
        let mut entries: Vec<RawEntry> = Vec::with_capacity(n);
        for (i, node) in self.nodes.iter().enumerate() {
            let mut e = RawEntry::unused();
            e.name = node.name.clone();
            e.kind = if i == 0 {
                TYPE_ROOT
            } else if node.storage {
                TYPE_STORAGE
            } else {
                TYPE_STREAM
            };
            e.color = BLACK;
            // [MS-CFB] 2.6.1: a stream has no class and no times, the root no creation time.
            e.state_bits = node.state_bits;
            if node.storage {
                e.clsid = node.clsid;
                e.modified = node.modified;
            }
            if node.storage && i > 0 {
                e.created = node.created;
            }
            entries.push(e);
        }
        // Child trees, sorted in directory order.
        let mut children = vec![Vec::new(); n];
        for (k, node) in self.nodes.iter().enumerate().skip(1) {
            children[node.parent].push(k as u32);
        }
        for (storage, mut kids) in children.into_iter().enumerate() {
            kids.sort_by(|&a, &b| {
                name_cmp(&self.nodes[a as usize].name, &self.nodes[b as usize].name)
            });
            entries[storage].child = link_tree(&kids, &mut entries);
        }

        // Layout: directory, mini FAT, mini stream, large streams, FAT, DIFAT.
        let dir_sectors = n.div_ceil(4);
        let mut mini_total = 0usize; // mini sectors
        let mut large: Vec<usize> = Vec::new();
        let mut mini_start = vec![0u32; n];
        for (i, node) in self.nodes.iter().enumerate().skip(1) {
            if node.storage {
                // [MS-CFB] 2.6.1: all zeroes, which `unused` gives it.
                continue;
            } else if node.data.is_empty() {
                entries[i].start = END_OF_CHAIN;
            } else if node.data.len() < MINI_CUTOFF as usize {
                mini_start[i] = mini_total as u32;
                mini_total += node.data.len().div_ceil(MINI_SECTOR);
            } else {
                large.push(i);
            }
            entries[i].size = node.data.len() as u64;
        }
        let minifat_sectors = mini_total.div_ceil(FAT_PER_SECTOR);
        let mini_stream_sectors = (mini_total * MINI_SECTOR).div_ceil(SECTOR);
        let large_sectors: usize = large
            .iter()
            .map(|&i| self.nodes[i].data.len().div_ceil(SECTOR))
            .sum();
        let body = dir_sectors + minifat_sectors + mini_stream_sectors + large_sectors;
        let mut fat_sectors: usize = 1;
        let difat_sectors = loop {
            let d = fat_sectors.saturating_sub(109).div_ceil(FAT_PER_SECTOR - 1);
            if fat_sectors * FAT_PER_SECTOR >= body + fat_sectors + d {
                break d;
            }
            fat_sectors += 1;
        };
        let total = body + fat_sectors + difat_sectors;
        let mut fat = vec![FREE; fat_sectors * FAT_PER_SECTOR];
        let chain = |start: usize, count: usize, fat: &mut [u32]| {
            for k in 0..count {
                fat[start + k] = if k + 1 == count {
                    END_OF_CHAIN
                } else {
                    (start + k + 1) as u32
                };
            }
        };

        let mut at = 0usize;
        let dir_start = at;
        chain(at, dir_sectors, &mut fat);
        at += dir_sectors;
        let minifat_start = if minifat_sectors > 0 {
            at as u32
        } else {
            END_OF_CHAIN
        };
        chain(at, minifat_sectors, &mut fat);
        at += minifat_sectors;
        entries[0].start = if mini_stream_sectors > 0 {
            at as u32
        } else {
            END_OF_CHAIN
        };
        entries[0].size = (mini_total * MINI_SECTOR) as u64;
        chain(at, mini_stream_sectors, &mut fat);
        at += mini_stream_sectors;
        for &i in &large {
            let count = self.nodes[i].data.len().div_ceil(SECTOR);
            entries[i].start = at as u32;
            chain(at, count, &mut fat);
            at += count;
        }
        let fat_start = at;
        for k in 0..fat_sectors {
            fat[fat_start + k] = FAT_SECTOR;
        }
        let difat_start = fat_start + fat_sectors;
        for k in 0..difat_sectors {
            fat[difat_start + k] = DIFAT_SECTOR;
        }
        for (i, node) in self.nodes.iter().enumerate().skip(1) {
            if !node.storage && !node.data.is_empty() && node.data.len() < MINI_CUTOFF as usize {
                entries[i].start = mini_start[i];
            }
        }
        // Mini FAT.
        let mut mini_fat = vec![FREE; minifat_sectors * FAT_PER_SECTOR];
        for (i, node) in self.nodes.iter().enumerate().skip(1) {
            if node.storage || node.data.is_empty() || node.data.len() >= MINI_CUTOFF as usize {
                continue;
            }
            let count = node.data.len().div_ceil(MINI_SECTOR);
            let start = mini_start[i] as usize;
            for k in 0..count {
                mini_fat[start + k] = if k + 1 == count {
                    END_OF_CHAIN
                } else {
                    (start + k + 1) as u32
                };
            }
        }

        let mut out = Vec::with_capacity((total + 1) * SECTOR);
        out.extend_from_slice(&header(
            fat_sectors,
            dir_start as u32,
            minifat_start,
            minifat_sectors,
            if difat_sectors > 0 {
                difat_start as u32
            } else {
                END_OF_CHAIN
            },
            difat_sectors,
            (0..fat_sectors).map(|k| (fat_start + k) as u32),
        ));
        for e in &entries {
            out.extend_from_slice(&e.encode());
        }
        for _ in n..dir_sectors * 4 {
            out.extend_from_slice(&RawEntry::unused().encode());
        }
        for w in &mini_fat {
            out.extend_from_slice(&w.to_le_bytes());
        }
        let mut mini = Vec::with_capacity(mini_total * MINI_SECTOR);
        for node in self.nodes.iter().skip(1) {
            if !node.storage && !node.data.is_empty() && node.data.len() < MINI_CUTOFF as usize {
                mini.extend_from_slice(&node.data);
                pad(&mut mini, MINI_SECTOR);
            }
        }
        pad(&mut mini, SECTOR);
        out.extend_from_slice(&mini);
        for &i in &large {
            out.extend_from_slice(&self.nodes[i].data);
            let rem = out.len() % SECTOR;
            if rem != 0 {
                out.resize(out.len() + SECTOR - rem, 0);
            }
        }
        for w in &fat {
            out.extend_from_slice(&w.to_le_bytes());
        }
        for k in 0..difat_sectors {
            for j in 0..FAT_PER_SECTOR - 1 {
                let idx = 109 + k * (FAT_PER_SECTOR - 1) + j;
                let v = if idx < fat_sectors {
                    (fat_start + idx) as u32
                } else {
                    FREE
                };
                out.extend_from_slice(&v.to_le_bytes());
            }
            let next = if k + 1 == difat_sectors {
                END_OF_CHAIN
            } else {
                (difat_start + k + 1) as u32
            };
            out.extend_from_slice(&next.to_le_bytes());
        }
        Ok(out)
    }
}

fn pad(v: &mut Vec<u8>, to: usize) {
    let rem = v.len() % to;
    if rem != 0 {
        v.resize(v.len() + to - rem, 0);
    }
}

pub(super) fn header(
    fat_sectors: usize,
    dir_start: u32,
    minifat_start: u32,
    minifat_sectors: usize,
    difat_start: u32,
    difat_sectors: usize,
    fat_ids: impl Iterator<Item = u32>,
) -> [u8; SECTOR] {
    let mut h = [0u8; SECTOR];
    h[..8].copy_from_slice(&super::SIGNATURE);
    h[0x18..0x1A].copy_from_slice(&0x3Eu16.to_le_bytes()); // minor version
    h[0x1A..0x1C].copy_from_slice(&3u16.to_le_bytes()); // major version
    h[0x1C..0x1E].copy_from_slice(&0xFFFEu16.to_le_bytes()); // little-endian
    h[0x1E..0x20].copy_from_slice(&9u16.to_le_bytes());
    h[0x20..0x22].copy_from_slice(&6u16.to_le_bytes());
    h[0x2C..0x30].copy_from_slice(&(fat_sectors as u32).to_le_bytes());
    h[0x30..0x34].copy_from_slice(&dir_start.to_le_bytes());
    h[0x38..0x3C].copy_from_slice(&MINI_CUTOFF.to_le_bytes());
    h[0x3C..0x40].copy_from_slice(&minifat_start.to_le_bytes());
    h[0x40..0x44].copy_from_slice(&(minifat_sectors as u32).to_le_bytes());
    h[0x44..0x48].copy_from_slice(&difat_start.to_le_bytes());
    h[0x48..0x4C].copy_from_slice(&(difat_sectors as u32).to_le_bytes());
    let mut ids = fat_ids;
    for i in 0..109 {
        let v = ids.next().unwrap_or(FREE);
        h[0x4C + 4 * i..0x50 + 4 * i].copy_from_slice(&v.to_le_bytes());
    }
    h
}
