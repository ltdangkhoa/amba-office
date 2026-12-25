//! Small XML and A1 helpers of the view reader, and the shared string table.

use std::borrow::Cow;
use std::io::BufRead;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use super::super::EResult;

pub(super) fn xml_reader<R: BufRead>(r: R) -> Reader<R> {
    let mut reader = Reader::from_reader(r);
    let cfg = reader.config_mut();
    cfg.trim_text(false);
    cfg.check_end_names = false;
    reader
}

/// Raw value of the unprefixed attribute `key`.
pub(super) fn attr_raw<'a>(e: &'a BytesStart<'_>, key: &[u8]) -> Option<Cow<'a, [u8]>> {
    e.attributes()
        .with_checks(false)
        .flatten()
        .find(|a| a.key.as_ref().as_bytes() == key)
        .map(|a| match a.value {
            Cow::Borrowed(s) => Cow::Borrowed(s.as_bytes()),
            Cow::Owned(s) => Cow::Owned(s.into_bytes()),
        })
}

/// Unescaped value of the unprefixed attribute `key`.
pub(super) fn attr(e: &BytesStart<'_>, key: &[u8]) -> Option<String> {
    e.attributes()
        .with_checks(false)
        .flatten()
        .find(|a| a.key.as_ref().as_bytes() == key)
        .and_then(|a| {
            quick_xml::escape::unescape(&a.value)
                .ok()
                .map(Cow::into_owned)
        })
}

/// Value of a prefixed attribute by local name (`r:id`, whatever the prefix).
pub(super) fn attr_local(e: &BytesStart<'_>, local: &[u8]) -> Option<String> {
    e.attributes()
        .with_checks(false)
        .flatten()
        .find(|a| a.key.prefix().is_some() && a.key.local_name().as_ref().as_bytes() == local)
        .and_then(|a| {
            quick_xml::escape::unescape(&a.value)
                .ok()
                .map(Cow::into_owned)
        })
}

/// An `xsd:boolean` attribute (`1` / `true`); absent is false.
pub(super) fn bool_attr(e: &BytesStart<'_>, key: &[u8]) -> bool {
    matches!(attr_raw(e, key).as_deref(), Some(b"1") | Some(b"true"))
}

pub(super) fn num_attr<T: std::str::FromStr>(e: &BytesStart<'_>, key: &[u8]) -> Option<T> {
    let v = attr_raw(e, key)?;
    std::str::from_utf8(&v).ok()?.trim().parse().ok()
}

/// Resolves a relationship target against the source part's directory into a package path.
pub(super) fn resolve_target(base: &str, target: &str) -> String {
    let target = target.replace('\\', "/");
    let mut parts: Vec<&str> = if let Some(abs) = target.strip_prefix('/') {
        return normalize(abs.split('/').collect());
    } else {
        base.split('/').filter(|s| !s.is_empty()).collect()
    };
    parts.extend(target.split('/'));
    normalize(parts)
}

fn normalize(parts: Vec<&str>) -> String {
    let mut out: Vec<&str> = Vec::new();
    for p in parts {
        match p {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            p => out.push(p),
        }
    }
    out.join("/")
}

/// Decodes the OOXML `_xHHHH_` escapes of string content (`_x000D_` is a carriage return,
/// `_x005F_` a literal underscore).
pub(super) fn decode_escapes(s: &str) -> Cow<'_, str> {
    if !s.contains("_x") {
        return Cow::Borrowed(s);
    }
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let mut last = 0;
    while i + 7 <= b.len() {
        if b[i] == b'_'
            && b[i + 1] == b'x'
            && b[i + 6] == b'_'
            && b[i + 2..i + 6].iter().all(u8::is_ascii_hexdigit)
        {
            let code = u32::from_str_radix(&s[i + 2..i + 6], 16).unwrap_or(0xFFFD);
            out.push_str(&s[last..i]);
            out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
            i += 7;
            last = i;
        } else {
            i += 1;
        }
    }
    out.push_str(&s[last..]);
    Cow::Owned(out)
}

/// `B12` → (11, 1), 0-based (row, col). `$` markers are allowed.
pub(super) fn parse_cell_ref(r: &[u8]) -> Option<(u32, u32)> {
    let mut col: u32 = 0;
    let mut row: u32 = 0;
    let mut letters = 0;
    let mut digits = 0;
    for &c in r {
        match c {
            b'$' => {}
            b'A'..=b'Z' | b'a'..=b'z' if digits == 0 => {
                col = col
                    .checked_mul(26)?
                    .checked_add((c.to_ascii_uppercase() - b'A' + 1) as u32)?;
                letters += 1;
            }
            b'0'..=b'9' if letters > 0 => {
                row = row.checked_mul(10)?.checked_add((c - b'0') as u32)?;
                digits += 1;
            }
            _ => return None,
        }
    }
    (letters > 0 && digits > 0 && row > 0).then(|| (row - 1, col - 1))
}

/// A row number (`r` of `<row>`) → 0-based row.
pub(super) fn parse_row_number(r: &[u8]) -> Option<u32> {
    std::str::from_utf8(r)
        .ok()?
        .trim()
        .parse::<u32>()
        .ok()?
        .checked_sub(1)
}

