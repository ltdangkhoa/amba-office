//! Whether two Office files hold the same content in different bytes.
//!
//! A change undone by writing its inverse (typing the previous text back) leaves the content as
//! it was, but not always the bytes: the engine writes the parts it touched its own way (line
//! ends of the XML declaration, quotes, entities). An undo of the change before that one would
//! then never find the bytes it wrote.
//!
//! So content is compared, and nothing looser: the same entries with the same uncompressed
//! bytes, XML parts after one parse and write (the same elements, attributes in order and every
//! text node, whitespace included).

use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use amba_office::verifier::xml;

/// The entries of a zip package by name, uncompressed.
fn entries(bytes: &[u8]) -> Option<BTreeMap<String, Vec<u8>>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut out = BTreeMap::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).ok()?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf).ok()?;
        out.insert(f.name().ok()?.to_string(), buf);
    }
    Some(out)
}

/// Whether an entry whose size or checksum differs holds other content. A real change of a large
/// file is found this way without unpacking the parts it left alone.
fn differs_at_once(a: &[u8], b: &[u8]) -> Option<bool> {
    let mut x = zip::ZipArchive::new(Cursor::new(a)).ok()?;
    let mut y = zip::ZipArchive::new(Cursor::new(b)).ok()?;
    for i in 0..x.len() {
        let mut f = x.by_index(i).ok()?;
        let name = f.name().ok()?.to_string();
        let Ok(mut g) = y.by_name(&name) else {
            return Some(true);
        };
        if (f.size(), f.crc32()) == (g.size(), g.crc32()) {
            continue;
        }
        let (mut old, mut new) = (Vec::new(), Vec::new());
        f.read_to_end(&mut old).ok()?;
        g.read_to_end(&mut new).ok()?;
        if old != new && !same_xml(&old, &new) {
            return Some(true);
        }
    }
    Some(false)
}

/// Same XML once parsed and written by the engine's own writer.
fn same_xml(a: &[u8], b: &[u8]) -> bool {
    match (xml::parse(a), xml::parse(b)) {
        (Ok(x), Ok(y)) => xml::to_bytes(&x) == xml::to_bytes(&y),
        _ => false,
    }
}

/// Whether the packages `a` and `b` hold the same parts with the same content (see the
/// module docs).
pub fn same_content(a: &[u8], b: &[u8]) -> bool {
    if a == b {
        return true;
    }
    if differs_at_once(a, b) == Some(true) {
        return false;
    }
    let (Some(x), Some(y)) = (entries(a), entries(b)) else {
        return false;
    };
    x.len() == y.len()
        && x.iter().all(|(name, data)| match y.get(name) {
            Some(other) if other == data => true,
            Some(other) => same_xml(data, other),
            None => false,
        })
}
