//! Replacing a file in one step.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::write::exists;
use crate::{held, SessionError, Stage, Version};

/// Replaces the file at `dst` with `bytes`, or creates it and its folder.
///
/// The bytes go to a temporary file in the same folder, are synced to disk, and the temporary
/// file is then renamed over `dst`. A reader sees the old file or the new one, never a part. On
/// an error `dst` is unchanged and the temporary file is removed. After a power loss the old file
/// may be back, still whole; where that matters, call [`sync_folder`] next.
///
/// The new file is always dated later than the one it replaces, also when both are written within
/// one tick of the disk's clock, so that no [`Version`] comes back. The time may then be a moment
/// ahead of the clock.
///
/// On Unix the new file has the permissions of the old one, and its group where that is allowed.
/// On macOS it also keeps extended attributes, such as Finder tags, and the access list. Other
/// systems lose both, and Windows also loses the file's own permissions.
///
/// On Windows another program can have the file open in a way that keeps it from being replaced.
/// This waits a quarter of a second for that program and then fails.
///
/// This does not take the file's lock. When it replaces a damaged file with a sound one it
/// notes that for [`crate::repaired::take`].
pub fn atomic_write(dst: &Path, bytes: &[u8]) -> std::io::Result<()> {
    crate::repaired::note_write(dst, bytes);
    let tmp = Temp::write(dst, bytes)?;
    let start = Instant::now();
    loop {
        match std::fs::rename(&tmp.0, dst) {
            Err(e) if held::in_use(&e, dst) && held::freed(dst, start, held::WAIT) => {}
            done => return done,
        }
    }
}

/// Puts the names in a folder on disk, on Unix. A file that was just renamed into `dir`, or made
/// there, is then still there after a power loss.
///
/// This costs a few milliseconds, so a write does not do it by itself. An undo copy needs it:
/// the copy must be on disk before the file it was made of changes. Not every disk can do this,
/// and the files themselves are written by then, so a failure is not reported.
pub fn sync_folder(dir: &Path) {
    #[cfg(unix)]
    let _ = File::open(dir).and_then(|d| d.sync_all());
    #[cfg(not(unix))]
    let _ = dir;
}

/// [`atomic_write`] over an existing file. `still` is asked with the new bytes safe on disk,
/// just before the rename, and may refuse it. On Windows the rename waits up to `wait` for another
/// program that has the file open, and `still` is asked again after that.
///
/// The version returned is that of the bytes written here. `None` when the file already has
/// another one: another program was quick, or the disk keeps other times.
pub(crate) fn replace(
    dst: &Path,
    bytes: &[u8],
    wait: Duration,
    still: impl Fn() -> Result<(), SessionError>,
) -> Result<Option<Version>, SessionError> {
    let tmp = Temp::write(dst, bytes).map_err(write_error)?;
    let written = Version::of_file(&tmp.0).ok();
    #[cfg(test)]
    fault::before_rename();
    still()?;
    crate::repaired::note_write(dst, bytes);
    let start = Instant::now();
    while let Err(e) = std::fs::rename(&tmp.0, dst) {
        if !held::in_use(&e, dst) {
            return Err(write_error(e));
        }
        if !held::freed(dst, start, wait) {
            return Err(held::busy());
        }
        // The other program may have saved the file before it closed it.
        still()?;
    }
    Ok(confirmed(dst, bytes, written))
}

/// Writes a file that does not exist yet. Of two that try, in this process or in two, one
/// succeeds; the other gets a conflict.
pub(crate) fn create(dst: &Path, bytes: &[u8]) -> Result<Option<Version>, SessionError> {
    let tmp = Temp::write(dst, bytes).map_err(write_error)?;
    let written = Version::of_file(&tmp.0).ok();
    #[cfg(test)]
    fault::before_rename();
    // A link never replaces a file, a rename does. Not every disk has links.
    let made = match link(&tmp.0, dst) {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => write_new(dst, bytes),
        linked => linked,
    };
    made.map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => exists(Version::of_file(dst).ok()),
        _ => write_error(e),
    })?;
    drop(tmp);
    Ok(confirmed(dst, bytes, written))
}

fn link(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    fault::links()?;
    std::fs::hard_link(from, to)
}

