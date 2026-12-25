//! Lists from the Word page view: bullets, numbering and the list level of the
//! paragraphs a selection touches. Bullets and numbering toggle as the format bar's do
//! ([`super::owner_format`], `w:numPr` with `w:ilvl` and `w:numId`); a document that defines
//! no list of the kind gets one: `list_num_for` reuses the document's matching `w:num`, or
//! adds a nine-level `w:abstractNum` and its `w:num` to `numbering.xml`, and creates that part
//! with its relationship and content type when the file has none. Bullet levels cycle
//! •, ◦, ▪ and numbered levels 1. a. i., each level one step deeper (720 twips, hanging 360).
//!
//! Indent and outdent move a list paragraph one level (0–8) and keep its `w:numId`; paragraphs
//! outside a list are skipped, and a span with nothing to move is refused as no change.

use crate::verifier::xml::El;
use serde::Deserialize;

use super::apply::list_nums;
use super::build::set_ppr;
use super::list_kinds::{numbering_part, nums_of_kind, NumberKind};
use super::owner_format::{
    format_span, list_kind, para_fmt, para_ref, paths, style_sheet, FormatChange, Formatted, Span,
};
use super::para_edit::{check_content, inspect, ParaError, ParaRefusal};
use super::para_split::{at_mut, done};
use super::revise::ensure_ppr;
use super::{Document, NS_W};
use crate::docx_layout::props::ParaFmt;
use crate::opc::{insert_ordered, relative_target, EResult};

/// The deepest list level (Word's nine levels, 0–8).
pub const MAX_LEVEL: u32 = 8;
const CT_NUMBERING: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml";

/// One list action of the format bar or the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ListAction {
    /// Bullets on, or off when every paragraph already has them.
    Bullet,
    /// Numbering on, or off when every paragraph already has it.
    Number,
    /// Takes the paragraphs out of their list.
    Clear,
    /// One level deeper.
    Indent,
    /// One level up.
    Outdent,
}

fn bullet_level(i: u32) -> El {
    El::new("w:lvl")
        .with_attr("w:ilvl", &i.to_string())
        .with_child(El::new("w:start").with_attr("w:val", "1"))
        .with_child(El::new("w:numFmt").with_attr("w:val", "bullet"))
        .with_child(El::new("w:lvlText").with_attr("w:val", ["•", "◦", "▪"][(i % 3) as usize]))
        .with_child(El::new("w:lvlJc").with_attr("w:val", "left"))
        .with_child(
            El::new("w:pPr").with_child(
                El::new("w:ind")
                    .with_attr("w:left", &(720 * (i + 1)).to_string())
                    .with_attr("w:hanging", "360"),
            ),
        )
        .with_child(
            El::new("w:rPr").with_child(
                El::new("w:rFonts")
                    .with_attr("w:ascii", "Arial")
                    .with_attr("w:hAnsi", "Arial")
                    .with_attr("w:cs", "Arial")
                    .with_attr("w:hint", "default"),
            ),
        )
}

/// AMBA's own nine bullet levels as the `w:abstractNum` `id`.
pub(crate) fn bullet_abstract(id: u32) -> El {
    (0..=MAX_LEVEL).fold(
        El::new("w:abstractNum")
            .with_attr("w:abstractNumId", &id.to_string())
            .with_child(El::new("w:multiLevelType").with_attr("w:val", "hybridMultilevel")),
        |a, i| a.with_child(bullet_level(i)),
    )
}

pub(super) fn max_id(root: &El, child: &str, attr_name: &str) -> u32 {
    root.els()
        .filter(|e| e.local() == child)
        .filter_map(|e| super::attr(e, attr_name).and_then(|v| v.parse::<u32>().ok()))
        .max()
        .unwrap_or(0)
}

