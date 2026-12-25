//! The lenient compound file reader.

use std::cell::RefCell;
use std::collections::HashMap;

use super::dir::{RawEntry, TYPE_ROOT, TYPE_STORAGE, TYPE_STREAM};
use super::{
    u16_at, u32_at, CfbError, Entry, Kind, Limits, END_OF_CHAIN, FREE, MAX_REGULAR, SIGNATURE,
};

/// An open compound file: the tables are read, stream bytes are read on demand.
pub struct Compound<'a> {
    pub(crate) data: &'a [u8],
    pub(crate) shift: u32,
    pub(crate) mini_shift: u32,
    pub(crate) cutoff: u64,
    pub(crate) sectors: usize,
    pub(crate) fat: Vec<u32>,
    /// Sectors that hold the FAT, in order, and the DIFAT sectors.
    pub(crate) fat_sectors: Vec<u32>,
    pub(crate) difat_sectors: Vec<u32>,
    pub(crate) mini_fat: Vec<u32>,
    pub(crate) mini_stream: Vec<u8>,
    pub(crate) dir: Vec<RawEntry>,
    /// Reachable entries in tree order, with their directory index.
    pub(crate) listing: Vec<(usize, Entry)>,
    index: HashMap<String, usize>,
    /// What the reader clamped so far, as POI and LibreOffice do: chains that leave the file
    /// or loop, tables past the end. Filled while tables and streams are read.
    repairs: RefCell<Vec<&'static str>>,
}

/// The deepest storage: one in the root has depth 1. Files of Office programs stay below 10.
const MAX_DEPTH: usize = 64;
/// The most bytes the paths of all entries have together.
const MAX_PATH_BYTES: usize = 16 * 1024 * 1024;
/// The streams together are at most this many times as large as the file. Those of a sound file
/// share no sector, so they are smaller than it; in a damaged one some do.
const MAX_SHARED: u64 = 4;

fn corrupt<T>(msg: &str) -> Result<T, CfbError> {
    Err(CfbError::Corrupt(msg.to_string()))
}

/// Case-insensitive key of a path: separators normalized, no leading or trailing slash.
fn key(path: &str) -> String {
    let parts: Vec<String> = path
        .split(['/', '\\'])
        .filter(|p| !p.is_empty())
        .map(str::to_uppercase)
        .collect();
    parts.join("/")
}

/// How many links each entry of an allocation table has to the end of its chain, itself
/// included; `u32::MAX` for one that leads into a loop. Entries from `end` on do not exist.
fn chain_lengths(next: &[u32], end: usize) -> Vec<u32> {
    let next = &next[..next.len().min(end)];
    const OPEN: u32 = u32::MAX;
    // 0: not known yet.
    let mut lengths = vec![0u32; next.len()];
    let mut walk = Vec::new();
    for first in 0..next.len() {
        let mut at = first;
        // An entry of this walk is `OPEN` already, so a loop ends here with that length.
        let mut length = loop {
            match lengths.get(at) {
                Some(0) => {}
                Some(&known) => break known,
                None => break 0,
            }
            lengths[at] = OPEN;
            walk.push(at);
            at = next[at] as usize;
        };
        while let Some(i) = walk.pop() {
            length = length.saturating_add(1);
            lengths[i] = length;
        }
    }
    lengths
}

