//! The typed op batch of `document_edit` (JSON `{"op": "...", ...}`) and the scope the ops
//! declare. Blocks (paragraphs, tables, content controls of the body) are numbered from 1
//! as `document_inspect` lists them in the document as it is when the op runs; tables are
//! numbered from 1 in document order, rows and columns from 1. The scope records which
//! original blocks changed and which header/footer parts, which the gate checks.
//!
//! Layout ops: `set_page` (page size, orientation and margins of a section; its
//! message reports the resulting page in mm), `format_paragraphs` (alignment, spacing, line
//! spacing, indents, keep/page-break flags merged into each paragraph's `w:pPr`),
//! `format_runs` (size, font, bold, italic, underline, colour merged into every run's
//! `w:rPr` and the paragraph marks; field codes are left alone) and `insert_page_break`
//! (a page-break paragraph before a block). The two format ops take a [`Target`].

use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::Value;

pub use super::format::{FormatLine, IndentMm, Target};
pub use super::page::{MarginsMm, PageSize};

use super::build::BlockSpec;
use super::select::ParaSel;
use super::text::RunSpec;
use crate::opc::EResult;

pub const MAX_OPS: usize = 300;

fn yes() -> bool {
    true
}
fn one() -> usize {
    1
}
fn everywhere() -> String {
    "all".into()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Op {
    ReplaceText {
        find: String,
        replace: String,
        /// `all` (body + headers/footers), `body` (incl. tables), `headers_footers`.
        #[serde(default = "everywhere", rename = "in")]
        within: String,
        #[serde(default = "yes")]
        all: bool,
        /// Only the n-th occurrence (1-based, in document order).
        #[serde(default)]
        occurrence: Option<usize>,
        /// Only inside this paragraph.
        #[serde(default)]
        paragraph: Option<ParaSel>,
        /// Drop highlighting / shading from the replaced text (template field marks).
        #[serde(default)]
        clear_highlight: bool,
    },
    SetText {
        #[serde(flatten)]
        target: ParaSel,
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
        runs: Option<Vec<RunSpec>>,
        #[serde(default)]
        clear_highlight: bool,
    },
    #[serde(alias = "insert_paragraphs")]
    InsertBlocks {
        #[serde(flatten)]
        target: ParaSel,
        /// `after` (default) | `before` the target; without a target `end` (default) | `start`.
        #[serde(default)]
        position: Option<String>,
        #[serde(alias = "paragraphs")]
        blocks: Vec<BlockSpec>,
    },
    DeleteBlocks {
        #[serde(flatten)]
        target: ParaSel,
        #[serde(default = "one")]
        count: usize,
    },
    ReplaceSection {
        heading: String,
        #[serde(default)]
        occurrence: Option<usize>,
        #[serde(alias = "paragraphs")]
        blocks: Vec<BlockSpec>,
    },
    ReplaceBody {
        #[serde(alias = "paragraphs")]
        blocks: Vec<BlockSpec>,
    },
    SetStyle {
        #[serde(flatten)]
        target: ParaSel,
        style: String,
    },
    SetCell {
        table: usize,
        row: usize,
        col: usize,
        text: String,
    },
    SetTable {
        table: usize,
        rows: Vec<Vec<Value>>,
        #[serde(default = "one")]
        start_row: usize,
        #[serde(default = "one")]
        start_col: usize,
    },
    AddTableRows {
        table: usize,
        rows: Vec<Vec<Value>>,
        #[serde(default)]
        after: Option<usize>,
        #[serde(default)]
        copy_row: Option<usize>,
    },
    DeleteTableRows {
        table: usize,
        from: usize,
        #[serde(default = "one")]
        count: usize,
    },
    SetHeader {
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
        paragraphs: Option<Vec<BlockSpec>>,
        #[serde(rename = "type", default)]
        ty: Option<String>,
        #[serde(default)]
        section: Option<usize>,
    },
    SetFooter {
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
        paragraphs: Option<Vec<BlockSpec>>,
        #[serde(rename = "type", default)]
        ty: Option<String>,
        #[serde(default)]
        section: Option<usize>,
    },
    UpdateFields {},
    /// Page size, orientation and margins of one section (1-based; default the last, the
    /// body's final `w:sectPr`). Only the given margins change. The result line reports the
    /// section's page and margins in mm.
    SetPage {
        #[serde(default)]
        section: Option<usize>,
        /// `A4` | `A5` | `Letter` | `Legal` or `{"w_mm": …, "h_mm": …}`.
        #[serde(default)]
        size: Option<PageSize>,
        /// `portrait` | `landscape`.
        #[serde(default)]
        orientation: Option<String>,
        #[serde(default)]
        margins_mm: Option<MarginsMm>,
    },
    /// Paragraph formatting merged into every paragraph of `target` (table cells included).
    FormatParagraphs {
        target: Target,
        /// `left` | `center` | `right` | `justify`.
        #[serde(default)]
        align: Option<String>,
        #[serde(default)]
        space_before_pt: Option<f64>,
        #[serde(default)]
        space_after_pt: Option<f64>,
        #[serde(default)]
        line: Option<FormatLine>,
        #[serde(default)]
        indent_mm: Option<IndentMm>,
        #[serde(default)]
        keep_next: Option<bool>,
        #[serde(default)]
        keep_lines: Option<bool>,
        #[serde(default)]
        page_break_before: Option<bool>,
    },
    /// Character formatting merged into every run of `target` and its paragraph marks;
    /// field-code runs are not touched.
    FormatRuns {
        target: Target,
        #[serde(default)]
        size_pt: Option<f64>,
        #[serde(default)]
        font: Option<String>,
        #[serde(default)]
        bold: Option<bool>,
        #[serde(default)]
        italic: Option<bool>,
        #[serde(default)]
        underline: Option<bool>,
        /// `RRGGBB`.
        #[serde(default)]
        color: Option<String>,
    },
    /// A paragraph holding only a page break (`<w:br w:type="page"/>`), inserted before
    /// block `before_block` (1-based, as document_inspect lists the blocks).
    InsertPageBreak {
        before_block: usize,
    },
}

impl Op {
    pub fn name(&self) -> &'static str {
        match self {
            Op::ReplaceText { .. } => "replace_text",
            Op::SetText { .. } => "set_text",
            Op::InsertBlocks { .. } => "insert_blocks",
            Op::DeleteBlocks { .. } => "delete_blocks",
            Op::ReplaceSection { .. } => "replace_section",
            Op::ReplaceBody { .. } => "replace_body",
            Op::SetStyle { .. } => "set_style",
            Op::SetCell { .. } => "set_cell",
            Op::SetTable { .. } => "set_table",
            Op::AddTableRows { .. } => "add_table_rows",
            Op::DeleteTableRows { .. } => "delete_table_rows",
            Op::SetHeader { .. } => "set_header",
            Op::SetFooter { .. } => "set_footer",
            Op::UpdateFields { .. } => "update_fields",
            Op::SetPage { .. } => "set_page",
            Op::FormatParagraphs { .. } => "format_paragraphs",
            Op::FormatRuns { .. } => "format_runs",
            Op::InsertPageBreak { .. } => "insert_page_break",
        }
    }
}

