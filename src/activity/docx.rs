//! docx intent (from the op batch), resolution against the document, and applied targets
//! (from the gate's [`DocScope`]).

use serde_json::Value;

use super::{clip, BlockSpan, FileKind, SummaryKey as K, Target, TargetSet};
use crate::docx::ops::{DocScope, Op, Target as DocTarget};
use crate::docx::select::{self, ParaSel};
use crate::docx::Document;

fn t(key: K) -> Target {
    Target::new(FileKind::Docx, key)
}

/// The selector of a [`ParaSel`] as summary args, and its block when it names one.
fn sel(mut tg: Target, s: &ParaSel) -> Target {
    if let Some(b) = s.block {
        tg = tg.arg("block", b);
        tg.paragraphs = Some(BlockSpan::new(b as u32, b as u32));
    }
    if let Some(h) = &s.heading {
        tg = tg.arg("heading", clip(h));
    }
    if let Some(a) = &s.anchor {
        tg = tg.arg("anchor", clip(a));
    }
    if let Some(b) = &s.bookmark {
        tg = tg.arg("bookmark", b.clone());
    }
    if let Some(c) = &s.content_control {
        tg = tg.arg("contentControl", c.clone());
    }
    if let Some(o) = s.occurrence {
        tg = tg.arg("occurrence", o);
    }
    tg
}

fn format_target(mut tg: Target, target: &DocTarget) -> Target {
    match target {
        DocTarget::Block(b) => {
            tg.paragraphs = Some(BlockSpan::new(*b as u32, *b as u32));
            tg
        }
        DocTarget::Blocks(a, b) => {
            tg.paragraphs = Some(BlockSpan::new(*a as u32, *b as u32));
            tg
        }
        DocTarget::Heading {
            heading,
            occurrence,
        } => {
            tg = tg.arg("heading", clip(heading)).arg("section", true);
            match occurrence {
                Some(o) => tg.arg("occurrence", *o),
                None => tg,
            }
        }
        DocTarget::Body => tg.arg("body", true),
    }
}