/// The `numId` of a list of `kind` (`bullet` or `number`): the document's own, else a new one.
pub(super) fn list_num_for(
    doc: &mut Document,
    kind: &str,
) -> Result<(String, Option<NumPart>), ParaError> {
    let bullet = kind == "bullet";
    let (b, n) = list_nums(doc)?;
    if let Some(id) = if bullet { b } else { n } {
        return Ok((id, None));
    }
    let def = if bullet {
        Def::Bullet
    } else {
        Def::Kind(NumberKind::Decimal)
    };
    add_list(doc, def)
}

/// The `numId` of a numbered list of `kind`: the document's own definition of that kind (no
/// duplicate is added), else a new one.
pub(super) fn list_num_for_kind(
    doc: &mut Document,
    kind: NumberKind,
) -> Result<(String, Option<NumPart>), ParaError> {
    if let Some(part) = numbering_part(doc) {
        if let Some(id) = nums_of_kind(&doc.doc(&part)?.root, kind).into_iter().next() {
            return Ok((id, None));
        }
    }
    add_list(doc, Def::Kind(kind))
}

/// A list definition `add_list` writes.
enum Def {
    Bullet,
    Kind(NumberKind),
}

/// Creates an empty numbering part with its relationship and content type.
pub(super) fn create_part(doc: &mut Document) -> EResult<String> {
    let main = doc.main.clone();
    let name = if doc.has_part("word/numbering.xml") {
        doc.next_part("word/numbering", ".xml").1
    } else {
        "word/numbering.xml".to_string()
    };
    doc.put_new(&name, El::new("w:numbering").with_attr("xmlns:w", NS_W));
    doc.add_rel(&main, "numbering", &relative_target(&main, &name))?;
    doc.add_content_type(&name, CT_NUMBERING)?;
    Ok(name)
}

/// Adds a nine-level `w:abstractNum` and its `w:num` (creating `numbering.xml` when missing).
fn add_list(doc: &mut Document, def: Def) -> Result<(String, Option<NumPart>), ParaError> {
    let existing = numbering_part(doc);
    let created = existing.is_none();
    let part = match existing {
        Some(p) => p,
        None => create_part(doc)?,
    };
    let root = &mut doc.doc(&part)?.root;
    let abs_id = max_id(root, "abstractNum", "abstractNumId") + 1;
    let num_id = max_id(root, "num", "numId") + 1;
    let abs = match def {
        Def::Kind(k) => k.abstract_num(abs_id),
        Def::Bullet => bullet_abstract(abs_id),
    };
    insert_ordered(root, abs, &["num", "numIdMacAtCleanup"]);
    let num = El::new("w:num")
        .with_attr("w:numId", &num_id.to_string())
        .with_child(El::new("w:abstractNumId").with_attr("w:val", &abs_id.to_string()));
    insert_ordered(root, num, &["numIdMacAtCleanup"]);
    doc.touch(&part);
    doc.styles = None;
    Ok((
        num_id.to_string(),
        Some(NumPart {
            name: part,
            created,
        }),
    ))
}

/// The `numId` a numbered list started on a paragraph takes: the previous paragraph's own when
/// it is in a numbered list (the list continues), else a new `w:num` on the same abstract
/// definition with `w:startOverride` 1, so the numbers restart at 1. `base` is the id
/// `list_num_for` found.
pub(super) fn numbered_start(
    doc: &mut Document,
    base: String,
    prev: Option<&ParaFmt>,
) -> Result<(String, Option<NumPart>), ParaError> {
    let styles = doc.styles()?.clone();
    if let Some((id, _)) = prev.and_then(|p| p.num.clone()) {
        if prev.is_some_and(|p| list_kind(&styles, p) == "number") {
            return Ok((id, None));
        }
    }
    let Some(abs) = styles.nums.get(&base).cloned() else {
        return Ok((base, None));
    };
    let main = doc.main.clone();
    let rels = doc.rels_of(&main)?;
    let Some(part) = rels
        .into_iter()
        .find(|r| r.kind == "numbering" && !r.external && doc.has_part(&r.target))
        .map(|r| r.target)
    else {
        return Ok((base, None));
    };
    let root = &mut doc.doc(&part)?.root;
    let id = max_id(root, "num", "numId") + 1;
    let num = El::new("w:num")
        .with_attr("w:numId", &id.to_string())
        .with_child(El::new("w:abstractNumId").with_attr("w:val", &abs))
        .with_child(
            El::new("w:lvlOverride")
                .with_attr("w:ilvl", "0")
                .with_child(El::new("w:startOverride").with_attr("w:val", "1")),
        );
    insert_ordered(root, num, &["numIdMacAtCleanup"]);
    doc.touch(&part);
    doc.styles = None;
    Ok((
        id.to_string(),
        Some(NumPart {
            name: part,
            created: false,
        }),
    ))
}

