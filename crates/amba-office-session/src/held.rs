//! Files that another program has open. On Windows such a program can keep others from reading or
//! replacing the file for as long as it likes; elsewhere it cannot.

use std::io::Error;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::{Holder, SessionError};

/// How long a write without a session waits for the other program.
pub(crate) const WAIT: Duration = Duration::from_millis(250);

/// How long to wait before the file is looked at again.
const PAUSE: Duration = Duration::from_millis(20);

/// The system's number for a file that is open in a way that does not allow what was asked.
const SHARING_VIOLATION: i32 = 32;

/// Whether `e`, from reading or replacing the file at `path`, means that another program has it
/// open.
pub(crate) fn in_use(e: &Error, path: &Path) -> bool {
    const ACCESS_DENIED: i32 = 5;
    // A rename over an open file is denied, but so is one over a read-only file.
    let denied = cfg!(windows) && e.raw_os_error() == Some(ACCESS_DENIED);
    refuses_sharing(e) || (denied && cannot_be_replaced(path))
}

/// Whether `e` says by itself that another program has the file open.
pub(crate) fn refuses_sharing(e: &Error) -> bool {
    const LOCK_VIOLATION: i32 = 33;
    // The numbers mean something else on other systems.
    cfg!(windows) && matches!(e.raw_os_error(), Some(SHARING_VIOLATION | LOCK_VIOLATION))
}

/// Waits until the file at `path` may be replaced, `limit` from `since` on at most. True when it
/// is worth another try.
pub(crate) fn freed(path: &Path, since: Instant, limit: Duration) -> bool {
    while since.elapsed() < limit {
        std::thread::sleep(PAUSE.min(limit));
        if !cannot_be_replaced(path) {
            return true;
        }
    }
    false
}

/// What `look` finds at a path. On Windows a file that is being replaced can seem to be missing for a
/// moment, so one that is not found is looked for again. A file that is missing costs 20 ms there.
pub(crate) fn there<T>(look: impl Fn() -> std::io::Result<T>) -> std::io::Result<T> {
    found_within(if cfg!(windows) { 4 } else { 0 }, look)
}

fn found_within<T>(more: u32, look: impl Fn() -> std::io::Result<T>) -> std::io::Result<T> {
    let mut found = look();
    for _ in 0..more {
        if !matches!(&found, Err(e) if e.kind() == std::io::ErrorKind::NotFound) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
        found = look();
    }
    found
}

/// Whether another program keeps the file at `path` from being read.
pub(crate) fn unreadable(path: &Path) -> bool {
    cfg!(windows) && std::fs::File::open(path).is_err_and(|e| in_use(&e, path))
}

/// The refusal once the wait is over.
pub(crate) fn busy() -> SessionError {
    SessionError::busy(Holder::another_program())
}

/// Whether a program has the file open and does not let others replace it.
#[cfg(windows)]
fn cannot_be_replaced(path: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    const DELETE: u32 = 0x0001_0000;
    // Asks for the right a rename needs, and does nothing with it. A read-only file grants it.
    let asked = std::fs::OpenOptions::new().access_mode(DELETE).open(path);
    matches!(asked, Err(e) if e.raw_os_error() == Some(SHARING_VIOLATION))
}

#[cfg(not(windows))]
fn cannot_be_replaced(_: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::io::ErrorKind;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn a_file_that_is_missing_for_a_moment_is_found() {
        let asked = Cell::new(0);
        let look = |missing: i32, kind: ErrorKind| {
            asked.set(0);
            found_within(4, || {
                asked.set(asked.get() + 1);
                if asked.get() <= missing {
                    return Err(Error::from(kind));
                }
                Ok(())
            })
            .is_ok()
        };
        assert!(look(2, ErrorKind::NotFound) && asked.get() == 3);
        assert!(!look(99, ErrorKind::NotFound) && asked.get() == 5);
        assert!(!look(99, ErrorKind::PermissionDenied) && asked.get() == 1);
    }

    #[test]
    fn a_file_that_is_being_replaced_is_there() {
        let dir = crate::test_dir::TestDir::new();
        let path = dir.file("a.xlsx", b"0");
        let done = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                while !done.load(Ordering::SeqCst) {
                    crate::Version::of_file(&path).unwrap();
                    there(|| path.canonicalize()).unwrap();
                }
            });
            for i in 0..300 {
                // Another look at the file may keep it from being replaced for longer than it waits.
                let _ = crate::atomic_write(&path, i.to_string().as_bytes());
            }
            done.store(true, Ordering::SeqCst);
        });
    }
}
