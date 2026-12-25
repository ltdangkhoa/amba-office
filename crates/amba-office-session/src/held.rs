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
