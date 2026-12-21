//! The byte proof of sheets left out of the round trip (see the scope rules in the parent
//! module): `content.xml` of the output is the original's with only the tables in scope
//! replaced and automatic styles and font faces added at the end of their sections, and
//! `settings.xml` gives the sheets left out the same view.

use std::collections::BTreeSet;
use std::ops::Range;

use quick_xml::events::Event;
use quick_xml::Reader;

use super::{content, Entries};
use crate::ods::{dom, settings, xtree};

/// A top-level piece of `content.xml` the proof locates.
#[derive(Debug)]
enum Seg {
    /// `office:font-face-decls` or `office:automatic-styles`: the bytes between its tags.
    Section(String, Range<usize>),
    /// A `table:table` of `office:spreadsheet`, start tag to end tag.
    Table(String, Range<usize>),
}

impl Seg {
    fn range(&self) -> &Range<usize> {
        match self {
            Seg::Section(_, r) | Seg::Table(_, r) => r,
        }
    }
}

/// The sections and tables of `xml`, in document order; `None` when it does not parse.
fn segments(xml: &[u8]) -> Option<Vec<Seg>> {
    let mut r = Reader::from_reader(xml);
    let mut path: Vec<Vec<u8>> = Vec::new();
    let mut out = Vec::new();
    loop {
        let before = r.buffer_position() as usize;
        match r.read_event().ok()? {
            Event::Start(e) => {
                let name = e.name().as_ref().as_bytes().to_vec();
                let section = path.len() == 1
                    && matches!(
                        name.as_slice(),
                        b"office:font-face-decls" | b"office:automatic-styles"
                    );
                let table = name == b"table:table"
                    && path.len() == 3
                    && path[1] == b"office:body"
                    && path[2] == b"office:spreadsheet";
                if section {
                    let span = r.read_to_end(e.name()).ok()?;
                    out.push(Seg::Section(
                        String::from_utf8_lossy(&name).into_owned(),
                        span.start as usize..span.end as usize,
                    ));
                } else if table {
                    let n = table_name(&e)?;
                    r.read_to_end(e.name()).ok()?;
                    out.push(Seg::Table(n, before..r.buffer_position() as usize));
                } else {
                    path.push(name);
                }
            }
            Event::Empty(e) => {
                let table = e.name().as_ref().as_bytes() == b"table:table"
                    && path.len() == 3
                    && path[1] == b"office:body"
                    && path[2] == b"office:spreadsheet";
                if table {
                    out.push(Seg::Table(
                        table_name(&e)?,
                        before..r.buffer_position() as usize,
                    ));
                }
            }
            Event::End(_) => {
                path.pop();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Some(out)
}

fn table_name(e: &quick_xml::events::BytesStart<'_>) -> Option<String> {
    let a = e.try_get_attribute("table:name").ok()??;
    Some(xtree::unesc(&a.value))
}

fn names_in(xml: &[u8]) -> BTreeSet<String> {
    String::from_utf8_lossy(xml)
        .split("style:name=\"")
        .skip(1)
        .filter_map(|s| s.split('"').next())
        .map(str::to_string)
        .collect()
}

/// The views `settings.xml` gives; `None` when it does not parse.
fn views(e: &Entries) -> Option<settings::Settings> {
    match e.iter().find(|(n, _)| n == "settings.xml") {
        Some((_, b)) => dom::parse(b).ok().map(|root| settings::read(&root)),
        None => Some(settings::Settings::default()),
    }
}

/// The `candidates` whose tables the bytes prove unchanged; empty when anything outside the
/// tables differs in a way the proof does not allow.
pub(super) fn proven(a: &Entries, b: &Entries, candidates: &BTreeSet<String>) -> BTreeSet<String> {
    let none = BTreeSet::new();
    let (Some(x), Some(y)) = (content(a), content(b)) else {
        return none;
    };
    fn settings_of(e: &Entries) -> Option<&Vec<u8>> {
        e.iter().find(|(n, _)| n == "settings.xml").map(|v| &v.1)
    }
    if settings_of(a) != settings_of(b) {
        let (Some(va), Some(vb)) = (views(a), views(b)) else {
            return none;
        };
        if va.show_grid != vb.show_grid
            || candidates
                .iter()
                .any(|n| va.sheets.get(n) != vb.sheets.get(n))
        {
            return none;
        }
    }
    let (Some(sa), Some(sb)) = (segments(x), segments(y)) else {
        return none;
    };
    if sa.len() != sb.len() {
        return none;
    }
    let mut proven = BTreeSet::new();
    let (mut ea, mut eb) = (0usize, 0usize);
    for (p, q) in sa.iter().zip(&sb) {
        let (ra, rb) = (p.range(), q.range());
        // The bytes between the previous piece and this one.
        if x.get(ea..ra.start) != y.get(eb..rb.start) {
            return none;
        }
        match (p, q) {
            (Seg::Section(n, _), Seg::Section(m, _)) if n == m => {
                let (old, new) = (&x[ra.clone()], &y[rb.clone()]);
                if !new.starts_with(old) {
                    return none;
                }
                let known = names_in(old);
                if names_in(&new[old.len()..])
                    .iter()
                    .any(|n| known.contains(n))
                {
                    return none;
                }
            }
            (Seg::Table(n, _), Seg::Table(m, _)) if n == m => {
                if candidates.contains(n) && x[ra.clone()] == y[rb.clone()] {
                    proven.insert(n.clone());
                }
            }
            _ => return none,
        }
        (ea, eb) = (ra.end, rb.end);
    }
    if x.get(ea..) != y.get(eb..) {
        return none;
    }
    proven
}
