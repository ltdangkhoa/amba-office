//! Semantic model of an xlsx package for fidelity comparison (verifier side).
//! Resolves styles to effective keys so that a re-serialised workbook (e.g. openpyxl)
//! compares equal to the original when nothing visible changed.
//!
//! Shared formulas are expanded per cell (a writer that un-shares them is not penalised);
//! array formulas keep their range as a `{array,REF}` suffix on the formula; pivot caches
//! and pivot tables are summarised (preserve-only: the eval never edits them).

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::verifier::package::{rels_path, resolve_target};
use crate::verifier::refs::{self, RefEdit};
use crate::verifier::xml;

mod compare;
use compare::{edit_cf_formulas, edit_dv_formulas, json_list};
mod diff;
mod load;
mod move_cut;
mod norm;
mod styles;

pub use diff::diff;
pub use load::load;
pub(crate) use load::{keeps_texts, load_skipping, sheet_parts};
pub use norm::{hex, norm_formula, norm_operand, norm_width, COL_COMPARE_LIMIT, COL_MODEL_LIMIT};
pub use styles::{norm_style_el, parse_styles, Styles};

type Parts = BTreeMap<String, Vec<u8>>;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Cell {
    pub kind: String,
    pub value: String,
    pub formula: Option<String>,
    pub style: String,
}

#[derive(Clone, Debug, Serialize, Default, PartialEq)]
pub struct ChartModel {
    pub types: Vec<String>,
    pub title: String,
    /// (name ref, categories ref, values ref) per series
    pub series: Vec<(String, String, String)>,
}

#[derive(Clone, Debug, Serialize, Default, PartialEq)]
pub struct Anchor {
    pub from: String,
    pub kind: String,
    pub detail: String,
    /// "Don't move or size with cells" (`editAs="absolute"`): a shift of cells leaves it.
    #[serde(skip)]
    pub fixed: bool,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct Sheet {
    pub name: String,
    pub part: String,
    pub cells: BTreeMap<(u32, u32), Cell>,
    pub merges: BTreeSet<String>,
    pub cond_formats: Vec<String>,
    pub validations: Vec<String>,
    pub col_widths: BTreeMap<u32, String>,
    pub pane: String,
    pub header_footer: String,
    pub page_setup: String,
    pub anchors: Vec<Anchor>,
    pub charts: Vec<ChartModel>,
    pub tables: Vec<String>,
    pub comments: Vec<String>,
    /// x14 extension objects (sparklines, x14 conditional formats, data validations): (kind, formula, sqref)
    pub ext_refs: Vec<(String, String, String)>,
    /// Pivot tables on this sheet: name, location, cache id, field summary.
    pub pivots: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct Workbook {
    pub sheets: Vec<Sheet>,
    pub defined_names: BTreeMap<String, String>,
    pub cached_formula_values: usize,
    pub formula_cells: usize,
    pub full_calc_on_load: bool,
    /// Pivot caches: source range + field names + record count.
    pub pivot_caches: Vec<String>,
    /// Effective style of a cell that has no `s` attribute (`cellXfs[0]`).
    pub default_style: String,
}
