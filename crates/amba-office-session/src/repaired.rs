//! Saves that repaired a damaged `.doc`, `.ppt` or `.xls`.
//!
//! `amba_office` reads these files even when the container or a presentation's records are
//! damaged, and every save writes a clean file, so a save over a damaged file repairs it.
//! [`crate::atomic_write`] remembers such a file. A viewer asks [`take`] when the file's version
//! changes and can tell the person once.

use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// The compound-file signature every `.doc`, `.ppt` and `.xls` starts with.
const CFB_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
/// Files remembered at most; the oldest are not tracked, a missed notice is harmless.
const MAX_TRACKED: usize = 256;

fn repaired() -> &'static Mutex<HashSet<PathBuf>> {
    static REPAIRED: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    REPAIRED.get_or_init(Default::default)
}

fn key(p: &Path) -> Option<PathBuf> {
    p.canonicalize().ok()
}

/// Whether compound-file `bytes` need the lenient readers' repairs: the container's, or a
/// presentation's records (false for a file that cannot be opened at all).
fn needs_repair(bytes: &[u8]) -> bool {
    amba_office::cfb::repairs(bytes).is_ok_and(|r| !r.is_empty())
        || !crate::older::ppt::repairs(bytes).is_empty()
}

/// Whether the compound file at `dst` needs the lenient readers' repairs (false when it is
/// missing, not a compound file, or cannot be opened at all).
fn is_damaged(dst: &Path) -> bool {
    let mut head = [0u8; 8];
    let is_cfb = std::fs::File::open(dst)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok()
        && head == CFB_MAGIC;
    is_cfb && std::fs::read(dst).is_ok_and(|b| needs_repair(&b))
}

/// Called before `new_bytes` replace `dst`: a clean compound file written over a damaged one
/// is a repairing save.
pub(crate) fn note_write(dst: &Path, new_bytes: &[u8]) {
    if !new_bytes.starts_with(&CFB_MAGIC) || !is_damaged(dst) {
        return;
    }
    if amba_office::cfb::repairs(new_bytes).is_ok() && !needs_repair(new_bytes) {
        if let (Some(k), Ok(mut set)) = (key(dst), repaired().lock()) {
            if set.len() < MAX_TRACKED {
                set.insert(k);
            }
        }
    }
}

/// True once after a save repaired the file at `path`.
pub fn take(path: &Path) -> bool {
    match (key(path), repaired().lock()) {
        (Some(k), Ok(mut set)) => set.remove(&k),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir::TestDir;
    use amba_office::cfb::Writer;

    fn sound() -> Vec<u8> {
        Writer::new()
            .stream("Big", vec![4; 9000])
            .stream("Mini", vec![5; 200])
            .finish()
            .unwrap()
    }

    /// A mini sector shift not below the sector shift: read as 64 bytes, noted as a repair.
    fn damaged() -> Vec<u8> {
        let mut f = sound();
        f[0x20] = 12;
        f
    }

    #[test]
    fn a_clean_save_over_a_damaged_file_is_reported_once() {
        let dir = TestDir::new();
        let p = dir.path().join("old.xls");
        std::fs::write(&p, damaged()).unwrap();
        crate::atomic_write(&p, &sound()).unwrap();
        assert!(take(&p), "the save repaired the container");
        assert!(!take(&p), "reported once");
    }

    #[test]
    fn sound_files_and_restoring_the_damaged_original_are_not_reported() {
        let dir = TestDir::new();
        let p = dir.path().join("a.doc");
        std::fs::write(&p, sound()).unwrap();
        crate::atomic_write(&p, &sound()).unwrap();
        assert!(!take(&p));
        // An undo writes the damaged original back: nothing was repaired.
        crate::atomic_write(&p, &damaged()).unwrap();
        crate::atomic_write(&p, &damaged()).unwrap();
        assert!(!take(&p));
        // Not a compound file at all.
        let t = dir.path().join("b.ppt");
        std::fs::write(&t, b"plain text").unwrap();
        crate::atomic_write(&t, &sound()).unwrap();
        assert!(!take(&t));
    }

    /// A sound container whose presentation has lost its user edits: read from the persist
    /// directory, noted as a repair.
    fn damaged_ppt() -> Vec<u8> {
        let ppt = amba_office::ppt::test_writer::sample(false);
        let file = amba_office::cfb::Compound::open(&ppt, &Default::default()).unwrap();
        let mut s = file.stream("PowerPoint Document").unwrap();
        let edit = s.len() - 36;
        assert_eq!(
            s[edit + 2..edit + 4],
            0x0FF5u16.to_le_bytes(),
            "the last record"
        );
        s[edit + 2] = 0xFF;
        Writer::new()
            .stream("Current User", file.stream("Current User").unwrap())
            .stream("PowerPoint Document", s)
            .stream("Pictures", file.stream("Pictures").unwrap())
            .finish()
            .unwrap()
    }

    #[test]
    fn a_clean_save_over_a_damaged_presentation_is_reported() {
        let dir = TestDir::new();
        let p = dir.path().join("deck.ppt");
        std::fs::write(&p, damaged_ppt()).unwrap();
        crate::atomic_write(&p, &damaged_ppt()).unwrap();
        assert!(!take(&p), "writing the damage back repairs nothing");
        let clean = amba_office::ppt::test_writer::sample(false);
        crate::atomic_write(&p, &clean).unwrap();
        assert!(take(&p), "the save repaired the presentation");
    }
}
