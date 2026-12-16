//! The head of a long Word document, for a layout that needs its first page only (a
//! preview's thumbnail): the body is cut after about `budget` bytes, at the end of a
//! paragraph or table row, the elements still open there are closed, and the body's final
//! `sectPr` (page size, margins, headers) is kept. The tree of the head is a small part of
//! the whole document's.

use quick_xml::events::Event;
use quick_xml::Reader;

/// Ancestors a cut may close: the body's block containers. A paragraph inside anything else
/// (a text box, a drawing, a field) is not a cut point.
const BLOCK_CONTAINERS: &[&[u8]] = &[
    b"body",
    b"tbl",
    b"tr",
    b"tc",
    b"sdt",
    b"sdtContent",
    b"customXml",
];

/// Nesting past which [`head`] gives up (the full reader then applies its own caps).
const MAX_DEPTH: usize = 512;

fn local(name: &[u8]) -> &[u8] {
    match name.iter().position(|&b| b == b':') {
        Some(i) => &name[i + 1..],
        None => name,
    }
}

/// `xml` cut after about `budget` bytes of body content; `None` when it is not longer than
/// that or has no place to cut (the whole document is then read).
pub(super) fn head(xml: &[u8], budget: usize) -> Option<Vec<u8>> {
    if xml.len() <= budget {
        return None;
    }
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().check_end_names = false;
    let mut buf = Vec::new();
    // Qualified names of the open elements.
    let mut stack: Vec<Vec<u8>> = Vec::new();
    // The depth of the body's children (the stack length inside one) and where the body starts.
    let mut body: Option<(usize, usize)> = None;
    let mut cut: Option<(usize, Vec<Vec<u8>>)> = None;
    let mut sect: Option<(usize, usize)> = None;
    let mut sect_start = 0usize;
    // Depth once cut (the stack is no longer kept).
    let mut depth = 0usize;
    // Open elements below the body that are not block containers (no cut inside them).
    let mut others = 0usize;
    let is_other = |name: &[u8]| !BLOCK_CONTAINERS.contains(&local(name));
    loop {
        let before = usize::try_from(reader.buffer_position()).ok()?;
        buf.clear();
        let ev = reader.read_event_into(&mut buf).ok()?;
        let after = usize::try_from(reader.buffer_position()).ok()?;
        match ev {
            Event::Start(e) => {
                let name = e.name().as_ref().as_bytes().to_vec();
                if cut.is_none() {
                    if body.is_none() && stack.len() == 1 && local(&name) == b"body" {
                        body = Some((stack.len() + 2, after));
                    }
                    if stack.len() >= 2 && is_other(&name) {
                        others += 1;
                    }
                    stack.push(name.clone());
                    // Deeper than any real document: left to the full reader and its caps.
                    if stack.len() > MAX_DEPTH {
                        return None;
                    }
                } else {
                    depth += 1;
                }
                let d = if cut.is_none() { stack.len() } else { depth };
                if body.is_some_and(|(bd, _)| d == bd) && local(&name) == b"sectPr" {
                    sect_start = before;
                }
            }
            Event::Empty(e) => {
                let d = if cut.is_none() { stack.len() } else { depth } + 1;
                if body.is_some_and(|(bd, _)| d == bd)
                    && local(e.name().as_ref().as_bytes()) == b"sectPr"
                {
                    sect = Some((before, after));
                }
            }
            Event::End(e) => {
                let name = e.name().as_ref().as_bytes().to_vec();
                let d = if cut.is_none() { stack.len() } else { depth };
                if body.is_some_and(|(bd, _)| d == bd) && local(&name) == b"sectPr" {
                    sect = Some((sect_start, after));
                }
                if cut.is_none() {
                    if let Some(top) = stack.pop() {
                        if stack.len() >= 2 && is_other(&top) {
                            others = others.saturating_sub(1);
                        }
                    }
                    let at_block_end = matches!(local(&name), b"p" | b"tr" | b"tbl");
                    let only_blocks = stack.len() >= 2 && others == 0;
                    if let Some((_, start)) = body {
                        if at_block_end && only_blocks && after - start > budget {
                            cut = Some((after, stack.clone()));
                            depth = stack.len();
                        }
                    }
                } else {
                    depth = depth.saturating_sub(1);
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let (at, open) = cut?;
    let (body_depth, _) = body?;
    let mut out = Vec::with_capacity(at + 4096);
    out.extend_from_slice(&xml[..at]);
    // Close what is open below the body, then the body's own section, body and document.
    for name in open.iter().skip(body_depth - 1).rev() {
        out.extend_from_slice(b"</");
        out.extend_from_slice(name);
        out.push(b'>');
    }
    if let Some((a, b)) = sect {
        out.extend_from_slice(xml.get(a..b)?);
    }
    for name in open.iter().take(body_depth - 1).rev() {
        out.extend_from_slice(b"</");
        out.extend_from_slice(name);
        out.push(b'>');
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;

    #[test]
    fn a_long_body_is_cut_at_a_block_end_and_keeps_its_section() {
        let mut body = String::new();
        for i in 0..200 {
            body.push_str(&format!("<w:p><w:r><w:t>Paragraph {i}</w:t></w:r></w:p>"));
            if i == 3 {
                body.push_str("<w:tbl><w:tr><w:tc><w:p><w:r><w:t>cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl>");
            }
        }
        let xml = format!(
            r#"<?xml version="1.0"?><w:document {W}><w:body>{body}<w:sectPr><w:pgSz w:w="16838" w:h="11906"/></w:sectPr></w:body></w:document>"#
        );
        assert!(head(xml.as_bytes(), xml.len()).is_none(), "short enough");
        let cut = head(xml.as_bytes(), 600).expect("cut");
        let text = String::from_utf8(cut).unwrap();
        assert!(text.len() < xml.len() / 4, "{}", text.len());
        assert!(text.contains("Paragraph 0") && text.contains("cell"));
        assert!(!text.contains("Paragraph 199"));
        assert!(text.ends_with(
            r#"<w:sectPr><w:pgSz w:w="16838" w:h="11906"/></w:sectPr></w:body></w:document>"#
        ));
        let doc = crate::verifier::xml::parse(text.as_bytes()).expect("well formed");
        assert_eq!(doc.root.local(), "document");
    }

    #[test]
    fn a_cut_inside_a_table_closes_it() {
        let mut rows = String::new();
        for i in 0..300 {
            rows.push_str(&format!(
                "<w:tr><w:tc><w:p><w:r><w:t>row {i}</w:t></w:r></w:p></w:tc></w:tr>"
            ));
        }
        let xml = format!(
            r#"<w:document {W}><w:body><w:tbl>{rows}</w:tbl><w:sectPr/></w:body></w:document>"#
        );
        let cut = String::from_utf8(head(xml.as_bytes(), 1000).expect("cut")).unwrap();
        assert!(
            cut.ends_with("</w:tr></w:tbl><w:sectPr/></w:body></w:document>"),
            "{cut}"
        );
        assert!(crate::verifier::xml::parse(cut.as_bytes()).is_ok());
    }
}
