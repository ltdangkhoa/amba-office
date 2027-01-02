//! The head of a worksheet for a viewer's first screen (`preview::Document::sheet_tile`): the
//! rows up to a cap, read without parsing the rest of the part, and the hooks a progressive
//! reader needs around the kept sheets.

use std::sync::Arc;

use super::layout::{sheet_layout, SheetLayout};
use super::{
    open_entry, read_external_rels, read_part, read_rels, rels_part_of, Archive, SheetKind,
    ViewSheet, ViewWorkbook,
};
use crate::clock::may_be_asked;
use crate::numfmt::Locale;
use crate::xlsx::style_table::StyleTable;
use crate::xlsx::EResult;

/// Cells a head read keeps at least ([`ViewWorkbook::sheet_head`]): rows past the ones
/// asked are read until there are this many, so a sparse sheet still fills a first screen.
pub const HEAD_MIN_CELLS: usize = 10_000;

/// The head of a worksheet ([`ViewWorkbook::sheet_head`]): the first rows, laid out, for a
/// grid's first screen while the whole sheet is still being read.
#[non_exhaustive]
#[derive(Clone)]
pub struct SheetHead {
    /// The rows read, laid out like a full sheet (automatic row heights, tables). Tiles of
    /// rows below [`SheetHead::rows_read`] come from it as from the whole sheet.
    pub sheet: Arc<ViewSheet>,
    /// The rows read (exclusive end); `None` when the head is the whole sheet (the part
    /// ended before the cap; the workbook then keeps it as the parsed sheet).
    pub rows_read: Option<u32>,
}

/// The geometry of a sheet head ([`SheetHead::layout`]): the [`SheetLayout`] of the rows
/// read, with `complete` and `rowsRead` beside its fields in JSON (the partial layout a grid
/// takes before the exact one).
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HeadLayout {
    /// The whole sheet is read: the layout is exact. When false, `layout.last_row` is a lower
    /// bound, rows past `rows_read` have no runs yet and the merges the file writes after its
    /// cells are missing.
    pub complete: bool,
    /// Rows read (exclusive end) of a partial layout; `None` when complete.
    pub rows_read: Option<u32>,
    /// The geometry of what is read ([`sheet_layout`]).
    #[serde(flatten)]
    pub layout: SheetLayout,
}

impl SheetHead {
    /// The whole sheet is read ([`SheetHead::rows_read`] is `None`).
    pub fn complete(&self) -> bool {
        self.rows_read.is_none()
    }

    /// The layout of the head, marked partial unless it is the whole sheet.
    pub fn layout(&self) -> HeadLayout {
        HeadLayout {
            complete: self.complete(),
            rows_read: self.rows_read,
            layout: sheet_layout(&self.sheet),
        }
    }
}

impl ViewWorkbook {
    /// The sheet at tab `index` if it is parsed and kept already (then as
    /// [`ViewWorkbook::sheet_at`] returns it), without reading anything; `None` too while
    /// another caller is reading it, so a head never waits for a whole read.
    pub(crate) fn kept_sheet(&self, index: usize) -> Option<EResult<Arc<ViewSheet>>> {
        self.loaded.try_get(index)?;
        Some(self.sheet_at(index))
    }

    /// The first rows of the sheet at tab `index`, for a grid's first screen: up to row
    /// `rows` (exclusive, 0-based), and further until [`HEAD_MIN_CELLS`] cells are read; the
    /// read then stops, without inflating the rest of the part. A sheet already parsed and
    /// kept is returned whole ([`SheetHead::rows_read`] `None`), as is one that ends before
    /// the cap (then kept, as [`ViewWorkbook::sheet_at`] would).
    ///
    /// Shared strings and styles are the workbook's, complete. What the part writes after
    /// the rows read (merges, conditional formats, hyperlinks, print settings) is missing, and
    /// formulas without a cached value show nothing. A partial head is not kept: a host keeps
    /// it until the whole sheet is read. In a view that knows the time
    /// ([`ViewWorkbook::with_clock`]) a head with a formula that asks for it is the whole sheet; what
    /// reads such a formula of another sheet shows the saved value until the whole sheet is read.
    ///
    /// The pattern for a large sheet, head now and the whole sheet in the background:
    ///
    /// ```no_run
    /// # use std::sync::Arc;
    /// # use amba_office::numfmt::Locale;
    /// # use amba_office::xlsx::tile_codec::encode_tile;
    /// # use amba_office::xlsx::view::ViewWorkbook;
    /// # fn send_layout(_: String) {}
    /// # fn send_tile(_: Vec<u8>) {}
    /// let wb = Arc::new(ViewWorkbook::open("big.xlsx")?);
    /// let head = wb.sheet_head(0, 2_048)?;
    /// // 1. The partial layout (`"complete":false`, `"rowsRead":N`) and the first tiles.
    /// send_layout(serde_json::to_string(&head.layout()).unwrap());
    /// let styles = wb.style_table(Locale::EnUs)?;
    /// send_tile(encode_tile(&head.sheet, &styles, 0, 0..100, 0..30));
    /// // 2. The whole sheet on a worker thread; the workbook keeps it.
    /// if !head.complete() {
    ///     let wb = wb.clone();
    ///     std::thread::spawn(move || {
    ///         if let Ok(sheet) = wb.sheet_at(0) {
    ///             // 3. The exact layout (`"complete":true`): the grid updates in place,
    ///             //    and tiles past the head come from `sheet` from now on.
    ///             let layout = amba_office::xlsx::view::sheet_layout(&sheet);
    ///             send_layout(serde_json::to_string(&layout).unwrap());
    ///         }
    ///     });
    /// }
    /// # Ok::<(), String>(())
    /// ```
    ///
    /// A tile of rows at or past [`SheetHead::rows_read`] needs the whole sheet: a host
    /// either waits for [`ViewWorkbook::sheet_at`] (a second caller waits for the read already
    /// running, it does not start another) or asks for a longer head. A head call does not
    /// wait for a whole read running on another thread: it reads its rows itself.
    pub fn sheet_head(&self, index: usize, rows: u32) -> EResult<SheetHead> {
        self.sheet_head_with(index, rows, HEAD_MIN_CELLS)
    }

