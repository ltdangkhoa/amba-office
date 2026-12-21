//! The owner's edit of a drawing object's link: sets, replaces or removes the
//! `a:hlinkClick` of one shape, picture, connector or group on a worksheet (the link
//! [`crate::xlsx::view::ViewWorkbook::sheet_drawing_links`] reads back).
//!
//! * A link is written the way spreadsheet applications write it: a hyperlink relationship
//!   of the drawing part, named by `r:id` on the `a:hlinkClick` of the object's own
//!   `xdr:cNvPr`. An external URL is a `TargetMode="External"` relationship; an internal
//!   location (`'Sheet 2'!A1`, a defined name) is a relationship whose target is `#` plus
//!   the location, without a target mode. DrawingML's `a:hlinkClick` has no attribute for
//!   a location, so an internal link needs its relationship too.
//! * An identical hyperlink relationship (same target and mode) is reused. A relationship
//!   the edit stops using is removed when nothing else in the drawing names it.
//! * The tooltip is the `tooltip` attribute: set when the link has one, removed otherwise.
//! * Scope: the anchor's object when it is a shape (`xdr:sp`), picture (`xdr:pic`),
//!   connector (`xdr:cxnSp`) or group (`xdr:grpSp`). A group's link is the group's own;
//!   removing a group's link also removes its members' links, so the group reads back with
//!   none. A chart or other graphic frame, or an object in `mc:AlternateContent`, is
//!   refused ([`DrawingLinkError::NotLinkable`]).
//!
//! The edit checks itself before saving: the drawing with the object's link elements left
//! out and the drawing's relationships other than the added and dropped one are the same
//! as before ([`DrawingLinkError::Internal`] otherwise). Its [`EditScope`] declares no
//! object, so the gate also holds every chart and anchor of the sheet unchanged.

use std::fmt;

use crate::opc::NS_REL;
use crate::verifier::package::rels_path;
use crate::verifier::xml::{self, Doc, El, Node};

use super::drawing_edit::{anchor_at, drawing_part};
use super::recalc::RecalcStats;
use super::scope::EditScope;
use super::view::DrawingLink;
use super::Workbook;
use crate::edit::Edited;

const NS_A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const HYPERLINK: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";
/// Longest URL or location written (characters).
pub const MAX_LINK_TARGET: usize = 2083;
/// Longest tooltip written (characters), as spreadsheet applications allow.
pub const MAX_LINK_TOOLTIP: usize = 255;

/// Why a drawing link edit was refused.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DrawingLinkError {
    /// The workbook or the sheet could not be read, or the sheet has no drawing.
    Workbook(String),
    /// No anchored object at that index.
    NoObject(u32),
    /// The object at that index cannot carry a link (its element name, such as
    /// `graphicFrame`).
    NotLinkable(u32, String),
    /// The link is unusable: neither or both of `url` and `location`, an empty or too long
    /// target or tooltip, or a control character.
    BadLink(String),
    /// The edit changed more than the link (a bug; nothing is written).
    Internal(String),
}

impl DrawingLinkError {
    /// A stable code: `workbook`, `no_object`, `not_linkable`, `bad_link`, `internal`.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Workbook(_) => "workbook",
            Self::NoObject(_) => "no_object",
            Self::NotLinkable(..) => "not_linkable",
            Self::BadLink(_) => "bad_link",
            Self::Internal(_) => "internal",
        }
    }
}

impl fmt::Display for DrawingLinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Workbook(e) => write!(f, "{e}"),
            Self::NoObject(i) => write!(f, "no drawing object {i}"),
            Self::NotLinkable(i, kind) => {
                write!(f, "drawing object {i} ({kind}) cannot carry a link")
            }
            Self::BadLink(e) => write!(f, "bad drawing link: {e}"),
            Self::Internal(e) => write!(f, "drawing link edit: {e}"),
        }
    }
}

impl std::error::Error for DrawingLinkError {}

