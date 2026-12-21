//! Activity targets: **where** an agent's edit of an office file lands, for a viewer that
//! follows the agent ("follow the agent").
//!
//! A host asks twice per write:
//!
//! 1. **Intent**, before the write: [`intent_xlsx`], [`intent_docx`], [`intent_pptx`] map an
//!    op batch to the places it will change. They are pure and deterministic: no file is
//!    read. Where an op names its place only by content (a docx heading, an anchor text), the
//!    target carries that text in [`Summary::args`] and [`resolve_docx`] fills in the block
//!    range from the document's bytes.
//! 2. **Applied**, after the write: [`applied_xlsx`], [`applied_docx`], [`applied_pptx`] read
//!    the scope the engine already computed for the verification gate and report the places
//!    that actually changed.
//!
//! Anything the crate cannot place (model-written scripts, unknown ops) is [`whole_file`].
//!
//! # Coordinates
//!
//! - Worksheet ranges are normalised A1, top-left first, without `$` and without a sheet
//!   prefix: `B5`, `B5:D40`, a whole column range `C:C` / `C:E`, a whole row range `5:5`.
//! - Docx blocks ([`BlockSpan`]) are 1-based and inclusive, numbered as `document_inspect`
//!   lists them: a paragraph, a table or a block-level content control is one block.
//! - Slides are 1-based positions in the deck.
//! - Intent targets are in the coordinates of the file **after the whole batch**, the same
//!   convention as the engine's scope: each op is placed where it acts (numbers as of when
//!   it runs, which is how ops are written) and later inserts, deletes, moves and renames of
//!   the same batch move it on. A delete names what it deletes, as of just before it runs.
//!   When a later op moves things by an amount the core cannot know without the file (an
//!   `append_rows` to `"used"`, a docx `replace_section`), earlier targets fall back to a
//!   coarser place: the whole sheet, or a docx target without a block range.
//! - Applied targets are in the coordinates of the written file.
//!
//! # Summaries
//!
//! Every target has a [`Summary`]: a stable key from the closed list [`SummaryKey`] (one per
//! op family) with arguments, for a localised activity line ("Filled 36 cells"). The key's
//! documentation lists its arguments; argument names are camelCase.
//!
//! # Size
//!
//! A [`TargetSet`] holds at most [`TargetSet::MAX_TARGETS`] targets and each target at most
//! [`TargetSet::MAX_RANGES`] ranges: consecutive targets of the same kind of edit on the same
//! place are merged, duplicates are dropped, many ranges become their bounding box and many
//! targets on one sheet (or one document) become one target. `collapsed` says when that lost
//! precision.

mod docx;
pub mod event;
mod pptx;
mod ranges;
mod xlsx;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_docx;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use docx::{applied_docx, intent_docx, resolve_docx};
pub use pptx::{applied_pptx, intent_pptx, pptx_slide_ids};
pub use xlsx::{applied_xlsx, intent_xlsx};

/// The kind of file a target is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileKind {
    /// A workbook (`.xlsx`, `.xlsm`).
    Xlsx,
    /// A Word document (`.docx`, `.docm`, `.dotx`).
    Docx,
    /// A deck (`.pptx`, `.pptm`, `.potx`).
    Pptx,
    /// Any other file.
    Other,
}

impl FileKind {
    /// The kind for a file extension (without the dot, any case).
    pub fn from_extension(ext: &str) -> Self {
        match ext.to_ascii_lowercase().as_str() {
            "xlsx" | "xlsm" | "xltx" | "xltm" => FileKind::Xlsx,
            "docx" | "docm" | "dotx" | "dotm" => FileKind::Docx,
            "pptx" | "pptm" | "potx" | "potm" => FileKind::Pptx,
            _ => FileKind::Other,
        }
    }
}

/// A 1-based, inclusive range of docx body blocks (`{"from": 3, "to": 7}`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BlockSpan {
    /// First block, 1-based.
    pub from: u32,
    /// Last block, 1-based, inclusive.
    pub to: u32,
}

