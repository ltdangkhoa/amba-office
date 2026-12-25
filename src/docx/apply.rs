//! Applies a `document_edit` op batch to a [`Document`], recording the declared scope.
//! Block ops (insert, delete, sections, body, styles) live in `apply_blocks`, page setup in
//! `page`, formatting of existing content and page breaks in `format`.

use std::cell::RefCell;

use crate::verifier::xml::{El, Node};

use super::build::{BlockSpec, Ctx, ParaSpec};
use super::new_lists::{drop_unused, Lists};
use super::ops::{DocScope, Limit, Op};
use super::replace::{replace_children, replace_in};
use super::select::{self, at_loc, Loc, ParaSel};
use super::text::{self, at_path_mut, base_rpr, build_runs, para_text, set_text};
use super::{attr, hf, p_style, table, Document};
use crate::opc::EResult;

#[path = "apply_blocks.rs"]
mod blocks;

#[derive(Debug, Clone, Default)]
pub struct ApplyOptions {
    pub track_changes: bool,
    /// Author of the tracked changes, checked with
    /// [`check_author`](crate::gate_docx::check_author) when `track_changes` is set.
    pub author: String,
    /// ISO 8601 date of the revisions (`2026-10-10T09:30:00Z`).
    pub date: String,
    pub limit: Option<Limit>,
    /// Image files new content may use (path as given, bytes).
    pub media: std::sync::Arc<Vec<(String, Vec<u8>)>>,
}

pub(crate) struct Run<'a> {
    pub doc: &'a mut Document,
    pub scope: DocScope,
}

/// List definitions the document uses most (bullet, numbered), else the first defined.
pub(crate) fn list_nums(doc: &mut Document) -> EResult<(Option<String>, Option<String>)> {
    let styles = doc.styles()?.clone();
    let body = doc.body()?;
    type Counts = Vec<(String, usize)>;
    let (mut bullets, mut numbers): (Counts, Counts) = (vec![], vec![]);
    for (_, p) in select::paragraphs(body) {
        let direct = p
            .child("pPr")
            .and_then(|x| x.child("numPr"))
            .and_then(|n| super::child_val(n, "numId"));
        let Some(id) =
            direct.or_else(|| p_style(p).and_then(|s| styles.style_num(&s)).map(|x| x.0))
        else {
            continue;
        };
        if id == "0" || !styles.nums.contains_key(&id) {
            continue;
        }
        let list = if styles.is_bullet(&id, 0) {
            &mut bullets
        } else {
            &mut numbers
        };
        match list.iter_mut().find(|x| x.0 == id) {
            Some(x) => x.1 += 1,
            None => list.push((id, 1)),
        }
    }
    let most = |v: &Vec<(String, usize)>| v.iter().max_by_key(|x| x.1).map(|x| x.0.clone());
    let any = |bullet: bool| {
        styles
            .nums
            .keys()
            .find(|id| styles.num_format(id, 0).is_some() && styles.is_bullet(id, 0) == bullet)
            .cloned()
    };
    Ok((
        most(&bullets).or_else(|| any(true)),
        most(&numbers).or_else(|| any(false)),
    ))
}

/// Builds the content context: styles, peer paragraphs, lists, text width. Lists the content
/// adds are written and declared.
pub(crate) fn with_ctx<T>(
    doc: &mut Document,
    peers: Vec<El>,
    default_style: Option<String>,
    lists: Option<Lists>,
    scope: &mut DocScope,
    f: impl FnOnce(&Ctx) -> EResult<T>,
) -> EResult<T> {
    let styles = doc.styles()?.clone();
    let sect = match doc.final_sect()? {
        Some(i) => Some(doc.block(i)?.clone()),
        None => None,
    };
    let media = doc.media.clone();
    let ctx = Ctx {
        peers,
        lists: RefCell::new(lists),
        default_style,
        media: &media,
        ..Ctx::new(&styles, super::build::text_width(sect.as_ref()))
    };
    let out = f(&ctx)?;
    if let Some(lists) = ctx.lists.into_inner() {
        lists.write(doc, scope)?;
    }
    Ok(out)
}