/// Writes `dst` under its own name, for disks without links. It never replaces a file. The
/// price: a reader can see a part of the file while it is written, and a crash can leave that
/// part. Losing a file that someone else just made would be worse.
fn write_new(dst: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut f = OpenOptions::new().write(true).create_new(true).open(dst)?;
    let written = fill(&mut f, bytes);
    drop(f);
    if written.is_err() {
        let _ = std::fs::remove_file(dst);
    }
    written
}

fn fill(f: &mut File, bytes: &[u8]) -> std::io::Result<()> {
    #[cfg(test)]
    fault::disk_full(f, bytes)?;
    f.write_all(bytes)?;
    f.sync_all()
}

/// A file dated further ahead of the clock than this was not written a moment ago.
const MOMENT: Duration = Duration::from_secs(60);

/// Dates `f`, just written, later than the file at `dst` it is to replace. Two quick writes can
/// get one time from the clock, and with sizes that repeat an older version would be back. Where
/// the disk does not take the time, the file keeps the one it has.
fn date_after(f: &File, dst: &Path) {
    let time = || f.metadata().and_then(|m| m.modified());
    let old = std::fs::metadata(dst).and_then(|m| m.modified());
    let (Ok(old), Ok(new)) = (old, time()) else {
        return;
    };
    if old.duration_since(new).map_or(true, |ahead| ahead > MOMENT) {
        return;
    }
    // Disks round: most to far less than the first step, memory cards to two seconds.
    for step in [1, 20, 2000].map(Duration::from_millis) {
        if f.set_modified(old + step).is_err() || time().is_ok_and(|t| t > old) {
            return;
        }
    }
}

fn write_error(e: std::io::Error) -> SessionError {
    SessionError::failed(Stage::Write, e.to_string())
}

/// The version of `dst` when `dst` holds `bytes`. `written` is the version of the temporary
/// file, which a rename keeps on most disks.
fn confirmed(dst: &Path, bytes: &[u8], written: Option<Version>) -> Option<Version> {
    #[cfg(test)]
    fault::renamed();
    let now = Version::of_file(dst).ok()?;
    if written.as_ref() == Some(&now) {
        return Some(now);
    }
    let same = std::fs::read(dst).is_ok_and(|b| b == bytes);
    (same && Version::of_file(dst).ok().as_ref() == Some(&now)).then_some(now)
}

/// A temporary file next to the one it will replace, removed on drop unless it was renamed.
struct Temp(PathBuf);

