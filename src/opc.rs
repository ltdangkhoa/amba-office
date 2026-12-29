//! OPC part store shared by the xlsx, docx and pptx engines: the zip package plus a cache of the
//! XML parts operations have parsed. `Parts::finish` re-serialises only the parts marked
//! dirty (and only when their bytes changed); every other entry is copied raw.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::verifier::package::{rels_path, resolve_target, Package};
use crate::verifier::xml::{self, Doc, El, Node};

use crate::hot_parts::HotParts;
use crate::zip_limits::Limits;

/// Result whose error is a human-readable message.
pub type EResult<T> = Result<T, String>;

/// Office document relationships namespace (`r:`).
pub const NS_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// Package relationships namespace (the `.rels` parts).
pub const NS_PKG_REL: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
/// Prefix of every Office relationship type URI.
pub const RT_PREFIX: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
/// XML declaration written at the top of new parts.
pub const XML_DECL: &str = "xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"";
/// Path of the package's content types part.
pub const CONTENT_TYPES: &str = "[Content_Types].xml";

/// A relationship of a part, target resolved to a package path.
#[derive(Clone, Debug)]
pub struct Rel {
    /// Relationship id, e.g. `rId3`.
    pub id: String,
    /// Last segment of the relationship type (`worksheet`, `slide`, `chart`, …).
    pub kind: String,
    /// Package path of the target (no leading `/`), or the URL as written for an external target.
    pub target: String,
    /// Whether `TargetMode="External"`.
    pub external: bool,
}

/// Value of an element's relationship id attribute (`r:id` under any prefix).
pub fn rid_attr(e: &El) -> Option<String> {
    e.attrs
        .iter()
        .find(|(k, _)| k.contains(':') && xml::local(k) == "id")
        .map(|(_, v)| v.clone())
}

/// Index of the `nth` element child within `children` (text/comment nodes skipped).
pub fn el_index(parent: &El, nth: usize) -> Option<usize> {
    parent
        .children
        .iter()
        .enumerate()
        .filter(|(_, n)| matches!(n, Node::El(_)))
        .nth(nth)
        .map(|(i, _)| i)
}

/// Insert `child` before the first existing child whose local name is in `before`
/// (schema order), else append.
pub fn insert_ordered(parent: &mut El, child: El, before: &[&str]) {
    let pos = parent
        .children
        .iter()
        .position(|n| matches!(n, Node::El(e) if before.contains(&e.local())))
        .unwrap_or(parent.children.len());
    parent.children.insert(pos, Node::El(child));
}

/// Relative target from the folder of `from` to `to` (both package paths).
pub fn relative_target(from: &str, to: &str) -> String {
    let base: Vec<&str> = from.split('/').collect();
    let base = &base[..base.len().saturating_sub(1)];
    let target: Vec<&str> = to.split('/').collect();
    let common = base
        .iter()
        .zip(target.iter())
        .take_while(|(a, b)| a == b)
        .count();
    let mut out: Vec<String> = vec!["..".into(); base.len() - common];
    out.extend(target[common..].iter().map(|s| s.to_string()));
    out.join("/")
}

/// Parsed view of an OPC package: XML parts are parsed on first access and cached; parts
/// marked with [`Parts::touch`] are re-serialised on save.
pub struct Parts {
    pub(crate) pkg: Package,
    pub(crate) docs: BTreeMap<String, Doc>,
    pub(crate) dirty: BTreeSet<String>,
    /// Parts removed in this session: never reused as names for new parts, so a new part
    /// is always "added" in the diff, not a changed original.
    removed: BTreeSet<String>,
    /// Off for workbooks (their part naming stays as before); on for decks.
    pub(crate) no_name_reuse: bool,
    /// Parsed parts shared by exact bytes ([`crate::hot_parts`]); Word packages only.
    hot: Option<&'static HotParts>,
}