/// The numbering part a list action wrote, for the edit's declared scope.
pub(super) struct NumPart {
    name: String,
    /// The part (with its relationship and content type) did not exist before.
    created: bool,
}

/// Declares the numbering part `list_num_for` wrote, so the gate accepts exactly that change.
pub(super) fn declare(scope: &mut super::ops::DocScope, part: Option<NumPart>) {
    if let Some(p) = part {
        if p.created {
            scope.new_parts.insert(p.name);
        } else {
            scope.stories.insert(p.name);
        }
    }
}

fn set_level(p: &mut El, num_id: &str, level: u32) {
    let np = El::new("w:numPr")
        .with_child(El::new("w:ilvl").with_attr("w:val", &level.to_string()))
        .with_child(El::new("w:numId").with_attr("w:val", num_id));
    set_ppr(ensure_ppr(p), "numPr", Some(np));
}

/// Moves the list paragraphs of `span` one level deeper or up.
fn change_level(input: &[u8], span: &Span, deeper: bool) -> Result<Formatted, ParaError> {
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.content_blocks()?;
    let paths = paths(&mut doc, span)?;
    let styles = doc.styles()?.clone();
    let (mut sheet, _) = style_sheet(&mut doc)?;
    let n = paths.len();
    let mut fmts = Vec::with_capacity(n);
    for (k, path) in paths.iter().enumerate() {
        let p = para_ref(&mut doc, path)?;
        if k == 0 {
            inspect(p, &span.from_text)?;
        }
        if k == n - 1 {
            inspect(p, &span.to_text)?;
        }
        check_content(p)?;
        fmts.push(para_fmt(&mut sheet, p).0);
    }
    let para_n = if n > 1 && span.to_offset == 0 {
        n - 1
    } else {
        n
    };
    let mut changed = false;
    for (path, pf) in paths.iter().zip(&fmts).take(para_n) {
        if list_kind(&styles, pf) == "none" {
            continue;
        }
        let Some((id, level)) = pf.num.clone() else {
            continue;
        };
        let next = if deeper {
            (level + 1).min(MAX_LEVEL)
        } else {
            level.saturating_sub(1)
        };
        if next == level {
            continue;
        }
        let block = doc.block_mut(path[0])?;
        set_level(at_mut(block, &path[1..])?, &id, next);
        changed = true;
    }
    if !changed {
        return Err(ParaRefusal::NoChange.into());
    }
    let what = if n == 1 {
        format!("paragraph {}", span.from + 1)
    } else {
        format!("paragraphs {}–{}", span.from + 1, span.to + 1)
    };
    let verb = if deeper { "indented" } else { "outdented" };
    let mut edited = done(
        &mut doc,
        blocks_before,
        format!("{verb} the list of {what}"),
    )?;
    edited.bytes = doc.save()?;
    Ok(Formatted { edited })
}

/// Applies a list `action` to `span` of the document `input`.
pub fn list_edit(input: &[u8], span: &Span, action: ListAction) -> Result<Formatted, ParaError> {
    let list = match action {
        ListAction::Indent => return change_level(input, span, true),
        ListAction::Outdent => return change_level(input, span, false),
        ListAction::Bullet => "bullet",
        ListAction::Number => "number",
        ListAction::Clear => "none",
    };
    format_span(
        input,
        span,
        &FormatChange {
            list: Some(list.into()),
            ..Default::default()
        },
    )
}

#[cfg(test)]
#[path = "owner_list_tests.rs"]
mod tests;
