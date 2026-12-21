//! Find and stats over a [`DelimitedView`]: the search of `find_scan.rs` (same matcher,
//! blocks, threads, pages, deadline and cancel) over the view's fields.

use std::ops::Range;

use super::find::FindPage;
use super::find_scan::{self, Hit, Matcher, Source};
use super::stats::RangeStats;
use super::{guard, guarded, Error, FindOptions, Limits, ViewFinder};
use crate::delimited::{DelimitedView, TypedValue};
use crate::xlsx::view::{CellRange, CellValue};

/// The fields of a view, searched on their text (what the grid shows).
struct TextSource<'a> {
    view: &'a DelimitedView,
    matcher: &'a Matcher,
}

impl Source for TextSource<'_> {
    type Worker = String;

    fn span(&self) -> Option<(u32, u32)> {
        self.view.row_count().checked_sub(1).map(|last| (0, last))
    }

    fn cells(&self) -> usize {
        (self.view.row_count() as usize).saturating_mul(self.view.col_count().max(1) as usize)
    }

    fn block(
        &self,
        buf: &mut String,
        rows: Range<u32>,
        from: Hit,
        cap: usize,
    ) -> Result<Vec<Hit>, Error> {
        let mut out = Vec::new();
        for (i, (row, rec)) in self.view.rows(rows).enumerate() {
            if guard::expired_every(i, 256) {
                return Err(Error::Timeout);
            }
            for (c, field) in rec.iter().enumerate() {
                let col = c as u32;
                if field.is_empty() || (row, col) < from {
                    continue;
                }
                if self.matcher.hit(field, buf) {
                    out.push((row, col));
                    if out.len() >= cap {
                        return Ok(out);
                    }
                }
            }
        }
        Ok(out)
    }
}

impl ViewFinder {
    /// The first `limit` fields of a delimited file that match `query`, from cell `from` (row,
    /// column; `(0, 0)` for the first page) on, row-major, and the next match after them: the
    /// search [`ViewFinder::sheet_find_page`] runs on a worksheet, over the text each field
    /// shows. A delimited file has no formulas, so both [`FindOptions::look_in`] choices match
    /// the field text, and [`FindOptions::for_replace`] matches it too (the stored input),
    /// with replace's per-character case folding.
    ///
    /// Honours `limits`' deadline ([`Error::Timeout`]) and [`super::Cancel`] token
    /// ([`Error::Cancelled`]) within a block of rows; nothing else of `limits` applies.
    ///
    /// ```
    /// use amba_office::delimited::{DelimitedView, ViewOptions};
    /// use amba_office::preview::{FindOptions, Limits, ViewFinder};
    ///
    /// let view = DelimitedView::open(b"a,b\nTi\xC3\xAAn,x\n".to_vec(), &ViewOptions::default());
    /// let page = ViewFinder::new()
    ///     .delimited_find_page(&view, "TIÊN", FindOptions::default(), (0, 0), 10, &Limits::default())
    ///     .unwrap();
    /// assert_eq!(page.cells, vec![(1, 0)]);
    /// ```
    #[allow(clippy::too_many_arguments)]
    pub fn delimited_find_page(
        &mut self,
        view: &DelimitedView,
        query: &str,
        opts: FindOptions,
        from: (u32, u32),
        limit: usize,
        limits: &Limits,
    ) -> Result<FindPage, Error> {
        if query.is_empty() {
            return Ok(FindPage::default());
        }
        let threads = if opts.threads == 0 || cfg!(target_arch = "wasm32") {
            find_scan::default_threads()
        } else {
            opts.threads.min(find_scan::MAX_THREADS)
        };
        let matcher = Matcher::new(query, opts, '.');
        let src = TextSource {
            view,
            matcher: &matcher,
        };
        let (cells, next) = guarded(limits, || find_scan::run(&src, threads, from, limit))?;
        Ok(FindPage { cells, next })
    }
}

impl DelimitedView {
    /// Stats of `range` as JSON, the same fields and rules as
    /// [`super::Document::sheet_stats`] (`{"sum","count","numericCount","average","min",
    /// "max"}`): `count` counts the non-empty fields; without [`crate::delimited::Typing`]
    /// every field is text, so no number is summed (as the grid's text tiles sum none); with
    /// it, numbers, percentages and dates are summed and booleans counted. Honours `limits`'
    /// deadline and cancel token.
    pub fn stats(&self, range: CellRange, limits: &Limits) -> Result<String, Error> {
        guarded(limits, || {
            let mut stats = RangeStats::default();
            let rows = range.first_row..range.last_row.saturating_add(1);
            let cols = range.first_col..range.last_col.saturating_add(1);
            for (i, (_, rec)) in self.rows(rows).enumerate() {
                if guard::expired_every(i, 1024) {
                    return Err(Error::Timeout);
                }
                for (c, field) in rec.iter().enumerate() {
                    if field.is_empty() || !cols.contains(&(c as u32)) {
                        continue;
                    }
                    let value = match self.value_of(field) {
                        TypedValue::Bool(b) => CellValue::Bool(b),
                        v => match v.number() {
                            Some(n) => CellValue::Number(n),
                            None => CellValue::Text(field),
                        },
                    };
                    stats.add(value);
                }
            }
            stats.json()
        })
    }
}
