//! What a paragraph may hold for the light text edit ([`super::para_edit`]): its inline
//! content and its runs' content, with the reason for anything refused. Text, tabs and
//! breaks, symbols and hyphens, fields (typed around, [`super::para_atoms`]), hyperlinks, text
//! content controls and inline wrappers, markers, ruby, math, note references (typed around,
//! `para_notes`), inline pictures (one character, `para_pictures`) and floating shapes are
//! kept; other inline objects (charts, SmartArt, VML), non-text controls and anything unknown
//! are refused, an unknown element with a sub-reason naming it. Tracked
//! changes are refused in [`Mode::Strict`]; [`Mode::Tracked`] keeps them for the owner's text
//! edits, which go around them ([`super::para_tracked`]).

use crate::verifier::xml::El;

use super::para_edit::{ParaRefusal, MARKERS};

/// Deepest nesting of inline wrappers followed (the layout reader's limit).
const MAX_DEPTH: usize = 24;

/// How a check treats tracked changes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    /// Any tracked change refuses ([`ParaRefusal::Tracked`]).
    Strict,
    /// Insertions, deletions, moves and property changes are kept (WT1).
    Tracked,
    /// Inside a `w:del` or `w:moveFrom`: deleted text is expected.
    Deleted,
}

pub(super) fn tracked_props(e: &El) -> bool {
    let mut hit = false;
    e.walk(&mut |x| {
        hit |= matches!(
            x.local(),
            "ins" | "del" | "moveFrom" | "moveTo" | "rPrChange" | "pPrChange"
        )
    });
    hit
}

/// A run's properties hold a tracked change other than a recorded format change.
fn tracked_run_props(rpr: &El) -> bool {
    rpr.els()
        .any(|x| matches!(x.local(), "ins" | "del" | "moveFrom" | "moveTo"))
}

fn check_run(r: &El, mode: Mode) -> Result<(), ParaRefusal> {
    for c in r.els() {
        match c.local() {
            "rPr" if mode == Mode::Strict && tracked_props(c) => return Err(ParaRefusal::Tracked),
            "rPr" if tracked_run_props(c) => return Err(ParaRefusal::Tracked),
            // Text, breaks and marks the layout reads as text or skips; fields are typed
            // around ([`super::para_atoms`]); ruby and math are kept as they are.
            "rPr"
            | "t"
            | "tab"
            | "lastRenderedPageBreak"
            | "commentReference"
            | "br"
            | "cr"
            | "sym"
            | "noBreakHyphen"
            | "softHyphen"
            | "ptab"
            | "ruby"
            | "fldChar"
            | "instrText"
            | "fldData"
            // Note references are one character the edit keeps intact (`para_notes`).
            | "footnoteReference"
            | "endnoteReference"
            | "footnoteRef"
            | "endnoteRef" => {}
            "delInstrText" | "delText" if mode == Mode::Deleted => {}
            "delInstrText" | "delText" => return Err(ParaRefusal::Tracked),
            // A floating shape or text box is no text: typed around. An inline picture is one
            // character of the line, typed around and removed whole (`para_pictures`).
            "drawing" | "AlternateContent" if floating(c) => {}
            "drawing" if super::para_pictures::editable(c) => {}
            "drawing" | "pict" | "object" | "AlternateContent" => return Err(ParaRefusal::Object),
            other => return Err(ParaRefusal::Unsupported(run_detail(other))),
        }
    }
    Ok(())
}

/// A `w:drawing` (or the `mc:Choice` of an `mc:AlternateContent`) holding anchored shapes
/// only, no inline one.
fn floating(x: &El) -> bool {
    let target = if x.local() == "AlternateContent" {
        match x.child("Choice") {
            Some(c) => c,
            None => return false,
        }
    } else {
        x
    };
    let (mut anchor, mut inline) = (false, false);
    target.walk(&mut |e| match e.local() {
        "anchor" => anchor = true,
        "inline" => inline = true,
        _ => {}
    });
    anchor && !inline
}

/// The sub-reason of run content the editor refuses.
fn run_detail(local: &str) -> &'static str {
    match local {
        "br" => "run-line-break",
        "cr" => "run-carriage-return",
        "sym" => "run-symbol",
        "noBreakHyphen" => "run-no-break-hyphen",
        "softHyphen" => "run-soft-hyphen",
        "ptab" => "run-position-tab",
        "ruby" => "run-ruby",
        "annotationRef" => "run-annotation-ref",
        "separator" | "continuationSeparator" => "run-note-separator",
        "pgNum" | "dayShort" | "monthShort" | "yearShort" | "dayLong" | "monthLong"
        | "yearLong" => "run-date-page-element",
        _ => "run-other-content",
    }
}

/// The sub-reason of paragraph content the editor refuses.
fn inline_detail(local: &str) -> &'static str {
    match local {
        "smartTag" => "inline-smart-tag",
        "customXml" => "inline-custom-xml",
        "dir" | "bdo" => "inline-bidi",
        "oMath" | "oMathPara" => "inline-math",
        "subDoc" => "inline-subdoc",
        _ => "inline-other-content",
    }
}

/// Checks the content of a paragraph or of an inline wrapper in it (`depth` > 0).
pub(super) fn check_inline(c: &El, depth: usize, mode: Mode) -> Result<(), ParaRefusal> {
    if depth > MAX_DEPTH {
        return Err(ParaRefusal::Unsupported("inline-too-deep"));
    }
    for x in c.els() {
        match x.local() {
            "pPr" if depth == 0 && mode == Mode::Strict && tracked_props(x) => {
                return Err(ParaRefusal::Tracked)
            }
            "pPr" if depth == 0 => {}
            // A wrapper's own properties.
            "smartTagPr" | "customXmlPr" if depth > 0 => {}
            "r" => check_run(x, mode)?,
            l if MARKERS.contains(&l) => {}
            "hyperlink" | "smartTag" | "customXml" | "dir" | "bdo" | "fldSimple" => {
                check_inline(x, depth + 1, mode)?
            }
            "sdt" => {
                if let Some(r) = super::para_atoms::sdt_refusal(x) {
                    return Err(r);
                }
                if let Some(content) = x.child("sdtContent") {
                    check_inline(content, depth + 1, mode)?;
                }
            }
            // Math is kept as it is; text is typed around it.
            "oMath" | "oMathPara" => {}
            "ins" | "moveTo" if mode == Mode::Tracked => check_inline(x, depth + 1, mode)?,
            "del" | "moveFrom" if mode == Mode::Tracked => {
                check_inline(x, depth + 1, Mode::Deleted)?
            }
            "moveFromRangeStart" | "moveFromRangeEnd" | "moveToRangeStart" | "moveToRangeEnd"
                if mode != Mode::Strict => {}
            "ins" | "del" | "moveFrom" | "moveTo" | "moveFromRangeStart" | "moveFromRangeEnd"
            | "moveToRangeStart" | "moveToRangeEnd" => return Err(ParaRefusal::Tracked),
            other => return Err(ParaRefusal::Unsupported(inline_detail(other))),
        }
    }
    Ok(())
}
