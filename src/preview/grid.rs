//! A read-only grid of a workbook for a viewer that paints cells itself: the geometry of a
//! visible sheet ([`Document::sheet_layout`]), windows of cells as AMBT tiles
//! ([`Document::sheet_tile`], format in [`crate::xlsx::tile_codec`]), the fonts its cell styles
//! name ([`Document::sheet_fonts`]) and find ([`Document::sheet_find`], `find.rs`).
//!
//! The first call on a sheet reads its first rows only (`grid_read.rs`): the first tile and a
//! partial layout ([`GridLayout::complete`] false) come from that head. A host then calls
//! [`Document::sheet_complete`] (or runs a [`super::SheetLoader`] on a worker thread) to read
//! the whole sheet; later tiles come from it and the layout is exact. The workbook, its
//! parsed sheets and its resolved cell styles are kept for the next call. `sheet` is an
//! index into [`Document::sheets`] (visible worksheets only), and AMBT tiles and the layout
//! JSON carry that same index.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;

use super::grid_cache::{stopped, KeptLayout};
use super::grid_read::{Need, Read};
use super::render;
use super::{guard, Document, Error, FontUse, Limits};
use crate::numfmt::Locale;
use crate::text::FontLibrary;
use crate::xlsx::replace::LookIn;
use crate::xlsx::style_table::StyleTable;
use crate::xlsx::tile_codec::{encode_tile, TILE_FORMAT_VERSION};
use crate::xlsx::view::{sheet_layout, LayoutTable, SheetLayout, ViewSheet, ViewWorkbook};

/// How [`Document::sheet_find`] (and every other find of this module) matches.
///
/// Serialised in camelCase, every field optional (`{"caseSensitive": true, "lookIn":
/// "formulas"}`); a missing field keeps its default.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FindOptions {
    /// Match letter case exactly. Default off: case-insensitive (Unicode lowercase; with
    /// [`FindOptions::for_replace`], each character's single-character lowercase as
    /// [`crate::xlsx::replace`] folds).
    pub case_sensitive: bool,
    /// The text must equal the query, not only contain it. Default off.
    pub whole_cell: bool,
    /// Threads a find over a large sheet uses, at most 8; 0 (the default): one per core.
    /// 1 searches on the calling thread only, as every find does on wasm.
    pub threads: usize,
    /// Which text of a cell is matched. [`LookIn::Values`] (the default): the shown text of
    /// every cell. [`LookIn::Formulas`]: a formula cell matches on its formula as the formula
    /// bar shows it, with its leading `=` (`=SUM(A1:A3)`, never its result); any other cell
    /// on its shown text, as with values. [`LookIn::Both`]: a cell matches when its shown
    /// text matches or, for a formula cell, when `=` and its formula matches; a cell that
    /// matches both ways is listed once, so one search answers what a values search and a
    /// formulas search answer together (their union, row-major). JSON `"values"` /
    /// `"formulas"` / `"both"`. With [`FindOptions::for_replace`], `Both` is refused with
    /// [`Error::InvalidOptions`]: a replace rewrites one text per cell.
    pub look_in: LookIn,
    /// Match what Find & Replace ([`crate::xlsx::replace::scan`] with the same case, whole
    /// cell and look-in choices) would touch: the cell's stored input, not its shown text.
    /// Default off. With it a cell matches when the text below contains (equals) the query:
    ///
    /// - a formula cell: `=` and its formula with [`LookIn::Formulas`]; never with
    ///   [`LookIn::Values`];
    /// - text: the text as stored, whatever its number format shows;
    /// - a number: with [`LookIn::Formulas`] the text the cell editor shows
    ///   ([`StyleTable::edit_text`], else its plain decimal form); with [`LookIn::Values`] its
    ///   shown text (a value a conditional format hides never matches);
    /// - a boolean: `TRUE` / `FALSE`;
    /// - an error, an empty cell or a run of styled blanks: never.
    ///
    /// Case folding is per character ([`FindOptions::case_sensitive`]), as replace folds,
    /// so the cells listed are exactly those a replace of the query would list.
    pub for_replace: bool,
}

