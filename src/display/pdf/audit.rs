//! Inspection for tests and QA: which glyphs a written PDF actually shows (TASK-871). For every page, the
//! embedded fonts used and the text of every shown code that draws `.notdef`: glyph 0 of a
//! TrueType program (through `CIDToGIDMap`), or a CFF glyph whose charstring is the
//! `.notdef` one. Reads only the structure this crate writes (Type 0 fonts, Identity-H).

use std::collections::BTreeMap;

use lopdf::content::Content;
use lopdf::{Document, Object};
use serde::Serialize;

/// An embedded font used on a page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditFont {
    /// `/BaseFont`, with its subset tag (`ABCDEF+HiraginoSans-W4`).
    pub base_font: String,
    /// The descendant's `/Subtype`: `CIDFontType2` (TrueType) or `CIDFontType0` (CFF).
    pub subtype: String,
    /// The font program's size in bytes (decompressed).
    pub program_len: usize,
}

/// What a page shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageGlyphs {
    /// Fonts selected by `Tf` on the page, in first-use order.
    pub fonts: Vec<AuditFont>,
    /// Number of codes shown by `Tj`/`TJ`.
    pub shown: usize,
    /// ToUnicode text of every shown code that draws `.notdef`.
    pub notdef: Vec<String>,
}

struct PageFont {
    info: AuditFont,
    /// CID → glyph id of the program (`None`: CFF, where CID n is glyph n).
    cid_to_gid: Option<Vec<u16>>,
    cff: Option<Vec<u8>>,
    to_unicode: BTreeMap<u16, String>,
}

fn stream(doc: &Document, obj: &Object) -> Result<Vec<u8>, String> {
    let s = doc
        .dereference(obj)
        .map_err(|e| e.to_string())?
        .1
        .as_stream()
        .map_err(|e| e.to_string())?;
    Ok(s.decompressed_content()
        .unwrap_or_else(|_| s.content.clone()))
}

fn dict<'a>(doc: &'a Document, obj: &'a Object) -> Result<&'a lopdf::Dictionary, String> {
    doc.dereference(obj)
        .map_err(|e| e.to_string())?
        .1
        .as_dict()
        .map_err(|e| e.to_string())
}

fn name(d: &lopdf::Dictionary, key: &[u8]) -> String {
    d.get(key)
        .and_then(|o| o.as_name())
        .map(|n| String::from_utf8_lossy(n).into_owned())
        .unwrap_or_default()
}

/// `bfchar` entries of a ToUnicode CMap as this crate writes them.
fn to_unicode(cmap: &[u8]) -> BTreeMap<u16, String> {
    let text = String::from_utf8_lossy(cmap);
    let mut out = BTreeMap::new();
    let mut in_bfchar = false;
    for line in text.lines() {
        if line.ends_with("beginbfchar") {
            in_bfchar = true;
            continue;
        }
        if line.starts_with("endbfchar") {
            in_bfchar = false;
        }
        if !in_bfchar {
            continue;
        }
        let parts: Vec<&str> = line
            .split(['<', '>'])
            .filter(|p| !p.trim().is_empty())
            .collect();
        if parts.len() != 2 || parts[0].len() != 4 {
            continue;
        }
        let Ok(cid) = u16::from_str_radix(parts[0], 16) else {
            continue;
        };
        let units: Vec<u16> = parts[1]
            .as_bytes()
            .chunks(4)
            .filter_map(|c| u16::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok())
            .collect();
        out.insert(cid, String::from_utf16_lossy(&units));
    }
    out
}

fn page_font(doc: &Document, font: &lopdf::Dictionary) -> Result<PageFont, String> {
    let descendants = font
        .get(b"DescendantFonts")
        .and_then(|o| o.as_array())
        .map_err(|e| e.to_string())?;
    let desc = dict(doc, descendants.first().ok_or("no descendant font")?)?;
    let fd = dict(doc, desc.get(b"FontDescriptor").map_err(|e| e.to_string())?)?;
    let cid_to_gid = match desc.get(b"CIDToGIDMap") {
        Ok(Object::Name(_)) => Some((0..=u16::MAX).collect()),
        Ok(o) => Some(
            stream(doc, o)?
                .chunks(2)
                .map(|c| u16::from_be_bytes([c[0], *c.get(1).unwrap_or(&0)]))
                .collect(),
        ),
        Err(_) => None,
    };
    let cff = match fd.get(b"FontFile3") {
        Ok(o) => Some(stream(doc, o)?),
        Err(_) => None,
    };
    let program = fd
        .get(b"FontFile2")
        .or_else(|_| fd.get(b"FontFile3"))
        .map_err(|e| e.to_string())?;
    let to_unicode = match font.get(b"ToUnicode") {
        Ok(o) => to_unicode(&stream(doc, o)?),
        Err(_) => BTreeMap::new(),
    };
    Ok(PageFont {
        info: AuditFont {
            base_font: name(font, b"BaseFont"),
            subtype: name(desc, b"Subtype"),
            program_len: stream(doc, program)?.len(),
        },
        cid_to_gid,
        cff,
        to_unicode,
    })
}

