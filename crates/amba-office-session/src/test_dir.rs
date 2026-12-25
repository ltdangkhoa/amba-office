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