impl Parts {
    /// Opens a zip package from its bytes, within the default [`Limits`].
    pub fn open(bytes: Vec<u8>) -> EResult<Self> {
        Self::open_with_limits(bytes, &Limits::default())
    }

    /// Opens a zip package from its bytes; errors with `package_too_large` when it is over
    /// `limits`, now or when a part is read later.
    pub fn open_with_limits(bytes: Vec<u8>, limits: &Limits) -> EResult<Self> {
        Ok(Self {
            pkg: Package::open_with_limits(bytes, limits)?,
            docs: BTreeMap::new(),
            dirty: BTreeSet::new(),
            removed: BTreeSet::new(),
            no_name_reuse: false,
            hot: None,
        })
    }

    /// [`Parts::open_with_limits`] over bytes shared with the caller (no copy).
    pub(crate) fn open_shared(bytes: std::sync::Arc<[u8]>, limits: &Limits) -> EResult<Self> {
        Ok(Self {
            pkg: Package::open_shared(bytes, limits)?,
            docs: BTreeMap::new(),
            dirty: BTreeSet::new(),
            removed: BTreeSet::new(),
            no_name_reuse: false,
            hot: None,
        })
    }

    /// Keeps `doc` as the parsed tree of `part`, unchanged from the package's view (not
    /// marked for saving): a reader's stand-in for the part, such as a preview's cut.
    pub(crate) fn put_parsed(&mut self, part: &str, doc: Doc) {
        self.docs.insert(part.to_string(), doc);
    }

    /// Parts parsed from now on are looked up in `hot` by their bytes first, and kept there.
    pub(crate) fn with_hot(mut self, hot: &'static HotParts) -> Self {
        self.hot = Some(hot);
        self
    }

    pub(crate) fn has_part(&self, part: &str) -> bool {
        self.docs.contains_key(part) || self.pkg.has(part)
    }

    /// Whether `part` is still unread and over the per-part cap of the package's limits, so
    /// reading it would be refused (`package_too_large`).
    pub(crate) fn over_part_cap(&self, part: &str) -> bool {
        !self.docs.contains_key(part) && self.pkg.over_part_cap(part)
    }

    pub(crate) fn part_names(&self) -> Vec<String> {
        let mut v = self.pkg.names();
        for k in self.docs.keys() {
            if !v.contains(k) {
                v.push(k.clone());
            }
        }
        v
    }

    pub(crate) fn read_raw(&mut self, part: &str) -> EResult<Vec<u8>> {
        if let Some(d) = self.docs.get(part) {
            return Ok(xml::to_bytes(d));
        }
        self.pkg.read(part)
    }

    /// Parsed XML part (parsed and cached on first access); errors when it is missing or
    /// not well-formed. Call [`Parts::touch`] after changing it.
    pub fn doc(&mut self, part: &str) -> EResult<&mut Doc> {
        if !self.docs.contains_key(part) {
            // Not kept raw: the tree is kept below.
            let raw = self.pkg.read_uncached(part)?;
            let d = match self.hot.and_then(|h| h.get(&raw)) {
                Some(d) => d,
                None => {
                    let d = xml::parse(&raw).map_err(|e| format!("{part}: {e}"))?;
                    if let Some(h) = self.hot {
                        h.keep(&raw, &d);
                    }
                    d
                }
            };
            self.docs.insert(part.to_string(), d);
        }
        Ok(self.docs.get_mut(part).expect("cached part"))
    }

