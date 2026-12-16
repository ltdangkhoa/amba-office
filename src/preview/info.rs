//! [`Info`]: a file's properties, page size and stored page count, read without layout.

use std::cell::Cell;
use std::io::{BufRead, BufReader, Cursor, Read};
use std::sync::Arc;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use super::render::{package_error, presentation};
use super::{guard, Error, Kind, Limit, Limits};
use crate::opc::Parts;
use crate::verifier::xml::El;

/// Longest text kept in a property, in characters (a title is shown, not stored).
const MAX_TEXT_CHARS: usize = 1_024;

/// Word's built-in page, US Letter in points: a section that names no size.
const LETTER: (f32, f32) = (612.0, 792.0);

/// Cheap facts about a file, from [`Document::info`](super::Document::info): its document
/// properties, its page size and, when the file knows it without layout, its page count.
///
/// Texts are trimmed, cut to 1,024 characters, and `None` when missing or empty. Dates are
/// the text the file stores (ISO 8601 such as `2024-03-01T09:30:00Z`), not parsed. A binary
/// file (`legacy`) has what its conversion carries over (often the title and author only).
#[non_exhaustive]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    /// `dc:title` of `docProps/core.xml`.
    pub title: Option<String>,
    /// `dc:subject`.
    pub subject: Option<String>,
    /// `dc:creator`: who made the file.
    pub author: Option<String>,
    /// `cp:lastModifiedBy`: who saved it last.
    pub last_modified_by: Option<String>,
    /// `dcterms:created`, as stored.
    pub created: Option<String>,
    /// `dcterms:modified`, as stored.
    pub modified: Option<String>,
    /// `Application` of `docProps/app.xml`: the program that saved the file.
    pub application: Option<String>,
    /// Width and height in points of the first page as the preview draws it: the first
    /// section's `w:pgSz` of a Word document (Letter when it names none), the slide size of
    /// a deck, the paper and orientation of a workbook's first visible worksheet (A4 when
    /// it names none, as printing does). `None` when the main part does not read, or a
    /// workbook has no visible worksheet.
    pub page_size_pt: Option<(f32, f32)>,
    /// The page count when it is known without layout: the slides of a deck (counted, exact),
    /// else the `Pages` field of `docProps/app.xml` as the saving program stored it, which
    /// may be stale or missing ([`Info::pages_stored`] tells which).
    /// [`Document::page_count`](super::Document::page_count) gives the exact count.
    pub pages: Option<usize>,
    /// Whether [`Info::pages`] is the stored `Pages` field (not counted by this crate).
    pub pages_stored: bool,
}

