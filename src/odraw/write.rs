//! Re-encoding a record tree with a few records changed ([MS-ODRAW] 2.2.1; the `.ppt`
//! record header of [MS-PPT] 2.3.1 is the same).
//!
//! A writer never rebuilds a drawing from a model. It takes the parsed tree, whose records
//! keep their raw bytes, and a set of patches keyed by record offset: [`rewrite`] copies every
//! record outside the patches byte for byte, emits each patch in place of its record, and
//! re-encodes only the containers on the path to a patch, because their length changed.

use std::collections::BTreeMap;

use super::records::Record;

/// What to put in place of the record at an offset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Patch {
    /// These bytes (zero or more whole records) replace the record.
    Replace(Vec<u8>),
    /// These records are added at the end of the container.
    Append(Vec<u8>),
}

/// Patches by [`Record::offset`].
pub type Patches = BTreeMap<usize, Patch>;

/// A record header followed by `body`.
pub fn record(ver: u8, instance: u16, rec_type: u16, body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(body.len() + 8);
    v.extend(((instance << 4) | ver as u16).to_le_bytes());
    v.extend(rec_type.to_le_bytes());
    v.extend((body.len() as u32).to_le_bytes());
    v.extend(body);
    v
}

/// `rec` with `patches` applied: untouched records are copied, containers holding a patch
/// get a new length. A patch inside an atom is ignored (atoms are replaced whole).
pub fn rewrite(rec: &Record<'_>, patches: &Patches) -> Vec<u8> {
    let mut out = Vec::with_capacity(rec.raw.len());
    write_into(rec, patches, &mut out);
    out
}

fn touches(rec: &Record<'_>, patches: &Patches) -> bool {
    patches
        .range(rec.offset..rec.offset + rec.raw.len())
        .next()
        .is_some()
}

fn write_into(rec: &Record<'_>, patches: &Patches, out: &mut Vec<u8>) {
    if let Some(Patch::Replace(b)) = patches.get(&rec.offset) {
        out.extend_from_slice(b);
        return;
    }
    if !rec.is_container() || !touches(rec, patches) {
        out.extend_from_slice(rec.raw);
        return;
    }
    let mut body = Vec::with_capacity(rec.raw.len());
    for c in &rec.children {
        write_into(c, patches, &mut body);
    }
    // Bytes after the last child that are too short to be a record are kept as they were.
    let used: usize = rec.children.iter().map(|c| c.raw.len()).sum();
    body.extend_from_slice(rec.body().get(used..).unwrap_or(&[]));
    if let Some(Patch::Append(b)) = patches.get(&rec.offset) {
        body.extend_from_slice(b);
    }
    out.extend(record(rec.ver, rec.instance, rec.rec_type, &body));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::odraw::records::parse_one;
    use crate::odraw::Limits;

    #[test]
    fn only_the_path_to_a_patch_is_re_encoded() {
        let a = record(0, 0, 0xF010, &[1, 2, 3, 4]);
        let b = record(0, 0, 0xF00A, &[9; 8]);
        let inner = record(0xF, 0, 0xF004, &[a.clone(), b.clone()].concat());
        let other = record(0xF, 0, 0xF004, &b);
        let top = record(0xF, 0, 0xF003, &[inner, other.clone()].concat());
        let tree = parse_one(&top, 100, &Limits::default()).unwrap();
        assert_eq!(rewrite(&tree, &Patches::new()), top);
        let mut p = Patches::new();
        let at = tree.children[0].children[0].offset;
        p.insert(at, Patch::Replace(record(0, 0, 0xF010, &[7; 8])));
        let out = rewrite(&tree, &p);
        let again = parse_one(&out, 0, &Limits::default()).unwrap();
        assert_eq!(again.children[0].children[0].body(), &[7; 8]);
        assert_eq!(again.children[0].children[1].raw, &b[..]);
        assert_eq!(again.children[1].raw, &other[..]);
        let mut p = Patches::new();
        p.insert(tree.children[1].offset, Patch::Append(a.clone()));
        let again = rewrite(&tree, &p);
        let again = parse_one(&again, 0, &Limits::default()).unwrap();
        assert_eq!(again.children[1].children.len(), 2);
    }
}