    /// Parses those of `parts` that are not yet, several at a time. One that cannot be read is left
    /// to [`Parts::doc`], which says why.
    pub(crate) fn parse_all(&mut self, parts: &[&str]) {
        const AT_ONCE: usize = 4;
        let missing = |p: &&&str| !self.docs.contains_key(**p);
        let left: Vec<&str> = parts.iter().filter(missing).copied().collect();
        // A preview has limits of its own for what it reads.
        if left.len() < 2 || crate::preview::guard::in_scope() {
            return;
        }
        for some in left.chunks(AT_ONCE) {
            let mut raws = Vec::with_capacity(some.len());
            for part in some {
                let Ok(raw) = self.pkg.read_uncached(part) else {
                    return;
                };
                match self.hot.and_then(|h| h.get(&raw)) {
                    Some(d) => self.put_parsed(part, d),
                    None => raws.push((*part, raw)),
                }
            }
            let docs: Vec<Option<Doc>> = std::thread::scope(|s| {
                let hs: Vec<_> = raws
                    .iter()
                    .map(|(_, raw)| {
                        let (deadline, cancel) = crate::preview::guard::stopping();
                        s.spawn(move || {
                            let _stop = crate::preview::guard::Scope::stoppable(deadline, cancel);
                            xml::parse(raw).ok()
                        })
                    })
                    .collect();
                hs.into_iter().map(|h| h.join().ok().flatten()).collect()
            });
            for ((part, raw), doc) in raws.iter().zip(docs) {
                let Some(d) = doc else { return };
                if let Some(h) = self.hot {
                    h.keep(raw, &d);
                }
                self.put_parsed(part, d);
            }
        }
    }

    /// The part, when it is parsed.
    pub(crate) fn parsed(&self, part: &str) -> Option<&Doc> {
        self.docs.get(part)
    }

    /// Marks a part as changed so it is written on save.
    pub fn touch(&mut self, part: &str) {
        self.dirty.insert(part.to_string());
    }

    pub(crate) fn is_dirty(&self, part: &str) -> bool {
        self.dirty.contains(part)
    }

    pub(crate) fn put_new(&mut self, part: &str, root: El) {
        self.put_doc(
            part,
            Doc {
                decl: Some(XML_DECL.into()),
                root,
            },
        );
    }

    pub(crate) fn put_doc(&mut self, part: &str, doc: Doc) {
        self.docs.insert(part.to_string(), doc);
        self.touch(part);
    }

    /// Copy a part verbatim (binary parts such as printer settings or media).
    pub(crate) fn put_raw(&mut self, part: &str, bytes: Vec<u8>) {
        self.docs.remove(part);
        self.dirty.remove(part);
        self.pkg.write(part, bytes);
    }

    /// [`Parts::put_raw`] deflated at level 1 on save (see [`Package::write_fast`]).
    pub(crate) fn put_raw_fast(&mut self, part: &str, bytes: Vec<u8>) {
        self.docs.remove(part);
        self.dirty.remove(part);
        self.pkg.write_fast(part, bytes);
    }

    /// Replaces `part` by a raw deflate stream the caller compressed (see
    /// [`Package::write_deflated`]).
    pub(crate) fn put_deflated(
        &mut self,
        part: &str,
        pieces: Vec<Vec<u8>>,
        crc: u32,
        size: u64,
    ) -> EResult<()> {
        self.docs.remove(part);
        self.dirty.remove(part);
        self.pkg.write_deflated(part, pieces, crc, size)
    }

    /// Removes a part, its relationships part and its content-type override.
    pub(crate) fn remove_part(&mut self, part: &str) -> EResult<()> {
        self.removed.insert(part.to_string());
        self.docs.remove(part);
        self.dirty.remove(part);
        self.pkg.remove(part);
        let rp = rels_path(part);
        if self.has_part(&rp) {
            self.docs.remove(&rp);
            self.dirty.remove(&rp);
            self.pkg.remove(&rp);
        }
        let ct = self.doc(CONTENT_TYPES)?;
        let pn = format!("/{part}");
        let before = ct.root.children.len();
        ct.root.children.retain(|n| !matches!(n, Node::El(e) if e.local() == "Override" && e.get("PartName") == Some(pn.as_str())));
        if ct.root.children.len() != before {
            self.touch(CONTENT_TYPES);
        }
        Ok(())
    }