    /// [`ViewWorkbook::sheet_head`] reading at least `min_cells` cells. Shared strings and styles are
    /// the workbook's, complete. What the part writes after the rows read (merges,
    /// conditional formats, hyperlinks, print settings) is missing, and formulas without a
    /// cached value show nothing. Not kept, unless the part ended first ([`SheetHead::rows`]).
    pub(crate) fn sheet_head_with(
        &self,
        index: usize,
        rows: u32,
        min_cells: usize,
    ) -> EResult<SheetHead> {
        self.sheet_head_tail(index, rows, min_cells, None)
    }

    /// [`ViewWorkbook::sheet_head_with`]; a partial head gets `tail` (taken from a whole read
    /// of the same sheet) before it is laid out, so its rows paint as the whole sheet's:
    /// merges, conditional formats, hyperlinks and computed formula values included.
    pub(crate) fn sheet_head_tail(
        &self,
        index: usize,
        rows: u32,
        min_cells: usize,
        tail: Option<&super::SheetTail>,
    ) -> EResult<SheetHead> {
        if let Some(sheet) = self.kept_sheet(index) {
            return Ok(SheetHead {
                sheet: sheet?,
                rows_read: None,
            });
        }
        let entry = self
            .sheets
            .get(index)
            .ok_or_else(|| format!("no sheet at index {index}"))?;
        let (Some(part), SheetKind::Worksheet) = (&entry.part, entry.kind) else {
            return Ok(SheetHead {
                sheet: self.sheet_at(index)?,
                rows_read: None,
            });
        };
        let mut archive = self.archive.clone();
        let (mut parsed, read) = match open_entry(&mut archive, part)? {
            Some(r) => {
                let size = r.get_ref().size();
                ViewSheet::parse_head(r, self.sst.clone(), rows, min_cells, size)?
            }
            None => (ViewSheet::empty(self.sst.clone()), None),
        };
        let _whole = crate::preview::guard::whole();
        if let (Some(t), Some(_)) = (tail, read) {
            parsed.graft_tail(t);
        }
        // Its rows would show another day until the whole sheet is read.
        if read.is_some() && self.clock().is_some() && may_be_asked(parsed.texts()) {
            return Ok(SheetHead {
                sheet: self.sheet_at(index)?,
                rows_read: None,
            });
        }
        self.lay_out(&mut archive, part, &mut parsed);
        if read.is_some() {
            self.tell_outside(index, &parsed);
            return Ok(SheetHead {
                sheet: Arc::new(parsed),
                rows_read: read,
            });
        }
        // The whole sheet after all: keep it, as a full read would have.
        {
            let mut slot = self.loaded.slot(index).ok_or("no sheet slot")?;
            if slot.is_none() {
                *slot = Some(Arc::new(parsed));
            }
        }
        self.loaded.filled(index);
        Ok(SheetHead {
            sheet: self.sheet_at(index)?,
            rows_read: None,
        })
    }

    /// What a parsed worksheet needs before a viewer shows it: hyperlink targets, table and
    /// pivot styles, Excel's automatic row heights and the shown range.
    pub(super) fn lay_out(&self, archive: &mut Archive, part: &str, parsed: &mut ViewSheet) {
        if parsed.hyperlinks().iter().any(|h| h.rid.is_some()) {
            let targets = read_external_rels(archive, &rels_part_of(part));
            parsed.resolve_hyperlinks(&targets);
        }
        // Excel's automatic row heights need the fonts; a broken styles part only costs
        // them, not the sheet.
        let fonts = self
            .font_table()
            .unwrap_or_else(|_| Arc::new(StyleTable::default_for(Locale::default())));
        for rel in read_rels(archive, &rels_part_of(part)).unwrap_or_default() {
            let Ok(Some(xml)) = read_part(archive, &rel.target) else {
                continue;
            };
            let area = match rel.ty.rsplit('/').next() {
                Some("table") => {
                    parsed
                        .tables
                        .extend(super::layout::LayoutTable::parse(&xml));
                    crate::xlsx::table_style::StyleArea::parse_table(&xml)
                }
                Some("pivotTable") => crate::xlsx::table_style::parse_pivot_area(&xml),
                _ => None,
            };
            parsed.areas.extend(area);
        }
        parsed.clock = self.clock();
        parsed.fit_rows(&fonts);
        parsed.measure_shown(|xf| fonts.style(xf).draws());
    }
}