impl BlockSpan {
    /// The span `from..=to` (swapped when given backwards).
    pub fn new(from: u32, to: u32) -> Self {
        BlockSpan {
            from: from.min(to),
            to: from.max(to),
        }
    }
}

/// A shape on a slide, as the op or the scope names it. At least one field is set.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShapeRef {
    /// Shape id (`p:cNvPr/@id`).
    pub id: Option<u32>,
    /// Shape name (`p:cNvPr/@name`).
    pub name: Option<String>,
    /// Placeholder type (`title`, `body`, …).
    pub placeholder: Option<String>,
    /// Placeholder index (`p:ph/@idx`).
    pub placeholder_idx: Option<u32>,
}

/// The kind of edit a target describes: a stable key for a localised activity line. The
/// list is closed; each variant documents its [`Summary::args`] (all optional unless noted).
/// Serialised in snake_case (`FillCells` is `"fill_cells"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SummaryKey {
    /// The whole file changed or the place is unknown (office scripts, unknown ops). No args.
    WholeFile,
    /// Several kinds of edit folded into one target by the cap. Args: `n` (edits folded),
    /// `keys` (the distinct keys folded, in order).
    MoreEdits,

    // ---- xlsx ----
    /// Cells written (`set_cells`, `set_range`). Args: `n` (cells), `formulas` (how many are
    /// formulas, when any).
    FillCells,
    /// Cell values emptied (`clear_cells`). No args.
    ClearCells,
    /// Rows added below a block (`append_rows`). Args: `n` (rows), `block` (the block as
    /// given: a range, a table name or `used`).
    AppendRows,
    /// Cell formats changed (`set_format`, `copy_format`, a styled `set_cells`). Args:
    /// `kinds` (changed properties: `bold`, `italic`, `strike`, `underline`, `fontSize`,
    /// `font`, `fontColor`, `fill`, `numFormat`, `align`, `valign`, `wrap`, `border`,
    /// `cellStyle`, `replace`, `copy`), `numFormat` (class of a number format: `general`,
    /// `number`, `accounting`, `currency`, `percent`, `date`, `text` or `custom`), `from`
    /// (the source range of `copy_format`).
    FormatCells,
    /// Rows inserted. Args: `at` (first new row, 1-based), `n`.
    InsertRows,
    /// Rows deleted. Args: `at` (first deleted row, 1-based), `n`.
    DeleteRows,
    /// Columns inserted. Args: `at` (first new column, letters), `n`.
    InsertCols,
    /// Columns deleted. Args: `at` (first deleted column, letters), `n`.
    DeleteCols,
    /// Cells merged. No args.
    MergeCells,
    /// A merge removed. No args.
    UnmergeCells,
    /// A sheet added. Args: `name`.
    AddSheet,
    /// A sheet renamed (target sheet = the new name). Args: `from`, `to`.
    RenameSheet,
    /// A sheet deleted. Args: `name`.
    DeleteSheet,
    /// A sheet copied (target sheet = the copy). Args: `from`, `name`.
    CopySheet,
    /// A sheet moved in the tab order. Args: `position` (1-based tab position); applied
    /// targets have no args and no sheet.
    MoveSheet,
    /// A sheet hidden or shown. Args: `hidden` (bool).
    HideSheet,
    /// A sheet's tab colour set or cleared. Args: `color` (`RRGGBB` or null).
    TabColor,
    /// Column widths set (ranges are whole columns). Args: `n` (columns).
    ColWidth,
    /// Row heights set (ranges are whole rows). Args: `n` (rows).
    RowHeight,
    /// Print settings of a sheet (xlsx) or page size and margins of a section (docx). Args:
    /// docx `section` (1-based), `orientation`.
    PageSetup,
    /// A conditional format added or moved. Args: `type` (`cell`, `expression`,
    /// `color_scale`, `data_bar`), `moved` (true for `set_cf_range`).
    ConditionalFormat,
    /// A data-validation rule added. Args: `type` (`list`, `whole`, …).
    DataValidation,
    /// Defined names set or deleted. Args: `name` (intent), `names` (applied, a list),
    /// `deleted` (bool).
    DefinedName,
    /// A table added or resized (xlsx), or added to a slide (pptx). Args: `action` (`add`,
    /// `resize`), `name` (xlsx), `rows` (pptx).
    Table,
    /// A chart added, or edited (xlsx). Args: `type` (`column`, `bar`, …), `title`; an edit
    /// adds `action` (`title`, `type`, `series`, `legend`, `axis_title`) and `anchor`.
    Chart,
    /// Cells that changed (applied). Args: `n` (cells).
    ChangedCells,
    /// Objects of a sheet that changed (applied). Args: `objects` (a list of
    /// `condFormats`, `validations`, `merges`, `colWidths`, `charts`, `tables`,
    /// `pageSetup`, `pivotCaches`).
    ChangedObjects,

    // ---- docx ----
    /// Text found and replaced (docx, pptx). Args: `find`, `replace` (both clipped to 80
    /// characters), `all` (bool), `occurrence`, docx `in` (`all`, `body`,
    /// `headers_footers`), pptx `includeNotes`, and the paragraph selector (see below).
    ReplaceText,
    /// A paragraph's text (docx) or a shape's text (pptx) replaced. Args: the selector.
    SetText,
    /// Blocks inserted. Args: `n`, `position` (`before`, `after`, `start`, `end`), the selector.
    InsertBlocks,
    /// Blocks deleted. Args: `n`, the selector.
    DeleteBlocks,
    /// The section under a heading replaced. Args: `heading`, `occurrence`, `section`
    /// (true), `n` (new blocks).
    ReplaceSection,
    /// The whole body replaced. Args: `body` (true), `n` (new blocks).
    ReplaceBody,
    /// A paragraph style applied. Args: `style`, the selector.
    ParagraphStyle,
    /// Table cells written (docx `set_cell`, `set_table`; pptx `set_table`). Args: `table`
    /// (1-based table number), docx `row`, `col` (`set_cell`), `rows` (rows written).
    EditTable,
    /// Table rows added (docx, pptx). Args: `table`, `n`, `after`.
    AddTableRows,
    /// Table rows deleted (docx, pptx). Args: `table`, `from`, `n`.
    DeleteTableRows,
    /// A header or footer replaced or changed. Args: intent `part` (`header`, `footer`),
    /// `section`, `type` (`default`, `first`, `even`); applied `parts` (part names).
    HeaderFooter,
    /// Fields set to refresh when the file opens. No args.
    UpdateFields,
    /// Paragraph formatting changed. Args: `kinds` (`align`, `spaceBefore`, `spaceAfter`,
    /// `line`, `indent`, `keepNext`, `keepLines`, `pageBreakBefore`), the format target.
    FormatParagraphs,
    /// Character formatting changed. Args: `kinds` (`size`, `font`, `bold`, `italic`,
    /// `underline`, `color`), the format target.
    FormatText,
    /// A page break inserted before a block. No args.
    PageBreak,
    /// Blocks that changed or are new (applied). Args: `n` (blocks), `tracked` (bool, the
    /// edit is tracked changes).
    ChangedBlocks,

    // ---- pptx ----
    /// Speaker notes replaced. No args.
    SetNotes,
    /// A slide added. Args: `layout`, `title`, `position` (`end` when appended).
    AddSlide,
    /// A slide duplicated (target slide = the copy). Args: `from` (1-based).
    DuplicateSlide,
    /// A slide deleted. Args: applied `id` (the slide id; the slide is gone).
    DeleteSlide,
    /// A slide moved (target slide = its new position). Args: `from`, `to` (intent).
    MoveSlide,
    /// A shape deleted. No args.
    DeleteShape,
    /// A slide's layout changed. Args: `layout` (the layout name or number as asked).
    ChangeLayout,
    /// A chart's data rewritten. Args: `chart` (1-based chart number on the slide).
    ChartData,
    /// A chart's data labels set. Args: `chart`.
    ChartLabels,
    /// A picture added or replaced. Args: `action` (`add`, `replace`), `image`, `name`.
    Picture,
    /// Shapes that changed, were added or were removed (applied). Args: `n` (shapes).
    ChangedShapes,
}