    /// Next free part name `{prefix}{i}{suffix}` (e.g. `xl/charts/chart`, `.xml`).
    pub(crate) fn next_part(&self, prefix: &str, suffix: &str) -> (u32, String) {
        let names = self.part_names();
        let i = (1..)
            .find(|i| {
                let n = format!("{prefix}{i}{suffix}");
                !names.contains(&n) && !(self.no_name_reuse && self.removed.contains(&n))
            })
            .unwrap_or(1);
        (i, format!("{prefix}{i}{suffix}"))
    }

    pub(crate) fn rels_of(&mut self, part: &str) -> EResult<Vec<Rel>> {
        let rp = rels_path(part);
        if !self.has_part(&rp) {
            return Ok(vec![]);
        }
        let d = self.doc(&rp)?;
        Ok(d.root
            .els()
            .map(|r| {
                let external = r.get("TargetMode") == Some("External");
                let t = r.get("Target").unwrap_or("");
                Rel {
                    id: r.get("Id").unwrap_or("").to_string(),
                    kind: r
                        .get("Type")
                        .unwrap_or("")
                        .rsplit('/')
                        .next()
                        .unwrap_or("")
                        .to_string(),
                    target: if external {
                        t.to_string()
                    } else {
                        resolve_target(part, t)
                    },
                    external,
                }
            })
            .collect())
    }

    /// Adds a relationship from `part`; `kind` is the last segment of the type URI.
    pub(crate) fn add_rel(&mut self, part: &str, kind: &str, target_rel: &str) -> EResult<String> {
        self.add_rel_typed(part, &format!("{RT_PREFIX}{kind}"), target_rel)
    }

    /// Adds a relationship with a full type URI.
    pub(crate) fn add_rel_typed(
        &mut self,
        part: &str,
        rel_type: &str,
        target_rel: &str,
    ) -> EResult<String> {
        let rp = rels_path(part);
        if !self.has_part(&rp) {
            self.put_new(&rp, El::new("Relationships").with_attr("xmlns", NS_PKG_REL));
        }
        let d = self.doc(&rp)?;
        let mut n = d.root.els().count() + 1;
        while d
            .root
            .els()
            .any(|r| r.get("Id") == Some(format!("rId{n}").as_str()))
        {
            n += 1;
        }
        let id = format!("rId{n}");
        d.root.children.push(Node::El(
            El::new("Relationship")
                .with_attr("Id", &id)
                .with_attr("Type", rel_type)
                .with_attr("Target", target_rel),
        ));
        self.touch(&rp);
        Ok(id)
    }

    /// Adds an external relationship (`TargetMode="External"`, e.g. a hyperlink URL).
    pub(crate) fn add_external_rel(
        &mut self,
        part: &str,
        kind: &str,
        url: &str,
    ) -> EResult<String> {
        let id = self.add_rel(part, kind, url)?;
        let d = self.doc(&rels_path(part))?;
        if let Some(r) = d.root.els_mut().find(|r| r.get("Id") == Some(id.as_str())) {
            r.set("TargetMode", "External");
        }
        Ok(id)
    }

    pub(crate) fn remove_rel(&mut self, part: &str, id: &str) -> EResult<()> {
        let rp = rels_path(part);
        if !self.has_part(&rp) {
            return Ok(());
        }
        let d = self.doc(&rp)?;
        d.root
            .children
            .retain(|n| !matches!(n, Node::El(e) if e.get("Id") == Some(id)));
        self.touch(&rp);
        Ok(())
    }

    pub(crate) fn add_content_type(&mut self, part: &str, ct: &str) -> EResult<()> {
        let d = self.doc(CONTENT_TYPES)?;
        d.root.children.push(Node::El(
            El::new("Override")
                .with_attr("PartName", &format!("/{part}"))
                .with_attr("ContentType", ct),
        ));
        self.touch(CONTENT_TYPES);
        Ok(())
    }

