//! What a whole read of a worksheet knows that a head of it does not, kept beside the exact
//! layout so a head can paint its rows as the whole sheet would: the merges, hyperlinks,
//! conditional formats and ignored errors the file writes after its cells, the range statistics of the formats
//! that look at a whole range (colour scales, data bars, icon sets, top/bottom, average,
//! duplicates), and the values computed for formulas without a cached value.

use std::sync::{Arc, OnceLock};

use super::{CellRange, Computed, Hyperlink, ViewSheet};
use crate::xlsx::cf_graphics::{CfScale, CfvoKind, RangeStats, StatsCache};
use crate::xlsx::cond_format::{CfKind, ConditionalFormat};

/// The largest [`SheetTail`] kept (estimated bytes); a sheet past it has none, and its
/// tiles need the whole sheet.
pub(crate) const MAX_TAIL_BYTES: usize = 16 << 20;

/// The tail of a worksheet read in full ([`ViewSheet::tail`]), for heads of the same sheet.
#[derive(Debug)]
pub(crate) struct SheetTail {
    merges: Vec<CellRange>,
    hyperlinks: Vec<Hyperlink>,
    cf_xml: Vec<u8>,
    number_text_ignored: Vec<CellRange>,
    /// Filled for every block with a rule over the whole range, empty for the others.
    stats: StatsCache,
    computed: Option<Arc<Computed>>,
}

/// A threshold decided by the range statistics alone (no formula to evaluate).
fn scale_is_static(scale: &CfScale) -> bool {
    scale.cfvos.iter().all(|c| match c.kind {
        CfvoKind::Min | CfvoKind::Max => true,
        CfvoKind::Formula => false,
        CfvoKind::Num | CfvoKind::Percent | CfvoKind::Percentile => {
            c.val.trim().parse::<f64>().is_ok()
        }
    })
}

/// An operand that is a literal: a number or a quoted string.
fn literal(f: &str) -> bool {
    let f = f.trim();
    f.parse::<f64>().is_ok()
        || (f.len() >= 2
            && f.starts_with('"')
            && f.ends_with('"')
            && !f[1..f.len() - 1].contains('"'))
}

/// Whether every rule of `formats` is decided by the cell itself, its block's statistics
/// or the date: none reads another cell by formula.
fn cells_local(formats: &[ConditionalFormat]) -> bool {
    formats
        .iter()
        .flat_map(|f| &f.rules)
        .all(|r| match &r.kind {
            CfKind::Expression { .. } => false,
            CfKind::CellIs { formulas, .. } => formulas.iter().all(|f| literal(f)),
            CfKind::ColorScale { scale }
            | CfKind::DataBar { scale }
            | CfKind::IconSet { scale } => scale_is_static(scale),
            _ => true,
        })
}

/// Whether a block has a rule that needs the statistics of its whole range.
fn needs_stats(f: &ConditionalFormat) -> bool {
    f.rules.iter().any(|r| {
        matches!(
            r.kind,
            CfKind::ColorScale { .. } | CfKind::DataBar { .. } | CfKind::IconSet { .. }
        ) || r.kind.needs_range()
    })
}

fn stats_bytes(s: &RangeStats) -> usize {
    s.nums_len() * 8 + s.counts_bytes()
}

impl ViewSheet {
    /// The tail of this sheet, read in full, for heads of it ([`ViewSheet::graft_tail`]).
    /// `None` when a conditional format evaluates a formula (it may read cells past a head)
    /// or the tail would take more than [`MAX_TAIL_BYTES`].
    pub(crate) fn tail(&self) -> Option<SheetTail> {
        let formats = self.conditional_formats();
        if !cells_local(formats) {
            return None;
        }
        let whole = self.cf_stats();
        let stats: StatsCache = formats
            .iter()
            .zip(whole)
            .map(|(f, cache)| {
                if needs_stats(f) {
                    OnceLock::from(cache.get_or_init(|| RangeStats::of(f, self)).clone())
                } else {
                    OnceLock::new()
                }
            })
            .collect();
        let computed = (self.uncached > 0)
            .then(|| self.computed.get().cloned())
            .flatten();
        let text = |s: &Option<String>| s.as_ref().map_or(0, String::len);
        let bytes = (self.merges.len() + self.number_text_ignored.len())
            * std::mem::size_of::<CellRange>()
            + self
                .hyperlinks
                .iter()
                .map(|h| 96 + text(&h.url) + text(&h.location) + text(&h.tooltip))
                .sum::<usize>()
            + self.cf_xml.len()
            + stats
                .iter()
                .filter_map(OnceLock::get)
                .map(stats_bytes)
                .sum::<usize>()
            + computed.as_ref().map_or(0, |c| {
                c.cells.values().map(|v| 64 + text(&v.note)).sum::<usize>()
            });
        if bytes > MAX_TAIL_BYTES {
            return None;
        }
        Some(SheetTail {
            merges: self.merges.clone(),
            hyperlinks: self.hyperlinks.clone(),
            cf_xml: self.cf_xml.clone(),
            number_text_ignored: self.number_text_ignored.clone(),
            stats,
            computed,
        })
    }

    /// Puts the tail of the whole sheet on this head of it, before the head is laid out
    /// (automatic row heights skip merged cells): its rows then paint as the whole sheet's.
    pub(crate) fn graft_tail(&mut self, tail: &SheetTail) {
        self.merges = tail.merges.clone();
        self.hyperlinks = tail.hyperlinks.clone();
        self.cf_xml = tail.cf_xml.clone();
        self.number_text_ignored = tail.number_text_ignored.clone();
        self.cf = OnceLock::new();
        self.cf_stats = OnceLock::from(tail.stats.clone());
        if let Some(c) = &tail.computed {
            self.computed = OnceLock::from(c.clone());
        }
    }
}
