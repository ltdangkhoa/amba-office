//! Worksheet parts the xlsx edit gate leaves out whole, so it can check an edit of a workbook
//! whose untouched sheet is too large to inflate.
//!
//! A part is *held out* when its declared size is over the per-part cap (reading it whole
//! would be refused) and its entry is raw-identical in both packages: same compression
//! method, CRC-32, sizes and compressed bytes. The edit copied it raw, so it inflates to the
//! same bytes on both sides and is never inflated here. The gate then runs on slim copies of
//! both packages in which each held-out part is the same empty worksheet; every other entry
//! is copied raw.
//!
//! That is as strict as reading the part only when nothing the gate compares could depend on
//! it differently in the two packages; [`problems`] lists the conditions and refuses the edit
//! (`package_too_large`) otherwise. The declared sizes and ratios of every entry are still
//! checked first, so a zip bomb is refused as before; a raw copy never decompresses, so a
//! bomb inside an untouched part is no risk to the gate either.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read, Write};

use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::verifier::model_xlsx;
use crate::verifier::package::{rels_path, resolve_target};
use crate::verifier::xml;
use crate::xlsx::scope::{EditScope, Step};
use crate::zip_limits::{self, LimitError, Limits};

type Parts = BTreeMap<String, Vec<u8>>;

const STYLES: &str = "xl/styles.xml";
const SST: &str = "xl/sharedStrings.xml";

/// What a held-out part holds in the slim copies: a worksheet with no content.
const EMPTY_SHEET: &[u8] = b"<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"/>";

fn corrupt(e: impl std::fmt::Display) -> LimitError {
    LimitError::Corrupt(e.to_string())
}

/// Worksheet parts of `orig` over the per-part cap of `limits` whose entries are
/// raw-identical in `out`. Both packages pass the declared checks (entry count, package
/// total, ratio) first.
pub(crate) fn held_out(
    orig: &[u8],
    out: &[u8],
    limits: &Limits,
) -> Result<BTreeSet<String>, LimitError> {
    let mut a = ZipArchive::new(Cursor::new(orig)).map_err(corrupt)?;
    let mut b = ZipArchive::new(Cursor::new(out)).map_err(corrupt)?;
    zip_limits::check_declared(&mut a, limits)?;
    zip_limits::check_declared(&mut b, limits)?;
    let mut held = BTreeSet::new();
    for i in 0..a.len() {
        let fa = a.by_index_raw(i).map_err(corrupt)?;
        let name = fa.name().map_err(corrupt)?.to_string();
        if fa.compression() == CompressionMethod::Stored
            || !zip_limits::is_worksheet(&name)
            || !limits.over_part_cap(&name, fa.size())
        {
            continue;
        }
        let Some(j) = b.index_for_name(&name) else {
            continue;
        };
        let fb = b.by_index_raw(j).map_err(corrupt)?;
        if same_raw(fa, fb).map_err(corrupt)? {
            held.insert(name);
        }
    }
    Ok(held)
}

/// Whether two raw (still compressed) entries are identical.
fn same_raw(mut a: impl ZipEntry, mut b: impl ZipEntry) -> std::io::Result<bool> {
    if a.meta() != b.meta() {
        return Ok(false);
    }
    let (mut x, mut y) = (vec![0u8; 64 << 10], vec![0u8; 64 << 10]);
    loop {
        let n = fill(&mut a, &mut x)?;
        let m = fill(&mut b, &mut y)?;
        if n != m || x[..n] != y[..m] {
            return Ok(false);
        }
        if n == 0 {
            return Ok(true);
        }
    }
}

/// A raw zip entry: its bytes and the header fields that must match.
trait ZipEntry: Read {
    fn meta(&self) -> (CompressionMethod, u32, u64, u64);
}

impl<R: Read> ZipEntry for zip::read::ZipFile<'_, R> {
    fn meta(&self) -> (CompressionMethod, u32, u64, u64) {
        (
            self.compression(),
            self.crc32(),
            self.size(),
            self.compressed_size(),
        )
    }
}