impl Run<'_> {
    fn note_update(&mut self, needs: bool) -> EResult<()> {
        if needs && self.doc.set_update_fields()? {
            self.scope.update_fields = true;
        }
        Ok(())
    }

    /// Paragraph locations (body, then each header/footer part) whose text contains `find`.
    #[allow(clippy::too_many_arguments)]
    fn replace_text(
        &mut self,
        find: &str,
        repl: &str,
        within: &str,
        all: bool,
        occurrence: Option<usize>,
        para: Option<&ParaSel>,
        clear: bool,
    ) -> EResult<String> {
        if find.is_empty() {
            return Err("'find' must not be empty".into());
        }
        if !matches!(within, "all" | "body" | "headers_footers") {
            return Err(format!(
                "'in' must be all, body or headers_footers, not '{within}'"
            ));
        }
        let mut skip = occurrence.map(|n| n.saturating_sub(1)).unwrap_or(0);
        let mut max = if occurrence.is_some() || !all {
            1
        } else {
            usize::MAX
        };
        let (mut done, mut crossed) = (0, 0);
        let mut rev = self.doc.rev.take();
        let only = match para {
            Some(sel) if !sel.is_empty() => Some(select::find(self.doc, sel)?),
            _ => None,
        };
        if within != "headers_footers" {
            let locs: Vec<Loc> = select::paragraphs(self.doc.body()?)
                .into_iter()
                .filter(|(l, p)| {
                    only.as_ref().is_none_or(|o| o == l) && para_text(p).contains(find)
                })
                .map(|(l, _)| l)
                .collect();
            for l in locs {
                if max == 0 {
                    break;
                }
                let b = self.doc.block_mut(l.block)?;
                let p = at_path_mut(b, &l.path);
                let (d, c) = replace_in(p, find, repl, &mut skip, &mut max, clear, rev.as_mut());
                done += d;
                crossed += c;
            }
        }
        if within != "body" && only.is_none() {
            let parts: Vec<String> = self
                .doc
                .story_parts()?
                .into_iter()
                .filter(|(k, _)| k == "header" || k == "footer")
                .map(|(_, p)| p)
                .collect();
            for part in parts {
                if max == 0 || !self.doc.has_part(&part) {
                    continue;
                }
                let root = &self.doc.doc(&part)?.root;
                let locs: Vec<Loc> = select::paragraphs(root)
                    .into_iter()
                    .filter(|(_, p)| para_text(p).contains(find))
                    .map(|(l, _)| l)
                    .collect();
                if locs.is_empty() {
                    continue;
                }
                let root = &mut self.doc.doc(&part)?.root;
                let mut n = 0;
                for l in locs {
                    let Some(b) = super::nth_el_mut(root, l.block) else {
                        continue;
                    };
                    let p = at_path_mut(b, &l.path);
                    let (d, c) =
                        replace_in(p, find, repl, &mut skip, &mut max, clear, rev.as_mut());
                    n += d;
                    crossed += c;
                }
                if n > 0 {
                    done += n;
                    self.doc.touch(&part);
                    self.scope.stories.insert(part);
                }
            }
        }
        self.doc.rev = rev;
        if done == 0 {
            return Err(if crossed > 0 {
                format!("'{find}' occurs only across a hyperlink, field or content-control boundary; edit that paragraph with set_text")
            } else if skip > 0 {
                format!(
                    "occurrence {} of '{find}' does not exist",
                    occurrence.unwrap_or(1)
                )
            } else {
                format!(
                    "'{find}' not found{}",
                    if within == "all" { "" } else { " there" }
                )
            });
        }
        Ok(format!("replaced {done} occurrence(s) of '{}'", clip(find)))
    }

    /// Replaces the text of a paragraph, a content control or a bookmark's range.
    fn set_text(
        &mut self,
        sel: &ParaSel,
        text: Option<&str>,
        runs: Option<&[text::RunSpec]>,
        clear: bool,
    ) -> EResult<String> {
        let base_of = |e: &El| {
            if clear {
                text::clear_marks(base_rpr(e))
            } else {
                base_rpr(e)
            }
        };
        let loc = select::find(self.doc, sel)?;
        let styles = self.doc.styles()?.clone();
        let target = at_loc(self.doc.body()?, &loc)
            .cloned()
            .ok_or("target not found")?;
        let specs: Vec<text::RunSpec> = match (text, runs) {
            (_, Some(r)) => r.to_vec(),
            (Some(t), None) => vec![text::RunSpec::Text(t.to_string())],
            (None, None) => return Err("give 'text' or 'runs'".into()),
        };
        let mut rev = self.doc.rev.take();
        let mut needs = false;
        let res = (|| -> EResult<String> {
            let b = self.doc.block_mut(loc.block)?;
            let el = at_path_mut(b, &loc.path);
            match el.local() {
                "sdt" => {
                    if let Some(pr) = el.child_mut("sdtPr") {
                        pr.children
                            .retain(|n| !matches!(n, Node::El(e) if e.local() == "showingPlcHdr"));
                    }
                    let content = el
                        .child_mut("sdtContent")
                        .ok_or("content control without content")?;
                    let block_level = content
                        .els()
                        .any(|e| matches!(e.local(), "p" | "tbl" | "sdt"));
                    if block_level {
                        let first = content
                            .children
                            .iter()
                            .position(|n| matches!(n, Node::El(e) if e.local() == "p"))
                            .ok_or("the content control holds no paragraph")?;
                        let rest: Vec<usize> = content
                            .children
                            .iter()
                            .enumerate()
                            .skip(first + 1)
                            .filter(|(_, n)| matches!(n, Node::El(_)))
                            .map(|(i, _)| i)
                            .collect();
                        let Node::El(p) = &mut content.children[first] else {
                            unreachable!("paragraph")
                        };
                        let (r, u) = build_runs(&specs, base_of(p).as_ref(), &styles)?;
                        needs = u;
                        set_text(p, r, rev.as_mut());
                        for i in rest.into_iter().rev() {
                            match rev.as_mut() {
                                Some(rv) => {
                                    if let Node::El(e) = &mut content.children[i] {
                                        if e.local() == "tbl" {
                                            return Err("with track_changes a content control holding a table cannot be replaced".into());
                                        }
                                        rv.delete_block(e);
                                    }
                                }
                                None => {
                                    content.children.remove(i);
                                }
                            }
                        }
                    } else {
                        let (r, u) = build_runs(&specs, base_of(content).as_ref(), &styles)?;
                        needs = u;
                        set_text(content, r, rev.as_mut());
                    }
                    Ok("content control".into())
                }
                "p" => {
                    if let Some(name) = &sel.bookmark {
                        if let Some((s, e)) = bookmark_range(el, name) {
                            // The bookmarked text's own formatting.
                            let mut inner = crate::verifier::xml::El::new("w:p");
                            inner.children = el.children[s + 1..e].to_vec();
                            let base = base_of(&inner).or_else(|| base_of(el));
                            let (r, u) = build_runs(&specs, base.as_ref(), &styles)?;
                            needs = u;
                            if e > s + 1 {
                                replace_children(el, s + 1, e - 1, r, rev.as_mut());
                            } else {
                                let r = match rev.as_mut() {
                                    Some(rv) => vec![rv.ins(r)],
                                    None => r,
                                };
                                for (k, x) in r.into_iter().enumerate() {
                                    el.children.insert(s + 1 + k, Node::El(x));
                                }
                            }
                            return Ok(format!("bookmark '{name}'"));
                        }
                    }
                    let (r, u) = build_runs(&specs, base_of(el).as_ref(), &styles)?;
                    needs = u;
                    set_text(el, r, rev.as_mut());
                    Ok(format!("paragraph '{}'", clip(&para_text(&target))))
                }
                other => Err(format!(
                    "block {} is a {other}, not a paragraph (tables: set_cell / set_table)",
                    loc.block + 1
                )),
            }
        })();
        self.doc.rev = rev;
        let what = res?;
        self.note_update(needs)?;
        Ok(format!("set the text of {what}"))
    }

    fn with_table<T>(
        &mut self,
        n: usize,
        f: impl FnOnce(&mut El, Option<&mut super::revise::Rev>) -> EResult<T>,
    ) -> EResult<T> {
        let locs = table::tables(self.doc.body()?);
        let loc = locs.get(n.wrapping_sub(1)).cloned().ok_or_else(|| {
            format!(
                "table {n} does not exist (the document has {} tables)",
                locs.len()
            )
        })?;
        let mut rev = self.doc.rev.take();
        let res = (|| {
            let b = self.doc.block_mut(loc.block)?;
            f(at_path_mut(b, &loc.path), rev.as_mut())
        })();
        self.doc.rev = rev;
        res
    }

    fn header_footer(
        &mut self,
        kind: &str,
        text: Option<&str>,
        paras: Option<&[BlockSpec]>,
        ty: Option<&str>,
        section: Option<usize>,
    ) -> EResult<String> {
        let ty = ty.unwrap_or("default");
        let specs: Vec<BlockSpec> = match (text, paras) {
            (_, Some(p)) => p.to_vec(),
            (Some(t), None) => t
                .split('\n')
                .map(|l| {
                    BlockSpec::Para(ParaSpec {
                        text: Some(l.to_string()),
                        ..Default::default()
                    })
                })
                .collect(),
            (None, None) => return Err("give 'text' or 'paragraphs'".into()),
        };
        if specs.iter().any(|s| matches!(s, BlockSpec::Table(_))) {
            return Err("headers and footers take paragraphs only".into());
        }
        // Existing part of this section: its paragraphs give the formatting.
        let secs = hf::sections(self.doc)?;
        let sec = match section {
            Some(n) => secs.get(n.wrapping_sub(1)),
            None => secs.last(),
        };
        let existing = sec
            .and_then(|s| s.refs.iter().find(|r| r.kind == kind && r.ty == ty))
            .map(|r| r.part.clone());
        let peers: Vec<El> = match existing.as_deref().filter(|p| self.doc.has_part(p)) {
            Some(p) => select::paragraphs(&self.doc.doc(p)?.root)
                .into_iter()
                .map(|(_, e)| e.clone())
                .collect(),
            None => vec![],
        };
        let want = if kind == "header" { "Header" } else { "Footer" };
        let default_style = self.doc.styles()?.resolve(want, "paragraph").ok();
        let mut needs = false;
        let lists = Lists::of_story(self.doc, &specs, &self.scope.lists)?;
        let scope = &mut self.scope;
        let content = with_ctx(self.doc, peers, default_style, lists, scope, |ctx| {
            specs
                .iter()
                .map(|s| {
                    let (p, u) = ctx.block(s)?;
                    needs |= u;
                    Ok(p)
                })
                .collect::<EResult<Vec<El>>>()
        })?;
        let mut rev = self.doc.rev.take();
        let w = hf::write(self.doc, kind, ty, section, content, rev.as_mut());
        self.doc.rev = rev;
        let w = w?;
        if w.created {
            self.scope.new_parts.insert(w.part.clone());
        } else {
            self.scope.stories.insert(w.part.clone());
        }
        self.scope.title_page |= w.title_page;
        self.note_update(needs)?;
        Ok(format!(
            "{} {kind} ({ty}) {}",
            if w.created { "added" } else { "replaced" },
            w.part
        ))
    }

    fn one(&mut self, op: &Op) -> EResult<String> {
        match op {
            Op::ReplaceText {
                find,
                replace,
                within,
                all,
                occurrence,
                paragraph,
                clear_highlight,
            } => self.replace_text(
                find,
                replace,
                within,
                *all,
                *occurrence,
                paragraph.as_ref(),
                *clear_highlight,
            ),
            Op::SetText {
                target,
                text,
                runs,
                clear_highlight,
            } => self.set_text(target, text.as_deref(), runs.as_deref(), *clear_highlight),
            Op::InsertBlocks {
                target,
                position,
                blocks,
            } => self.insert_blocks(target, position.as_deref(), blocks),
            Op::DeleteBlocks { target, count } => self.delete_blocks(target, *count),
            Op::ReplaceSection {
                heading,
                occurrence,
                blocks,
            } => self.replace_section(heading, *occurrence, blocks),
            Op::ReplaceBody { blocks } => self.replace_body(blocks),
            Op::SetStyle { target, style } => self.set_style(target, style),
            Op::SetCell {
                table,
                row,
                col,
                text,
            } => {
                self.with_table(*table, |t, rev| table::set_cell(t, *row, *col, text, rev))?;
                Ok(format!("table {table} row {row} col {col} set"))
            }
            Op::SetTable {
                table,
                rows,
                start_row,
                start_col,
            } => {
                self.with_table(*table, |t, rev| {
                    table::set_cells(t, rows, *start_row, *start_col, rev)
                })?;
                Ok(format!(
                    "table {table}: {} row(s) written from row {start_row}",
                    rows.len()
                ))
            }
            Op::AddTableRows {
                table,
                rows,
                after,
                copy_row,
            } => {
                self.with_table(*table, |t, rev| {
                    table::add_rows(t, rows, *after, *copy_row, rev)
                })?;
                Ok(format!("table {table}: {} row(s) added", rows.len()))
            }
            Op::DeleteTableRows { table, from, count } => {
                self.with_table(*table, |t, rev| table::delete_rows(t, *from, *count, rev))?;
                Ok(format!(
                    "table {table}: {count} row(s) deleted from row {from}"
                ))
            }
            Op::SetHeader {
                text,
                paragraphs,
                ty,
                section,
            } => self.header_footer(
                "header",
                text.as_deref(),
                paragraphs.as_deref(),
                ty.as_deref(),
                *section,
            ),
            Op::SetFooter {
                text,
                paragraphs,
                ty,
                section,
            } => self.header_footer(
                "footer",
                text.as_deref(),
                paragraphs.as_deref(),
                ty.as_deref(),
                *section,
            ),
            Op::UpdateFields {} => {
                self.note_update(true)?;
                Ok("fields refresh when the document opens".into())
            }
            Op::SetPage {
                section,
                size,
                orientation,
                margins_mm,
            } => {
                let (origin, msg) = super::page::set_page(
                    self.doc,
                    *section,
                    size.as_ref(),
                    orientation.as_deref(),
                    margins_mm.as_ref(),
                )?;
                if let Some(o) = origin {
                    self.scope.page_setup.insert(o);
                }
                Ok(msg)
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
                let f = super::format::para_format(
                    align.as_deref(),
                    *space_before_pt,
                    *space_after_pt,
                    line.as_ref(),
                    indent_mm.as_ref(),
                    *keep_next,
                    *keep_lines,
                    *page_break_before,
                )?;
                self.format_paragraphs(target, &f)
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
                let f = super::format::run_format(
                    *size_pt,
                    font.as_deref(),
                    *bold,
                    *italic,
                    *underline,
                    color.as_deref(),
                )?;
                self.format_runs(target, &f)
            }
            Op::InsertPageBreak { before_block } => self.insert_page_break(*before_block),
        }
    }
}