/// What happened at a target: a [`SummaryKey`] and its arguments.
///
/// docx selector args, shared by the keys that take "the selector": `block` (1-based),
/// `heading`, `anchor` (clipped to 80 characters), `bookmark`, `contentControl`,
/// `occurrence`. Format targets add `section: true` for a heading (the heading and its
/// section) and `body: true` for the whole body. [`resolve_docx`] reads them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    /// The kind of edit.
    pub key: SummaryKey,
    /// Arguments, by camelCase name; see the key's documentation.
    #[serde(default)]
    pub args: BTreeMap<String, Value>,
}

/// One place an edit touches. Fields that do not apply are `null` / empty / `false`, and
/// every field is always serialised, so the JSON shape is fixed:
///
/// ```json
/// {"kind":"xlsx","sheet":"CĐKT","ranges":["B5:D40"],"paragraphs":null,"slides":[],
///  "shapes":[],"wholeFile":false,"summary":{"key":"format_cells","args":{"kinds":["numFormat"]}}}
/// ```
///
/// - xlsx: `sheet` (tab name; `null` when the op does not say, e.g. `resize_table`) and
///   `ranges`. A sheet with no ranges is the sheet as a whole (a tab op, or a coarse place).
/// - docx: `paragraphs`, a block span; `null` when the place is known only by content (see
///   [`resolve_docx`]) or is not in the body (headers, footers, page setup).
/// - pptx: `slides` (1-based; empty when the slide number is not known before the write,
///   e.g. a slide appended at the end) and `shapes` on them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    /// The kind of file.
    pub kind: FileKind,
    /// xlsx: the sheet's tab name.
    pub sheet: Option<String>,
    /// xlsx: normalised A1 ranges on `sheet`.
    pub ranges: Vec<String>,
    /// docx: the block span.
    pub paragraphs: Option<BlockSpan>,
    /// pptx: 1-based slide numbers.
    pub slides: Vec<u32>,
    /// pptx: shapes on the slides.
    pub shapes: Vec<ShapeRef>,
    /// The whole file: no finer place is known.
    pub whole_file: bool,
    /// What happened there.
    pub summary: Summary,
}

