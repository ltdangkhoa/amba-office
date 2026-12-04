//! Paragraph indents from the Word page view's paragraph dialog (WIL1 of M122): left, right and
//! the special first-line or hanging indent, in twips. Written into `w:ind` as Word writes it:
//! `w:left`, `w:right`, then `w:firstLine` or `w:hanging` (the two exclude each other); the
//! character-unit and bidi twins of a set value are dropped so the twips value counts. A special
//! indent of zero is written as `w:firstLine="0"` only where the style or the list would
//! otherwise indent the first line.

use crate::verifier::xml::{local, El};

use super::build::set_ppr;
use super::owner_format::bad;
use super::p_style;
use super::para_edit::ParaError;
use super::revise::ensure_ppr;
use crate::docx_layout::styles::StyleSheet;

/// The largest indent Word accepts, twips (55.87 cm).
pub const MAX_INDENT: i64 = 31_680;

/// The indents one action sets, twips; `first` is positive for a first-line indent and
/// negative for a hanging one.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct IndentSet {
    pub left: Option<i64>,
    pub right: Option<i64>,
    pub first: Option<i64>,
}

impl IndentSet {
    /// The checked set; None when nothing is set.
    pub fn checked(
        left: Option<i64>,
        right: Option<i64>,
        first: Option<i64>,
    ) -> Result<Option<IndentSet>, ParaError> {
        for (name, v) in [
            ("leftIndent", left),
            ("rightIndent", right),
            ("firstLine", first),
        ] {
            if v.is_some_and(|v| v.abs() > MAX_INDENT) {
                return Err(bad(format!("'{name}' must be within ±{MAX_INDENT} twips")));
            }
        }
        let s = IndentSet { left, right, first };
        Ok((s != IndentSet::default()).then_some(s))
    }
}

/// Word's attribute order in `w:ind`.
fn rank(name: &str) -> u8 {
    match name {
        "left" | "start" => 0,
        "leftChars" | "startChars" => 1,
        "right" | "end" => 2,
        "rightChars" | "endChars" => 3,
        "hanging" => 4,
        "hangingChars" => 5,
        "firstLine" => 6,
        _ => 7,
    }
}

/// Sets the indents `s` on paragraph `p`; `in_list` when the paragraph is in a list (whose level
/// indents its first line).
pub(super) fn set_indents(p: &mut El, s: &IndentSet, sheet: &mut StyleSheet, in_list: bool) {
    let styled_first = sheet.para(p_style(p).as_deref(), None).0.first_line != 0.0;
    let ppr = ensure_ppr(p);
    let mut ind = ppr
        .child("ind")
        .cloned()
        .unwrap_or_else(|| El::new("w:ind"));
    let mut put = |drop: &[&str], set: Option<(&str, i64)>| {
        ind.attrs.retain(|(k, _)| !drop.contains(&local(k)));
        if let Some((k, v)) = set {
            ind.set(k, &v.to_string());
        }
    };
    if let Some(v) = s.left {
        put(
            &["left", "start", "leftChars", "startChars"],
            Some(("w:left", v)),
        );
    }
    if let Some(v) = s.right {
        put(
            &["right", "end", "rightChars", "endChars"],
            Some(("w:right", v)),
        );
    }
    if let Some(v) = s.first {
        let set = match v {
            0 if styled_first || in_list => Some(("w:firstLine", 0)),
            0 => None,
            v if v > 0 => Some(("w:firstLine", v)),
            v => Some(("w:hanging", -v)),
        };
        put(
            &["firstLine", "hanging", "firstLineChars", "hangingChars"],
            set,
        );
    }
    ind.attrs.sort_by_key(|(k, _)| rank(local(k)));
    let keep = !ind.attrs.is_empty();
    set_ppr(ppr, "ind", keep.then_some(ind));
}

#[cfg(test)]
#[path = "owner_indent_tests.rs"]
mod tests;
