//! Entity and character references of the XML readers.
//!
//! Since quick-xml 0.38 a reference (`&amp;`, `&#x41;`) is its own `Event::GeneralRef`
//! between the `Event::Text` pieces around it, and text no longer needs unescaping. Every
//! reader that collects text appends [`ref_text`] for the references in the same place.

use std::borrow::Cow;

use quick_xml::escape::{resolve_predefined_entity, EscapeError};
use quick_xml::events::BytesRef;

/// The text a reference stands for: a character reference or one of the five predefined
/// entities. Any other entity is an error, as it was when text was unescaped as a whole.
pub(crate) fn ref_text(r: &BytesRef<'_>) -> Result<Cow<'static, str>, quick_xml::Error> {
    if let Some(c) = r.resolve_char_ref()? {
        return Ok(Cow::Owned(c.to_string()));
    }
    resolve_predefined_entity(r)
        .map(Cow::Borrowed)
        .ok_or_else(|| EscapeError::UnrecognizedEntity(0..r.len(), r.to_string()).into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use quick_xml::events::Event;
    use quick_xml::Reader;

    fn text_of(xml: &str) -> Result<String, quick_xml::Error> {
        let mut r = Reader::from_str(xml);
        let mut out = String::new();
        loop {
            match r.read_event()? {
                Event::Text(t) => out.push_str(&t),
                Event::GeneralRef(g) => out.push_str(&ref_text(&g)?),
                Event::Eof => return Ok(out),
                _ => {}
            }
        }
    }

    #[test]
    fn predefined_and_character_references_resolve() {
        assert_eq!(
            text_of("<t>a &amp; b &lt;&gt;&quot;&apos; &#65;&#x42;</t>").unwrap(),
            "a & b <>\"' AB"
        );
    }

    #[test]
    fn unknown_entities_and_bad_character_references_are_errors() {
        assert!(text_of("<t>&nbsp;</t>").is_err());
        assert!(text_of("<t>&#xZZ;</t>").is_err());
        assert!(text_of("<t>&#0;</t>").is_err());
    }
}
