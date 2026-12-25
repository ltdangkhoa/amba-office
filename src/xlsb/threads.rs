//! Threaded comments of `.xlsb` worksheets: a note with replies and a resolved state.
//!
//! [MS-XLSB] 2.1.7 lists no binary part for them; Excel keeps them in a binary package as the
//! same XML parts as in xlsx ([MS-XLSX] 2.1.17 Threaded Comments, 2.1.18 Persons):
//! `threadedComment{n}.xml` related from the worksheet, `person.xml` related from the
//! workbook, each with its content type override. The cell keeps a legacy note (the binary
//! comments part) that stands for the thread, authored `tc={id}`.
//!
//! The converter carries both parts into the xlsx twin as they are, so the twin's thread ops
//! (reply, edit, resolve, delete) work on them. A save writes a thread part back only when
//! the twin's differs from the original twin's: an existing part is replaced, a new one is
//! added with its relationship and content type, and a sheet whose last thread went loses
//! the part, its relationship and its override. The persons part is replaced or added the
//! same way. Every other part keeps its bytes.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::gate_bin::BinReport;
use crate::verifier::package::rels_path;
use crate::verifier::xml::{self, El, Node};
use crate::xls::SaveError;
use crate::xlsx::threads::{CommentThread, CT_PERSON, CT_THREADED, RT_PERSON, RT_THREADED};

use super::convert::{Package, MAX_PART_BYTES};
use super::XlsbError;

const RELS_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

fn fail(reason: impl Into<String>) -> SaveError {
    SaveError {
        code: "xlsb_edit_unsupported",
        reason: reason.into(),
    }
}

/// The threaded comments of a package: (sheet name, part bytes), and the persons part.
#[derive(Default)]
pub(super) struct Found {
    pub sheets: Vec<(String, Vec<u8>)>,
    pub persons: Option<Vec<u8>>,
}

/// Whether a relationship type (or an entry name) is a thread or persons one.
pub(super) fn is_thread_kind(kind: &str) -> bool {
    kind.ends_with("/threadedComment") || kind.ends_with("/person")
}

/// Whether an entry is a threaded comments or persons part.
pub(super) fn is_thread_entry(name: &str) -> bool {
    name.contains("threadedComments/") || name.contains("persons/")
}

/// The thread part named by a sheet's relationships (id, type, resolved target).
pub(super) fn thread_of(rels: &[(String, String, String)]) -> Option<String> {
    rels.iter()
        .find(|r| r.1.ends_with("/threadedComment"))
        .map(|r| r.2.clone())
}

/// The workbook part and its persons part, if any.
pub(super) fn book_persons(pkg: &mut Package) -> Result<(String, Option<String>), XlsbError> {
    let book = pkg
        .rels("")?
        .into_iter()
        .find(|r| r.1.ends_with("/officeDocument"))
        .map_or_else(|| "xl/workbook.bin".to_string(), |r| r.2);
    let persons = pkg
        .rels(&book)?
        .into_iter()
        .find(|r| r.1.ends_with("/person"))
        .map(|r| r.2);
    Ok((book, persons))
}

/// The thread part of worksheet `part` (sheet `name`), read into `found`.
pub(super) fn read_sheet(
    pkg: &mut Package,
    name: &str,
    part: &str,
    found: &mut Found,
) -> Result<(), XlsbError> {
    if let Some(tp) = thread_of(&pkg.rels(part)?) {
        if let Some(raw) = pkg.part(&tp, MAX_PART_BYTES)? {
            found.sheets.push((name.to_string(), raw));
        }
    }
    Ok(())
}

/// The persons part of the package, read into `found`.
pub(super) fn read_persons(pkg: &mut Package, found: &mut Found) -> Result<(), XlsbError> {
    if let (_, Some(pp)) = book_persons(pkg)? {
        found.persons = pkg.part(&pp, MAX_PART_BYTES)?;
    }
    Ok(())
}

/// Writes the threads of `found` into the twin `xlsx`. A part that does not parse is left
/// out; a save then refuses note edits on its sheet ([`unread`]).
pub(super) fn into_twin(xlsx: Vec<u8>, found: &Found) -> Result<Vec<u8>, XlsbError> {
    if found.sheets.is_empty() && found.persons.is_none() {
        return Ok(xlsx);
    }
    let bad = |e: String| XlsbError::Corrupt(format!("threads: {e}"));
    let mut wb = crate::xlsx::Workbook::open(xlsx).map_err(bad)?;
    if let Some(p) = &found.persons {
        let _ = wb.carry_persons(p);
    }
    for (name, raw) in &found.sheets {
        let part = wb.sheet_part(name).map_err(bad)?;
        let _ = wb.carry_thread_part(&part, raw);
    }
    wb.save().map_err(bad)
}

