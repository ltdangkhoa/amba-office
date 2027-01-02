use crate::held::there;
use std::fmt;
use std::path::Path;
use std::str::FromStr;
use std::time::UNIX_EPOCH;

use sha2::{Digest, Sha256};

/// Between the version of a file and the number of a layout, in what an editor sends back.
const LAYOUT: char = '@';

/// The state of a file on disk, cheap to read: its modification time and size.
///
/// What an editor sends back can also name the layout it took a place from
/// ([`PageLayout::seen`](crate::page_layout::PageLayout::seen)). A write on it is refused when a
/// newer layout was handed out since. Of a delimited file it names the encoding and the delimiter that were
/// chosen for it ([`Session::read_text_as`](crate::Session::read_text_as)), in the versions a session answers
/// too: another delimiter makes other columns, so a write made on the old ones is refused.
///
/// A viewer keeps the version it read and sends it back with an edit, so an edit made on an old
/// view is refused. Treat the text as opaque. What this crate writes always gets a version of its
/// own. Another program's write of the same size can leave the version as it was, when it falls
/// within the resolution of the file system's clock or sets the time back. A session that read
/// the file for a view, or wrote it, compares the content too before it writes on such a version,
/// and answers a [`Conflict`](crate::SessionError::Conflict). Of a package it compares the list of
/// parts, with the size and the CRC-32 of each: only a part made to have the checksum of the old
/// one would pass. Without such a note of the session, equal versions prove nothing about the
/// content; [`struct@Hash`] does.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Version(String);

impl Version {
    /// The version of the file at `path` now.
    pub fn of_file(path: &Path) -> std::io::Result<Version> {
        let meta = there(|| std::fs::metadata(path))?;
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok());
        Ok(Version(format!(
            "{}:{}",
            modified.map_or(0, |d| d.as_nanos()),
            meta.len()
        )))
    }

    /// The version of the file alone, without the layout an editor took a place from.
    pub fn file(&self) -> Version {
        Version(self.split().0.to_string())
    }

    /// This version as the layout `generation` shows it.
    pub(crate) fn seen_in(&self, generation: u32) -> Version {
        Version(format!("{}{LAYOUT}{generation}", self.split().0))
    }

    /// The version of the file, and the number of the layout.
    pub(crate) fn split(&self) -> (&str, Option<u32>) {
        let parts = self.0.rsplit_once(LAYOUT);
        match parts.map(|(file, layout)| (file, layout, layout.parse::<u32>())) {
            // Only as it is written here, so that it can be answered as it came.
            Some((file, text, Ok(layout))) if layout.to_string() == text => (file, Some(layout)),
            _ => (&self.0, None),
        }
    }

    /// The version as text, to keep or to send to a viewer.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A version a viewer sent back.
impl From<String> for Version {
    fn from(s: String) -> Version {
        Version(s)
    }
}

/// A version a viewer sent back.
impl From<&str> for Version {
    fn from(s: &str) -> Version {
        Version(s.to_string())
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The SHA-256 of a file's content. Its text form is 64 lower-case hex digits.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hash([u8; 32]);

impl Hash {
    /// The hash of `bytes`.
    pub fn of(bytes: &[u8]) -> Hash {
        Hash(Sha256::digest(bytes).into())
    }
}

impl fmt::Display for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}

impl fmt::Debug for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Hash({self})")
    }
}

/// The text is not 64 hex digits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseHashError;

impl fmt::Display for ParseHashError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a SHA-256 hash in hex")
    }
}

impl std::error::Error for ParseHashError {}

impl FromStr for Hash {
    type Err = ParseHashError;

    fn from_str(s: &str) -> Result<Hash, ParseHashError> {
        let digit = |c: u8| {
            (c as char)
                .to_digit(16)
                .map(|d| d as u8)
                .ok_or(ParseHashError)
        };
        if s.len() != 64 {
            return Err(ParseHashError);
        }
        let mut out = [0u8; 32];
        for (to, pair) in out.iter_mut().zip(s.as_bytes().as_chunks::<2>().0) {
            *to = digit(pair[0])? << 4 | digit(pair[1])?;
        }
        Ok(Hash(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir::TestDir;

    #[test]
    fn a_hash_is_sha256_in_hex_and_reads_back() {
        let h = Hash::of(b"abc");
        let text = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(h.to_string(), text);
        assert_eq!(text.parse(), Ok(h));
        assert_eq!("".parse::<Hash>(), Err(ParseHashError));
        assert_eq!("é".repeat(32).parse::<Hash>(), Err(ParseHashError));
    }

    #[test]
    fn a_version_can_name_a_layout() {
        let v = Version::from("12:34");
        let seen = v.seen_in(7);
        assert_ne!(seen, v);
        assert_eq!((seen.file(), seen.split().1), (v.clone(), Some(7)));
        assert_eq!(seen.seen_in(8), v.seen_in(8));
        assert_eq!((v.file(), v.split().1), (v.clone(), None));
        for odd in ["12:34@", "12:34@x", "12:34@-1", "12:34@+7", "12:34@07", "@"] {
            let odd = Version::from(odd);
            assert_eq!((odd.file(), odd.split().1), (odd.clone(), None));
        }
    }

    #[test]
    fn a_version_is_the_time_and_size_of_the_file() {
        let dir = TestDir::new();
        let a = dir.file("a.xlsx", b"four");
        let v = Version::of_file(&a).unwrap();
        let (ns, size) = v.as_str().split_once(':').unwrap();
        assert!(ns.parse::<u128>().unwrap() > 0);
        assert_eq!(size, "4");
        assert_eq!(v, Version::of_file(&a).unwrap());
        assert_eq!(Version::from(v.as_str()), v);
        std::fs::write(&a, b"longer").unwrap();
        assert_ne!(v, Version::of_file(&a).unwrap());
        assert!(Version::of_file(&dir.path().join("none")).is_err());
    }
}