impl Target {
    /// An empty target of `kind` with summary `key` and no args.
    pub fn new(kind: FileKind, key: SummaryKey) -> Self {
        Target {
            kind,
            sheet: None,
            ranges: vec![],
            paragraphs: None,
            slides: vec![],
            shapes: vec![],
            whole_file: false,
            summary: Summary {
                key,
                args: BTreeMap::new(),
            },
        }
    }

    /// Sets summary argument `name` (builder style).
    pub fn arg(mut self, name: &str, v: impl Into<Value>) -> Self {
        self.summary.args.insert(name.to_string(), v.into());
        self
    }

    fn sheet(mut self, s: &str) -> Self {
        self.sheet = Some(s.to_string());
        self
    }

    /// Whether the target names no place finer than its file or sheet.
    fn placeless(&self) -> bool {
        self.ranges.is_empty()
            && self.paragraphs.is_none()
            && self.slides.is_empty()
            && self.shapes.is_empty()
    }
}

/// The targets of one intent or applied report, at most [`Self::MAX_TARGETS`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TargetSet {
    /// The targets, in batch order.
    pub targets: Vec<Target>,
    /// `true` when the cap merged targets or ranges into coarser ones.
    pub collapsed: bool,
}

impl TargetSet {
    /// Most targets a set keeps.
    pub const MAX_TARGETS: usize = 20;
    /// Most ranges one target keeps; more become their bounding box.
    pub const MAX_RANGES: usize = 16;

    /// An empty set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the set has no targets.
    pub fn is_empty(&self) -> bool {
        self.targets.is_empty()
    }