/// `raw` as our XML writer writes it, so two copies compare by content.
fn norm(raw: Option<Vec<u8>>) -> Option<Vec<u8>> {
    raw.map(|r| xml::parse(&r).map_or(r, |d| xml::to_bytes(&d)))
}

/// The thread part of sheet `name` in the edited twin when it differs from the original
/// twin's: `Some(None)` when the sheet's last thread went.
pub(super) fn changed(
    base: &mut crate::xlsx::Workbook,
    twin: &mut crate::xlsx::Workbook,
    name: &str,
) -> Result<Option<Option<Vec<u8>>>, SaveError> {
    let read = |wb: &mut crate::xlsx::Workbook| {
        let part = wb.sheet_part(name)?;
        wb.thread_raw(&part)
    };
    let a = norm(read(base).map_err(fail)?);
    let b = norm(read(twin).map_err(fail)?);
    Ok((a != b).then_some(b))
}

/// The edited twin's persons part when it differs from the original twin's.
pub(super) fn changed_persons(
    base: &mut crate::xlsx::Workbook,
    twin: &mut crate::xlsx::Workbook,
) -> Result<Option<Vec<u8>>, SaveError> {
    let a = norm(base.persons_raw().map_err(fail)?);
    let b = norm(twin.persons_raw().map_err(fail)?);
    Ok(if a != b { b } else { None })
}

/// Why the threads of sheet `name` (worksheet `part`) cannot be saved: the package has a
/// thread part the converter could not read.
pub(super) fn unread(
    pkg: &mut Package,
    part: &str,
    base: &mut crate::xlsx::Workbook,
    name: &str,
) -> Result<Option<String>, SaveError> {
    if thread_of(&pkg.rels(part)?).is_none() {
        return Ok(None);
    }
    let twin_part = base.sheet_part(name).map_err(fail)?;
    Ok(base.thread_part(&twin_part).map_err(fail)?.is_none().then(|| {
        format!("the threaded comments of `{name}` cannot be read; editing its notes is not saved to .xlsb")
    }))
}

