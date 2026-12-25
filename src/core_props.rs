//! The author core properties of an OPC package (`docProps/core.xml`): who last saved the file
//! (`cp:lastModifiedBy`) and, when the file names none, who made it (`dc:creator`); and the title,
//! author and program (`docProps/app.xml`) a new file starts with. The names are the caller's; the
//! crate never reads one from the system.

use crate::verifier::xml::{El, Node};

use crate::opc::{EResult, Parts};
use crate::zip_limits::Limits;

const CORE: (&str, &str) = ("core-properties", "docProps/core.xml");
const APP: (&str, &str) = ("extended-properties", "docProps/app.xml");
const NS_DC: &str = "http://purl.org/dc/elements/1.1/";
const NS_CP: &str = "http://schemas.openxmlformats.org/package/2006/metadata/core-properties";
const NS_APP: &str = "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties";

/// `package` saved by `name`: `cp:lastModifiedBy` set to it, and `dc:creator` when missing or
/// empty. `None` when nothing changes: an empty name, bytes that are not a zip package, a
/// package without core properties, or properties that already say so.
///
/// Only the core properties part is inflated; every other entry is copied raw (its compressed
/// bytes as they are), so a part past the per-part size limit does not stop the update. The
/// entry count, the package total and the compression ratio of every entry are still checked.
pub fn stamp_author(package: &[u8], name: &str) -> EResult<Option<Vec<u8>>> {
    stamp_author_with(package, name, &Limits::default())
}

/// [`stamp_author`] within `limits`.
pub(crate) fn stamp_author_with(
    package: &[u8],
    name: &str,
    limits: &Limits,
) -> EResult<Option<Vec<u8>>> {
    let name = name.trim();
    if name.is_empty() || !package.starts_with(b"PK") {
        return Ok(None);
    }
    let mut parts = Parts::open_with_limits(package.to_vec(), limits)?;
    let Some(part) = props_part(&mut parts, CORE)? else {
        return Ok(None);
    };
    let doc = parts.doc(&part)?;
    let root = &mut doc.root;
    let mut changed = set_text(root, "lastModifiedBy", NS_CP, "cp", name, true);
    changed |= set_text(root, "creator", NS_DC, "dc", name, false);
    if !changed {
        return Ok(None);
    }
    parts.touch(&part);
    parts.finish().map(Some)
}

/// `package` with this title (`dc:title`), author (`dc:creator`) and program (`Application` of
/// `docProps/app.xml`) in place of its own; an empty one leaves the property empty. For a new file
/// made from a template, which has the template's. A part the package does not have is not added.
pub fn set_new_file_properties(
    package: &[u8],
    title: &str,
    author: &str,
    program: &str,
) -> EResult<Vec<u8>> {
    let mut parts = Parts::open_with_limits(package.to_vec(), &Limits::default())?;
    let mut changed = false;
    if let Some(part) = props_part(&mut parts, CORE)? {
        let root = &mut parts.doc(&part)?.root;
        let mut core = set_text(root, "title", NS_DC, "dc", title.trim(), true);
        core |= set_text(root, "creator", NS_DC, "dc", author.trim(), true);
        if core {
            parts.touch(&part);
            changed = true;
        }
    }
    if let Some(part) = props_part(&mut parts, APP)? {
        let root = &mut parts.doc(&part)?.root;
        if set_text(root, "Application", NS_APP, "ep", program.trim(), true) {
            parts.touch(&part);
            changed = true;
        }
    }
    if !changed {
        return Ok(package.to_vec());
    }
    parts.finish()
}

/// The part the package relationships name for this kind, else the usual one.
fn props_part(parts: &mut Parts, (kind, usual): (&str, &str)) -> EResult<Option<String>> {
    let named = parts
        .rels_of("")?
        .into_iter()
        .find(|r| r.kind == kind)
        .map(|r| r.target);
    let part = named.unwrap_or_else(|| usual.into());
    Ok(parts.has_part(&part).then_some(part))
}

/// Sets the text of child `local` of `root` to `name`; `overwrite` false keeps a non-empty one.
/// Returns whether the element changed.
fn set_text(
    root: &mut El,
    local: &str,
    ns: &str,
    fallback: &str,
    name: &str,
    overwrite: bool,
) -> bool {
    if let Some(e) = root.child_mut(local) {
        let current = e.text();
        if current == name || (!overwrite && !current.trim().is_empty()) {
            return false;
        }
        e.set_text(name);
        return true;
    }
    if name.is_empty() {
        return false;
    }
    let prefix = prefix_of(root, ns).unwrap_or_else(|| {
        root.set(&format!("xmlns:{fallback}"), ns);
        fallback.to_string()
    });
    let qname = if prefix.is_empty() {
        local.to_string()
    } else {
        format!("{prefix}:{local}")
    };
    root.children
        .push(Node::El(El::new(&qname).with_text(name)));
    true
}

/// The prefix `root` binds to namespace `ns` (empty for the default namespace).
fn prefix_of(root: &El, ns: &str) -> Option<String> {
    root.attrs
        .iter()
        .filter(|(_, v)| v == ns)
        .find_map(|(k, _)| match k.as_str() {
            "xmlns" => Some(String::new()),
            k => k.strip_prefix("xmlns:").map(str::to_string),
        })
}

#[cfg(test)]
#[path = "core_props_tests.rs"]
mod tests;
