//! Strict XML well-formedness check for every output part (ADR-067 verification gate).
//!
//! `xml::parse` is deliberately lenient (it must load whatever a writer produced so the
//! semantic model can be compared); this check is not. It rejects mismatched or missing
//! end tags, more than one root, text or elements after the root, duplicate attributes,
//! malformed entity references and invalid UTF-8. rust_xlsxwriter 0.82 producing an
//! unclosed `<ext>` (TASK-427) is exactly the class of bug this catches.

use quick_xml::events::Event;
use quick_xml::Reader;

/// Parts that are XML by convention in OPC packages.
pub fn is_xml_part(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    l.ends_with(".xml") || l.ends_with(".rels") || l.ends_with(".vml")
}

pub fn check(bytes: &[u8]) -> Result<(), String> {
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
    use super::check;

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