impl Temp {
    fn write(dst: &Path, bytes: &[u8]) -> std::io::Result<Temp> {
        let dir = dst
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        std::fs::create_dir_all(dir)?;
        let name = dst
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("workbook");
        let tmp = Temp(dir.join(format!(
            ".{name}.amba-{}.tmp",
            uuid::Uuid::new_v4().simple()
        )));
        #[cfg(unix)]
        let mut f = unix::create_like(dst, &tmp.0)?;
        #[cfg(not(unix))]
        let mut f = File::create(&tmp.0)?;
        fill(&mut f, bytes)?;
        date_after(&f, dst);
        Ok(tmp)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// What a new file takes over from the one it replaces.
#[cfg(unix)]
pub(crate) mod unix {
    use std::fs::{File, Metadata, OpenOptions, Permissions};
    use std::io::Result;
    use std::os::unix::fs::{fchown, MetadataExt, OpenOptionsExt, PermissionsExt};
    use std::path::Path;

    /// Makes the empty file `tmp` with the permissions of `dst`, or the usual ones when there is
    /// no `dst`. Nobody can open it who could not open `dst`, at no moment.
    pub(super) fn create_like(dst: &Path, tmp: &Path) -> Result<File> {
        let mut new = OpenOptions::new();
        new.write(true).create_new(true);
        let Some(old) = std::fs::metadata(dst).ok().filter(Metadata::is_file) else {
            return new.open(tmp);
        };
        // Closed to others until its group is right.
        let f = new.mode(0o600).open(tmp)?;
        let same_group =
            f.metadata()?.gid() == old.gid() || fchown(&f, None, Some(old.gid())).is_ok();
        #[cfg(target_os = "macos")]
        if same_group {
            copy_attributes(dst, &old, tmp, &f)?;
        }
        // A disk without permissions may refuse this. The file is then closed to others.
        let _ = f.set_permissions(Permissions::from_mode(mode_for(old.mode(), same_group)));
        Ok(f)
    }

    /// In another group than the old file, the group may do no more than everyone could.
    pub(crate) fn mode_for(old: u32, same_group: bool) -> u32 {
        let everyone = old & 0o007;
        let group = if same_group { 0o070 } else { everyone << 3 };
        old & (0o707 | group)
    }

    /// The system's copy takes the extended attributes and the access list along with the
    /// content, which is then dropped. Best effort: the write goes on without them.
    ///
    /// `f` is `tmp`, opened before: the access list or the mode may forbid to open it again.
    #[cfg(target_os = "macos")]
    fn copy_attributes(dst: &Path, old: &Metadata, tmp: &Path, f: &File) -> Result<()> {
        use std::os::macos::fs::MetadataExt;
        // Not to be backed up, tracked, hidden. A copy with another flag, such as locked, could
        // not be written or removed.
        const HARMLESS: u32 = 0x1 | 0x40 | 0x8000;
        if old.st_flags() & !HARMLESS == 0 {
            let _ = std::fs::copy(dst, tmp);
            f.set_len(0)?;
        }
        Ok(())
    }
}

/// Failures the tests ask for, on their own thread.
#[cfg(test)]
pub(crate) mod fault {
    use std::cell::{Cell, RefCell};
    use std::io::Write;

    type Hook = Box<dyn FnOnce()>;

    thread_local! {
        static FULL: Cell<bool> = const { Cell::new(false) };
        static NO_LINKS: Cell<bool> = const { Cell::new(false) };
        static BEFORE_RENAME: RefCell<Option<Hook>> = const { RefCell::new(None) };
        static AFTER_RENAME: RefCell<Option<Hook>> = const { RefCell::new(None) };
    }

    /// The next write finds the disk full after half of its bytes.
    pub(crate) fn fill_disk() {
        FULL.set(true);
    }

    /// The disk of the next new file has no hard links.
    pub(crate) fn no_links() {
        NO_LINKS.set(true);
    }

    pub(super) fn links() -> std::io::Result<()> {
        if NO_LINKS.replace(false) {
            return Err(std::io::ErrorKind::Unsupported.into());
        }
        Ok(())
    }

    /// Runs `f` once, between the next temporary file and its rename.
    pub(crate) fn on_rename(f: impl FnOnce() + 'static) {
        BEFORE_RENAME.set(Some(Box::new(f)));
    }

    /// Runs `f` once, right after the next rename.
    pub(crate) fn on_renamed(f: impl FnOnce() + 'static) {
        AFTER_RENAME.set(Some(Box::new(f)));
    }

    pub(super) fn disk_full(f: &mut std::fs::File, bytes: &[u8]) -> std::io::Result<()> {
        if !FULL.replace(false) {
            return Ok(());
        }
        f.write_all(&bytes[..bytes.len() / 2])?;
        Err(std::io::ErrorKind::StorageFull.into())
    }

    pub(super) fn renamed() {
        if let Some(f) = AFTER_RENAME.take() {
            f();
        }
    }

    pub(super) fn before_rename() {
        if let Some(f) = BEFORE_RENAME.take() {
            f();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir::TestDir;

    fn names(dir: &Path) -> Vec<String> {
        let mut n: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        n.sort();
        n
    }

    #[test]
    fn replaces_and_creates_files() {
        let dir = TestDir::new();
        let a = dir.file("a.xlsx", b"old");
        atomic_write(&a, b"new").unwrap();
        assert_eq!(std::fs::read(&a).unwrap(), b"new");
        let b = dir.path().join("sub").join("b.xlsx");
        atomic_write(&b, b"first").unwrap();
        assert_eq!(std::fs::read(&b).unwrap(), b"first");
        assert_eq!(names(dir.path()), ["a.xlsx", "sub"]);
        assert_eq!(names(&dir.path().join("sub")), ["b.xlsx"]);
    }

    #[test]
    fn a_failed_write_leaves_no_temporary_file() {
        let dir = TestDir::new();
        // A folder that is not empty cannot be renamed over, so the last step fails.
        let dst = dir.path().join("a.xlsx");
        std::fs::create_dir(&dst).unwrap();
        std::fs::write(dst.join("inside"), b"x").unwrap();
        assert!(atomic_write(&dst, b"new").is_err());
        assert_eq!(names(dir.path()), ["a.xlsx"]);
        assert_eq!(names(&dst), ["inside"]);
    }
}
