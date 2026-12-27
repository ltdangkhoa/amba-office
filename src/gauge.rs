//! How large a file is inside, told before it is read: what a host asks to refuse a file that
//! would take too much memory or time. Nothing is kept of the parts looked at.

use std::io::{Cursor, Read};

use zip::ZipArchive;

use crate::verifier::package::resolve_target;
use crate::verifier::xml::{parse_split, El};
use crate::zip_limits::{check_declared, read_entry_limited, Limits};

type Archive<'a> = ZipArchive<Cursor<&'a [u8]>>;

/// The bytes of the main part of a Word package (`word/document.xml`), unpacked. They are
/// counted while unpacking, as the package may declare less than there is, and no further than
/// just past `enough`: a larger answer only says that there are more.
pub fn document_xml_bytes(package: &[u8], enough: u64) -> Result<u64, String> {
    let mut zip = open(package)?;
    let main = main_part(&mut zip, "word/document.xml")?;
    let part = zip.by_name(&main).map_err(|e| format!("{main}: {e}"))?;
    if part.size() > enough {
        return Ok(part.size());
    }
    let mut part = part.take(enough.saturating_add(1));
    std::io::copy(&mut part, &mut std::io::sink()).map_err(|e| format!("{main}: {e}"))
}

/// The slides a PowerPoint package lists.
pub fn deck_slides(package: &[u8]) -> Result<u64, String> {
    let mut zip = open(package)?;
    let main = main_part(&mut zip, "ppt/presentation.xml")?;
    let mut slides = 0;
    each_element(&mut zip, &main, &mut |above, e| {
        // The list below the root: the sections of a deck name each slide again.
        let listed = matches!(above, [_, _, list] if list.local() == "sldIdLst");
        slides += u64::from(listed && e.local() == "sldId");
    })?;
    Ok(slides)
}

fn open(package: &[u8]) -> Result<Archive<'_>, String> {
    let mut zip = ZipArchive::new(Cursor::new(package)).map_err(|e| e.to_string())?;
    check_declared(&mut zip, &Limits::default())?;
    Ok(zip)
}

/// The main part the package names, or `usual`: found as the readers find it, so that what is
/// measured is what they read.
fn main_part(zip: &mut Archive<'_>, usual: &str) -> Result<String, String> {
    const RELS: &str = "_rels/.rels";
    let mut main = None;
    if zip.index_for_name(RELS).is_some() {
        each_element(zip, RELS, &mut |above, e| {
            let kind = e.get("Type").and_then(|t| t.rsplit('/').next());
            if main.is_none()
                && above.len() == 2
                && kind == Some("officeDocument")
                && e.get("TargetMode") != Some("External")
            {
                let target = resolve_target("", e.get("Target").unwrap_or(""));
                main = Some(target.trim_start_matches('/').to_string());
            }
        })?;
    }
    Ok(main.unwrap_or_else(|| usual.into()))
}

/// Calls `see` with what is above each element of `part` (the document, the root, down to the
/// parent) and the element. None is kept.
fn each_element(
    zip: &mut Archive<'_>,
    part: &str,
    see: &mut dyn FnMut(&[El], &El),
) -> Result<(), String> {
    let mut entry = zip.by_name(part).map_err(|e| format!("{part}: {e}"))?;
    let raw = read_entry_limited(&mut entry, &Limits::default(), &mut 0)?;
    parse_split(&raw, &mut |above, e| {
        see(above, &e);
        // The root stays: a part without one is not well formed.
        (above.len() < 2).then_some(e)
    })
    .map(|_| ())
    .map_err(|e| format!("{part}: {e}"))
}