impl Default for FindOptions {
    fn default() -> FindOptions {
        FindOptions {
            case_sensitive: false,
            whole_cell: false,
            threads: 0,
            look_in: LookIn::Values,
            for_replace: false,
        }
    }
}

impl FindOptions {
    /// Sets [`FindOptions::case_sensitive`].
    pub fn with_case_sensitive(mut self, on: bool) -> FindOptions {
        self.case_sensitive = on;
        self
    }

    /// Sets [`FindOptions::whole_cell`].
    pub fn with_whole_cell(mut self, on: bool) -> FindOptions {
        self.whole_cell = on;
        self
    }

    /// Sets [`FindOptions::threads`].
    pub fn with_threads(mut self, n: usize) -> FindOptions {
        self.threads = n;
        self
    }

    /// Sets [`FindOptions::look_in`].
    pub fn with_look_in(mut self, look_in: LookIn) -> FindOptions {
        self.look_in = look_in;
        self
    }

    /// Sets [`FindOptions::for_replace`].
    pub fn with_for_replace(mut self, on: bool) -> FindOptions {
        self.for_replace = on;
        self
    }
}

/// The cells [`Document::sheet_find`] found.
#[non_exhaustive]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SheetMatches {
    /// `(row, column)`, 0-based sheet coordinates, row-major; at most
    /// [`Limits::max_find_results`].
    pub cells: Vec<(u32, u32)>,
    /// More cells matched than [`Limits::max_find_results`]; the rest are not listed.
    pub truncated: bool,
}

/// The geometry of a sheet for a grid ([`Document::sheet_layout`]): exact once the whole sheet
/// is read, else that of the rows read so far.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq)]
pub struct GridLayout {
    /// The geometry ([`crate::xlsx::view::sheet_layout`]) of what is read.
    pub layout: SheetLayout,
    /// The whole sheet is read: the layout is exact. When false, `layout` covers the rows
    /// read only: its `last_row` is a lower bound, row runs past [`GridLayout::rows_read`]
    /// and the merges the file writes after its cells are missing.
    pub complete: bool,
    /// Rows read (exclusive end) of a partial layout; `None` when complete.
    pub rows_read: Option<u32>,
    /// The sheet's Excel tables ([`crate::xlsx::view::ViewSheet::tables`]): name, range,
    /// header and totals rows, column names. The JSON carries them as `tables`.
    pub tables: Vec<LayoutTable>,
}

/// What [`Document::sheet_layout_json`] writes: the shape the host app's canvas grid reads.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct LayoutJson<'a> {
    format_version: u32,
    sheet_names: Vec<String>,
    sheet_index: u32,
    date1904: bool,
    complete: bool,
    rows_read: Option<u32>,
    tables: &'a [LayoutTable],
    #[serde(flatten)]
    layout: &'a SheetLayout,
}

/// The layout of `view` (visible sheet `sheet`, read as `read`) with its JSON.
pub(super) fn kept_layout(
    book: &ViewWorkbook,
    view: &ViewSheet,
    read: Read,
    sheet: usize,
) -> Result<KeptLayout, Error> {
    let grid = grid_layout(view, read);
    let json = LayoutJson {
        format_version: TILE_FORMAT_VERSION,
        complete: grid.complete,
        rows_read: grid.rows_read,
        sheet_names: render::visible_sheets(book)
            .into_iter()
            .map(|(_, n)| n)
            .collect(),
        sheet_index: u32::try_from(sheet).unwrap_or(u32::MAX),
        date1904: book.date1904(),
        tables: &grid.tables,
        layout: &grid.layout,
    };
    let json = serde_json::to_string(&json).map_err(|e| Error::Corrupt(e.to_string()))?;
    let tail = match read {
        Read::Whole => view.tail().map(Arc::new),
        Read::Head(_) => None,
    };
    Ok(KeptLayout { grid, json, tail })
}

pub(super) fn grid_layout(view: &ViewSheet, read: Read) -> GridLayout {
    let rows_read = match read {
        Read::Whole => None,
        Read::Head(rows) => Some(rows),
    };
    GridLayout {
        layout: sheet_layout(view),
        complete: rows_read.is_none(),
        rows_read,
        tables: view.tables().to_vec(),
    }
}