/// The shared string table (`xl/sharedStrings.xml`), rich text flattened to plain text.
/// Stored as one buffer plus end offsets.
#[derive(Default, Debug)]
pub struct SharedStrings {
    text: String,
    ends: Vec<u32>,
    /// The items with more than a text (formats, phonetic marks), ascending.
    rich: Vec<u32>,
}

impl SharedStrings {
    /// Number of strings (`<si>` items).
    pub fn len(&self) -> usize {
        self.ends.len()
    }

    /// True when the table has no strings.
    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    /// The string at 0-based index `i` (a cell's `<v>` for `t="s"`); `None` when out of range.
    pub fn get(&self, i: usize) -> Option<&str> {
        let end = *self.ends.get(i)? as usize;
        let start = if i == 0 { 0 } else { self.ends[i - 1] as usize };
        self.text.get(start..end)
    }

    /// Whether item `i` has more than its text: runs with formats, or phonetic marks.
    pub fn is_rich(&self, i: u32) -> bool {
        self.rich.binary_search(&i).is_ok()
    }

    fn push(&mut self, s: &str, rich: bool) {
        if rich {
            self.rich.push(self.ends.len() as u32);
        }
        self.text.push_str(&decode_escapes(s));
        self.ends.push(self.text.len() as u32);
    }
}

/// Collects the text of a string item (`<si>` / `<is>`) until its end tag: the `<t>` of the
/// item and of its runs, without phonetic runs (`<rPh>`). Whether it has more than a `<t>`.
pub(super) fn read_string_item<R: BufRead>(
    reader: &mut Reader<R>,
    buf: &mut Vec<u8>,
    end: &[u8],
    out: &mut String,
) -> EResult<bool> {
    let mut in_t = false;
    let mut phonetic = 0u32;
    let mut rich = false;
    loop {
        buf.clear();
        match reader.read_event_into(buf) {
            Ok(Event::Start(e)) => match e.local_name().as_ref().as_bytes() {
                b"t" => in_t = phonetic == 0,
                b"rPh" => {
                    phonetic += 1;
                    rich = true;
                }
                _ => rich = true,
            },
            Ok(Event::Empty(e)) if e.local_name().as_ref().as_bytes() != b"t" => rich = true,
            Ok(Event::End(e)) => match e.local_name().as_ref().as_bytes() {
                b"t" => in_t = false,
                b"rPh" => phonetic = phonetic.saturating_sub(1),
                n if n == end => return Ok(rich),
                _ => {}
            },
            Ok(Event::Text(t)) if in_t => out.push_str(&t),
            Ok(Event::GeneralRef(r)) if in_t => {
                out.push_str(&crate::xml_ref::ref_text(&r).map_err(|e| e.to_string())?);
            }
            Ok(Event::CData(t)) if in_t => out.push_str(&t),
            Ok(Event::Eof) => return Err("unexpected end of string item".into()),
            Err(e) => return Err(e.to_string()),
            _ => {}
        }
    }
}

pub(super) fn parse_shared_strings<R: BufRead>(r: R) -> EResult<SharedStrings> {
    let mut reader = xml_reader(r);
    let mut buf = Vec::new();
    let mut inner = Vec::new();
    let mut sst = SharedStrings::default();
    let mut item = String::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) if e.local_name().as_ref().as_bytes() == b"sst" => {
                if let Some(n) = num_attr::<usize>(&e, b"uniqueCount") {
                    sst.ends.reserve(n.min(4_000_000));
                }
            }
            Ok(Event::Start(e)) if e.local_name().as_ref().as_bytes() == b"si" => {
                item.clear();
                let rich = read_string_item(&mut reader, &mut inner, b"si", &mut item)
                    .map_err(|e| format!("sharedStrings.xml: {e}"))?;
                sst.push(&item, rich);
            }
            Ok(Event::Empty(e)) if e.local_name().as_ref().as_bytes() == b"si" => {
                sst.push("", false)
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("sharedStrings.xml: {e}")),
            _ => {}
        }
        buf.clear();
    }
    Ok(sst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_refs() {
        assert_eq!(parse_cell_ref(b"A1"), Some((0, 0)));
        assert_eq!(parse_cell_ref(b"$AB$12"), Some((11, 27)));
        assert_eq!(parse_cell_ref(b"XFD1048576"), Some((1_048_575, 16_383)));
        assert_eq!(parse_cell_ref(b"A0"), None);
        assert_eq!(parse_cell_ref(b"12"), None);
    }

    #[test]
    fn escapes_and_targets() {
        assert_eq!(decode_escapes("a_x000D_b"), "a\rb");
        assert_eq!(decode_escapes("x_x005F_x0041_"), "x_x0041_");
        assert_eq!(decode_escapes("Tổng_xyz"), "Tổng_xyz");
        assert_eq!(
            resolve_target("xl", "worksheets/sheet1.xml"),
            "xl/worksheets/sheet1.xml"
        );
        assert_eq!(
            resolve_target("xl", "/xl/worksheets/s.xml"),
            "xl/worksheets/s.xml"
        );
        assert_eq!(
            resolve_target("xl/worksheets", "../drawings/d.xml"),
            "xl/drawings/d.xml"
        );
    }
}
