//! A scratch folder for this crate's tests, removed on drop, and sessions to use on it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use amba_office::text::FontLibrary;

use crate::{EventSink, Limits, Ports, Session};

pub(crate) struct TestDir(PathBuf);

impl TestDir {
    pub(crate) fn new() -> TestDir {
        let dir = std::env::temp_dir().join(format!("amba-session-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        TestDir(dir)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }

    pub(crate) fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.0.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }
}

/// Makes `link` a symbolic link to `to`. False where Windows does not let this account do that.
pub(crate) fn symlink(to: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(to, link);
    #[cfg(windows)]
    let made = if to.is_dir() {
        std::os::windows::fs::symlink_dir(to, link)
    } else {
        std::os::windows::fs::symlink_file(to, link)
    };
    // The privilege is missing.
    if cfg!(windows) && matches!(&made, Err(e) if e.raw_os_error() == Some(1314)) {
        eprintln!("not tested: this account may not make symbolic links");
        return false;
    }
    made.unwrap();
    true
}

/// Opens `path` as another program would, letting others do with it what `share` says. Waits
/// for a virus scanner that has the new file for a moment.
#[cfg(windows)]
pub(crate) fn hold(path: &Path, share: u32) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    let mut open = std::fs::OpenOptions::new();
    open.read(true).write(true).share_mode(share);
    for _ in 0..500 {
        if let Ok(f) = open.open(path) {
            return f;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    open.open(path).unwrap()
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A session with the default limits and no listener.
pub(crate) fn session() -> Session {
    session_with(Limits::default(), None)
}

pub(crate) fn session_with(limits: Limits, events: Option<Arc<dyn EventSink>>) -> Session {
    let mut ports = Ports::new(FontLibrary::bundled());
    ports.events = events;
    Session::new(ports, limits)
}
