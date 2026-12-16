//! Where an open view reads its parts from: the package bytes the caller handed over, or the
//! file it was opened from, re-read part by part so the view does not hold the whole package.
//!
//! A file source remembers the length and modification time it was indexed with and refuses
//! to read once either changes (the zip index would no longer match). Each clone of the
//! archive opens the file on its first read and closes it when dropped, so no handle stays
//! open while the view only sits in a cache.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// What a [`Source`] reads.
enum Backing {
    /// The package bytes. Wrapping the caller's `Vec` keeps it as is: converting it to
    /// `Arc<[u8]>` copied the whole file on open.
    Bytes(Vec<u8>),
    /// Package bytes shared with the caller (a preview's document), read in place.
    Shared(Arc<[u8]>),
    /// The file at `path`, as it was when opened.
    File {
        path: PathBuf,
        len: u64,
        modified: Option<SystemTime>,
    },
}

/// A seekable reader over the package, cheap to clone (the archive clones it per part read).
pub(super) struct Source {
    backing: Arc<Backing>,
    pos: u64,
    /// The open file of a file source, opened on first read by this clone.
    file: Option<File>,
}

impl Clone for Source {
    fn clone(&self) -> Self {
        Self {
            backing: self.backing.clone(),
            pos: self.pos,
            file: None,
        }
    }
}

impl Source {
    pub(super) fn bytes(bytes: Vec<u8>) -> Self {
        Self {
            backing: Arc::new(Backing::Bytes(bytes)),
            pos: 0,
            file: None,
        }
    }

    pub(super) fn shared(bytes: Arc<[u8]>) -> Self {
        Self {
            backing: Arc::new(Backing::Shared(bytes)),
            pos: 0,
            file: None,
        }
    }

    pub(super) fn file(path: &Path) -> io::Result<Self> {
        let meta = std::fs::metadata(path)?;
        if !meta.is_file() {
            return Err(io::Error::other("not a file"));
        }
        Ok(Self {
            backing: Arc::new(Backing::File {
                path: path.to_path_buf(),
                len: meta.len(),
                modified: meta.modified().ok(),
            }),
            pos: 0,
            file: None,
        })
    }

    /// A copy of the whole package (a file source reads its file again, if unchanged).
    pub(super) fn to_vec(&self) -> io::Result<Vec<u8>> {
        match &*self.backing {
            Backing::Bytes(b) => Ok(b.clone()),
            Backing::Shared(b) => Ok(b.to_vec()),
            Backing::File { len, .. } => {
                let mut f = self.open_checked()?;
                let mut out = Vec::with_capacity(*len as usize);
                f.read_to_end(&mut out)?;
                if out.len() as u64 != *len {
                    return Err(changed());
                }
                Ok(out)
            }
        }
    }

    fn len(&self) -> u64 {
        match &*self.backing {
            Backing::Bytes(b) => b.len() as u64,
            Backing::Shared(b) => b.len() as u64,
            Backing::File { len, .. } => *len,
        }
    }

    /// Opens a file source, refusing when the file is no longer the one indexed.
    fn open_checked(&self) -> io::Result<File> {
        let Backing::File {
            path,
            len,
            modified,
        } = &*self.backing
        else {
            return Err(io::Error::other("not a file source"));
        };
        let f = File::open(path)?;
        let meta = f.metadata()?;
        if meta.len() != *len || meta.modified().ok() != *modified {
            return Err(changed());
        }
        Ok(f)
    }
}

/// Copies the bytes of `b` from `pos` into `buf`; how many.
fn read_at(b: &[u8], pos: u64, buf: &mut [u8]) -> usize {
    let start = usize::try_from(pos).unwrap_or(usize::MAX).min(b.len());
    let n = buf.len().min(b.len() - start);
    buf[..n].copy_from_slice(&b[start..start + n]);
    n
}

fn changed() -> io::Error {
    io::Error::other("workbook changed on disk since it was opened")
}

impl Read for Source {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = match &*self.backing {
            Backing::Bytes(b) => read_at(b, self.pos, buf),
            Backing::Shared(b) => read_at(b, self.pos, buf),
            Backing::File { .. } => {
                if self.file.is_none() {
                    self.file = Some(self.open_checked()?);
                }
                let f = self.file.as_mut().expect("opened above");
                f.seek(SeekFrom::Start(self.pos))?;
                f.read(buf)?
            }
        };
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for Source {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let pos = match to {
            SeekFrom::Start(p) => Some(p),
            SeekFrom::End(d) => self.len().checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        };
        self.pos = pos
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek before the start"))?;
        Ok(self.pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_and_file_read_the_same_and_a_changed_file_is_refused() {
        let data: Vec<u8> = (0..=255u8).cycle().take(10_000).collect();
        let path = std::env::temp_dir().join(format!(
            "amba-office-view-source-{}.bin",
            std::process::id()
        ));
        std::fs::write(&path, &data).unwrap();
        for mut s in [Source::bytes(data.clone()), Source::file(&path).unwrap()] {
            s.seek(SeekFrom::End(-10)).unwrap();
            let mut tail = Vec::new();
            s.clone().read_to_end(&mut tail).unwrap();
            assert_eq!(tail, data[data.len() - 10..]);
            assert_eq!(s.to_vec().unwrap(), data);
        }
        let s = Source::file(&path).unwrap();
        std::fs::write(&path, &data[..100]).unwrap();
        let mut c = s.clone();
        let err = c.read(&mut [0; 4]).unwrap_err();
        assert!(err.to_string().contains("changed on disk"), "{err}");
        assert!(s.to_vec().is_err());
        std::fs::remove_file(&path).ok();
    }
}