/// A part that is missing or does not read is `None`; a zip limit stays an error.
fn optional<T>(r: Result<T, Error>) -> Result<Option<T>, Error> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(Error::Corrupt(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Reads [`Info`] from an OOXML package (a binary file's converted twin included).
pub(super) fn read(package: &Arc<[u8]>, kind: Kind, limits: &Limits) -> Result<Info, Error> {
    let mut info = Info::default();
    let mut parts = Parts::open_shared(package.clone(), &limits.zip).map_err(package_error)?;
    let rels = optional(parts.rels_of("").map_err(package_error))?.unwrap_or_default();
    let target = |kind: &str, fallback: &str| {
        rels.iter()
            .find(|r| r.kind == kind && !r.external)
            .map(|r| r.target.trim_start_matches('/').to_string())
            .unwrap_or_else(|| fallback.to_string())
    };
    let main = target(
        "officeDocument",
        match kind {
            Kind::Word => "word/document.xml",
            Kind::Slides => "ppt/presentation.xml",
            Kind::Sheet => "xl/workbook.xml",
        },
    );

    if let Some(core) = optional(root_of(
        &mut parts,
        &target("core-properties", "docProps/core.xml"),
    ))?
    .flatten()
    {
        info.title = text_of(&core, "title");
        info.subject = text_of(&core, "subject");
        info.author = text_of(&core, "creator");
        info.last_modified_by = text_of(&core, "lastModifiedBy");
        info.created = text_of(&core, "created");
        info.modified = text_of(&core, "modified");
    }
    let app = optional(root_of(
        &mut parts,
        &target("extended-properties", "docProps/app.xml"),
    ))?
    .flatten();
    if let Some(app) = &app {
        info.application = text_of(app, "Application");
    }
    if guard::expired() {
        return Err(Error::Timeout);
    }

    match kind {
        Kind::Slides => {
            if let Some((count, size)) = optional(presentation(package, limits))? {
                info.pages = Some(count);
                info.page_size_pt = Some(size);
            }
        }
        Kind::Word | Kind::Sheet => {
            info.pages = app
                .as_ref()
                .and_then(|a| text_of(a, "Pages"))
                .and_then(|t| t.parse().ok());
            info.pages_stored = info.pages.is_some();
            info.page_size_pt = if kind == Kind::Word {
                optional(word_page(package, &main, limits))?.flatten()
            } else {
                optional(sheet_page(&mut parts, package, &main, limits))?.flatten()
            };
        }
    }
    Ok(info)
}

/// The parsed root of `part`; `None` when the package has no such part.
fn root_of(parts: &mut Parts, part: &str) -> Result<Option<El>, Error> {
    if !parts.has_part(part) {
        return Ok(None);
    }
    let raw = parts.read_raw(part).map_err(package_error)?;
    let doc = crate::verifier::xml::parse(&raw).map_err(Error::Corrupt)?;
    Ok(Some(doc.root))
}

/// The trimmed text of `root`'s child `local`, cut to [`MAX_TEXT_CHARS`]; `None` when empty.
fn text_of(root: &El, local: &str) -> Option<String> {
    let text = root.child(local)?.text();
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    Some(text.chars().take(MAX_TEXT_CHARS).collect())
}

/// A streaming reader over the inflated bytes of `part`, refused when the part is over
/// `cap` (the package check at open has already bounded the rest).
fn stream<'a, 'b>(
    zip: &'a mut zip::ZipArchive<Cursor<&'b [u8]>>,
    part: &str,
    cap: u64,
) -> Result<Reader<BufReader<impl Read + use<'a, 'b>>>, Error> {
    let file = zip
        .by_name(part)
        .map_err(|e| Error::Corrupt(format!("{part}: {e}")))?;
    if file.size() > cap {
        return Err(Error::TooLarge(Limit::Package));
    }
    let mut reader = Reader::from_reader(BufReader::new(file.take(cap)));
    let cfg = reader.config_mut();
    cfg.trim_text(false);
    cfg.check_end_names = false;
    Ok(reader)
}

/// Calls `visit` on every start tag of `reader` (with its depth, the root at 1) until it
/// returns `Some`, the part ends or breaks, or the deadline, cancel or depth cap trips.
fn scan<R: BufRead, T>(
    reader: &mut Reader<R>,
    limits: &Limits,
    mut visit: impl FnMut(&BytesStart<'_>, usize) -> Option<T>,
    mut close: impl FnMut(&str),
) -> Option<T> {
    let mut buf = Vec::new();
    let mut depth = 0usize;
    let mut events = 0usize;
    loop {
        events += 1;
        if guard::expired_every(events, 4096) {
            return None;
        }
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                depth += 1;
                if depth > limits.max_xml_depth {
                    guard::note_too_deep();
                    return None;
                }
                if let Some(v) = visit(&e, depth) {
                    return Some(v);
                }
            }
            Ok(Event::Empty(e)) => {
                if let Some(v) = visit(&e, depth + 1) {
                    return Some(v);
                }
            }
            Ok(Event::End(e)) => {
                close(e.local_name().as_ref());
                depth = depth.saturating_sub(1);
            }
            Ok(Event::Eof) | Err(_) => return None,
            Ok(_) => {}
        }
    }
}

/// The unescaped value of the attribute whose local name is `local` (any prefix).
fn attr(e: &BytesStart<'_>, local: &str) -> Option<String> {
    e.attributes()
        .with_checks(false)
        .flatten()
        .find(|a| a.key.local_name().as_ref() == local)
        .and_then(|a| {
            quick_xml::escape::unescape(&a.value)
                .ok()
                .map(|v| v.into_owned())
        })
}

/// The first section's page size of a Word document: the first `w:pgSz` of a `w:sectPr` in
/// document order (not one inside `w:sectPrChange`, the size before a tracked change),
/// streamed from the main part, with the layout's clamp. Letter when no section names one.
fn word_page(
    package: &Arc<[u8]>,
    main: &str,
    limits: &Limits,
) -> Result<Option<(f32, f32)>, Error> {
    let mut zip = zip::ZipArchive::new(Cursor::new(&package[..]))
        .map_err(|e| Error::Corrupt(e.to_string()))?;
    let mut reader = stream(&mut zip, main, limits.zip.max_part_bytes)?;
    // Depth of the open `sectPr` and `sectPrChange`, 0 when none is open.
    let (sect, change) = (Cell::new(0usize), Cell::new(0usize));
    let twips = |e: &BytesStart<'_>, k: &str, d: f32| {
        attr(e, k)
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .map_or(d, |v| (v / 20.0).clamp(36.0, 1584.0))
    };
    let found = scan(
        &mut reader,
        limits,
        |e, depth| {
            match e.local_name().as_ref() {
                "sectPr" if sect.get() == 0 => sect.set(depth),
                "sectPrChange" if change.get() == 0 => change.set(depth),
                "pgSz" if sect.get() > 0 && change.get() == 0 => {
                    return Some((twips(e, "w", LETTER.0), twips(e, "h", LETTER.1)));
                }
                _ => {}
            }
            None
        },
        |name| match name {
            "sectPr" if change.get() == 0 => sect.set(0),
            "sectPrChange" => change.set(0),
            _ => {}
        },
    );
    Ok(Some(found.unwrap_or(LETTER)))
}

/// The paper of a workbook's first visible worksheet (`pageSetup` `paperSize` and
/// `orientation`), streamed from the sheet part; `None` without a visible worksheet.
fn sheet_page(
    parts: &mut Parts,
    package: &Arc<[u8]>,
    main: &str,
    limits: &Limits,
) -> Result<Option<(f32, f32)>, Error> {
    let Some(book) = root_of(parts, main)? else {
        return Ok(None);
    };
    let rels = parts.rels_of(main).map_err(package_error)?;
    let sheet = book
        .child("sheets")
        .into_iter()
        .flat_map(|s| s.els().filter(|e| e.local() == "sheet"))
        .filter(|s| !matches!(s.get("state"), Some("hidden" | "veryHidden")))
        .find_map(|s| {
            let id = crate::opc::rid_attr(s)?;
            rels.iter()
                .find(|r| r.id == id && r.kind == "worksheet" && !r.external)
                .map(|r| r.target.trim_start_matches('/').to_string())
        });
    let Some(sheet) = sheet else {
        return Ok(None);
    };
    let mut zip = zip::ZipArchive::new(Cursor::new(&package[..]))
        .map_err(|e| Error::Corrupt(e.to_string()))?;
    let cap = limits
        .zip
        .max_worksheet_bytes
        .unwrap_or(limits.zip.max_part_bytes);
    let file = zip
        .by_name(&sheet)
        .map_err(|e| Error::Corrupt(format!("{sheet}: {e}")))?;
    if file.size() > cap {
        return Err(Error::TooLarge(Limit::Package));
    }
    // `pageSetup` follows the cells: a byte scan skips them at inflate speed.
    let setup = find_tag(file.take(cap), b"pageSetup").and_then(|tag| {
        let mut reader = Reader::from_reader(&tag[..]);
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) => {
                let paper = attr(&e, "paperSize").and_then(|v| v.trim().parse::<u32>().ok());
                let landscape = attr(&e, "orientation").as_deref() == Some("landscape");
                Some((paper, landscape))
            }
            _ => None,
        }
    });
    let (paper, landscape) = setup.unwrap_or((None, false));
    let (w, h) = crate::xlsx::print::paper_points(paper);
    let (w, h) = if landscape { (h, w) } else { (w, h) };
    Ok(Some((w as f32, h as f32)))
}