impl From<DrawingLinkError> for String {
    fn from(e: DrawingLinkError) -> String {
        e.to_string()
    }
}

/// The relationship target and mode a link is written with: `(target, external)`.
fn target_of(link: &DrawingLink) -> Result<(String, bool), DrawingLinkError> {
    let bad = |m: &str| Err(DrawingLinkError::BadLink(m.into()));
    let url = link.url.as_deref().map(str::trim).filter(|u| !u.is_empty());
    let loc = link
        .location
        .as_deref()
        .map(|l| l.trim().trim_start_matches('#'))
        .filter(|l| !l.is_empty());
    let (target, external) = match (url, loc) {
        (Some(u), None) => (u.to_string(), true),
        (None, Some(l)) => (format!("#{l}"), false),
        (None, None) => return bad("neither a url nor a location"),
        (Some(_), Some(_)) => return bad("both a url and a location"),
    };
    if target.chars().count() > MAX_LINK_TARGET {
        return bad("the target is too long");
    }
    if let Some(t) = &link.tooltip {
        if t.chars().count() > MAX_LINK_TOOLTIP {
            return bad("the tooltip is too long");
        }
    }
    let texts = std::iter::once(target.as_str()).chain(link.tooltip.as_deref());
    if texts.into_iter().any(|t| t.chars().any(char::is_control)) {
        return bad("a control character");
    }
    Ok((target, external))
}

/// The `r:`-style id attribute key of an element (`r:id`), if any.
fn rid_key(e: &El) -> Option<String> {
    e.attrs
        .iter()
        .find(|(k, _)| k.ends_with(":id") && !k.starts_with("xmlns"))
        .map(|(k, _)| k.clone())
}

/// The prefix the root binds `ns` to (`a`, `r`), if any.
fn prefix_of(root: &El, ns: &str) -> Option<String> {
    root.attrs
        .iter()
        .find(|(k, v)| k.starts_with("xmlns:") && v == ns)
        .map(|(k, _)| k["xmlns:".len()..].to_string())
}

/// Every hyperlink relationship id named by an `a:hlinkClick` under `e`.
fn click_ids(e: &El, out: &mut Vec<String>) {
    e.walk(&mut |c| {
        if c.local() == "hlinkClick" {
            if let Some(v) = rid_key(c).and_then(|k| c.get(&k).map(str::to_string)) {
                out.push(v);
            }
        }
    });
}

/// Whether any attribute in `e` names relationship `id` (`r:id`, `r:embed`, `r:link`, …).
fn names_rel(e: &El, id: &str) -> bool {
    let mut used = false;
    e.walk(&mut |c| {
        used |= c
            .attrs
            .iter()
            .any(|(k, v)| v == id && k.contains(':') && !k.starts_with("xmlns"));
    });
    used
}

/// `e` with every `a:hlinkClick` removed (deep).
fn strip_clicks(e: &mut El) {
    e.children
        .retain(|n| !matches!(n, Node::El(c) if c.local() == "hlinkClick"));
    for c in e.els_mut() {
        strip_clicks(c);
    }
}

/// The object an anchor holds, its index among the anchor's children.
fn object_index(anchor: &El) -> Option<usize> {
    anchor.children.iter().position(|n| {
        matches!(n, Node::El(e) if matches!(e.local(),
            "sp" | "pic" | "cxnSp" | "grpSp" | "graphicFrame" | "AlternateContent" | "contentPart"))
    })
}

/// The object's own `cNvPr` (under its `nv…Pr`).
fn own_c_nv_pr(object: &mut El) -> Option<&mut El> {
    object
        .els_mut()
        .find(|e| e.local().starts_with("nv"))?
        .child_mut("cNvPr")
}

