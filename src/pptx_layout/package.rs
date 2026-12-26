//! Package access for the renderer: XML roots, relationships and picture bytes of the parts a
//! slide uses, each read once per deck and shared by every slide (masters, layouts, themes and
//! pictures repeat across slides).

use std::collections::HashMap;
use std::rc::Rc;

use crate::verifier::xml::El;

use crate::display::Image;
use crate::opc::{Parts, Rel};
use crate::pptx::media::sniff;
use crate::xlsx::view::ViewWorkbook;

/// Largest picture drawn, bytes.
const MAX_PICTURE_BYTES: usize = 40 * 1024 * 1024;
/// Largest embedded chart workbook read for series without a cache, bytes.
const MAX_CHART_BOOK_BYTES: usize = 40 * 1024 * 1024;

/// A picture's media type and bytes.
pub(crate) type Picture = Rc<Image>;

pub(crate) struct Package {
    parts: Parts,
    roots: HashMap<String, Option<Rc<El>>>,
    rels: HashMap<String, Rc<Vec<Rel>>>,
    pictures: HashMap<String, Option<Picture>>,
    books: HashMap<String, Option<Rc<ViewWorkbook>>>,
}

impl Package {
    pub fn new(parts: Parts) -> Package {
        Package {
            parts,
            roots: HashMap::new(),
            rels: HashMap::new(),
            pictures: HashMap::new(),
            books: HashMap::new(),
        }
    }

    /// The root element of an XML part; `None` when it is missing or not well formed.
    pub fn root(&mut self, part: &str) -> Option<Rc<El>> {
        if let Some(r) = self.roots.get(part) {
            return r.clone();
        }
        let r = if self.parts.has_part(part) {
            self.parts.doc(part).ok().map(|d| Rc::new(d.root.clone()))
        } else {
            None
        };
        // The parsed copy in the part store is no longer needed.
        self.parts.docs.remove(part);
        self.roots.insert(part.to_string(), r.clone());
        r
    }

    /// The relationships of a part (empty when it has none).
    pub fn rels(&mut self, part: &str) -> Rc<Vec<Rel>> {
        if let Some(r) = self.rels.get(part) {
            return r.clone();
        }
        let r = Rc::new(self.parts.rels_of(part).unwrap_or_default());
        self.rels.insert(part.to_string(), r.clone());
        r
    }

    /// The target part of relationship `rid` of `part` (internal targets only).
    pub fn target(&mut self, part: &str, rid: &str) -> Option<String> {
        self.rels(part)
            .iter()
            .find(|r| r.id == rid && !r.external)
            .map(|r| r.target.clone())
    }

    /// The target of the first relationship of `kind` from `part`.
    pub fn target_of_kind(&mut self, part: &str, kind: &str) -> Option<String> {
        self.rels(part)
            .iter()
            .find(|r| r.kind == kind && !r.external)
            .map(|r| r.target.clone())
    }

    /// The picture behind relationship `rid` of `part`, when it is a type a canvas draws.
    pub fn picture(&mut self, part: &str, rid: &str) -> Option<Picture> {
        let target = self.target(part, rid)?;
        if let Some(p) = self.pictures.get(&target) {
            return p.clone();
        }
        let p = self
            .parts
            .read_raw(&target)
            .ok()
            .filter(|b| b.len() <= MAX_PICTURE_BYTES)
            .and_then(|bytes| {
                let mime = mime(&target, &bytes)?;
                Some(Rc::new(Image {
                    mime: mime.to_string(),
                    data: bytes.into(),
                }))
            });
        self.pictures.insert(target, p.clone());
        p
    }
}

impl Package {
    /// The workbook behind relationship `rid` of `part` (a chart's `c:externalData`), read
    /// once per deck; `None` when it is missing, too large or not a workbook.
    pub fn workbook(&mut self, part: &str, rid: &str) -> Option<Rc<ViewWorkbook>> {
        let target = self.target(part, rid)?;
        if let Some(b) = self.books.get(&target) {
            return b.clone();
        }
        let b = self
            .parts
            .read_raw(&target)
            .ok()
            .filter(|b| b.len() <= MAX_CHART_BOOK_BYTES)
            .and_then(|bytes| ViewWorkbook::from_bytes(bytes).ok())
            .map(Rc::new);
        self.books.insert(target, b.clone());
        b
    }
}

/// Media type of picture bytes; `None` for types a WebView cannot draw (TIFF). EMF and WMF
/// are drawn by [`crate::metafile`], not by the WebView.
fn mime(part: &str, bytes: &[u8]) -> Option<&'static str> {
    match crate::metafile::sniff(bytes) {
        Some(crate::metafile::Kind::Emf) => return Some("image/x-emf"),
        Some(crate::metafile::Kind::Wmf) => return Some("image/x-wmf"),
        None => {}
    }
    if let Some((_, m)) = sniff(bytes) {
        return (m != "image/tiff").then_some(m);
    }
    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        return Some("image/webp");
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).to_ascii_lowercase();
    if part.to_ascii_lowercase().ends_with(".svg") || head.contains("<svg") {
        return Some("image/svg+xml");
    }
    None
}