/// Whether CID `cid` of a bare CFF program draws the `.notdef` charstring.
fn cff_notdef(cff: &[u8], cid: u16) -> bool {
    use allsorts::binary::read::ReadScope;
    use allsorts::cff::CFF;
    let Ok(cff) = ReadScope::new(cff).read::<CFF<'_>>() else {
        return true;
    };
    let Some(font) = cff.fonts.first() else {
        return true;
    };
    let strings = &font.char_strings_index;
    match strings.read_object(cid as usize) {
        Some(s) => cid == 0 || Some(s) == strings.read_object(0),
        None => true,
    }
}

/// The glyphs every page of `bytes` shows (see the module docs).
pub fn audit(bytes: &[u8]) -> Result<Vec<PageGlyphs>, String> {
    // Strict: the audit reads the crate's own output, which must conform; a lenient load
    // would repair or drop what does not (an object nested past lopdf's depth limit).
    let options = lopdf::LoadOptions {
        strict: true,
        ..lopdf::LoadOptions::default()
    };
    let doc = Document::load_mem_with_options(bytes, options).map_err(|e| e.to_string())?;
    let mut pages = Vec::new();
    for (_, page) in doc.get_pages() {
        let mut fonts: BTreeMap<Vec<u8>, PageFont> = BTreeMap::new();
        for (key, font) in doc.get_page_fonts(page).map_err(|e| e.to_string())? {
            fonts.insert(key, page_font(&doc, font)?);
        }
        let content = doc.get_page_content(page);
        let content = Content::decode(&content).map_err(|e| e.to_string())?;
        let mut out = PageGlyphs::default();
        let mut current: Option<&PageFont> = None;
        for op in &content.operations {
            match op.operator.as_str() {
                "Tf" => {
                    let key = op
                        .operands
                        .first()
                        .and_then(|o| o.as_name().ok())
                        .ok_or("Tf without a font")?;
                    current = fonts.get(key);
                    let f = current.ok_or("Tf names a missing font")?;
                    if !out.fonts.contains(&f.info) {
                        out.fonts.push(f.info.clone());
                    }
                }
                "Tj" | "TJ" => {
                    let f = current.ok_or("text shown without a font")?;
                    let items: Vec<&Object> = match op.operands.first() {
                        Some(Object::Array(a)) => a.iter().collect(),
                        Some(o) => vec![o],
                        None => Vec::new(),
                    };
                    for it in items {
                        let Object::String(bytes, _) = it else {
                            continue;
                        };
                        for c in bytes.chunks(2) {
                            let cid = u16::from_be_bytes([c[0], *c.get(1).unwrap_or(&0)]);
                            out.shown += 1;
                            let notdef = match (&f.cid_to_gid, &f.cff) {
                                (Some(map), _) => map.get(cid as usize).copied().unwrap_or(0) == 0,
                                (None, Some(cff)) => cff_notdef(cff, cid),
                                (None, None) => false,
                            };
                            if notdef {
                                out.notdef
                                    .push(f.to_unicode.get(&cid).cloned().unwrap_or_default());
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        pages.push(out);
    }
    Ok(pages)
}

#[cfg(test)]
mod tests {
    use super::audit;

    /// A PDF whose page carries `/X` nested `depth` arrays deep, with a correct xref.
    fn nested_pdf(depth: usize) -> Vec<u8> {
        let deep = format!("{}{}", "[".repeat(depth), "]".repeat(depth));
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 10 10] /X {deep} >>"),
        ];
        let mut out = b"%PDF-1.7\n".to_vec();
        let mut offsets = Vec::new();
        for (i, body) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend(format!("{} 0 obj\n{body}\nendobj\n", i + 1).into_bytes());
        }
        let xref = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).into_bytes());
        for o in offsets {
            out.extend(format!("{o:010} 00000 n \n").into_bytes());
        }
        out.extend(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1
            )
            .into_bytes(),
        );
        out
    }

    /// A deeply nested object (RUSTSEC-2026-0187 in lopdf < 0.42) is refused with an error,
    /// not a stack overflow; a shallow one still reads.
    #[test]
    fn a_deeply_nested_object_is_an_error_not_a_stack_overflow() {
        assert_eq!(audit(&nested_pdf(4)).unwrap().len(), 1);
        assert!(audit(&nested_pdf(200_000)).is_err());
    }
}
