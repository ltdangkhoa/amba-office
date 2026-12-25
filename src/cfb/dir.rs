//! Directory entries: parsing, encoding and the name order of the red-black tree.

use std::cmp::Ordering;

use super::{u16_at, u32_at, FREE};

pub(crate) const TYPE_UNUSED: u8 = 0;
pub(crate) const TYPE_STORAGE: u8 = 1;
pub(crate) const TYPE_STREAM: u8 = 2;
pub(crate) const TYPE_ROOT: u8 = 5;
pub(crate) const RED: u8 = 0;
pub(crate) const BLACK: u8 = 1;

/// One 128-byte directory entry, as stored.
#[derive(Clone)]
pub(crate) struct RawEntry {
    pub name: Vec<u16>,
    pub kind: u8,
    pub color: u8,
    pub left: u32,
    pub right: u32,
    pub child: u32,
    pub clsid: [u8; 16],
    pub state_bits: u32,
    pub created: u64,
    pub modified: u64,
    pub start: u32,
    pub size: u64,
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u32_at(b, at) as u64 | (u32_at(b, at + 4) as u64) << 32
}

impl RawEntry {
    /// An unused slot, as writers pad the directory sector.
    pub fn unused() -> Self {
        RawEntry {
            name: Vec::new(),
            kind: TYPE_UNUSED,
            color: RED,
            left: FREE,
            right: FREE,
            child: FREE,
            clsid: [0; 16],
            state_bits: 0,
            created: 0,
            modified: 0,
            start: 0,
            size: 0,
        }
    }

    /// Parses 128 bytes. `mask_size` drops the high half of the size (version 3 files).
    pub fn parse(e: &[u8], mask_size: bool) -> Self {
        let len = (u16_at(e, 64) as usize).min(64) / 2;
        let name = (0..len.saturating_sub(1))
            .map(|i| u16_at(e, 2 * i))
            .collect();
        let mut clsid = [0u8; 16];
        if let Some(src) = e.get(80..96) {
            clsid.copy_from_slice(src);
        }
        let size = u64_at(e, 120);
        RawEntry {
            name,
            kind: e.get(66).copied().unwrap_or(TYPE_UNUSED),
            color: e.get(67).copied().unwrap_or(BLACK),
            left: u32_at(e, 68),
            right: u32_at(e, 72),
            child: u32_at(e, 76),
            clsid,
            state_bits: u32_at(e, 96),
            created: u64_at(e, 100),
            modified: u64_at(e, 108),
            start: u32_at(e, 116),
            size: if mask_size { size & 0xFFFF_FFFF } else { size },
        }
    }

    pub fn encode(&self) -> [u8; 128] {
        let mut b = [0u8; 128];
        for (i, u) in self.name.iter().take(31).enumerate() {
            b[2 * i..2 * i + 2].copy_from_slice(&u.to_le_bytes());
        }
        let name_bytes = if self.name.is_empty() {
            0
        } else {
            (self.name.len().min(31) + 1) * 2
        };
        b[64..66].copy_from_slice(&(name_bytes as u16).to_le_bytes());
        b[66] = self.kind;
        b[67] = self.color;
        b[68..72].copy_from_slice(&self.left.to_le_bytes());
        b[72..76].copy_from_slice(&self.right.to_le_bytes());
        b[76..80].copy_from_slice(&self.child.to_le_bytes());
        b[80..96].copy_from_slice(&self.clsid);
        b[96..100].copy_from_slice(&self.state_bits.to_le_bytes());
        b[100..108].copy_from_slice(&self.created.to_le_bytes());
        b[108..116].copy_from_slice(&self.modified.to_le_bytes());
        b[116..120].copy_from_slice(&self.start.to_le_bytes());
        b[120..128].copy_from_slice(&self.size.to_le_bytes());
        b
    }

    pub fn name_string(&self) -> String {
        String::from_utf16_lossy(&self.name)
    }
}

fn upper(u: u16) -> u16 {
    match char::from_u32(u as u32) {
        Some(c) => {
            let mut it = c.to_uppercase();
            match (it.next(), it.next()) {
                (Some(up), None) if (up as u32) <= 0xFFFF => up as u16,
                _ => u,
            }
        }
        None => u,
    }
}

/// `name` in the form in which equal names are the same.
pub(crate) fn folded(name: &[u16]) -> Vec<u16> {
    name.iter().map(|&u| upper(u)).collect()
}

/// [MS-CFB] 2.6.4: shorter names first, then by upper-cased UTF-16 code units.
pub(crate) fn name_cmp(a: &[u16], b: &[u16]) -> Ordering {
    a.len()
        .cmp(&b.len())
        .then_with(|| a.iter().map(|&u| upper(u)).cmp(b.iter().map(|&u| upper(u))))
}

/// Links `sorted` (indexes into `entries`, already in name order) into a balanced tree and
/// returns the index of its root, or `FREE` when empty. Nodes on the last level of an
/// incomplete tree are red and all others black, which is a valid red-black coloring.
pub(crate) fn link_tree(sorted: &[u32], entries: &mut [RawEntry]) -> u32 {
    let n = sorted.len();
    if n == 0 {
        return FREE;
    }
    let levels = usize::BITS - n.leading_zeros();
    let complete = (n + 1).is_power_of_two();
    let root = build(sorted, entries, 1, levels, complete);
    if let Some(r) = entries.get_mut(root as usize) {
        r.color = BLACK;
    }
    root
}

fn build(sorted: &[u32], entries: &mut [RawEntry], depth: u32, levels: u32, complete: bool) -> u32 {
    if sorted.is_empty() {
        return FREE;
    }
    let mid = sorted.len() / 2;
    let id = sorted[mid];
    let left = build(&sorted[..mid], entries, depth + 1, levels, complete);
    let right = build(&sorted[mid + 1..], entries, depth + 1, levels, complete);
    if let Some(e) = entries.get_mut(id as usize) {
        e.left = left;
        e.right = right;
        e.color = if !complete && depth == levels {
            RED
        } else {
            BLACK
        };
    }
    id
}