impl<'a> Compound<'a> {
    /// Reads the tables of a compound file. `Err` for anything that is not one, whose tables
    /// are damaged (cycles, offsets outside the file) or that is over `limits`.
    pub fn open(data: &'a [u8], limits: &Limits) -> Result<Self, CfbError> {
        if data.len() < 512 || data[..8] != SIGNATURE {
            return Err(CfbError::NotCfb);
        }
        if data.len() as u64 > limits.max_input_bytes {
            return Err(CfbError::Limit(format!("input is {} bytes", data.len())));
        }
        let shift = u16_at(data, 0x1E) as u32;
        if !(7..=16).contains(&shift) {
            return corrupt("sector size");
        }
        // The mini sector is 64 bytes in every version; POI never reads the field.
        let mut repairs = Vec::new();
        let mut mini_shift = u16_at(data, 0x20) as u32;
        if !(2..shift).contains(&mini_shift) {
            repairs.push("mini sector size");
            mini_shift = 6.min(shift - 1);
        }
        let size = 1usize << shift;
        let mut c = Compound {
            data,
            shift,
            mini_shift,
            cutoff: u32_at(data, 0x38) as u64,
            sectors: (data.len() - 512).div_ceil(size),
            fat: Vec::new(),
            fat_sectors: Vec::new(),
            difat_sectors: Vec::new(),
            mini_fat: Vec::new(),
            mini_stream: Vec::new(),
            dir: Vec::new(),
            listing: Vec::new(),
            index: HashMap::new(),
            repairs: RefCell::new(repairs),
        };
        c.read_fat()?;
        let dir_bytes = c.chain(
            u32_at(data, 0x30),
            None,
            Some(limits.max_entries as u64 * 128),
        )?;
        let mask = shift == 9;
        c.dir = dir_bytes
            .as_chunks::<128>()
            .0
            .iter()
            .map(|e| RawEntry::parse(e, mask))
            .collect();
        if c.dir.len() > limits.max_entries {
            return Err(CfbError::Limit(format!(
                "{} directory entries",
                c.dir.len()
            )));
        }
        let (root_start, root_size) = match c.dir.first() {
            Some(r) if r.kind == TYPE_ROOT => (r.start, r.size),
            _ => return corrupt("no root entry"),
        };
        let mini_fat = c.chain(u32_at(data, 0x3C), None, None)?;
        c.mini_fat = mini_fat
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| u32::from_le_bytes(*b))
            .collect();
        let capacity = c.sectors as u64 * size as u64;
        c.mini_stream = c.chain(root_start, Some(root_size.min(capacity)), None)?;
        c.build_listing()?;
        c.check_streams()?;
        Ok(c)
    }

    fn sector(&self, n: u32) -> Option<&'a [u8]> {
        let size = 1usize << self.shift;
        let at = (n as usize).checked_add(1)?.checked_mul(size)?;
        let data: &'a [u8] = self.data;
        if at >= data.len() {
            return None;
        }
        data.get(at..(at + size).min(data.len()))
    }

    /// The FAT sector list (header and DIFAT chain), then the FAT itself. A DIFAT chain that
    /// loops or leaves the file ends there; a FAT sector past the end reads as free sectors.
    fn read_fat(&mut self) -> Result<(), CfbError> {
        let per = (1usize << self.shift) / 4;
        let mut fat_sectors: Vec<u32> = (0..109)
            .map(|i| u32_at(self.data, 0x4C + 4 * i))
            .filter(|&s| s < MAX_REGULAR)
            .collect();
        let mut difat = u32_at(self.data, 0x44);
        let mut seen = vec![false; self.sectors];
        while difat < MAX_REGULAR {
            let slot = seen.get_mut(difat as usize);
            let (Some(slot), Some(sector)) = (slot, self.sector(difat)) else {
                self.repair("DIFAT sector past the end of the file");
                break;
            };
            if std::mem::replace(slot, true) {
                self.repair("DIFAT chain loops");
                break;
            }
            self.difat_sectors.push(difat);
            fat_sectors.extend(
                (0..per - 1)
                    .map(|i| u32_at(sector, 4 * i))
                    .filter(|&s| s < MAX_REGULAR),
            );
            difat = u32_at(sector, 4 * (per - 1));
            if fat_sectors.len() > self.sectors {
                break;
            }
        }
        if fat_sectors.len() > self.sectors {
            self.repair("more FAT sectors than sectors in the file");
            fat_sectors.truncate(self.sectors);
        }
        for &s in &fat_sectors {
            match self.sector(s) {
                Some(sector) => self.fat.extend((0..per).map(|i| u32_at(sector, 4 * i))),
                None => {
                    self.repair("FAT sector past the end of the file");
                    self.fat.extend(std::iter::repeat_n(FREE, per));
                }
            }
        }
        self.fat_sectors = fat_sectors;
        Ok(())
    }

    fn repair(&self, what: &'static str) {
        let mut r = self.repairs.borrow_mut();
        if !r.contains(&what) {
            r.push(what);
        }
    }

    /// What the reader repaired so far (empty for a sound file): the tables, and the streams
    /// already read, whose chains it had to clamp. [`super::repairs`] reads every stream.
    pub fn repairs(&self) -> Vec<&'static str> {
        self.repairs.borrow().clone()
    }

    /// The bytes of a FAT chain, cut to `size` when given. `cap` bounds the bytes collected.
    /// A chain that loops or leaves the file or the FAT ends there, and a size larger than
    /// the file is clamped to it; each is noted in [`Compound::repairs`].
    pub(crate) fn chain(
        &self,
        start: u32,
        size: Option<u64>,
        cap: Option<u64>,
    ) -> Result<Vec<u8>, CfbError> {
        let capacity = self.sectors as u64 * (1u64 << self.shift);
        let size = size.map(|n| {
            if n > capacity {
                self.repair("stream is larger than the file");
            }
            n.min(capacity)
        });
        let mut out = Vec::new();
        let mut s = start;
        let mut steps = 0;
        // Brent's cycle detection: `mark` is a sector seen at the last power-of-two step.
        let (mut mark, mut power) = (FREE, 1usize);
        while s < MAX_REGULAR {
            steps += 1;
            if steps > self.sectors || s == mark {
                self.repair("sector chain loops");
                break;
            }
            if steps == power {
                mark = s;
                power *= 2;
            }
            let Some(sector) = self.sector(s) else {
                self.repair("sector chain leaves the file");
                break;
            };
            out.extend_from_slice(sector);
            if size.is_some_and(|n| out.len() as u64 >= n) {
                break;
            }
            if cap.is_some_and(|n| out.len() as u64 > n) {
                return Err(CfbError::Limit("directory is too large".into()));
            }
            s = match self.fat.get(s as usize) {
                Some(&next) => next,
                None => {
                    self.repair("sector outside the FAT");
                    break;
                }
            };
        }
        if let Some(n) = size {
            if (out.len() as u64) < n {
                self.repair("stream is shorter than its size");
            }
            out.truncate(n as usize);
        }
        Ok(out)
    }

    fn mini_chain(&self, start: u32, size: u64) -> Result<Vec<u8>, CfbError> {
        if size > self.mini_stream.len() as u64 {
            self.repair("mini stream is larger than the root's mini stream");
        }
        let size = size.min(self.mini_stream.len() as u64);
        let unit = 1usize << self.mini_shift;
        let mut out = Vec::new();
        let mut s = start;
        let mut steps = 0;
        let (mut mark, mut power) = (FREE, 1usize);
        while s < MAX_REGULAR && (out.len() as u64) < size {
            steps += 1;
            if steps > self.mini_fat.len() + 1 || s == mark {
                self.repair("mini chain loops");
                break;
            }
            if steps == power {
                mark = s;
                power *= 2;
            }
            let at = (s as usize).saturating_mul(unit);
            let Some(b) = self
                .mini_stream
                .get(at..at.saturating_add(unit).min(self.mini_stream.len()))
                .filter(|b| !b.is_empty())
            else {
                self.repair("mini stream sector outside the mini stream");
                break;
            };
            out.extend_from_slice(b);
            s = self
                .mini_fat
                .get(s as usize)
                .copied()
                .unwrap_or(END_OF_CHAIN);
        }
        if (out.len() as u64) < size {
            self.repair("stream is shorter than its size");
        }
        out.truncate(size as usize);
        Ok(out)
    }

    /// Walks the sibling links of a tree in no assumed order. Entries already seen are
    /// skipped, so a cycle ends the walk.
    fn siblings(&self, first: u32, seen: &mut [bool]) -> Vec<usize> {
        let mut out = Vec::new();
        let mut stack = vec![first];
        while let Some(i) = stack.pop() {
            let i = i as usize;
            let Some(e) = self.dir.get(i) else { continue };
            if seen.get(i).copied().unwrap_or(true) {
                continue;
            }
            seen[i] = true;
            out.push(i);
            stack.push(e.left);
            stack.push(e.right);
        }
        out
    }

    fn build_listing(&mut self) -> Result<(), CfbError> {
        let mut seen = vec![false; self.dir.len()];
        if let Some(r) = seen.first_mut() {
            *r = true;
        }
        let mut listing = vec![(0usize, self.entry_of(0, "/".into()))];
        let mut stack: Vec<(usize, String, usize)> = vec![(0, String::new(), 1)];
        let mut path_bytes = 0;
        while let Some((parent, prefix, depth)) = stack.pop() {
            let Some(first) = self
                .dir
                .get(parent)
                .filter(|p| p.kind == TYPE_ROOT || p.kind == TYPE_STORAGE)
                .map(|p| p.child)
            else {
                continue;
            };
            for k in self.siblings(first, &mut seen) {
                let Some(e) = self.dir.get(k) else { continue };
                if e.kind != TYPE_STORAGE && e.kind != TYPE_STREAM {
                    continue;
                }
                let path = format!("{prefix}/{}", e.name_string());
                path_bytes += path.len();
                if path_bytes > MAX_PATH_BYTES {
                    return Err(CfbError::Limit(
                        "the paths of the entries are too long".into(),
                    ));
                }
                listing.push((k, self.entry_of(k, path.clone())));
                if e.kind == TYPE_STORAGE {
                    if depth > MAX_DEPTH {
                        return Err(CfbError::Limit(format!(
                            "storages nested deeper than {MAX_DEPTH}"
                        )));
                    }
                    stack.push((k, path, depth + 1));
                }
            }
        }
        // A path order does not depend on how the tree was walked.
        listing[1..].sort_by(|a, b| a.1.path.cmp(&b.1.path).then(a.0.cmp(&b.0)));
        for (i, (_, e)) in listing.iter().enumerate() {
            self.index.entry(key(&e.path)).or_insert(i);
        }
        self.listing = listing;
        Ok(())
    }

    /// Bounds what reading every stream once gives, which saving and comparing a file do.
    fn check_streams(&self) -> Result<(), CfbError> {
        let sectors = chain_lengths(&self.fat, self.sectors);
        let minis = chain_lengths(&self.mini_fat, usize::MAX);
        let mut total = 0u64;
        for (i, e) in &self.listing {
            if e.kind != Kind::Stream || e.size == 0 {
                continue;
            }
            let (chains, shift) = match e.size < self.cutoff {
                true => (&minis, self.mini_shift),
                false => (&sectors, self.shift),
            };
            let start = self.dir[*i].start;
            let chain = match chains.get(start as usize) {
                Some(&n) => u64::from(n),
                // One sector is read before its link is missed.
                None => u64::from(start < MAX_REGULAR),
            };
            total += e.size.min(chain << shift).min(self.data.len() as u64);
        }
        if total > MAX_SHARED * self.data.len() as u64 {
            return Err(CfbError::Limit("the streams share their sectors".into()));
        }
        Ok(())
    }

    fn entry_of(&self, i: usize, path: String) -> Entry {
        let e = &self.dir[i];
        let kind = match e.kind {
            TYPE_ROOT => Kind::Root,
            TYPE_STREAM => Kind::Stream,
            _ => Kind::Storage,
        };
        Entry {
            path,
            kind,
            size: if e.kind == TYPE_STORAGE { 0 } else { e.size },
            clsid: e.clsid,
            state_bits: e.state_bits,
            created: e.created,
            modified: e.modified,
        }
    }

    /// Every reachable entry, the root first, then the rest ordered by path.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.listing.iter().map(|(_, e)| e)
    }

    /// The entry at `path` (case-insensitive; `/` is the root), if any.
    pub fn entry(&self, path: &str) -> Option<&Entry> {
        let k = key(path);
        if k.is_empty() {
            return self.listing.first().map(|(_, e)| e);
        }
        self.index
            .get(&k)
            .and_then(|&i| self.listing.get(i))
            .map(|(_, e)| e)
    }

    /// Whether a storage or stream exists at `path`.
    pub fn contains(&self, path: &str) -> bool {
        self.entry(path).is_some()
    }

    /// The bytes of the stream at `path`.
    pub fn stream(&self, path: &str) -> Result<Vec<u8>, CfbError> {
        let k = key(path);
        let found = self
            .index
            .get(&k)
            .and_then(|&i| self.listing.get(i))
            .filter(|(_, e)| e.kind == Kind::Stream);
        let Some(&(di, _)) = found else {
            return Err(CfbError::NotFound(path.to_string()));
        };
        let e = &self.dir[di];
        if e.size == 0 {
            return Ok(Vec::new());
        }
        if e.size < self.cutoff {
            self.mini_chain(e.start, e.size)
        } else {
            self.chain(e.start, Some(e.size), None)
        }
    }
}