/// Reads until `buf` is full or the input ends; the number of bytes read.
fn fill(r: &mut impl Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

/// `bytes` with each part in `held` replaced by an empty worksheet and every other entry
/// copied raw, in the same order.
pub(crate) fn slim(bytes: &[u8], held: &BTreeSet<String>) -> Result<Vec<u8>, LimitError> {
    let mut src = ZipArchive::new(Cursor::new(bytes)).map_err(corrupt)?;
    let mut w = ZipWriter::new(Cursor::new(Vec::with_capacity(bytes.len() / 2)));
    let opts = crate::zip_write::options(CompressionMethod::Deflated);
    for i in 0..src.len() {
        let f = src.by_index_raw(i).map_err(corrupt)?;
        let name = f.name().map_err(corrupt)?.to_string();
        if held.contains(&name) {
            drop(f);
            w.start_file(name.as_str(), opts).map_err(corrupt)?;
            w.write_all(EMPTY_SHEET).map_err(corrupt)?;
        } else {
            w.raw_copy_file(f).map_err(corrupt)?;
        }
    }
    Ok(w.finish().map_err(corrupt)?.into_inner())
}

/// Why the gate cannot vouch for the held-out parts of an edit; empty when it can. `orig`
/// and `out` are the slim packages' parts; `full_orig` the original package, scanned (never
/// held whole) when the shared strings changed.
///
/// A held-out part is vouched for when all of these hold:
/// - the batch made no structural step, since one may rewrite formulas on any sheet;
/// - the styles are byte-identical;
/// - the same sheet names point to the part in both packages, and the batch declared no
///   cell, rewritten formula, new sheet or object family on them;
/// - every part reachable from it through relationships is byte-identical;
/// - the shared strings are byte-identical, or the output only appended strings and no cell
///   of the part points past the original's list (a streaming scan of the part).
///
/// What the model reads from the part then comes out the same on both sides.
pub(crate) fn problems(
    orig: &Parts,
    out: &Parts,
    full_orig: &[u8],
    scope: &EditScope,
    held: &BTreeSet<String>,
) -> Vec<String> {
    let mut problems = Vec::new();
    if held.is_empty() {
        return problems;
    }
    let structural = scope.steps.iter().any(|s| matches!(s, Step::Edit(_)));
    let styles = orig.get(STYLES) == out.get(STYLES);
    let strings = strings_kept(orig, out);
    let so = model_xlsx::sheet_parts(orig).unwrap_or_default();
    let sa = model_xlsx::sheet_parts(out).unwrap_or_default();
    let names = |list: &[(String, String)], part: &str| -> Vec<String> {
        list.iter()
            .filter(|(_, p)| p == part)
            .map(|(n, _)| n.clone())
            .collect()
    };
    let declared = |n: &String| {
        scope.cells.contains_key(n)
            || scope.rewritten.contains_key(n)
            || scope.new_sheets.contains(n)
            || scope.objects.iter().any(|(s, _)| s == n)
    };
    for part in held {
        let here = names(&so, part);
        let why = if structural {
            Some("the change has a structural step".to_string())
        } else if !styles {
            Some("the styles changed".to_string())
        } else if here.is_empty() || here != names(&sa, part) {
            Some("its sheet changed in the sheet list".to_string())
        } else if here.iter().any(declared) {
            Some("the change is declared on its sheet".to_string())
        } else if let Some(p) = first_changed_related(orig, out, part) {
            Some(format!("the related part {p} changed"))
        } else {
            match strings {
                Strings::Same => None,
                Strings::Changed => Some("the shared strings changed".to_string()),
                Strings::Appended(n) => match max_shared_index(full_orig, part) {
                    Ok(Some(i)) if i >= n => {
                        Some("it points past the original shared strings".to_string())
                    }
                    Ok(_) => None,
                    Err(e) => Some(format!("it could not be scanned ({e})")),
                },
            }
        };
        if let Some(why) = why {
            problems.push(format!(
                "{}: {part} is past the per-part limit and {why}, so the change cannot be verified",
                LimitError::TOO_LARGE
            ));
        }
    }
    problems
}

/// The first part reachable from `part` through relationships (the relationship parts
/// included) whose bytes differ between `orig` and `out`.
fn first_changed_related(orig: &Parts, out: &Parts, part: &str) -> Option<String> {
    let mut seen = BTreeSet::from([part.to_string()]);
    let mut queue = vec![part.to_string()];
    while let Some(p) = queue.pop() {
        let rp = rels_path(&p);
        if orig.get(&rp) != out.get(&rp) {
            return Some(rp);
        }
        let Some(doc) = orig.get(&rp).and_then(|b| xml::parse(b).ok()) else {
            continue;
        };
        for r in doc.root.els().filter(|e| e.local() == "Relationship") {
            if r.get("TargetMode") == Some("External") {
                continue;
            }
            let target = r.get("Target").unwrap_or("");
            let t = resolve_target(&p, target.split('#').next().unwrap_or(""));
            if t.is_empty() || !seen.insert(t.clone()) {
                continue;
            }
            if orig.get(&t) != out.get(&t) {
                return Some(t);
            }
            queue.push(t);
        }
    }
    None
}

/// How the shared strings of the output relate to the original's.
#[derive(Clone, Copy)]
enum Strings {
    Same,
    /// The original's strings, as the model reads them, are the first `n` of the output's
    /// (the edit appended some).
    Appended(u64),
    Changed,
}

fn strings_kept(orig: &Parts, out: &Parts) -> Strings {
    let (a, b) = (orig.get(SST), out.get(SST));
    if a == b {
        return Strings::Same;
    }
    match (string_texts(a), string_texts(b)) {
        (Some(x), Some(y)) if y.starts_with(&x) => Strings::Appended(x.len() as u64),
        _ => Strings::Changed,
    }
}

/// Each shared string as the model reads it: its `t` texts, phonetic runs left out.
fn string_texts(bytes: Option<&Vec<u8>>) -> Option<Vec<String>> {
    let Some(b) = bytes else {
        return Some(Vec::new());
    };
    let d = xml::parse(b).ok()?;
    let text = |si: &xml::El| {
        let mut s = String::new();
        for c in si.els() {
            match c.local() {
                "t" => s.push_str(&c.text()),
                "r" => s.push_str(&c.child("t").map(|t| t.text()).unwrap_or_default()),
                _ => {}
            }
        }
        s
    };
    Some(d.root.els().map(text).collect())
}

/// The largest shared string index a cell of `part` holds, read as a stream (the part is
/// never held); `None` when no cell is a shared string.
fn max_shared_index(bytes: &[u8], part: &str) -> Result<Option<u64>, String> {
    use quick_xml::events::Event;

    let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let i = zip.index_for_name(part).ok_or("the part is missing")?;
    // The declared size passed the ratio and package checks; the zip reader stops an entry
    // that inflates past it.
    let f = zip.by_index(i).map_err(|e| e.to_string())?;
    let mut r = quick_xml::Reader::from_reader(std::io::BufReader::with_capacity(64 << 10, f));
    let mut buf = Vec::new();
    let (mut shared, mut in_v, mut max) = (false, false, None);
    loop {
        match r.read_event_into(&mut buf).map_err(|e| e.to_string())? {
            Event::Start(e) => match e.local_name().as_ref() {
                "c" => {
                    shared = e
                        .attributes()
                        .with_checks(false)
                        .flatten()
                        .any(|a| a.key.as_ref() == "t" && &*a.value == "s")
                }
                "v" => in_v = shared,
                _ => {}
            },
            Event::Text(t) if in_v => {
                let n = t
                    .trim()
                    .parse::<u64>()
                    .map_err(|_| "a shared string index is not a number")?;
                max = max.max(Some(n));
            }
            Event::End(e) => match e.local_name().as_ref() {
                "v" => in_v = false,
                "c" => shared = false,
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
        buf.clear();
    }
    Ok(max)
}

#[cfg(test)]
#[path = "gate_held_tests.rs"]
mod tests;