/// Sets (`Some`) or removes (`None`) the link of the `anchor`-th object of `sheet`'s
/// drawing (the index `SheetChart::anchor` and `sheet_drawing_links` report). See the
/// module doc for what is written and what is refused.
pub fn set_drawing_link(
    input: &[u8],
    sheet: &str,
    anchor: u32,
    link: Option<&DrawingLink>,
) -> Result<Edited, DrawingLinkError> {
    let target = link.map(target_of).transpose()?;
    let wb_err = DrawingLinkError::Workbook;
    let mut wb = Workbook::open(input.to_vec()).map_err(wb_err)?;
    let drawing = drawing_part(&mut wb, sheet).map_err(DrawingLinkError::Workbook)?;
    let rels_part = rels_path(&drawing);
    let before: Doc = wb
        .doc(&drawing)
        .map_err(DrawingLinkError::Workbook)?
        .clone();
    let rels_before: Option<Doc> = if wb.has_part(&rels_part) {
        Some(
            wb.doc(&rels_part)
                .map_err(DrawingLinkError::Workbook)?
                .clone(),
        )
    } else {
        None
    };
    let at =
        anchor_at(&before.root, sheet, anchor).map_err(|_| DrawingLinkError::NoObject(anchor))?;
    let Node::El(a) = &before.root.children[at] else {
        return Err(DrawingLinkError::NoObject(anchor));
    };
    let Some(oi) = object_index(a) else {
        return Err(DrawingLinkError::NoObject(anchor));
    };
    let Node::El(object) = &a.children[oi] else {
        return Err(DrawingLinkError::NoObject(anchor));
    };
    let kind = object.local().to_string();
    if !matches!(kind.as_str(), "sp" | "pic" | "cxnSp" | "grpSp") {
        return Err(DrawingLinkError::NotLinkable(anchor, kind));
    }
    let mut old_ids = Vec::new();
    click_ids(object, &mut old_ids);

    // The relationship: an identical hyperlink one, else a new one.
    let mut added: Option<String> = None;
    let new_id = match &target {
        None => None,
        Some((t, external)) => {
            let found = rels_before.as_ref().and_then(|d| {
                d.root
                    .els()
                    .find(|r| {
                        r.get("Type") == Some(HYPERLINK)
                            && r.get("Target") == Some(t.as_str())
                            && (r.get("TargetMode") == Some("External")) == *external
                    })
                    .and_then(|r| r.get("Id").map(str::to_string))
            });
            Some(match found {
                Some(id) => id,
                None => {
                    let id = if *external {
                        wb.add_external_rel(&drawing, "hyperlink", t)
                    } else {
                        wb.add_rel(&drawing, "hyperlink", t)
                    }
                    .map_err(DrawingLinkError::Workbook)?;
                    added = Some(id.clone());
                    id
                }
            })
        }
    };

    // The drawing: the object's own link set, or every link under it removed.
    let a_prefix = prefix_of(&before.root, NS_A);
    let r_prefix = prefix_of(&before.root, NS_REL);
    let doc = wb.doc(&drawing).map_err(DrawingLinkError::Workbook)?;
    let Node::El(a) = &mut doc.root.children[at] else {
        unreachable!("checked above")
    };
    let Node::El(object) = &mut a.children[oi] else {
        unreachable!("checked above")
    };
    match (&new_id, link) {
        (Some(id), Some(link)) => {
            let Some(pr) = own_c_nv_pr(object) else {
                return Err(DrawingLinkError::NotLinkable(anchor, kind));
            };
            let existing = pr
                .children
                .iter()
                .position(|n| matches!(n, Node::El(c) if c.local() == "hlinkClick"));
            let click = match existing {
                Some(i) => match &mut pr.children[i] {
                    Node::El(c) => c,
                    _ => unreachable!("an element"),
                },
                None => {
                    let mut c = El::new(&format!(
                        "{}:hlinkClick",
                        a_prefix.as_deref().unwrap_or("a")
                    ));
                    if a_prefix.is_none() {
                        c.set("xmlns:a", NS_A);
                    }
                    if r_prefix.is_none() {
                        c.set("xmlns:r", NS_REL);
                    }
                    pr.children.insert(0, Node::El(c));
                    match &mut pr.children[0] {
                        Node::El(c) => c,
                        _ => unreachable!("just inserted"),
                    }
                }
            };
            let key = rid_key(click)
                .unwrap_or_else(|| format!("{}:id", r_prefix.as_deref().unwrap_or("r")));
            click.set(&key, id);
            match link.tooltip.as_deref().filter(|t| !t.is_empty()) {
                Some(t) => click.set("tooltip", t),
                None => click.remove("tooltip"),
            }
        }
        _ => strip_clicks(object),
    }
    let after = doc.clone();

    // Relationships no one names any more.
    let mut dropped = Vec::new();
    if let Some(rd) = rels_before.as_ref() {
        for id in &old_ids {
            if Some(id) == new_id.as_ref() || dropped.contains(id) || names_rel(&after.root, id) {
                continue;
            }
            let is_link = rd
                .root
                .els()
                .any(|r| r.get("Id") == Some(id.as_str()) && r.get("Type") == Some(HYPERLINK));
            if is_link {
                dropped.push(id.clone());
            }
        }
    }
    if !dropped.is_empty() {
        let rd = wb.doc(&rels_part).map_err(DrawingLinkError::Workbook)?;
        rd.root.children.retain(|n| {
            !matches!(n, Node::El(r) if r.get("Id").is_some_and(|i| dropped.iter().any(|d| d == i)))
        });
        wb.touch(&rels_part);
    }
    let rels_after = if wb.has_part(&rels_part) {
        Some(
            wb.doc(&rels_part)
                .map_err(DrawingLinkError::Workbook)?
                .clone(),
        )
    } else {
        None
    };
    check_only_link_changed(
        &before,
        &after,
        at,
        rels_before.as_ref(),
        rels_after.as_ref(),
        added.as_deref(),
        &dropped,
    )?;
    wb.touch(&drawing);
    let applied = match link {
        Some(_) => format!("set the link of drawing object {anchor} on '{sheet}'"),
        None => format!("removed the link of drawing object {anchor} on '{sheet}'"),
    };
    Ok(Edited {
        bytes: wb.save().map_err(DrawingLinkError::Workbook)?,
        scope: EditScope::default(),
        applied: vec![applied],
        recalc: RecalcStats::default(),
    })
}

