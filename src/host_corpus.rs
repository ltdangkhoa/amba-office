//! Test files that cannot travel with the crate: third-party templates (each under its own
//! licence) and workbook shapes kept in the AMBA repository's `tests/office-corpus`. Tests
//! that need them skip when that directory is absent, as in any checkout outside that
//! repository, and one line on stderr says so. `AMBA_OFFICE_CORPUS` points at another copy; once
//! it is set, nothing skips: a folder or file that is not there fails the test.

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Once;

const VARIABLE: &str = "AMBA_OFFICE_CORPUS";

pub(crate) fn dir() -> Option<PathBuf> {
    let found = find(std::env::var_os(VARIABLE).map(PathBuf::from));
    if found.is_none() {
        static SAID: Once = Once::new();
        // Straight to stderr: the test runner hides what a passing test prints with `eprintln!`.
        SAID.call_once(|| {
            let _ = writeln!(
                std::io::stderr(),
                "some tests are skipped or run in part: they need tests/office-corpus of the AMBA repository ({VARIABLE})"
            );
        });
    }
    found
}

/// The corpus at `set`, the folder of the variable, or beside the crate in the AMBA repository.
fn find(set: Option<PathBuf>) -> Option<PathBuf> {
    let there = |d: &PathBuf| d.join("templates").is_dir();
    if let Some(d) = set {
        assert!(there(&d), "{VARIABLE}: no templates in {}", d.display());
        return Some(d);
    }
    Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../tests/office-corpus"))
        .filter(there)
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
    let p = if own.exists() {
        own
    } else {
        dir().map_or(own, |d| d.join("fixtures").join(name))
    };
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The bytes of `rel` under the corpus directory; returns from the test when it is absent.
macro_rules! host_corpus {
    ($rel:expr) => {
        match $crate::host_corpus::read($rel) {
            Some(bytes) => bytes,
            None => return,
        }
    };
}

#[cfg(test)]
mod tests {
    #[test]
    #[should_panic(expected = "AMBA_OFFICE_CORPUS: no templates in")]
    fn a_named_corpus_that_is_not_there_is_an_error() {
        super::find(Some("tests/corpus/no-such-folder".into()));
    }
}