    /// Adds `t` at the end and applies the merge, dedupe and cap rules.
    pub fn push(&mut self, t: Target) {
        self.targets.push(t);
        self.normalize();
    }

    /// Appends the targets of `other` and applies the merge, dedupe and cap rules.
    pub fn merge(&mut self, other: TargetSet) {
        self.collapsed |= other.collapsed;
        self.targets.extend(other.targets);
        self.normalize();
    }

    /// Applies the rules: consecutive targets of the same key on the same place merge
    /// (ranges, slides and shapes united, touching block spans joined, `n` summed),
    /// identical targets are dropped, a target with more than [`Self::MAX_RANGES`] ranges
    /// keeps their bounding box, and more than [`Self::MAX_TARGETS`] targets fold per sheet
    /// (or per file) and then into one trailing [`SummaryKey::MoreEdits`] target.
    pub fn normalize(&mut self) {
        let mut out: Vec<Target> = Vec::with_capacity(self.targets.len());
        for t in std::mem::take(&mut self.targets) {
            if let Some(last) = out.last_mut() {
                if absorb(last, &t) {
                    continue;
                }
            }
            if !out.contains(&t) {
                out.push(t);
            }
        }
        for t in &mut out {
            if t.ranges.len() > Self::MAX_RANGES {
                t.ranges = ranges::bbox_strings(&t.ranges);
                self.collapsed = true;
            }
        }
        if out.len() > Self::MAX_TARGETS {
            self.collapsed = true;
            out = fold_by_place(out);
        }
        if out.len() > Self::MAX_TARGETS {
            let rest = out.split_off(Self::MAX_TARGETS - 1);
            out.push(fold_rest(rest));
        }
        self.targets = out;
    }
}

/// One whole-file target of `kind`, for office-script outputs and ops the core cannot place.
pub fn whole_file(kind: FileKind) -> TargetSet {
    let mut t = Target::new(kind, SummaryKey::WholeFile);
    t.whole_file = true;
    TargetSet {
        targets: vec![t],
        collapsed: false,
    }
}

fn args_without_n(t: &Target) -> BTreeMap<&String, &Value> {
    t.summary.args.iter().filter(|(k, _)| *k != "n").collect()
}

fn add_n(into: &mut Target, from: &Target) {
    let (a, b) = (
        into.summary.args.get("n").and_then(Value::as_u64),
        from.summary.args.get("n").and_then(Value::as_u64),
    );
    if let (Some(a), Some(b)) = (a, b) {
        into.summary.args.insert("n".into(), (a + b).into());
    }
}

/// Merges `t` into `last` when both are the same kind of edit on the same place.
fn absorb(last: &mut Target, t: &Target) -> bool {
    if last.kind != t.kind
        || last.sheet != t.sheet
        || last.summary.key != t.summary.key
        || last.whole_file != t.whole_file
        || args_without_n(last) != args_without_n(t)
        || last.ranges.is_empty() != t.ranges.is_empty()
        || last.slides.is_empty() != t.slides.is_empty()
        // Shapes belong to their slide: never pool shapes of different slides.
        || ((!last.shapes.is_empty() || !t.shapes.is_empty()) && last.slides != t.slides)
    {
        return false;
    }
    let paragraphs = match (last.paragraphs, t.paragraphs) {
        (None, None) => None,
        (Some(a), Some(b)) if b.from <= a.to + 1 && a.from <= b.to + 1 => {
            Some(BlockSpan::new(a.from.min(b.from), a.to.max(b.to)))
        }
        _ => return false,
    };
    // Sheet-level and placeless targets of the same key (two renames, two hides) stay
    // separate unless they are equal, which dedupe handles.
    if t.placeless() {
        return false;
    }
    last.paragraphs = paragraphs;
    for r in &t.ranges {
        if !last.ranges.contains(r) {
            last.ranges.push(r.clone());
        }
    }
    for s in &t.slides {
        if !last.slides.contains(s) {
            last.slides.push(*s);
        }
    }
    for s in &t.shapes {
        if !last.shapes.contains(s) {
            last.shapes.push(s.clone());
        }
    }
    add_n(last, t);
    true
}