/// Child indices of the bookmark's start and end when both sit directly in `p`.
fn bookmark_range(p: &El, name: &str) -> Option<(usize, usize)> {
    let s = p.children.iter().position(|n| matches!(n, Node::El(e) if e.local() == "bookmarkStart" && attr(e, "name") == Some(name)))?;
    let Node::El(start) = &p.children[s] else {
        return None;
    };
    let id = attr(start, "id")?.to_string();
    let e = p.children.iter().position(|n| matches!(n, Node::El(e) if e.local() == "bookmarkEnd" && attr(e, "id") == Some(id.as_str())))?;
    (e > s).then_some((s, e))
}

pub(crate) fn clip(s: &str) -> String {
    let c: String = s.chars().take(60).collect();
    if s.chars().count() > 60 {
        format!("{c}…")
    } else {
        c
    }
}

/// Checks the declared limit against what the batch changed.
fn check_limit(scope: &DocScope, limit: &Limit) -> EResult<()> {
    if let Some(allowed) = &limit.blocks {
        if let Some(b) = scope.changed.iter().find(|b| !allowed.contains(&(*b + 1))) {
            return Err(format!(
                "the ops change block {}, outside the declared scope (scope.blocks)",
                b + 1
            ));
        }
    }
    if limit.headers_footers == Some(false)
        && (!scope.stories.is_empty() || scope.new_parts.iter().any(|p| *p != scope.lists.part))
    {
        return Err(
            "the ops change headers/footers, outside the declared scope (scope.headers_footers)"
                .into(),
        );
    }
    Ok(())
}