impl Document {
    /// The locale that number formats of [`Document::sheet_tile`] and the shown text that
    /// [`Document::sheet_find`] matches are written in (separators, short dates, month
    /// names), and that [`Document::sheet_drawings`] draws charts in. Default
    /// [`Locale::EnUs`], the locale of the printed pages ([`Document::to_pdf`],
    /// [`Document::sheet_page_display`]), which this does not change. A new locale drops the
    /// kept drawings.
    pub fn set_locale(&mut self, locale: Locale) {
        if locale != self.locale {
            self.grid.forget_drawings();
        }
        self.locale = locale;
    }

    /// The locale set with [`Document::set_locale`].
    pub fn locale(&self) -> Locale {
        self.locale
    }

    /// The geometry of visible worksheet `sheet` for a virtualised grid: sizes as runs,
    /// extent, frozen pane, merges, gridlines, zoom ([`SheetLayout`], the same value as
    /// [`crate::xlsx::view::sheet_layout`]), of what is read so far. Before the whole sheet is
    /// read ([`Document::sheet_complete`]) that is its first rows, read here if nothing was
    /// ([`GridLayout::complete`] false); the head of a long sheet takes milliseconds where
    /// the whole sheet takes seconds. Honours the limits, the deadline and the
    /// [`super::Cancel`] token. [`Error::OutOfRange`] past the last visible sheet,
    /// [`Error::Unsupported`] for a file that is not a workbook.
    pub fn sheet_layout(&mut self, sheet: usize) -> Result<GridLayout, Error> {
        Ok(self.layout_entry(sheet, Need::Any)?.grid.clone())
    }

    /// [`Document::sheet_layout`] as JSON (camelCase), with `formatVersion`
    /// ([`crate::xlsx::tile_codec::TILE_FORMAT_VERSION`], which a renderer checks against its
    /// own before it decodes a tile), `sheetNames` (the visible sheets,
    /// as [`Document::sheets`] lists them), `sheetIndex` (`sheet`), `date1904`, `complete`, `tables`
    /// ([`GridLayout::tables`]) and `rowsRead` (null when complete) beside the layout's own fields: the object a canvas
    /// grid takes as its sheet layout, ready to hand to a webview as is.
    ///
    /// Once the sheet is read in full the layout and its JSON are kept per sheet, so asking
    /// again (switching back to the tab) takes microseconds; see also
    /// [`Document::prefetch_layouts`].
    pub fn sheet_layout_json(&mut self, sheet: usize) -> Result<String, Error> {
        Ok(self.layout_entry(sheet, Need::Any)?.json.clone())
    }

    /// The layout of visible sheet `sheet` with its JSON: the kept one, else made from what
    /// `need` reads and kept when that is the whole sheet.
    fn layout_entry(&mut self, sheet: usize, need: Need) -> Result<Arc<KeptLayout>, Error> {
        if let Some(kept) = self.grid.layout(sheet) {
            stopped(&self.limits)?;
            return Ok(kept);
        }
        let (kept, read) = self.with_sheet(sheet, need, |book, view, read, _| {
            Ok((kept_layout(book, view, read, sheet)?, read))
        })?;
        Ok(match read {
            Read::Whole => self.grid.keep_layout(sheet, kept),
            Read::Head(_) => Arc::new(kept),
        })
    }

    /// The exact layout of visible sheet `sheet`, read in full if needed, kept.
    pub(super) fn whole_layout(&mut self, sheet: usize) -> Result<Arc<KeptLayout>, Error> {
        self.layout_entry(sheet, Need::Whole)
    }