/// Longest start tag [`find_tag`] returns, in bytes.
const MAX_TAG: usize = 4096;

/// The first start tag named `local` (any prefix) in `read`, from its `<` to its `>`, found by
/// a byte scan rather than XML events. Text and attribute values cannot hold a raw `<`, so
/// `<local` or `<prefix:local` followed by a space, `/` or `>` is a tag (a comment or CDATA
/// section that spells one is not told apart). `None` when there is none, the tag is over
/// [`MAX_TAG`], the bytes do not read, or the deadline or cancel trips.
fn find_tag(mut read: impl Read, local: &[u8]) -> Option<Vec<u8>> {
    let mut window: Vec<u8> = Vec::new();
    let mut chunk = vec![0u8; 64 << 10];
    // Bytes of `window` already searched for a name start.
    let mut from = 0usize;
    let mut start: Option<usize> = None;
    let mut ended = false;
    loop {
        if start.is_none() {
            start = name_at(&window, from, local);
            if start.is_none() {
                // Keep a tail that may hold the head of a tag cut by the chunk end.
                let keep = local.len() + 64;
                if window.len() > keep {
                    window.drain(..window.len() - keep);
                }
                from = window.len().saturating_sub(keep);
            }
        }
        if let Some(s) = start {
            if let Some(end) = window[s..].iter().position(|&b| b == b'>') {
                return Some(window[s..s + end + 1].to_vec());
            }
            if window.len() - s > MAX_TAG {
                return None;
            }
        }
        if ended || guard::expired() {
            return None;
        }
        match read.read(&mut chunk) {
            Ok(0) => ended = true,
            Ok(n) => window.extend_from_slice(&chunk[..n]),
            Err(_) => return None,
        }
    }
}