/// One target for several on the same place: their bounding box, joined spans, united slides.
fn fold(group: Vec<Target>) -> Target {
    let first = group[0].clone();
    let same_key = group.iter().all(|t| t.summary.key == first.summary.key);
    let mut out = if same_key {
        let mut t = Target::new(first.kind, first.summary.key);
        let n: u64 = group
            .iter()
            .map(|t| t.summary.args.get("n").and_then(Value::as_u64).unwrap_or(0))
            .sum();
        if n > 0 {
            t = t.arg("n", n);
        }
        t
    } else {
        let mut keys: Vec<SummaryKey> = vec![];
        for t in &group {
            if !keys.contains(&t.summary.key) {
                keys.push(t.summary.key);
            }
        }
        Target::new(first.kind, SummaryKey::MoreEdits)
            .arg("n", group.len())
            .arg("keys", serde_json::to_value(keys).unwrap_or_default())
    };
    out.sheet = first.sheet.clone();
    out.whole_file = group.iter().any(|t| t.whole_file);
    // A sheet-level member (no ranges) makes the whole group sheet-level.
    if first.sheet.is_none() || group.iter().all(|t| !t.ranges.is_empty()) {
        let all: Vec<String> = group.iter().flat_map(|t| t.ranges.clone()).collect();
        out.ranges = ranges::bbox_strings(&all);
    }
    if group.iter().all(|t| t.paragraphs.is_some()) {
        let spans = group.iter().filter_map(|t| t.paragraphs);
        out.paragraphs = spans.reduce(|a, b| BlockSpan::new(a.from.min(b.from), a.to.max(b.to)));
    }
    let mut slides: Vec<u32> = group.iter().flat_map(|t| t.slides.clone()).collect();
    slides.sort_unstable();
    slides.dedup();
    out.slides = slides;
    for t in &group {
        for s in &t.shapes {
            if !out.shapes.contains(s) && out.shapes.len() < TargetSet::MAX_RANGES {
                out.shapes.push(s.clone());
            }
        }
    }
    out
}

/// Folds targets per (kind, sheet), keeping the order of each group's first target.
fn fold_by_place(ts: Vec<Target>) -> Vec<Target> {
    type Place = (FileKind, Option<String>);
    let mut groups: Vec<(Place, Vec<Target>)> = vec![];
    for t in ts {
        let k = (t.kind, t.sheet.clone());
        match groups.iter_mut().find(|(g, _)| *g == k) {
            Some((_, v)) => v.push(t),
            None => groups.push((k, vec![t])),
        }
    }
    groups
        .into_iter()
        .map(|(_, g)| {
            if g.len() == 1 {
                g.into_iter().next().unwrap()
            } else {
                fold(g)
            }
        })
        .collect()
}

/// The overflow past the cap as one placeless `more_edits` target.
fn fold_rest(rest: Vec<Target>) -> Target {
    let kind = if rest.iter().all(|t| t.kind == rest[0].kind) {
        rest[0].kind
    } else {
        FileKind::Other
    };
    let n: usize = rest
        .iter()
        .map(|t| match t.summary.key {
            SummaryKey::MoreEdits => {
                t.summary.args.get("n").and_then(Value::as_u64).unwrap_or(1) as usize
            }
            _ => 1,
        })
        .sum();
    let mut keys: Vec<SummaryKey> = vec![];
    for t in &rest {
        if !keys.contains(&t.summary.key) {
            keys.push(t.summary.key);
        }
    }
    Target::new(kind, SummaryKey::MoreEdits)
        .arg("n", n)
        .arg("keys", serde_json::to_value(keys).unwrap_or_default())
}

/// Clips user text in summary args to 80 characters.
fn clip(s: &str) -> String {
    const MAX: usize = 80;
    if s.chars().count() > MAX {
        let c: String = s.chars().take(MAX).collect();
        format!("{c}…")
    } else {
        s.to_string()
    }
}
