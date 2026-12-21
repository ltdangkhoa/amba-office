//! Links on worksheet drawing objects: the `a:hlinkClick` of a shape's, picture's,
//! connector's, group's or graphic frame's `xdr:cNvPr`, resolved through the drawing part's
//! relationships. A spreadsheet often uses a shape as a navigation button (a click jumps to
//! another sheet), so a viewer needs the target to follow it.
//!
//! A link is either external (`url`: the relationship's target as written, for a
//! `TargetMode="External"` relationship or any target that does not start with `#`) or
//! internal (`location`: the target after its `#`, such as `'TOTAL SUMMARY'!A1`). An internal
//! location of the form `Sheet!A1` (or `'It''s'!B2:C4`, or a bare `A1` on the drawing's own
//! sheet, or a defined name whose value is such a reference) is also parsed into a
//! [`LinkPlace`]. The sheet is not checked: what to do with a hidden or missing sheet is the
//! host's call.
//!
//! A group takes its own link, else the first link among its members in document order: one
//! link per drawing. `a:hlinkHover` is not read.

use serde::{Deserialize, Serialize};

use crate::verifier::xml::El;

use super::DefinedName;

/// Where an internal drawing link points: a sheet by tab name and an A1 cell or range.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkPlace {
    /// The sheet's tab name, quotes removed (`It's` for `'It''s'!A1`).
    pub sheet: String,
    /// The cell or range in A1 form, without `$` (`B2`, `B2:C4`).
    pub cell: String,
}

/// The link of a drawing object ([`super::ViewWorkbook::sheet_drawing_links`]), also the
/// input of [`crate::xlsx::drawing_link_edit::set_drawing_link`] (JSON `{ "url" }` or
/// `{ "location" }`, with an optional `"tooltip"`; `place` is ignored on input).
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DrawingLink {
    /// An external target as written (a web address, `mailto:`, a file path); `None` for an
    /// internal link.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// An internal target without its leading `#`: `'TOTAL SUMMARY'!A1`, `Sheet2!B3:C4`, or a
    /// defined name; `None` for an external link.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    /// [`DrawingLink::location`] parsed into a sheet and a cell, when it is a cell or range
    /// reference (or a defined name whose value is one).
    #[serde(skip_serializing_if = "Option::is_none", skip_deserializing)]
    pub place: Option<LinkPlace>,
    /// The link's tooltip (`a:hlinkClick/@tooltip`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
}

impl DrawingLink {
    /// An external link to `url`.
    pub fn to_url(url: &str) -> DrawingLink {
        DrawingLink {
            url: Some(url.to_string()),
            location: None,
            place: None,
            tooltip: None,
        }
    }

    /// An internal link to `location` (`'Sheet 2'!A1`, a defined name; no leading `#`).
    pub fn to_location(location: &str) -> DrawingLink {
        DrawingLink {
            url: None,
            location: Some(location.to_string()),
            place: None,
            tooltip: None,
        }
    }

    /// This link with `tooltip` (`None` removes it).
    pub fn with_tooltip(mut self, tooltip: Option<&str>) -> DrawingLink {
        self.tooltip = tooltip.map(str::to_string);
        self
    }
}

/// A hyperlink relationship of a drawing part: id, target as written, external.
#[derive(Clone, Debug)]
pub(super) struct LinkRel {
    pub id: String,
    pub target: String,
    pub external: bool,
}

/// Where a link resolves names and sheet-less references.
pub(super) struct LinkContext<'a> {
    /// The tab index and name of the drawing's sheet.
    pub tab: usize,
    pub sheet: &'a str,
    pub names: &'a [DefinedName],
}

/// The link of a drawing object (its own `cNvPr` first, then its members'); `None` without
/// one or when its relationship is missing.
pub(super) fn link_of(object: &El, rels: &[LinkRel], cx: &LinkContext<'_>) -> Option<DrawingLink> {
    object.find_all("cNvPr").into_iter().find_map(|pr| {
        let click = pr.child("hlinkClick")?;
        let rid = crate::pptx_layout::hlink_rid(pr)?;
        let rel = rels.iter().find(|r| r.id == rid)?;
        let tooltip = click
            .get("tooltip")
            .filter(|t| !t.is_empty())
            .map(str::to_string);
        Some(link_from_target(&rel.target, rel.external, tooltip, cx))
    })
}

fn link_from_target(
    target: &str,
    external: bool,
    tooltip: Option<String>,
    cx: &LinkContext<'_>,
) -> DrawingLink {
    match target.strip_prefix('#').filter(|_| !external) {
        Some(location) => DrawingLink {
            url: None,
            location: Some(location.to_string()),
            place: parse_location(location, cx),
            tooltip,
        },
        None => DrawingLink {
            url: Some(target.to_string()),
            location: None,
            place: None,
            tooltip,
        },
    }
}

/// `Sheet!A1`, `'It''s'!$B$2:$C$4`, a bare `A1` (the drawing's own sheet) or a defined name
/// whose value is one of those; `None` otherwise.
pub(super) fn parse_location(location: &str, cx: &LinkContext<'_>) -> Option<LinkPlace> {
    let location = location.trim();
    if let Some(place) = reference(location, cx.sheet) {
        return Some(place);
    }
    // A defined name: local to this sheet first, then workbook-wide.
    let named = |local: Option<usize>| {
        cx.names
            .iter()
            .find(|n| n.local_sheet == local && n.name.eq_ignore_ascii_case(location))
    };
    let name = named(Some(cx.tab)).or_else(|| named(None))?;
    let value = name.value.trim().trim_start_matches('=');
    // Only a sheet-qualified reference: a bare one in a name has no sheet of its own.
    match crate::a1::split_sheet_prefix(value) {
        (Some(_), _) => reference(value, cx.sheet),
        (None, _) => None,
    }
}

/// A cell or range reference with an optional sheet prefix.
fn reference(text: &str, own_sheet: &str) -> Option<LinkPlace> {
    let (sheet, cells) = crate::a1::split_sheet_prefix(text);
    if sheet.is_none() && text.contains('!') {
        // A quoted name without its closing quote.
        return None;
    }
    let cells = cells.trim();
    let ((c0, r0), (c1, r1)) = crate::a1::parse_range_ref(cells)?;
    let a1 = |c: usize, r: usize| format!("{}{r}", crate::a1::col_idx_to_letters(c));
    let cell = if cells.contains(':') {
        format!("{}:{}", a1(c0, r0), a1(c1, r1))
    } else {
        a1(c0, r0)
    };
    let sheet = sheet.unwrap_or_else(|| own_sheet.to_string());
    (!sheet.is_empty()).then_some(LinkPlace { sheet, cell })
}
