//! Block ops of `document_edit`: insert / delete blocks, replace a section's body or the
//! whole body (template fill), paragraph style changes. New paragraphs copy the formatting
//! of existing paragraphs of the same style (the replaced ones first, then the nearest).

use crate::verifier::xml::El;

use super::super::build::{set_ppr, BlockSpec};
use super::super::new_lists::Lists;
use super::super::revise::Rev;
use super::super::select::{self, ParaSel};
use super::super::text::{at_path_mut, para_text};
use super::super::Document;
use super::{clip, with_ctx, Run};
use crate::opc::EResult;

/// Top-level paragraphs, nearest to block `center` first.
fn peers_near(doc: &mut Document, center: usize) -> EResult<Vec<El>> {
    let mut v: Vec<(usize, El)> = doc
        .body()?
        .els()
        .enumerate()
        .filter(|(_, e)| e.local() == "p")
        .map(|(i, e)| (i.abs_diff(center), e.clone()))
        .collect();
    v.sort_by_key(|x| x.0);
    Ok(v.into_iter().map(|x| x.1).collect())
}

fn has_section_break(e: &El) -> bool {
    e.local() == "p" && e.child("pPr").and_then(|p| p.child("sectPr")).is_some()
}

impl Run<'_> {
    /// Builds blocks with peers for body block `at`, where they replace the blocks up to `end`;
    /// returns them (marked inserted when tracking).
    fn build(
        &mut self,
        specs: &[BlockSpec],
        peers: Vec<El>,
        at: usize,
        end: usize,
    ) -> EResult<Vec<El>> {
        if specs.is_empty() {
            return Err("'blocks' is empty".into());
        }
        let mut needs = false;
        let lists = Lists::at_blocks(self.doc, specs, at, end, &self.scope.lists)?;
        let mut out = with_ctx(self.doc, peers, None, lists, &mut self.scope, |ctx| {
            specs
                .iter()
                .map(|s| {
                    let (b, u) = ctx.block(s)?;
                    needs |= u;
                    Ok(b)
                })
                .collect::<EResult<Vec<El>>>()
        })?;
        if let Some(rv) = self.doc.rev.as_mut() {
            for b in out.iter_mut() {
                rv.insert_block(b);
            }
        }
        self.note_update(needs)?;
        Ok(out)
    }

    fn insert_at(&mut self, at: usize, blocks: Vec<El>) -> EResult<usize> {
        let n = blocks.len();
        for (k, b) in blocks.into_iter().enumerate() {
            self.doc.insert_block(at + k, b)?;
        }
        Ok(n)
    }

    /// Deletes block `i` (tracked: marks its content deleted in place).
    fn drop_block(&mut self, i: usize) -> EResult<()> {
        if has_section_break(self.doc.block(i)?) {
            return Err(format!("block {} ends a section (page layout, headers/footers); deleting it is not supported", i + 1));
        }
        let mut rev: Option<Rev> = self.doc.rev.take();
        let res = match rev.as_mut() {
            Some(rv) => {
                let b = self.doc.block_mut(i)?;
                if b.local() == "tbl" || !b.find_all("tbl").is_empty() {
                    Err("with track_changes, tables cannot be deleted (Word would keep an empty table); run without track_changes".to_string())
                } else {
                    rv.delete_block(b);
                    Ok(())
                }
            }
            None => self.doc.remove_block(i).map(|_| ()),
        };
        self.doc.rev = rev;
        res
    }

    pub(super) fn insert_blocks(
        &mut self,
        target: &ParaSel,
        position: Option<&str>,
        specs: &[BlockSpec],
    ) -> EResult<String> {
        let content = self.doc.content_blocks()?;
        let (at, center) = if target.is_empty() {
            match position.unwrap_or("end") {
                "end" => (content, content.saturating_sub(1)),
                "start" => (0, 0),
                other => {
                    return Err(format!(
                        "without a target, 'position' must be start or end, not '{other}'"
                    ))
                }
            }
        } else {
            let loc = select::find(self.doc, target)?;
            match position.unwrap_or("after") {
                "after" => (loc.block + 1, loc.block),
                "before" => (loc.block, loc.block),
                other => return Err(format!("'position' must be after or before, not '{other}'")),
            }
        };
        let peers = peers_near(self.doc, center)?;
        let blocks = self.build(specs, peers, at, at)?;
        let n = self.insert_at(at, blocks)?;
        Ok(format!("inserted {n} block(s) at block {}", at + 1))
    }

    pub(super) fn delete_blocks(&mut self, target: &ParaSel, count: usize) -> EResult<String> {
        if target.is_empty() {
            return Err("give the first block to delete (block, anchor, heading, …)".into());
        }
        let loc = select::find(self.doc, target)?;
        let content = self.doc.content_blocks()?;
        if count == 0 || loc.block + count > content {
            return Err(format!(
                "blocks {}–{} do not exist (the body has {content} blocks)",
                loc.block + 1,
                loc.block + count.max(1)
            ));
        }
        let first = clip(&para_text(self.doc.block(loc.block)?));
        for i in (loc.block..loc.block + count).rev() {
            self.drop_block(i)?;
        }
        Ok(format!(
            "deleted {count} block(s) from block {} ('{first}')",
            loc.block + 1
        ))
    }

    pub(super) fn replace_section(
        &mut self,
        heading: &str,
        occurrence: Option<usize>,
        specs: &[BlockSpec],
    ) -> EResult<String> {
        let sel = ParaSel {
            heading: Some(heading.to_string()),
            occurrence,
            ..Default::default()
        };
        let loc = select::find(self.doc, &sel)?;
        if !loc.path.is_empty() {
            return Err(format!(
                "heading '{heading}' is inside a table or content control"
            ));
        }
        let styles = self.doc.styles()?.clone();
        let body = self.doc.body()?;
        let end = select::section_end(body, loc.block, &styles);
        let region: Vec<El> = body
            .els()
            .skip(loc.block + 1)
            .take(end - loc.block - 1)
            .cloned()
            .collect();
        if region.iter().any(has_section_break) {
            return Err(format!("the section under '{heading}' contains a section break; edit its blocks one by one"));
        }
        let mut peers: Vec<El> = region
            .iter()
            .filter(|e| e.local() == "p")
            .cloned()
            .collect();
        peers.extend(peers_near(self.doc, loc.block)?);
        let blocks = self.build(specs, peers, loc.block + 1, end)?;
        let tracked = self.doc.rev.is_some();
        for i in (loc.block + 1..end).rev() {
            self.drop_block(i)?;
        }
        let at = if tracked { end } else { loc.block + 1 };
        let n = self.insert_at(at, blocks)?;
        Ok(format!(
            "section '{}': {} block(s) replaced by {n}",
            clip(heading),
            region.len()
        ))
    }

    pub(super) fn replace_body(&mut self, specs: &[BlockSpec]) -> EResult<String> {
        let content = self.doc.content_blocks()?;
        let blocks: Vec<El> = self.doc.body()?.els().take(content).cloned().collect();
        if blocks.iter().any(has_section_break) {
            return Err("the document has several sections; replace_body would merge them — use replace_section or delete_blocks/insert_blocks".into());
        }
        let peers: Vec<El> = blocks
            .iter()
            .filter(|e| e.local() == "p")
            .cloned()
            .collect();
        let new = self.build(specs, peers, 0, content)?;
        let tracked = self.doc.rev.is_some();
        for i in (0..content).rev() {
            self.drop_block(i)?;
        }
        let at = if tracked { content } else { 0 };
        let n = self.insert_at(at, new)?;
        Ok(format!("body replaced: {content} block(s) → {n}"))
    }

    pub(super) fn set_style(&mut self, target: &ParaSel, style: &str) -> EResult<String> {
        let loc = select::find(self.doc, target)?;
        let styles = self.doc.styles()?.clone();
        let id = styles.resolve(style, "paragraph")?;
        let default = styles.default_of("paragraph").map(|s| s.id.clone());
        let mut rev = self.doc.rev.take();
        let res = (|| {
            let b = self.doc.block_mut(loc.block)?;
            let p = at_path_mut(b, &loc.path);
            if p.local() != "p" {
                return Err(format!("block {} is not a paragraph", loc.block + 1));
            }
            let old = p.clone();
            let ppr = super::super::revise::ensure_ppr(p);
            set_ppr(
                ppr,
                "pStyle",
                (Some(&id) != default.as_ref())
                    .then(|| El::new("w:pStyle").with_attr("w:val", &id)),
            );
            if let Some(rv) = rev.as_mut() {
                rv.record_ppr_change(&old, p);
            }
            if p.child("pPr").is_some_and(|x| x.els().next().is_none()) {
                p.children.retain(
                    |n| !matches!(n, crate::verifier::xml::Node::El(e) if e.local() == "pPr"),
                );
            }
            Ok(format!("paragraph '{}' → style {id}", clip(&para_text(p))))
        })();
        self.doc.rev = rev;
        res
    }
}