/// Up-front limit the caller declares (`document_edit {scope}`): which existing blocks may
/// change (numbers as document_inspect lists them before the edit), whether blocks may be
/// added or removed, whether headers/footers may change.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Limit {
    #[serde(default)]
    pub blocks: Option<Vec<usize>>,
    #[serde(default)]
    pub structure: Option<bool>,
    #[serde(default)]
    pub headers_footers: Option<bool>,
}

/// What the batch declared it changes; anything else that differs fails the gate.
#[derive(Debug, Clone, Default)]
pub struct DocScope {
    /// Origin of every body element of the output (index in the original body, None = new).
    pub body_map: Vec<Option<usize>>,
    /// Original body blocks that changed or were removed.
    pub changed: BTreeSet<usize>,
    /// Existing header/footer parts whose content changed.
    pub stories: BTreeSet<String>,
    /// Parts created: header/footer parts (referenced from a section) and media parts.
    pub new_parts: BTreeSet<String>,
    /// Lists added to the numbering part for the new blocks.
    pub lists: super::new_lists::NewLists,
    /// Targets of relationships the main document part gained (media parts, link URLs).
    pub rel_targets: BTreeSet<String>,
    /// Original body blocks whose section properties got a new page size or margins
    /// (`set_page`): only `w:pgSz`, `w:pgMar` (and a tracked `w:sectPrChange`) of their
    /// `w:sectPr` may differ, unless the block is also in `changed`.
    pub page_setup: BTreeSet<usize>,
    /// A section gained the first-page header switch (`w:titlePg`).
    pub title_page: bool,
    /// `w:updateFields` was set in settings (TOC / SEQ fields refresh on open).
    pub update_fields: bool,
    /// The main part's content type switched from template to document.
    pub converted_template: bool,
    /// The edits are tracked changes.
    pub tracked: bool,
    /// Author of the tracked changes; empty means
    /// [`REVISION_AUTHOR`](crate::gate_docx::REVISION_AUTHOR).
    pub author: String,
}

impl DocScope {
    /// The only author new revisions may carry: [`DocScope::author`], or
    /// [`REVISION_AUTHOR`](crate::gate_docx::REVISION_AUTHOR) when that is empty.
    pub fn revision_author(&self) -> &str {
        if self.author.is_empty() {
            crate::gate_docx::REVISION_AUTHOR
        } else {
            &self.author
        }
    }
}

/// A batch: an array of ops, or `{"track_changes": bool, "ops": [...]}` (eval op files).
pub fn parse_batch(v: &Value) -> EResult<(Vec<Op>, bool)> {
    match v {
        Value::Object(o) => Ok((
            parse_ops(o.get("ops").ok_or("an op batch object needs 'ops'")?)?,
            o.get("track_changes")
                .and_then(|x| x.as_bool())
                .unwrap_or(false),
        )),
        other => Ok((parse_ops(other)?, false)),
    }
}

pub fn parse_ops(v: &Value) -> EResult<Vec<Op>> {
    let arr = v.as_array().ok_or("'ops' must be an array of operations")?;
    if arr.is_empty() || arr.len() > MAX_OPS {
        return Err(format!("'ops' must contain 1–{MAX_OPS} operations"));
    }
    arr.iter()
        .enumerate()
        .map(|(i, o)| {
            serde_json::from_value::<Op>(o.clone()).map_err(|e| {
                format!(
                    "ops[{i}] ({}): {e}",
                    o.get("op").and_then(|x| x.as_str()).unwrap_or("?")
                )
            })
        })
        .collect()
}

pub use super::apply::apply_ops;