    /// The window `rows` × `cols` (0-based, end exclusive) of visible worksheet `sheet` as an
    /// AMBT tile ([`crate::xlsx::tile_codec`], read back with
    /// [`crate::xlsx::tile_codec::decode_tile`]): cell text with number formats applied in
    /// [`Document::locale`], resolved styles, merges, sizes, hidden rows and columns. The
    /// tile's sheet index is `sheet`. A window over 65,535 rows or columns is cut there.
    ///
    /// Before the whole sheet is read ([`Document::sheet_complete`]) a tile comes from the
    /// sheet's first rows, read here if they do not reach `rows.end` yet (a few thousand
    /// rows past it, or the whole sheet once that is cheaper). Such a tile has the cells,
    /// styles and sizes of its rows, but not what the file writes after its cells: merges,
    /// conditional formats and hyperlinks; formulas without a cached value show nothing.
    /// Ask for the tiles again after [`Document::sheet_complete`].
    ///
    /// Once the exact layout is out, a tile equals the whole sheet's. A sheet whose cells are
    /// no longer kept (a prefetched sheet past the document's cell budget,
    /// [`super::FinishedSheet::kept`] false, or one dropped since) keeps what its whole read
    /// found after the cells (merges, conditional formats with their range statistics,
    /// hyperlinks, computed formula values), and its tiles come from its first rows with
    /// those: no whole read. A sheet whose conditional formats evaluate formulas, or whose
    /// tail would be too large, is read in full again for its tiles.
    ///
    /// The workbook, its parsed sheets and its resolved styles (one table per locale) are
    /// kept, so the next tile only encodes. Honours the limits, the deadline and the
    /// [`super::Cancel`] token (checked before and after encoding; a call they stop returns
    /// the error, never a tile). [`Error::OutOfRange`] past the last visible sheet,
    /// [`Error::Unsupported`] for a file that is not a workbook.
    pub fn sheet_tile(
        &mut self,
        sheet: usize,
        rows: Range<u32>,
        cols: Range<u32>,
    ) -> Result<Vec<u8>, Error> {
        let index = u32::try_from(sheet).unwrap_or(u32::MAX);
        // A kept whole sheet serves the tile. Once the exact layout is out, a head serves it
        // only with the whole read's tail (merges, conditional formats, computed values), so
        // the tile is the whole sheet's; a sheet without one is read in full.
        let need = match self.grid.layout(sheet) {
            Some(kept) if kept.tail.is_none() => Need::Whole,
            _ => Need::Rows(rows.end),
        };
        self.with_sheet(sheet, need, |_, view, _, table| {
            let table = table()?;
            if guard::expired() {
                return Err(Error::Timeout);
            }
            Ok(encode_tile(view, &table, index, rows, cols))
        })
    }

    /// The fonts the cell styles of visible worksheet `sheet` name, distinct, for a canvas
    /// grid to register before it paints tiles.
    ///
    /// Each [`FontUse`] is named the way a grid writes a style's CSS font
    /// (`[italic ][bold ]<px>px "<font name>", <stand-ins>, <fallback>`): `family` is the
    /// style's font name as the tile carries it (`"`, `\`, `;`, `{`, `}`, `<` and `>` removed,
    /// trimmed), `weight` 700 for bold and 400 otherwise, `italic` as the style says. Its face
    /// is the one this document's [`FontLibrary`] resolves for that name and style, the face
    /// [`Document::page_display`] lays the same font out with (Carlito for Calibri with the
    /// bundled fonts): register [`Document::font_data`] under `family`, `weight` and style as
    /// for pages, and honour the `synthetic_*` flags the same way.
    ///
    /// Covers every cell of the sheet (styled empty cells too). When the sheet has
    /// conditional formats or table styles, which can turn bold or italic on per cell, every
    /// bold and italic variant of each name is listed. Before the whole sheet is read
    /// ([`Document::sheet_complete`]) it lists the fonts of every cell style of the workbook
    /// instead (a superset, read without the sheet's cells), with the variants only for the
    /// table styles in the rows read; ask again after it to drop unused ones and add the
    /// variants of conditional formats. Empty without fonts (an empty library). Honours the
    /// limits, the deadline and the [`super::Cancel`] token.
    ///
    /// The list of a sheet read in full is kept, so asking again takes microseconds.
    pub fn sheet_fonts(&mut self, sheet: usize) -> Result<Vec<FontUse>, Error> {
        if let Some(kept) = self.grid.fonts(sheet) {
            stopped(&self.limits)?;
            return Ok(kept.to_vec());
        }
        let lib = self.fonts.clone();
        let (fonts, read) = self.with_sheet(sheet, Need::Any, |_, view, read, table| {
            let table = table()?;
            Ok((
                fonts_of_sheet(view, &table, &lib, read == Read::Whole)?,
                read,
            ))
        })?;
        if read == Read::Whole {
            self.grid.keep_fonts(sheet, fonts.clone());
        }
        Ok(fonts)
    }

