//! The zip package: reading the parts the save rewrites, and writing the package with
//! `mimetype` first and stored, rewritten parts deflated and every other entry copied raw.

use std::collections::BTreeMap;
use std::io::{Read, Write};

use super::super::xtree::{self, XEl};
use super::super::{check_package, open_package, SPREADSHEET_MIME};
use super::{fail, SaveError};

pub(super) struct Package<'a> {
    original: &'a [u8],
    names: Vec<String>,
}

/// Parts at least this large are deflated on several threads.
const PARALLEL_DEFLATE: usize = 1 << 20;

fn zerr(e: impl std::fmt::Display) -> SaveError {
    fail("ods_corrupt", e.to_string())
}

/// The largest part read whole.
const MAX_PART: u64 = 512 * 1024 * 1024;

impl<'a> Package<'a> {
    /// Opens `original`, refusing what the converter refuses (encrypted packages, other
    /// document types, flat XML).
    pub fn open(original: &'a [u8]) -> Result<Self, SaveError> {
        let mut zip = open_package(original)?;
        check_package(&mut zip)?;
        let mut ordered = Vec::with_capacity(zip.len());
        for i in 0..zip.len() {
            ordered.push(
                zip.by_index_raw(i)
                    .map_err(zerr)?
                    .name()
                    .map_err(zerr)?
                    .to_string(),
            );
        }
        Ok(Self {
            original,
            names: ordered,
        })
    }

    /// The entry names, in order.
    pub fn names(&self) -> &[String] {
        &self.names
    }

    pub fn has(&self, name: &str) -> bool {
        self.names.iter().any(|n| n == name)
    }

    /// A part's bytes, `None` when absent.
    pub fn part(&self, name: &str) -> Result<Option<Vec<u8>>, SaveError> {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(self.original)).map_err(zerr)?;
        let Ok(file) = zip.by_name(name) else {
            return Ok(None);
        };
        let mut out = Vec::new();
        file.take(MAX_PART + 1)
            .read_to_end(&mut out)
            .map_err(|e| fail("ods_corrupt", format!("{name}: {e}")))?;
        if out.len() as u64 > MAX_PART {
            return Err(fail("ods_corrupt", format!("{name} is too large")));
        }
        Ok(Some(out))
    }

    /// The manifest with entries for `added` parts, `None` when the package has none.
    pub fn manifest_with<'n>(
        &self,
        added: impl Iterator<Item = &'n String>,
    ) -> Result<Option<Vec<u8>>, SaveError> {
        let Some(bytes) = self.part("META-INF/manifest.xml")? else {
            return Ok(None);
        };
        let mut doc = xtree::parse(bytes, false)
            .map_err(|e| fail("ods_corrupt", format!("manifest: {e}")))?;
        for name in added {
            let listed = doc
                .root
                .elements()
                .any(|e| e.attr("manifest:full-path").as_deref() == Some(name.as_str()));
            if !listed {
                doc.root.push(
                    XEl::new("manifest:file-entry")
                        .with("manifest:full-path", name)
                        .with("manifest:media-type", "text/xml"),
                );
            }
        }
        Ok(Some(doc.to_bytes()))
    }

    /// The package with `replaced` parts rewritten and `added` parts appended.
    pub fn write(
        &self,
        replaced: &BTreeMap<String, Vec<u8>>,
        added: &BTreeMap<String, Vec<u8>>,
    ) -> Result<Vec<u8>, SaveError> {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(self.original)).map_err(zerr)?;
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::with_capacity(
            self.original.len() + 4096,
        )));
        let deflated = crate::zip_write::options(zip::CompressionMethod::Deflated);
        let stored = crate::zip_write::options(zip::CompressionMethod::Stored);
        // `mimetype` first, stored, as ODF requires; the original's entry when it already is.
        let first_ok = {
            let f = zip.by_index_raw(0).map_err(zerr)?;
            f.name().is_ok_and(|n| n == "mimetype")
                && f.compression() == zip::CompressionMethod::Stored
        };
        if first_ok {
            w.raw_copy_file(zip.by_index_raw(0).map_err(zerr)?)
                .map_err(zerr)?;
        } else {
            w.start_file("mimetype", stored).map_err(zerr)?;
            w.write_all(SPREADSHEET_MIME.as_bytes()).map_err(zerr)?;
        }
        for i in 0..zip.len() {
            let name = zip
                .by_index_raw(i)
                .map_err(zerr)?
                .name()
                .map_err(zerr)?
                .to_string();
            if name == "mimetype" {
                continue;
            }
            match replaced.get(&name) {
                // A large part (`content.xml` of a big sheet) is deflated at the default
                // level in chunks on several threads and copied in as a finished entry.
                Some(bytes) if bytes.len() >= PARALLEL_DEFLATE => {
                    let time = zip.by_index_raw(i).map_err(zerr)?.last_modified();
                    let (z, crc) = crate::zip_write::deflate_parallel_at(bytes, 6).map_err(zerr)?;
                    match crate::zip_write::one_entry_zip(&name, &z, crc, bytes.len() as u64, time)
                    {
                        Some(one) => {
                            let mut a =
                                zip::ZipArchive::new(std::io::Cursor::new(one)).map_err(zerr)?;
                            w.raw_copy_file(a.by_index_raw(0).map_err(zerr)?)
                                .map_err(zerr)?;
                        }
                        None => {
                            w.start_file(name.as_str(), deflated).map_err(zerr)?;
                            w.write_all(bytes).map_err(zerr)?;
                        }
                    }
                }
                Some(bytes) => {
                    w.start_file(name.as_str(), deflated).map_err(zerr)?;
                    w.write_all(bytes).map_err(zerr)?;
                }
                None => {
                    let f = zip.by_index_raw(i).map_err(zerr)?;
                    w.raw_copy_file(f).map_err(zerr)?;
                }
            }
        }
        for (name, bytes) in added {
            w.start_file(name.as_str(), deflated).map_err(zerr)?;
            w.write_all(bytes).map_err(zerr)?;
        }
        Ok(w.finish().map_err(zerr)?.into_inner())
    }
}