/// The edit's own check: the drawing outside the edited anchor's link elements, and the
/// relationships other than `added` and `dropped`, are unchanged.
pub(crate) fn check_only_link_changed(
    before: &Doc,
    after: &Doc,
    at: usize,
    rels_before: Option<&Doc>,
    rels_after: Option<&Doc>,
    added: Option<&str>,
    dropped: &[String],
) -> Result<(), DrawingLinkError> {
    let bare = |d: &Doc| {
        let mut d = d.clone();
        if let Some(Node::El(a)) = d.root.children.get_mut(at) {
            strip_clicks(a);
        }
        xml::canonical(&d)
    };
    if bare(before) != bare(after) {
        return Err(DrawingLinkError::Internal(
            "the drawing changed outside the link".into(),
        ));
    }
    let list = |d: Option<&Doc>, skip: &[&str]| -> Vec<String> {
        d.map(|d| {
            d.root
                .els()
                .filter(|r| !r.get("Id").is_some_and(|i| skip.contains(&i)))
                .map(|r| {
                    let mut s = String::new();
                    xml::write_el(r, &mut s);
                    s
                })
                .collect()
        })
        .unwrap_or_default()
    };
    let dropped: Vec<&str> = dropped.iter().map(String::as_str).collect();
    let added: Vec<&str> = added.into_iter().collect();
    if list(rels_before, &dropped) != list(rels_after, &added) {
        return Err(DrawingLinkError::Internal(
            "the drawing's relationships changed outside the link".into(),
        ));
    }
    Ok(())
}
