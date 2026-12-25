//! Strict XML well-formedness check for every output part (ADR-067 verification gate).
//!
//! `xml::parse` is deliberately lenient (it must load whatever a writer produced so the
//! semantic model can be compared); this check is not. It rejects mismatched or missing
//! end tags, more than one root, text or elements after the root, duplicate attributes,
//! malformed entity references, invalid UTF-8 and characters no XML can hold, as they are or by
//! their number (`&#1;`): the parsers here read over those, other programs refuse the file.
//! rust_xlsxwriter 0.82 producing an unclosed `<ext>` is exactly the class of bug this catches.

use std::collections::BTreeMap;

use quick_xml::events::Event;
use quick_xml::Reader;

/// Parts that are XML by convention in OPC packages.
pub fn is_xml_part(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    l.ends_with(".xml") || l.ends_with(".rels") || l.ends_with(".vml")
}

/// Refuses `bytes` when they are no well-formed XML.
pub fn check(bytes: &[u8]) -> Result<(), String> {
    check_edited(bytes, None)
}

/// [`check`] of a part an edit wrote, `before` being the part it was. A part that had characters
/// no XML can hold may keep them: an edit may leave the rest of a part as it is, byte for byte.
pub(crate) fn check_edited(bytes: &[u8], before: Option<&[u8]>) -> Result<(), String> {
    structure(bytes)?;
    no_new_characters(bytes, before)
}

/// [`check_edited`] of part `name` of a package made from `orig`. A new part may be a copy of one
/// of its parts.
pub(crate) fn check_written(
    name: &str,
    bytes: &[u8],
    orig: &BTreeMap<String, Vec<u8>>,
) -> Result<(), String> {
    structure(bytes)?;
    let before = orig.get(name);
    if unwritable(bytes).is_none()
        || (before.is_none() && orig.values().any(|b| b.as_slice() == bytes))
    {
        return Ok(());
    }
    no_new_characters(bytes, before.map(Vec::as_slice))
}

/// Refuses characters no XML can hold in `bytes`, unless `before` had some.
pub(crate) fn no_new_characters(bytes: &[u8], before: Option<&[u8]>) -> Result<(), String> {
    match unwritable(bytes) {
        Some(at) if before.and_then(unwritable).is_none() => {
            Err(format!("a character XML cannot hold (near byte {at})"))
        }
        _ => Ok(()),
    }
}

/// Where the UTF-8 text `bytes` first has a character no XML can hold, or its number. It reads
/// the bytes, not the events of a parser: a gate runs it over whole sheets.
fn unwritable(bytes: &[u8]) -> Option<usize> {
    bytes.iter().enumerate().find_map(|(i, &b)| {
        let bad = match b {
            b'\t' | b'\n' | b'\r' => false,
            0..=0x1F => true,
            // U+FFFE and U+FFFF.
            0xEF => matches!(bytes.get(i + 1..i + 3), Some([0xBF, 0xBE | 0xBF])),
            b'&' => names_unwritable(&bytes[i..]),
            _ => false,
        };
        bad.then_some(i)
    })
}

/// Whether `bytes` start with the number of such a character (`&#1;`, `&#xFFFE;`).
fn names_unwritable(bytes: &[u8]) -> bool {
    let Some(number) = bytes.strip_prefix(b"&#") else {
        return false;
    };
    let Some(end) = number.iter().take(12).position(|&b| b == b';') else {
        return false;
    };
    let Ok(number) = std::str::from_utf8(&number[..end]) else {
        return false;
    };
    let code = match number.strip_prefix('x') {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => number.parse(),
    };
    code.ok()
        .and_then(char::from_u32)
        .is_some_and(|c| !crate::xml_chars::allowed(c))
}