fn kinds(pairs: &[(&'static str, bool)]) -> Vec<&'static str> {
    pairs
        .iter()
        .filter(|(_, on)| *on)
        .map(|(k, _)| *k)
        .collect()
}

#[derive(Default)]
struct Run {
    out: Vec<Target>,
}

impl Run {
    /// Moves earlier block spans for `n` blocks inserted at 1-based `at` (or deleted from it).
    fn shift(&mut self, at: u32, n: u32, insert: bool) {
        let mut gone = vec![];
        for (i, tg) in self.out.iter_mut().enumerate() {
            let Some(s) = tg.paragraphs else { continue };
            let r = super::ranges::Rect::rows(s.from, s.to).shift(
                super::ranges::Axis::Row,
                at,
                n,
                insert,
            );
            match r {
                Some(r) => tg.paragraphs = Some(BlockSpan::new(r.r1, r.r2)),
                None => gone.push(i),
            }
        }
        for i in gone.into_iter().rev() {
            self.out.remove(i);
        }
    }

    /// Earlier block numbers can no longer be trusted (an op moved blocks by an amount only
    /// the document knows): drop them, keep the summaries.
    fn lose_numbering(&mut self) {
        for tg in &mut self.out {
            tg.paragraphs = None;
        }
    }
}

/// Where a docx op batch will land. Block numbers come from the ops (`{"block"}`,
/// `{"blocks"}`, `before_block`); places named by content (heading, anchor, bookmark,
/// content control, a table number, the body) are left in `summary.args` with
/// `paragraphs: null` for [`resolve_docx`]. See the [module docs](super) for conventions.
pub fn intent_docx(ops: &[Op]) -> TargetSet {
    let mut run = Run::default();
    for op in ops {
        intent_one(&mut run, op);
    }
    let mut set = TargetSet {
        targets: run.out,
        collapsed: false,
    };
    set.normalize();
    set
}

fn intent_one(run: &mut Run, op: &Op) {
    let tg = match op {
        Op::ReplaceText {
            find,
            replace,
            within,
            all,
            occurrence,
            paragraph,
            ..
        } => {
            let mut tg = t(K::ReplaceText)
                .arg("find", clip(find))
                .arg("replace", clip(replace))
                .arg("in", within.clone())
                .arg("all", *all);
            if let Some(o) = occurrence {
                tg = tg.arg("occurrence", *o);
            }
            match paragraph {
                Some(p) => sel(tg, p),
                None => tg,
            }
        }
        Op::SetText { target, .. } => sel(t(K::SetText), target),
        Op::InsertBlocks {
            target,
            position,
            blocks,
        } => {
            let n = blocks.len() as u32;
            let pos = position
                .clone()
                .unwrap_or_else(|| if target.is_empty() { "end" } else { "after" }.to_string());
            let mut tg = sel(t(K::InsertBlocks), target)
                .arg("n", n)
                .arg("position", pos.clone());
            let at = match (target.block, pos.as_str()) {
                (Some(b), "before") => Some(b as u32),
                (Some(b), _) => Some(b as u32 + 1),
                (None, "start") if target.is_empty() => Some(1),
                // At the end nothing earlier moves; the new blocks' numbers are in the file.
                (None, "end") if target.is_empty() => None,
                _ => {
                    run.lose_numbering();
                    None
                }
            };
            tg.paragraphs = None;
            if let (Some(at), true) = (at, n > 0) {
                run.shift(at, n, true);
                tg.paragraphs = Some(BlockSpan::new(at, at + n - 1));
            }
            tg
        }
        Op::DeleteBlocks { target, count } => {
            let n = *count as u32;
            let mut tg = sel(t(K::DeleteBlocks), target).arg("n", n);
            match target.block {
                Some(b) if n > 0 => {
                    run.shift(b as u32, n, false);
                    tg.paragraphs = Some(BlockSpan::new(b as u32, b as u32 + n - 1));
                }
                _ => run.lose_numbering(),
            }
            tg
        }
        Op::ReplaceSection {
            heading,
            occurrence,
            blocks,
        } => {
            run.lose_numbering();
            let tg = t(K::ReplaceSection)
                .arg("heading", clip(heading))
                .arg("section", true)
                .arg("n", blocks.len());
            match occurrence {
                Some(o) => tg.arg("occurrence", *o),
                None => tg,
            }
        }
        Op::ReplaceBody { blocks } => {
            run.lose_numbering();
            t(K::ReplaceBody).arg("body", true).arg("n", blocks.len())
        }
        Op::SetStyle { target, style } => {
            sel(t(K::ParagraphStyle), target).arg("style", style.clone())
        }
        Op::SetCell {
            table, row, col, ..
        } => t(K::EditTable)
            .arg("table", *table)
            .arg("row", *row)
            .arg("col", *col),
        Op::SetTable { table, rows, .. } => {
            t(K::EditTable).arg("table", *table).arg("rows", rows.len())
        }
        Op::AddTableRows {
            table, rows, after, ..
        } => {
            let tg = t(K::AddTableRows).arg("table", *table).arg("n", rows.len());
            match after {
                Some(a) => tg.arg("after", *a),
                None => tg,
            }
        }
        Op::DeleteTableRows { table, from, count } => t(K::DeleteTableRows)
            .arg("table", *table)
            .arg("from", *from)
            .arg("n", *count),
        Op::SetHeader { ty, section, .. } | Op::SetFooter { ty, section, .. } => {
            let part = if matches!(op, Op::SetHeader { .. }) {
                "header"
            } else {
                "footer"
            };
            let mut tg = t(K::HeaderFooter).arg("part", part);
            if let Some(s) = section {
                tg = tg.arg("section", *s);
            }
            if let Some(ty) = ty {
                tg = tg.arg("type", ty.clone());
            }
            tg
        }
        Op::UpdateFields {} => t(K::UpdateFields),
        Op::SetPage {
            section,
            orientation,
            ..
        } => {
            let mut tg = t(K::PageSetup);
            if let Some(s) = section {
                tg = tg.arg("section", *s);
            }
            if let Some(o) = orientation {
                tg = tg.arg("orientation", o.clone());
            }
            tg
        }
        Op::FormatParagraphs {
            target,
            align,
            space_before_pt,
            space_after_pt,
            line,
            indent_mm,
            keep_next,
            keep_lines,
            page_break_before,
        } => {
            let k = kinds(&[
                ("align", align.is_some()),
                ("spaceBefore", space_before_pt.is_some()),
                ("spaceAfter", space_after_pt.is_some()),
                ("line", line.is_some()),
                ("indent", indent_mm.is_some()),
                ("keepNext", keep_next.is_some()),
                ("keepLines", keep_lines.is_some()),
                ("pageBreakBefore", page_break_before.is_some()),
            ]);
            format_target(t(K::FormatParagraphs).arg("kinds", k), target)
        }
        Op::FormatRuns {
            target,
            size_pt,
            font,
            bold,
            italic,
            underline,
            color,
        } => {
            let k = kinds(&[
                ("size", size_pt.is_some()),
                ("font", font.is_some()),
                ("bold", bold.is_some()),
                ("italic", italic.is_some()),
                ("underline", underline.is_some()),
                ("color", color.is_some()),
            ]);
            format_target(t(K::FormatText).arg("kinds", k), target)
        }
        Op::InsertPageBreak { before_block } => {
            let at = *before_block as u32;
            run.shift(at, 1, true);
            let mut tg = t(K::PageBreak);
            tg.paragraphs = Some(BlockSpan::new(at, at));
            tg
        }
    };
    run.out.push(tg);
}

fn arg_str<'a>(tg: &'a Target, k: &str) -> Option<&'a str> {
    tg.summary.args.get(k).and_then(Value::as_str)
}

fn arg_num(tg: &Target, k: &str) -> Option<usize> {
    tg.summary
        .args
        .get(k)
        .and_then(Value::as_u64)
        .map(|n| n as usize)
}

/// Fills in `paragraphs` of a docx target whose place is named by content, from the
/// document's bytes: a heading, anchor, bookmark or content control (the block that holds
/// it; with `section: true`, the heading and its section up to the next heading of the same
/// or a higher level, as the format ops apply it), a table number (`table`, the table's
/// block) or the whole body (`body: true`).
///
/// Reads no file and writes nothing. Returns the target unchanged when it is not a docx
/// target, already has a block span, has nothing to resolve, or cannot be resolved (bytes
/// that are not a docx, a heading that is not there). Within a batch that also inserts or
/// deletes blocks, the result is exact only for the document the op runs on: pass the bytes
/// from before the write for intent, after it for applied.
pub fn resolve_docx(target: &Target, doc_bytes: &[u8]) -> Target {
    let mut out = target.clone();
    if target.kind != FileKind::Docx || target.paragraphs.is_some() {
        return out;
    }
    if let Some(span) = resolve_span(target, doc_bytes) {
        out.paragraphs = Some(span);
    }
    out
}

fn resolve_span(tg: &Target, bytes: &[u8]) -> Option<BlockSpan> {
    let args = &tg.summary.args;
    let selector = ParaSel {
        block: None,
        heading: arg_str(tg, "heading").map(str::to_string),
        anchor: arg_str(tg, "anchor").map(str::to_string),
        bookmark: arg_str(tg, "bookmark").map(str::to_string),
        content_control: arg_str(tg, "contentControl").map(str::to_string),
        occurrence: arg_num(tg, "occurrence"),
    };
    let body = args.get("body").and_then(Value::as_bool) == Some(true);
    let table = arg_num(tg, "table");
    if selector.is_empty() && !body && table.is_none() {
        return None;
    }
    // A clipped argument (…) no longer matches the document's text.
    if [&selector.heading, &selector.anchor]
        .iter()
        .any(|s| s.as_deref().is_some_and(|x| x.ends_with('…')))
    {
        return None;
    }
    let mut doc = Document::open(bytes.to_vec()).ok()?;
    if body {
        let n = doc.content_blocks().ok()? as u32;
        return (n > 0).then(|| BlockSpan::new(1, n));
    }
    if let Some(n) = table.filter(|_| selector.is_empty()) {
        let block = doc
            .body()
            .ok()?
            .els()
            .enumerate()
            .filter(|(_, e)| e.local() == "tbl")
            .nth(n.checked_sub(1)?)?
            .0 as u32;
        return Some(BlockSpan::new(block + 1, block + 1));
    }
    let loc = select::find(&mut doc, &selector).ok()?;
    let start = loc.block as u32 + 1;
    let section = args.get("section").and_then(Value::as_bool) == Some(true);
    if section && selector.heading.is_some() && loc.path.is_empty() {
        let styles = doc.styles().ok()?.clone();
        let end = select::section_end(doc.body().ok()?, loc.block, &styles) as u32;
        return Some(BlockSpan::new(start, end.max(start)));
    }
    Some(BlockSpan::new(start, start))
}

/// Where a docx edit landed, from the [`DocScope`] the engine filled for the gate, and the
/// body's content block count after the edit (`DocEdited::blocks_after`).
///
/// Blocks are the written document's: runs of new or changed blocks (`changed_blocks`), a
/// `delete_blocks` span of one block where removed blocks were (the block that now follows
/// them), header/footer parts, page setup and field refresh. The scope does not record which
/// op changed what, so the keys are the `changed_*` family, not the op's own key.
pub fn applied_docx(scope: &DocScope, blocks_after: usize) -> TargetSet {
    let limit = blocks_after as u32;
    let mut out: Vec<Target> = vec![];
    let mut runs: Vec<BlockSpan> = vec![];
    for (i, origin) in scope.body_map.iter().enumerate() {
        let b = i as u32 + 1;
        if b > limit {
            break;
        }
        let touched = match origin {
            None => true,
            Some(o) => scope.changed.contains(o),
        };
        if !touched {
            continue;
        }
        match runs.last_mut() {
            Some(s) if s.to + 1 == b => s.to = b,
            _ => runs.push(BlockSpan::new(b, b)),
        }
    }
    for s in runs {
        let mut tg = t(K::ChangedBlocks).arg("n", s.to - s.from + 1);
        if scope.tracked {
            tg = tg.arg("tracked", true);
        }
        tg.paragraphs = Some(s);
        out.push(tg);
    }
    // Original blocks that no output block comes from were deleted; place each run of them
    // at the output block that follows.
    let kept: std::collections::BTreeSet<usize> =
        scope.body_map.iter().flatten().copied().collect();
    let mut deleted: Vec<(u32, u32)> = vec![]; // (output position, count)
    for &o in scope.changed.iter().filter(|o| !kept.contains(o)) {
        let pos = scope
            .body_map
            .iter()
            .position(|x| x.is_some_and(|x| x > o))
            .unwrap_or(scope.body_map.len()) as u32
            + 1;
        let pos = pos.min(limit.max(1));
        match deleted.last_mut() {
            Some((p, n)) if *p == pos => *n += 1,
            _ => deleted.push((pos, 1)),
        }
    }
    for (pos, n) in deleted {
        let mut tg = t(K::DeleteBlocks).arg("n", n);
        tg.paragraphs = Some(BlockSpan::new(pos, pos));
        out.push(tg);
    }
    let parts: Vec<&String> = scope
        .stories
        .iter()
        .chain(scope.new_parts.iter().filter(|p| {
            let l = p.to_ascii_lowercase();
            l.contains("header") || l.contains("footer")
        }))
        .collect();
    if !parts.is_empty() || scope.title_page {
        out.push(t(K::HeaderFooter).arg("parts", serde_json::to_value(parts).unwrap_or_default()));
    }
    if !scope.page_setup.is_empty() {
        out.push(t(K::PageSetup));
    }
    if scope.update_fields {
        out.push(t(K::UpdateFields));
    }
    let mut set = TargetSet {
        targets: out,
        collapsed: false,
    };
    set.normalize();
    set
}
