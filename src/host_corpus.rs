//! Test files that cannot travel with the crate: third-party templates (each under its own
//! licence) and workbook shapes kept in the AMBA repository's `tests/office-corpus`. Tests
//! that need them skip when that directory is absent, as in any checkout outside that
//! repository. `AMBA_OFFICE_CORPUS` points at another copy.

use std::path::PathBuf;

pub(crate) fn dir() -> Option<PathBuf> {
    let d = std::env::var_os("AMBA_OFFICE_CORPUS")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../tests/office-corpus")
        });
    d.join("templates").is_dir().then_some(d)
}

/// `rel` under the corpus directory, or `None` when there is no corpus.
pub(crate) fn read(rel: &str) -> Option<Vec<u8>> {
    let p = dir()?.join(rel);
    Some(std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())))
}

/// A synthetic input: `tests/corpus/<name>`, or for the files only the app's tests use, the
/// AMBA repository's `tests/office-corpus/fixtures/<name>`.
pub(crate) fn fixture(name: &str) -> Vec<u8> {
    let own = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/corpus")
        .join(name);
    let p = match dir() {
        Some(d) if !own.exists() => d.join("fixtures").join(name),
        _ => own,
    };
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The bytes of `rel` under the corpus directory; returns from the test when it is absent.
macro_rules! host_corpus {
    ($rel:expr) => {
        match $crate::host_corpus::read($rel) {
            Some(bytes) => bytes,
            None => {
                eprintln!("skipped: needs tests/office-corpus of the AMBA repository");
                return;
            }
        }
    };
}