    /// The cells of visible worksheet `sheet` whose shown text contains `query` (or equals
    /// it, [`FindOptions::whole_cell`]), row-major. The shown text is the tile's: number
    /// formats applied in [`Document::locale`], numbers in `General` shortened to the column
    /// width, values a conditional format hides left empty. An empty query matches nothing.
    /// At most [`Limits::max_find_results`] cells, then [`SheetMatches::truncated`].
    ///
    /// Reads the whole sheet first if only its head is read (as [`Document::sheet_complete`]),
    /// then searches the kept sheet (no re-read); honours the deadline and the
    /// [`super::Cancel`] token between cells. [`Error::OutOfRange`] past the last visible sheet,
    /// [`Error::Unsupported`] for a file that is not a workbook. A large sheet is searched on
    /// several threads ([`FindOptions::threads`]); [`Document::sheet_find_page`] returns the
    /// matches a page at a time.
    pub fn sheet_find(
        &mut self,
        sheet: usize,
        query: &str,
        opts: FindOptions,
    ) -> Result<SheetMatches, Error> {
        let max = self.limits.max_find_results;
        let page = self.sheet_find_page(sheet, query, opts, (0, 0), max)?;
        Ok(SheetMatches {
            cells: page.cells,
            truncated: page.next.is_some(),
        })
    }
}

/// Characters a grid strips from a font name before it writes the CSS font.
const CSS_UNSAFE: &[char] = &['"', '\\', ';', '{', '}', '<', '>'];

/// The fonts `view`'s cells name (see [`Document::sheet_fonts`]); those of every cell style
/// of `table` when `view` is not the whole sheet.
pub(super) fn fonts_of_sheet(
    view: &ViewSheet,
    table: &StyleTable,
    lib: &FontLibrary,
    whole: bool,
) -> Result<Vec<FontUse>, Error> {
    let mut styles = BTreeSet::new();
    if whole {
        for (i, cell) in view.cells_in(0..u32::MAX, 0..u32::MAX).enumerate() {
            if guard::expired_every(i, 4096) {
                return Err(Error::Timeout);
            }
            styles.insert(cell.style);
        }
    } else {
        styles.extend((0..table.styles.len()).filter_map(|i| u32::try_from(i).ok()));
    }
    let variants = !view.conditional_formats().is_empty() || !view.style_areas().is_empty();
    let mut wanted: Vec<(String, bool, bool)> = Vec::new();
    let mut push = |name: String, bold: bool, italic: bool| {
        let known = |w: &(String, bool, bool)| w.0 == name && w.1 == bold && w.2 == italic;
        if !name.is_empty() && !wanted.iter().any(known) {
            wanted.push((name, bold, italic));
        }
    };
    for style in styles {
        let font = &table.style(style).font;
        let name: String = font.name.replace(CSS_UNSAFE, "").trim().to_string();
        if variants {
            for (b, i) in [(false, false), (true, false), (false, true), (true, true)] {
                push(name.clone(), b, i);
            }
        } else {
            push(name, font.bold, font.italic);
        }
    }
    Ok(wanted
        .into_iter()
        .filter_map(|(family, bold, italic)| {
            let r = lib.resolve(&family, bold, italic)?;
            Some(FontUse {
                family,
                weight: if bold { 700 } else { 400 },
                italic,
                synthetic_bold: r.synthetic_bold,
                synthetic_italic: r.synthetic_italic,
                face: r.face,
            })
        })
        .collect())
}

impl Limits {
    /// Sets [`Limits::max_find_results`] (at least 1).
    pub fn with_max_find_results(mut self, n: usize) -> Limits {
        self.max_find_results = n.max(1);
        self
    }
}