/// Applies the ops in order; the first failure aborts the batch (nothing is written).
pub fn apply_ops(
    doc: &mut Document,
    ops: &[Op],
    opts: &ApplyOptions,
) -> EResult<(DocScope, Vec<String>)> {
    let mut author = String::new();
    if opts.track_changes {
        crate::gate_docx::check_author(&opts.author)?;
        doc.enable_tracking(&opts.author, &opts.date)?;
        author.clone_from(&opts.author);
    }
    doc.media = opts.media.clone();
    let original_blocks = doc.origin.len();
    let mut run = Run {
        doc,
        scope: DocScope {
            tracked: opts.track_changes,
            author,
            ..Default::default()
        },
    };
    let mut applied = vec![];
    for (i, op) in ops.iter().enumerate() {
        let msg = run
            .one(op)
            .map_err(|e| format!("ops[{i}] ({}): {e}", op.name()))?;
        applied.push(msg);
    }
    let mut scope = run.scope;
    drop_unused(run.doc, &mut scope)?;
    run.doc.resolve_pending(&mut scope)?;
    scope.body_map = run.doc.origin.clone();
    scope.changed = run.doc.changed.clone();
    if let Some(l) = &opts.limit {
        if l.structure == Some(false) {
            let kept = scope.body_map.iter().flatten().count();
            if kept != original_blocks || kept != scope.body_map.len() {
                return Err("the ops add or remove blocks, but the declared scope does not allow structural changes (scope.structure)".into());
            }
        }
        check_limit(&scope, l)?;
    }
    Ok((scope, applied))
}
