//! Hyperlinks and bookmarks of the body, for the PDF's link annotations and named places.
//!
//! A link target is kept on the run formatting ([`super::props::RunFmt::link`]) as one string:
//! `#name` for a place in the document (a bookmark), the address otherwise. `w:hyperlink`
//! elements (`r:id` to an external relationship, `w:anchor` to a bookmark) and `HYPERLINK`
//! fields (`"address"`, `\l "bookmark"`) are read.

use std::sync::Arc;

use crate::verifier::xml::El;

use super::props::attr;
use crate::display::LinkTarget;
use crate::opc::{rid_attr, Rel};

/// Longest link target kept, bytes.
const MAX_TARGET: usize = 4096;

fn join(address: Option<&str>, anchor: Option<&str>) -> Option<Arc<str>> {
    let address = address.map(str::trim).filter(|a| !a.is_empty());
    let anchor = anchor.map(str::trim).filter(|a| !a.is_empty());
    let s = match (address, anchor) {
        (Some(a), Some(n)) => format!("{a}#{n}"),
        (Some(a), None) => a.to_string(),
        (None, Some(n)) => format!("#{n}"),
        (None, None) => return None,
    };
    (s.len() <= MAX_TARGET).then(|| Arc::from(s))
}

/// The target of a `w:hyperlink` element.
pub(crate) fn hyperlink_target(e: &El, rels: &[Rel]) -> Option<Arc<str>> {
    let address = rid_attr(e).and_then(|id| {
        rels.iter()
            .find(|r| r.id == id && r.kind == "hyperlink")
            .map(|r| r.target.clone())
    });
    join(address.as_deref(), attr(e, "anchor"))
}

/// The target of a `HYPERLINK` field instruction, `None` for any other field.
pub(crate) fn field_target(instr: &str) -> Option<Arc<str>> {
    let mut tokens = Vec::new();
    let mut chars = instr.trim().chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else if c == '"' {
            chars.next();
            let mut t = String::new();
            for c in chars.by_ref() {
                if c == '"' {
                    break;
                }
                t.push(c);
            }
            tokens.push((t, true));
        } else {
            let mut t = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() {
                    break;
                }
                t.push(c);
                chars.next();
            }
            tokens.push((t, false));
        }
    }
    let mut it = tokens.into_iter();
    let (kw, _) = it.next()?;
    if !kw.eq_ignore_ascii_case("HYPERLINK") {
        return None;
    }
    let (mut address, mut anchor) = (None, None);
    let mut pending: Option<String> = None;
    for (t, quoted) in it {
        if !quoted && t.starts_with('\\') {
            pending = Some(t.to_ascii_lowercase());
            continue;
        }
        match pending.take().as_deref() {
            Some("\\l") => anchor = Some(t),
            Some(_) => {}
            None if address.is_none() => address = Some(t),
            None => {}
        }
    }
    join(address.as_deref(), anchor.as_deref())
}

/// A bookmark start's name, unless it is Word's hidden "last edit" mark.
pub(crate) fn bookmark_name(e: &El) -> Option<String> {
    let name = attr(e, "name")?.trim();
    (!name.is_empty() && !name.eq_ignore_ascii_case("_GoBack")).then(|| name.to_string())
}

/// The display list target of a kept link string.
pub(crate) fn link_target(s: &str) -> LinkTarget {
    match s.strip_prefix('#') {
        Some(name) => LinkTarget::Anchor(name.to_string()),
        None => LinkTarget::Uri(s.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hyperlink_fields_give_the_address_or_the_bookmark() {
        assert_eq!(
            field_target(r#" HYPERLINK "https://example.com/a b" \o "tip" "#).as_deref(),
            Some("https://example.com/a b")
        );
        assert_eq!(
            field_target(r#"HYPERLINK \l "_Toc123""#).as_deref(),
            Some("#_Toc123")
        );
        assert_eq!(
            field_target(r#"HYPERLINK "https://x.vn" \l "muc-2""#).as_deref(),
            Some("https://x.vn#muc-2")
        );
        assert_eq!(field_target("PAGE"), None);
        assert_eq!(field_target("HYPERLINK"), None);
        assert_eq!(link_target("#a"), LinkTarget::Anchor("a".into()));
        assert_eq!(
            link_target("https://x"),
            LinkTarget::Uri("https://x".into())
        );
    }
}