/// What a thread save changed in the package.
#[derive(Default)]
pub(super) struct Changed {
    pub dirty: BTreeMap<String, Vec<u8>>,
    pub added: BTreeMap<String, Vec<u8>>,
    pub removed: BTreeSet<String>,
    /// The source's relationships, when they changed.
    pub rels: Option<Vec<u8>>,
    /// New parts that need a content type override.
    pub types: Vec<(String, &'static str, bool)>,
    /// Removed parts whose override goes.
    pub untyped: Vec<String>,
}

/// What the thread saves of one package left for its end: content types and removed parts.
#[derive(Default)]
pub(super) struct Pending {
    pub types: Vec<(String, &'static str, bool)>,
    pub removed: BTreeSet<String>,
    pub untyped: Vec<String>,
}

impl Pending {
    /// Takes `changed` in: its parts into `dirty` and `added` (its relationships part,
    /// `rels_part`, by whether the package `zipped` has it), the rest kept for the end.
    pub fn absorb(
        &mut self,
        changed: Changed,
        rels_part: &str,
        zipped: &[String],
        dirty: &mut BTreeMap<String, Vec<u8>>,
        added: &mut BTreeMap<String, Vec<u8>>,
    ) {
        dirty.extend(changed.dirty);
        added.extend(changed.added);
        if let Some(r) = changed.rels {
            match zipped.iter().any(|z| z == rels_part) {
                true => dirty.insert(rels_part.to_string(), r),
                false => added.insert(rels_part.to_string(), r),
            };
        }
        self.types.extend(changed.types);
        self.removed.extend(changed.removed);
        self.untyped.extend(changed.untyped);
    }
}

/// `rels_xml` (the relationships of `source`) with a relationship of `kind` to `target`.
fn with_rel(
    rels_xml: Option<&[u8]>,
    source: &str,
    kind: &str,
    target: &str,
) -> Result<Vec<u8>, SaveError> {
    let mut doc = match rels_xml {
        Some(raw) => xml::parse(raw).map_err(|e| fail(format!("relationships: {e}")))?,
        None => xml::Doc {
            decl: Some(r#"xml version="1.0" encoding="UTF-8" standalone="yes""#.into()),
            root: El::new("Relationships").with_attr("xmlns", RELS_NS),
        },
    };
    let used: HashSet<String> = doc
        .root
        .els()
        .filter_map(|e| e.get("Id").map(String::from))
        .collect();
    let id = (1..)
        .map(|n| format!("rId{n}"))
        .find(|id| !used.contains(id))
        .expect("a free id");
    doc.root.children.push(Node::El(
        El::new("Relationship")
            .with_attr("Id", &id)
            .with_attr("Type", kind)
            .with_attr("Target", &crate::opc::relative_target(source, target)),
    ));
    Ok(xml::to_bytes(&doc))
}

/// `rels_xml` without its threaded comments relationship.
fn without_thread_rel(rels_xml: &[u8]) -> Result<Vec<u8>, SaveError> {
    let mut doc = xml::parse(rels_xml).map_err(|e| fail(format!("relationships: {e}")))?;
    doc.root.children.retain(
        |n| !matches!(n, Node::El(e) if e.get("Type").is_some_and(|t| t.ends_with("/threadedComment"))),
    );
    Ok(xml::to_bytes(&doc))
}

/// Saves `want` as the thread part of worksheet `part` (`None`: the sheet has no thread
/// left). `rels_xml` is the sheet's relationships part as it stands; `taken` tells which
/// part names exist.
pub(super) fn save_sheet(
    pkg: &mut Package,
    part: &str,
    rels_xml: Option<&[u8]>,
    taken: &dyn Fn(&str) -> bool,
    want: Option<Vec<u8>>,
) -> Result<Changed, SaveError> {
    let mut out = Changed::default();
    match (thread_of(&pkg.rels(part)?), want) {
        (Some(tp), Some(w)) => {
            out.dirty.insert(tp, w);
        }
        (None, Some(w)) => {
            let name = super::notes_out::free(taken, &|n| {
                format!("xl/threadedComments/threadedComment{n}.xml")
            });
            out.rels = Some(with_rel(rels_xml, part, RT_THREADED, &name)?);
            out.added.insert(name.clone(), w);
            out.types.push((name, CT_THREADED, false));
        }
        (Some(tp), None) => {
            if let Some(r) = rels_xml {
                out.rels = Some(without_thread_rel(r)?);
            }
            out.removed.insert(tp.clone());
            out.untyped.push(tp);
        }
        (None, None) => {}
    }
    Ok(out)
}

/// Saves `want` as the workbook's persons part.
pub(super) fn save_persons(
    pkg: &mut Package,
    taken: &dyn Fn(&str) -> bool,
    want: Vec<u8>,
) -> Result<Changed, SaveError> {
    let mut out = Changed::default();
    let (book, persons) = book_persons(pkg)?;
    match persons {
        Some(pp) => {
            out.dirty.insert(pp, want);
        }
        None => {
            let name = super::notes_out::free(taken, &|n| match n {
                1 => "xl/persons/person.xml".into(),
                n => format!("xl/persons/person{n}.xml"),
            });
            let rels_xml = pkg.part(&rels_path(&book), MAX_PART_BYTES)?;
            out.rels = Some(with_rel(rels_xml.as_deref(), &book, RT_PERSON, &name)?);
            out.added.insert(name.clone(), want);
            out.types.push((name, CT_PERSON, false));
        }
    }
    Ok(out)
}

/// `types` without the overrides of `parts`.
pub(super) fn without_types(types: &str, parts: &[String]) -> String {
    let mut out = types.to_string();
    for p in parts {
        let key = format!("PartName=\"/{p}\"");
        while let Some(at) = out.find(&key) {
            let start = out[..at].rfind('<').unwrap_or(at);
            let end = out[at..].find("/>").map_or(out.len(), |e| at + e + 2);
            out.replace_range(start..end, "");
        }
    }
    out
}

/// The threads of each sheet of an xlsx package, by sheet name.
fn threads_by_sheet(xlsx: &[u8]) -> Option<BTreeMap<String, Vec<CommentThread>>> {
    let names = crate::xlsx::read::Workbook::from_bytes(xlsx.to_vec())
        .ok()?
        .sheet_names();
    let mut wb = crate::xlsx::Workbook::open(xlsx.to_vec()).ok()?;
    let mut out = BTreeMap::new();
    for name in names {
        let part = wb.sheet_part(&name).ok()?;
        out.insert(name, wb.read_threads(&part).ok()?);
    }
    Some(out)
}

/// The saved file, converted again, shows the twin's threads (cells, entries, resolved
/// state) on every sheet.
pub(super) fn threads_shown(out: &[u8], edited_xlsx: &[u8], r: &mut BinReport) {
    let back = super::convert(out)
        .ok()
        .and_then(|c| threads_by_sheet(&c.xlsx));
    match (back, threads_by_sheet(edited_xlsx)) {
        (Some(a), Some(b)) if a == b => {}
        (Some(a), Some(b)) => {
            let sheets: Vec<&String> = b.keys().filter(|k| a.get(*k) != b.get(*k)).collect();
            r.fail(format!(
                "threads: the saved threaded comments of {sheets:?} differ from the edit"
            ));
        }
        _ => r.fail("threads: cannot read the threaded comments"),
    }
}

/// Why a thread or persons part of the output is not one, if it is not.
pub(super) fn bad_part(after: &[u8]) -> Option<String> {
    match xml::parse(after) {
        Err(e) => Some(e),
        Ok(d) if matches!(d.root.local(), "ThreadedComments" | "personList") => None,
        Ok(d) => Some(format!("unexpected root <{}>", d.root.local())),
    }
}