/// The index of the `<` of the first `<local` or `<prefix:local` tag name in `window` whose
/// name starts at or after `from`.
fn name_at(window: &[u8], from: usize, local: &[u8]) -> Option<usize> {
    let mut i = from;
    while i + local.len() < window.len() {
        let at = window[i..].windows(local.len()).position(|w| w == local)? + i;
        let after = window.get(at + local.len()).copied();
        if !matches!(after, Some(b' ' | b'\t' | b'\r' | b'\n' | b'/' | b'>')) {
            i = at + 1;
            continue;
        }
        let before = &window[..at];
        match before.last() {
            Some(b'<') => return Some(at - 1),
            Some(b':') => {
                // A prefix of name characters back to its `<`.
                let prefix = before[..before.len() - 1]
                    .iter()
                    .rev()
                    .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
                    .count();
                let lt = before.len() - 1 - prefix;
                if prefix > 0 && lt > 0 && before[lt - 1] == b'<' {
                    return Some(lt - 1);
                }
            }
            _ => {}
        }
        i = at + 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::find_tag;

    /// Reads one byte at a time, so every tag is cut by a chunk end.
    struct Trickle<'a>(&'a [u8]);

    impl std::io::Read for Trickle<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            match (self.0.split_first(), buf.first_mut()) {
                (Some((b, rest)), Some(slot)) => {
                    *slot = *b;
                    self.0 = rest;
                    Ok(1)
                }
                _ => Ok(0),
            }
        }
    }

    #[test]
    fn a_byte_scan_finds_the_tag_with_any_prefix_and_skips_look_alikes() {
        let xml = br#"<x:worksheet><x:sheetPr><x:pageSetUpPr fitToPage="1"/></x:sheetPr><x:sheetData><x:row><x:c t="inlineStr"><x:is><x:t>pageSetup &lt;pageSetup</x:t></x:is></x:c></x:row></x:sheetData><x:pageSetupX/><x:pageSetup paperSize="8" orientation="landscape"/></x:worksheet>"#;
        let want = &br#"<x:pageSetup paperSize="8" orientation="landscape"/>"#[..];
        assert_eq!(find_tag(&xml[..], b"pageSetup").as_deref(), Some(want));
        assert_eq!(find_tag(Trickle(xml), b"pageSetup").as_deref(), Some(want));
        let plain = br#"<worksheet><pageSetup orientation="landscape"/></worksheet>"#;
        assert_eq!(
            find_tag(&plain[..], b"pageSetup").as_deref(),
            Some(&br#"<pageSetup orientation="landscape"/>"#[..])
        );
        assert_eq!(find_tag(&b"<worksheet/>"[..], b"pageSetup"), None);
        assert_eq!(
            find_tag(&b"<pageSetup paperSize=\"9\""[..], b"pageSetup"),
            None
        );
    }
}