/// The well-formedness of `bytes` but for the characters in them.
pub(crate) fn structure(bytes: &[u8]) -> Result<(), String> {
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        // UTF-16 parts are legal OPC but never produced by Office for these formats; skip.
        return Ok(());
    }
    let text = std::str::from_utf8(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes))
        .map_err(|e| format!("invalid UTF-8 at byte {}", e.valid_up_to()))?;
    let mut reader = Reader::from_str(text);
    {
        let c = reader.config_mut();
        c.check_end_names = true;
        c.check_comments = true;
        c.trim_text(false);
    }
    let mut depth: usize = 0;
    let mut roots = 0usize;
    loop {
        let pos = reader.buffer_position();
        let ev = reader
            .read_event()
            .map_err(|e| format!("{e} (near byte {pos})"))?;
        let is_empty = matches!(ev, Event::Empty(_));
        match ev {
            Event::Start(s) | Event::Empty(s) => {
                if depth == 0 {
                    roots += 1;
                    if roots > 1 {
                        return Err(format!(
                            "second root element <{}> (near byte {pos})",
                            String::from_utf8_lossy(s.name().as_ref().as_bytes())
                        ));
                    }
                }
                for a in s.attributes().with_checks(true) {
                    let a = a.map_err(|e| {
                        format!(
                            "attribute error in <{}>: {e} (near byte {pos})",
                            String::from_utf8_lossy(s.name().as_ref().as_bytes())
                        )
                    })?;
                    quick_xml::escape::unescape(&a.value).map_err(|e| {
                        format!(
                            "bad attribute value in <{}>: {e} (near byte {pos})",
                            String::from_utf8_lossy(s.name().as_ref().as_bytes())
                        )
                    })?;
                }
                if !is_empty {
                    depth += 1;
                }
            }
            Event::End(_) => {
                if depth == 0 {
                    return Err(format!("unexpected end tag (near byte {pos})"));
                }
                depth -= 1;
            }
            Event::Text(t) => {
                if depth == 0 && !t.bytes().all(|b| b.is_ascii_whitespace()) {
                    return Err(format!("text outside the root element (near byte {pos})"));
                }
            }
            Event::GeneralRef(r) => {
                if depth == 0 {
                    return Err(format!("text outside the root element (near byte {pos})"));
                }
                crate::xml_ref::ref_text(&r)
                    .map_err(|e| format!("bad text/entity: {e} (near byte {pos})"))?;
            }
            Event::CData(_) if depth == 0 => {
                return Err(format!("CDATA outside the root element (near byte {pos})"))
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if depth != 0 {
        return Err(format!("{depth} element(s) not closed at end of document"));
    }
    if roots == 0 {
        return Err("no root element".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{check, check_edited, check_written};

    #[test]
    fn accepts_well_formed() {
        assert!(check(
            br#"<?xml version="1.0" encoding="UTF-8"?><a x="1"><b>t &amp; u</b><c/></a>"#
        )
        .is_ok());
        assert!(check("<a>Việt 日本 한국</a>".as_bytes()).is_ok());
    }

    #[test]
    fn rejects_unclosed_ext_like_rust_xlsxwriter_0_82() {
        let bad =
            br#"<worksheet><extLst><ext uri="{x}"><x14:sparklineGroups/></extLst></worksheet>"#;
        assert!(check(bad).is_err());
        assert!(check(b"<a><b></a>").is_err());
        assert!(check(b"<a><b>").is_err());
    }

    #[test]
    fn rejects_characters_no_xml_can_hold() {
        for bad in [
            "<a>x\u{1}y</a>",
            "<a>x&#1;y</a>",
            "<a>x&#x1F;y</a>",
            "<a>x&#65534;y</a>",
            "<a b=\"\u{c}\"/>",
            "<a b=\"&#x0B;\"/>",
            "<a>\u{fffe}</a>",
            "<a>\u{ffff}</a>",
        ] {
            assert!(check(bad.as_bytes()).is_err(), "{bad:?}");
        }
        let fine = "<a b=\"&#9;&#10;&#xD;\">\t\r\n&#x1F600;\u{fffd}\u{ff21} &amp;#1; \u{7f}</a>";
        assert_eq!(check(fine.as_bytes()), Ok(()));
    }

    #[test]
    fn a_part_that_had_some_may_keep_them() {
        let (old, new) = (&b"<a><b>\x01</b></a>"[..], &b"<a><b>\x01</b><c/></a>"[..]);
        assert_eq!(check_edited(new, Some(old)), Ok(()));
        assert!(check_edited(new, Some(b"<a/>")).is_err());
        assert!(check_edited(new, None).is_err());
        assert!(check_edited(b"<a>\x01", Some(old)).is_err(), "unclosed");

        let orig = [("one.xml".to_string(), old.to_vec())].into();
        assert_eq!(check_written("one.xml", new, &orig), Ok(()));
        assert_eq!(check_written("copy.xml", old, &orig), Ok(()));
        assert!(check_written("new.xml", new, &orig).is_err());
    }

    #[test]
    fn rejects_structural_errors() {
        assert!(check(b"<a/><b/>").is_err(), "two roots");
        assert!(check(b"<a/>junk").is_err(), "trailing text");
        assert!(
            check(br#"<a x="1" x="2"/>"#).is_err(),
            "duplicate attribute"
        );
        assert!(check(b"<a>&bogus;</a>").is_err(), "unknown entity");
        assert!(check(b"<a>\xff</a>").is_err(), "invalid utf-8");
        assert!(check(b"").is_err(), "empty");
    }
}