    /// Declares a `Default` content type for an extension unless one exists.
    pub(crate) fn ensure_default_content_type(&mut self, ext: &str, ct: &str) -> EResult<()> {
        let low = ext.to_ascii_lowercase();
        let d = self.doc(CONTENT_TYPES)?;
        if d.root.els().any(|e| {
            e.local() == "Default"
                && e.get("Extension").map(|x| x.to_ascii_lowercase()) == Some(low.clone())
        }) {
            return Ok(());
        }
        let el = El::new("Default")
            .with_attr("Extension", &low)
            .with_attr("ContentType", ct);
        insert_ordered(&mut d.root, el, &["Override"]);
        self.touch(CONTENT_TYPES);
        Ok(())
    }

    pub(crate) fn content_type_of(&mut self, part: &str) -> EResult<Option<String>> {
        let pn = format!("/{part}");
        let ext = part.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        let d = self.doc(CONTENT_TYPES)?;
        let over = d
            .root
            .els()
            .find(|e| e.local() == "Override" && e.get("PartName") == Some(pn.as_str()))
            .and_then(|e| e.get("ContentType"));
        if let Some(c) = over {
            return Ok(Some(c.to_string()));
        }
        Ok(d.root
            .els()
            .find(|e| {
                e.local() == "Default"
                    && e.get("Extension").map(|x| x.to_ascii_lowercase()) == Some(ext.clone())
            })
            .and_then(|e| e.get("ContentType"))
            .map(String::from))
    }

    /// Prefix bound to the relationships namespace on a part's root (declared if missing).
    pub(crate) fn r_prefix(&mut self, part: &str) -> EResult<String> {
        let d = self.doc(part)?;
        if let Some((k, _)) = d
            .root
            .attrs
            .iter()
            .find(|(k, v)| k.starts_with("xmlns:") && v == NS_REL)
        {
            return Ok(k[6..].to_string());
        }
        d.root.set("xmlns:r", NS_REL);
        self.touch(part);
        Ok("r".into())
    }

    /// Every part reachable from the package relationships (`_rels/.rels`) through
    /// internal relationships.
    pub(crate) fn reachable(&mut self) -> EResult<BTreeSet<String>> {
        let mut seen = BTreeSet::new();
        let mut queue: VecDeque<String> = VecDeque::new();
        for r in self.rels_of("")? {
            if !r.external {
                queue.push_back(r.target.trim_start_matches('/').to_string());
            }
        }
        while let Some(p) = queue.pop_front() {
            if !self.has_part(&p) || !seen.insert(p.clone()) {
                continue;
            }
            for r in self.rels_of(&p)? {
                if !r.external {
                    let t = r.target.split('#').next().unwrap_or("").to_string();
                    if !t.is_empty() {
                        queue.push_back(t);
                    }
                }
            }
        }
        Ok(seen)
    }

    /// Serialise dirty parts and build the package.
    pub(crate) fn finish(mut self) -> EResult<Vec<u8>> {
        for part in std::mem::take(&mut self.dirty) {
            let Some(d) = self.docs.get(&part) else {
                continue;
            };
            let bytes = xml::to_bytes(d);
            self.pkg.write_if_changed(&part, bytes)?;
        }
        self.pkg.save()
    }
}

#[cfg(test)]
mod tests {
    use super::relative_target;

    #[test]
    fn relative_targets() {
        assert_eq!(
            relative_target("ppt/slides/slide1.xml", "ppt/charts/chart3.xml"),
            "../charts/chart3.xml"
        );
        assert_eq!(
            relative_target("ppt/presentation.xml", "ppt/slides/slide2.xml"),
            "slides/slide2.xml"
        );
        assert_eq!(
            relative_target("ppt/charts/chart1.xml", "ppt/embeddings/a.xlsx"),
            "../embeddings/a.xlsx"
        );
    }
}
