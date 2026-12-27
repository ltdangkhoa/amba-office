//! Excel's sizing rules for the viewer: the default column width and the
//! automatic height of rows.
//!
//! # Columns
//!
//! A `<col width>` is a stored width: characters of the default font's maximum digit width
//! (MDW), cell padding included. Excel draws it as
//! `px = trunc(((256 × width + trunc(128 / MDW)) / 256) × MDW)` ([`col_width_px`]; the app's
//! `colWidthPx` uses the same formula). Without `<col>`, a column takes
//! `sheetFormatPr defaultColWidth` (also a stored width) or, without that, Excel's rule for
//! `baseColWidth` (default 8): `baseColWidth × MDW + 5` px of padding, rounded up to a
//! multiple of 8 px ([`width_from_base_col_width`]). With Calibri 11 (MDW 7 px) that is
//! 56 + 5 = 61 → 64 px, Excel's familiar default column, which its dialog shows as 8.43
//! (the width without padding: `(64 − 5) / 7`). Using 8.43 as a stored width gave 59 px.
//!
//! MDW is fixed at 7 px, Calibri 11 and Arial 10 at 96 DPI (Carlito's digits, Calibri's
//! widths, are 1038/2048 em: 7.43 px at 11 pt, 7 whole pixels), so a workbook whose Normal
//! style uses another font or size still gets Calibri 11 column widths.
//!
//! # Rows
//!
//! Excel sizes a row automatically unless the row has `customHeight="1"`:
//! - The sheet's default row (`sheetFormatPr defaultRowHeight`) is kept as written. Excel
//!   writes its own value there (15 pt for Calibri 11). Without the attribute the default
//!   is the line height of the default font (style 0). Some other renderers print these rows at
//!   14.25 pt (19 px, from Carlito's metrics); we follow Excel. `dyDescent` (x14ac) is
//!   Excel's baseline offset for drawing text, and Excel does not use it to size rows, so
//!   it is ignored.
//! - A row grows to the tallest line height of the fonts of its non-empty cells
//!   ([`line_height_pt_for`]), so 14 pt Vietnamese capitals keep their stacked marks. This
//!   applies also when the row has an `ht` without `customHeight`: Excel's own `ht` already
//!   includes it, and a smaller value from another writer would clip the text.
//! - A row with no `ht` also grows for wrapped text: lines × line height, with the line
//!   count from the column width (see `wrapped_lines`). Where the file stores an
//!   `ht`, Excel shows that height and does not refit wrapped text on open, so neither do we.
//! - A row never shrinks below the sheet default, custom heights and `ht="0"` rows are
//!   kept, hidden rows stay hidden, and in a `zeroHeight` sheet rows without their own
//!   `<row>` attributes stay hidden.
//! - Wrapped text in a hidden or zero-width column is not measured (its width would make
//!   every character a line), and hidden rows are not measured at all.
//! - Like Excel's AutoFit, cells in a merge that spans rows are ignored, and merged cells
//!   do not grow a row for wrapped text. Rotated text, rich-text runs with their own sizes
//!   and the row's default style are not considered.
//!
//! # Line heights
//!
//! Up to 22 pt, Calibri and Cambria rows come from the font metrics, the way GDI sizes a font
//! for Excel: the pixel size is `round(pt × 96 / 72)` and the row
//! `round(winAscent × px / em) + round(winDescent × px / em) + 2` px (`gdi_line_px`). With
//! Carlito's win metrics (1950 + 550 per 2048 em, the same as Calibri's) this reproduces every
//! entry of Excel's Calibri table from 8 to 22 pt (11 pt → 20 px = 15 pt, 14 pt → 25 px =
//! 18.75 pt) and also gives the sizes between them, which the table could only interpolate
//! (15 pt → 26 px = 19.5 pt, interpolation said 27 px). Caladea's metrics (950 + 222 per
//! 1000) give the same pixels as Cambria's (1946 + 455 per 2048) at every size; Excel's own
//! Cambria rows were not measured, so Cambria follows the rule unconfirmed.
//!
//! Above 22 pt Excel's Calibri rows are 1–6 px taller than the rule (24 pt → 42 px, rule 41;
//! 72 pt → 125 px, rule 119), which the metrics do not explain (Calibri has no `VDMX` or
//! `hdmx` table that would). So above 22 pt every font uses Excel's measured Calibri table
//! (`LINE_HEIGHTS`, interpolated, whole pixels), as do all other fonts at every size: an
//! approximation (Excel measures each font; Arial 10 → 12.75 pt agrees, tall-ascender fonts
//! are a little taller). The rule needs only the constants, so heights do
//! not depend on the `bundled-fonts` feature; a test checks them against the bundled files.
//!
//! Arial, Times New Roman and Courier New stay on the table although their bundled twins
//! (Liberation Sans, Serif, Mono) have exactly the Office fonts' win metrics (1854 + 434,
//! 1825 + 443 and 1705 + 615 per 2048 em). Unlike Calibri, those Office fonts carry a `VDMX`
//! table, which GDI may consult for a font's pixel height instead of the win metrics, and
//! Liberation has none; for Arial the rule and `VDMX` disagree at most sizes (10 pt: rule
//! 17 px, `VDMX` 18 px, Excel 17 px). Without Excel's own rows for those fonts the rule would
//! be a guess, so they keep the table until they are measured.
//!
//! # Wrapped text
//!
//! With the `bundled-fonts` feature, text in a font with a bundled metric twin (Calibri,
//! Cambria, Arial, Helvetica, Times New Roman, Times, Courier New, Courier, or the twins
//! themselves) is broken into lines by the text engine ([`crate::text`]) with that twin, so
//! the line count uses the Office font's advance widths; the usable width is the column's
//! pixels minus 5 px of padding. A build without the feature breaks the same text by the twin's
//! advances, which it keeps as numbers (`twin_advances.rs`). Other fonts use an estimate from
//! Calibri proportions.

use std::collections::HashMap;

use super::{CellRange, Raw, RowMeta, ViewSheet};
use crate::xlsx::style_table::{Font, StyleTable};

/// Maximum digit width in pixels of Excel's default font, Calibri 11 at 96 DPI; a sheet
/// measures its own from the Normal style ([`ViewSheet::max_digit_width`]).
pub const MAX_DIGIT_WIDTH_PX: f64 = 7.0;
/// Excel's largest row height in points.
const MAX_ROW_HEIGHT: f64 = 409.0;
/// Excel's cell padding in pixels (2 on each side and the gridline).
const PADDING_PX: f64 = 5.0;

/// Pixels of a stored column width (characters of `mdw` px, padding included) at 100 %.
pub fn col_width_px(width: f64, mdw: f64) -> u32 {
    let px = ((256.0 * width + (128.0 / mdw).trunc()) / 256.0 * mdw).trunc();
    px.max(0.0) as u32
}

/// The stored default column width for `sheetFormatPr baseColWidth`: `base × MDW + 5` px
/// rounded up to a multiple of 8 px, back in characters (8 → 9.140625, 64 px at MDW 7).
pub fn width_from_base_col_width(base: u32, mdw: f64) -> f64 {
    let px = ((base as f64 * mdw + PADDING_PX) / 8.0).ceil() * 8.0;
    (px / mdw * 256.0).trunc() / 256.0
}

/// Excel's row height (points) for Calibri at these sizes (points), 96 DPI.
const LINE_HEIGHTS: [(f64, f64); 16] = [
    (8.0, 11.25),
    (9.0, 12.0),
    (10.0, 12.75),
    (11.0, 15.0),
    (12.0, 15.75),
    (14.0, 18.75),
    (16.0, 21.0),
    (18.0, 23.25),
    (20.0, 26.25),
    (22.0, 28.5),
    (24.0, 31.5),
    (26.0, 33.75),
    (28.0, 36.75),
    (36.0, 46.5),
    (48.0, 63.0),
    (72.0, 93.75),
];

/// Largest size (points) at which the metric rule reproduces Excel's Calibri rows.
const METRIC_RULE_MAX_PT: f64 = 22.0;
/// Pixels Excel adds to a font's GDI height for a row.
const ROW_PAD_PX: f64 = 2.0;

/// OS/2 `usWinAscent`, `usWinDescent` and units per em of a font with a bundled metric twin.
#[derive(Clone, Copy, Debug, PartialEq)]
struct WinMetrics {
    ascent: f64,
    descent: f64,
    em: f64,
}

/// Carlito's win metrics, equal to Calibri's (checked against `fonts/Carlito-Regular.ttf`).
const CALIBRI_METRICS: WinMetrics = WinMetrics {
    ascent: 1950.0,
    descent: 550.0,
    em: 2048.0,
};
/// Caladea's win metrics, Cambria's in 1000 units (checked against `fonts/caladea-regular.ttf`).
const CAMBRIA_METRICS: WinMetrics = WinMetrics {
    ascent: 950.0,
    descent: 222.0,
    em: 1000.0,
};

/// The win metrics of `family` when it is Calibri or Cambria (or their bundled twins).
fn metrics_of(family: &str) -> Option<WinMetrics> {
    match family.trim().to_ascii_lowercase().as_str() {
        "calibri" | "carlito" => Some(CALIBRI_METRICS),
        "cambria" | "caladea" => Some(CAMBRIA_METRICS),
        _ => None,
    }
}

/// GDI's row pixels for a font of `size` points with win metrics `m` at 96 DPI: the pixel
/// size is rounded, then the ascent and the descent each, plus Excel's 2 px.
fn gdi_line_px(m: WinMetrics, size: f64) -> f64 {
    let ppem = (size * 96.0 / 72.0).round();
    (m.ascent * ppem / m.em).round() + (m.descent * ppem / m.em).round() + ROW_PAD_PX
}

/// The height (points) of a single line of text in `family` at `size` points: what an
/// automatically sized row needs for it, in whole pixels (multiples of 0.75 pt). Calibri and
/// Cambria up to 22 pt come from their metrics, everything else from Excel's Calibri table
/// ([`line_height_pt`]); the module docs give the reasons.
pub fn line_height_pt_for(family: &str, size: f64) -> f64 {
    let size = if size.is_finite() && size > 0.0 {
        size
    } else {
        11.0
    };
    match metrics_of(family) {
        Some(m) if size <= METRIC_RULE_MAX_PT => (gdi_line_px(m, size) * 0.75).min(MAX_ROW_HEIGHT),
        _ => line_height_pt(size),
    }
}

/// The height (points) of a single line of text in a font of `size` points by Excel's
/// Calibri row-height table, interpolated between its sizes, in whole pixels (multiples of
/// 0.75 pt).
pub fn line_height_pt(size: f64) -> f64 {
    let size = if size.is_finite() && size > 0.0 {
        size
    } else {
        11.0
    };
    let (first, last) = (LINE_HEIGHTS[0], LINE_HEIGHTS[LINE_HEIGHTS.len() - 1]);
    let pt = if size <= first.0 {
        size * first.1 / first.0
    } else if size >= last.0 {
        size * last.1 / last.0
    } else {
        let i = LINE_HEIGHTS.partition_point(|&(s, _)| s <= size);
        let ((s0, h0), (s1, h1)) = (LINE_HEIGHTS[i - 1], LINE_HEIGHTS[i]);
        h0 + (h1 - h0) * (size - s0) / (s1 - s0)
    };
    let px = (pt / 0.75 - 1e-9).ceil().max(1.0);
    (px * 0.75).min(MAX_ROW_HEIGHT)
}

/// Estimated advance of `c` in maximum digit widths (Calibri proportions).
fn advance(c: char) -> f64 {
    match c as u32 {
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F => {
            0.0
        }
        0x1100..=0x115F
        | 0x2E80..=0xA4CF
        | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF
        | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6 => 2.0,
        _ if c == ' ' => 0.45,
        _ if c.is_ascii_digit() => 1.0,
        _ if c.is_uppercase() => 1.15,
        _ => 0.9,
    }
}

/// Whether `family` is an Office font with a bundled metric twin, or such a twin.
#[cfg(feature = "bundled-fonts")]
pub(super) fn has_bundled_twin(family: &str) -> bool {
    matches!(
        family.trim().to_ascii_lowercase().as_str(),
        "calibri"
            | "calibri light"
            | "carlito"
            | "cambria"
            | "caladea"
            | "arial"
            | "helvetica"
            | "liberation sans"
            | "times new roman"
            | "times"
            | "liberation serif"
            | "courier new"
            | "courier"
            | "liberation mono"
    )
}

/// Lines `text` takes when wrapped in a column `px` pixels wide in `font`: measured by
/// the text engine for fonts with a bundled twin (without the font files, from the twin's
/// advances), else [`estimated_lines`].
fn wrapped_lines(text: &str, px: u32, font: &Font) -> usize {
    #[cfg(feature = "bundled-fonts")]
    if has_bundled_twin(&font.name) {
        return measured_lines(text, px, font);
    }
    #[cfg(not(feature = "bundled-fonts"))]
    if let Some(lines) = table_lines(text, px, font) {
        return lines;
    }
    estimated_lines(text, px, font.size)
}

/// Lines of `text` laid out by the text engine with the bundled faces (Carlito for Calibri,
/// Caladea for Cambria, Liberation for Arial, Times New Roman and Courier New) in the column's
/// width less the padding.
#[cfg(feature = "bundled-fonts")]
fn measured_lines(text: &str, px: u32, font: &Font) -> usize {
    use crate::text::{layout_paragraph, FontLibrary, Paragraph, RunStyle};
    use std::sync::OnceLock;
    static FONTS: OnceLock<FontLibrary> = OnceLock::new();
    let fonts = FONTS.get_or_init(FontLibrary::bundled);
    let avail_pt = ((px as f64 - PADDING_PX).max(1.0) * 0.75) as f32;
    let size = if font.size.is_finite() && font.size > 0.0 {
        font.size
    } else {
        11.0
    };
    let style = RunStyle {
        bold: font.bold,
        italic: font.italic,
        ..RunStyle::new(font.name.as_str(), size as f32)
    };
    let mut lines = 0;
    for para in text.split('\n') {
        let para = para.trim_end_matches('\r');
        lines += match layout_paragraph(fonts, &Paragraph::plain(para, style.clone()), avail_pt) {
            Ok(l) => l.lines.len().max(1),
            Err(_) => estimated_lines(para, px, size),
        };
    }
    lines.max(1)
}

/// [`measured_lines`] without the font files: broken by the advances of the font's twin.
#[cfg(any(test, not(feature = "bundled-fonts")))]
fn table_lines(text: &str, px: u32, font: &Font) -> Option<usize> {
    let twin = super::twin_advances::Twin::of(font)?;
    let width = ((px as f64 - PADDING_PX).max(1.0) * 0.75) as f32;
    let size = if font.size.is_finite() && font.size > 0.0 {
        font.size
    } else {
        11.0
    };
    let lines = text
        .split('\n')
        .map(|p| twin.lines(p.trim_end_matches('\r'), width, size as f32, advance))
        .sum::<usize>();
    Some(lines.max(1))
}

/// Lines `text` takes when wrapped in a column `px` pixels wide in a `size` pt font:
/// greedy breaks at spaces, explicit line breaks kept, over-long words split. An estimate
/// from Calibri proportions, not a measurement.
fn estimated_lines(text: &str, px: u32, size: f64) -> usize {
    let avail = (px as f64 - PADDING_PX).max(1.0);
    let unit = MAX_DIGIT_WIDTH_PX * size / 11.0;
    let space = advance(' ') * unit;
    let mut lines = 0;
    for para in text.split('\n') {
        let (mut n, mut x) = (1usize, 0.0f64);
        for word in para
            .trim_end_matches('\r')
            .split(' ')
            .filter(|w| !w.is_empty())
        {
            let w: f64 = word.chars().map(advance).sum::<f64>() * unit;
            if x > 0.0 && x + space + w > avail {
                n += 1;
                x = 0.0;
            } else if x > 0.0 {
                x += space;
            }
            if w > avail {
                let extra = (w / avail).ceil() as usize - 1;
                n += extra;
                x = w - extra as f64 * avail;
            } else {
                x += w;
            }
        }
        lines += n;
    }
    lines.max(1)
}

#[cfg(test)]
thread_local! {
    /// Off: `fit_rows` measures every wrapped cell, as before its shortcuts (tests compare).
    pub(in crate::xlsx::view) static FIT_SHORTCUTS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Whether `fit_rows` skips wrapped text in rows whose stored height wins anyway and reuses
/// the lines of a text it measured already; both leave the result as it was.
fn shortcuts() -> bool {
    #[cfg(test)]
    return FIT_SHORTCUTS.with(|s| s.get());
    #[cfg(not(test))]
    true
}

impl ViewSheet {
    /// Height in points `text` needs in column `col` with wrapping on, in `font`: lines (line
    /// breaks and the column width) × the font's line height, as automatic rows are sized.
    /// The row a line break typed into a cell grows to.
    pub fn wrapped_height_pt(&self, col: u32, text: &str, font: &Font) -> f64 {
        let line = line_height_pt_for(&font.name, font.size);
        if self.col_hidden(col) {
            return line;
        }
        (line * wrapped_lines(text, self.col_width_px(col), font) as f64).min(MAX_ROW_HEIGHT)
    }

    /// Applies Excel's automatic row heights (see the module rules) for the fonts and
    /// alignment of `table`. Called once, when the workbook loads the sheet.
    pub(in crate::xlsx::view) fn fit_rows(&mut self, table: &StyleTable) {
        let normal = table.normal_font();
        self.mdw = super::max_digit_width(normal);
        self.date1904 = table.date1904;
        if !self.default_row_height_set {
            self.default_row_height = line_height_pt_for(&normal.name, normal.size);
        }
        let needs = self.row_needs(table, self.cells.stored());
        self.apply_row_needs(needs);
    }

    /// [`Self::fit_rows`] again for `rows` only, after their cells changed (an edit patched
    /// in memory): each of these rows gets its height as the file states it, then its
    /// automatic height from its cells, the same as fitting the whole sheet would give it.
    /// The other rows and the sheet's defaults are left as they are.
    pub(in crate::xlsx::view) fn refit_rows(
        &mut self,
        table: &StyleTable,
        rows: &std::collections::BTreeSet<u32>,
    ) {
        restore_rows(&mut self.rows, &self.rows_file, rows);
        let needs = self.row_needs(
            table,
            rows.iter()
                .flat_map(|&r| self.cells.stored_window(r..r + 1, 0..u32::MAX)),
        );
        self.apply_row_needs(needs);
    }

    /// (row, single-line need, need with wrapped text) of the rows of `cells` (row-major).
    fn row_needs(
        &self,
        table: &StyleTable,
        cells: impl Iterator<Item = super::Cell>,
    ) -> Vec<(u32, f64, f64)> {
        let base = self.default_row_height;
        // (row, single-line need, need with wrapped text), rows ascending.
        let mut needs: Vec<(u32, f64, f64)> = Vec::new();
        // The current height of the row being scanned (cells are row-major), and whether the
        // wrapped need is used for it: only a row without a stored height (see below).
        let mut current = (u32::MAX, base);
        let mut row_is_hidden = false;
        let mut wrap_counts = false;
        // Lines of a text already wrapped in this column width and style:
        // a sheet repeats texts, and laying each one out again dominated the sheet's read.
        let mut lines_of: HashMap<(&str, u32, u32), usize> = HashMap::new();
        // Per cell style: its line height and whether it wraps (unrotated); the last style
        // is kept apart, as neighbouring cells mostly share one.
        let mut per_xf: HashMap<u32, (f64, bool)> = HashMap::new();
        let mut last_xf: Option<(u32, f64, bool)> = None;
        let mut merges = MergeIndex::new(&self.merges);
        for c in cells {
            let text = match c.value {
                Raw::Empty => continue,
                Raw::Shared(_) | Raw::Local(_) => Some(c.value),
                _ => None,
            };
            let (line, wraps) = match last_xf {
                Some((xf, line, wraps)) if xf == c.style => (line, wraps),
                _ => {
                    let (line, wraps) = *per_xf.entry(c.style).or_insert_with(|| {
                        let style = table.style(c.style);
                        (
                            line_height_pt_for(&style.font.name, style.font.size),
                            style.alignment.wrap && style.alignment.rotation == 0,
                        )
                    });
                    last_xf = Some((c.style, line, wraps));
                    (line, wraps)
                }
            };
            // Wrapped text in a hidden or zero-width column is not measured: at width 0 every
            // character would wrap onto its own line and the row would grow tall.
            let wrap = text.is_some() && wraps && !self.col_hidden(c.col);
            if current.0 != c.row {
                current = (c.row, self.row_height(c.row));
                row_is_hidden = self.row_hidden(c.row);
                wrap_counts = match self.row_meta(c.row) {
                    Some(m) => m.height.is_none(),
                    None => !self.rows_hidden_by_default,
                } || !shortcuts();
            }
            if row_is_hidden {
                continue;
            }
            if line <= current.1 && !wrap {
                continue;
            }
            let merge = merges.at(c.row, c.col);
            if merge.is_some_and(|m| m.first_row != m.last_row) {
                continue;
            }
            let mut wrapped = line;
            if let (true, true, None, Some(v)) = (wrap, wrap_counts, merge, text) {
                if let super::CellValue::Text(t) = self.value_of(v) {
                    let style = table.style(c.style);
                    let px = self.col_width_px(c.col);
                    let lines = if shortcuts() {
                        *lines_of
                            .entry((t, px, c.style))
                            .or_insert_with(|| wrapped_lines(t, px, &style.font))
                    } else {
                        wrapped_lines(t, px, &style.font)
                    };
                    wrapped = (line * lines as f64).min(MAX_ROW_HEIGHT);
                }
            }
            match needs.last_mut() {
                Some(n) if n.0 == c.row => {
                    n.1 = n.1.max(line);
                    n.2 = n.2.max(wrapped);
                }
                _ => needs.push((c.row, line, wrapped)),
            }
        }

        drop(lines_of);
        drop(merges);
        needs
    }

    /// Applies [`Self::row_needs`] to the row heights.
    fn apply_row_needs(&mut self, needs: Vec<(u32, f64, f64)>) {
        let base = self.default_row_height;
        let mut added = Vec::new();
        for (row, line, wrapped) in needs {
            match self.rows.binary_search_by_key(&row, |r| r.0) {
                Ok(i) => {
                    let m = &mut self.rows[i].1;
                    // Custom heights and `ht="0"` stay; a stored `ht` only grows for fonts.
                    let want = match m.height {
                        Some(h) if m.custom_height || h == 0.0 => continue,
                        Some(h) => (line > h).then_some(line),
                        None => (wrapped.max(line) > base).then_some(wrapped.max(line)),
                    };
                    if let Some(h) = want {
                        m.height = Some(h);
                        m.fitted = true;
                    }
                }
                Err(_) if self.rows_hidden_by_default => {}
                Err(_) => {
                    let h = wrapped.max(line);
                    if h > base {
                        added.push((
                            row,
                            RowMeta {
                                height: Some(h),
                                fitted: true,
                                ..RowMeta::default()
                            },
                        ));
                    }
                }
            }
        }
        if !added.is_empty() {
            self.rows.extend(added);
            self.rows.sort_by_key(|r| r.0);
        }
    }
}

/// Puts the rows of `edited` in `rows` back to what `file` says of them (a row the file does
/// not list is taken out); both lists are sorted by row. One pass over the rows from the first
/// edited one to the last: taking the rows out and in one by one would move the rest of the
/// list each time, which takes seconds when every row of a large sheet has a stored height.
fn restore_rows(
    rows: &mut Vec<(u32, RowMeta)>,
    file: &[(u32, RowMeta)],
    edited: &std::collections::BTreeSet<u32>,
) {
    let (Some(&first), Some(&last)) = (edited.first(), edited.last()) else {
        return;
    };
    let from = rows.partition_point(|m| m.0 < first);
    let to = rows.partition_point(|m| m.0 <= last);
    let mut between: Vec<(u32, RowMeta)> = rows[from..to]
        .iter()
        .filter(|m| !edited.contains(&m.0))
        .cloned()
        .collect();
    between.extend(edited.iter().filter_map(|r| {
        let i = file.binary_search_by_key(r, |m| m.0).ok()?;
        Some(file[i].clone())
    }));
    // Two sorted runs without a row in common.
    between.sort_by_key(|m| m.0);
    rows.splice(from..to, between);
}

/// The merges over the rows `fit_rows` visits, ascending: a sweep keeps the merges that
/// span the current row, so finding the merge of a cell costs the merges on its row, not
/// all of them. [`MergeIndex::at`] answers as `merges.iter().find(contains)` did: the first
/// merge in file order that holds the cell.
struct MergeIndex<'a> {
    merges: &'a [CellRange],
    /// Indexes into `merges`, by first row.
    by_first: Vec<usize>,
    /// Next entry of `by_first` not yet active.
    next: usize,
    /// Indexes of the merges spanning `row`.
    active: Vec<usize>,
    row: Option<u32>,
}

impl<'a> MergeIndex<'a> {
    fn new(merges: &'a [CellRange]) -> Self {
        let mut by_first: Vec<usize> = (0..merges.len()).collect();
        by_first.sort_by_key(|&i| merges[i].first_row);
        MergeIndex {
            merges,
            by_first,
            next: 0,
            active: Vec::new(),
            row: None,
        }
    }

    /// The first merge (file order) holding (`row`, `col`).
    fn at(&mut self, row: u32, col: u32) -> Option<&'a CellRange> {
        if self.merges.is_empty() {
            return None;
        }
        if self.row != Some(row) {
            if self.row.is_some_and(|r| r > row) {
                // Rows went back (not the case for a parsed sheet): sweep again.
                self.next = 0;
                self.active.clear();
            }
            while let Some(&i) = self.by_first.get(self.next) {
                if self.merges[i].first_row > row {
                    break;
                }
                self.active.push(i);
                self.next += 1;
            }
            let merges = self.merges;
            self.active.retain(|&i| merges[i].last_row >= row);
            self.row = Some(row);
        }
        self.active
            .iter()
            .copied()
            .filter(|&i| self.merges[i].contains(row, col))
            .min()
            .map(|i| &self.merges[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The wrapping helpers take pixels; the cases are written as stored widths at MDW 7.
    fn wrapped_lines(text: &str, width: f64, font: &Font) -> usize {
        super::wrapped_lines(text, col_width_px(width, 7.0), font)
    }

    fn estimated_lines(text: &str, width: f64, size: f64) -> usize {
        super::estimated_lines(text, col_width_px(width, 7.0), size)
    }

    #[test]
    fn merge_index_finds_the_first_merge_in_file_order() {
        let r = |a: &str| CellRange::parse(a).unwrap();
        // Overlapping, out of row order, single-row and tall merges.
        let merges = vec![
            r("C3:D9"),
            r("A1:B2"),
            r("B2:E4"),
            r("A20:Z20"),
            r("D5:D6"),
            r("A7:C30"),
        ];
        let mut idx = MergeIndex::new(&merges);
        for row in 0..40 {
            for col in 0..30 {
                let want = merges.iter().find(|m| m.contains(row, col));
                assert_eq!(idx.at(row, col), want, "({row}, {col})");
            }
        }
        // Rows going back sweep again.
        assert_eq!(idx.at(1, 1), Some(&merges[1]));
        assert_eq!(MergeIndex::new(&[]).at(0, 0), None);
    }

    /// [`restore_rows`] one row at a time, as it was first written: the reference.
    fn restore_one_by_one(
        rows: &mut Vec<(u32, RowMeta)>,
        file: &[(u32, RowMeta)],
        edited: &std::collections::BTreeSet<u32>,
    ) {
        for &r in edited {
            if let Ok(i) = rows.binary_search_by_key(&r, |m| m.0) {
                rows.remove(i);
            }
            if let Ok(i) = file.binary_search_by_key(&r, |m| m.0) {
                let at = rows.partition_point(|m| m.0 < r);
                rows.insert(at, file[i].clone());
            }
        }
    }

    /// `n` rows the file lists (those `listed` keeps), and the same after automatic heights:
    /// some grown, and some rows the file does not list added.
    #[allow(clippy::type_complexity)]
    fn row_lists(
        n: u32,
        listed: impl Fn(u32) -> bool,
    ) -> (Vec<(u32, RowMeta)>, Vec<(u32, RowMeta)>) {
        let (mut file, mut rows) = (Vec::new(), Vec::new());
        for r in 0..n {
            let fitted = RowMeta {
                height: Some(40.0),
                fitted: true,
                ..RowMeta::default()
            };
            if listed(r) {
                let meta = RowMeta {
                    height: (r % 4 != 3).then_some(15.0 + f64::from(r % 3)),
                    custom_height: r % 6 == 0,
                    hidden: r % 5 == 0,
                    style: (r % 9 == 0).then_some(3),
                    fitted: false,
                };
                file.push((r, meta.clone()));
                rows.push((r, if r % 7 == 0 { fitted } else { meta }));
            } else if r % 11 == 0 {
                rows.push((r, fitted));
            }
        }
        (file, rows)
    }

    #[test]
    fn restored_rows_equal_one_by_one() {
        let n = 600u32;
        let lists = [
            ("every row", row_lists(n, |_| true)),
            ("some rows", row_lists(n, |r| r % 3 != 0)),
            ("a gap", row_lists(n, |r| !(100..500).contains(&r))),
            ("no row", row_lists(n, |_| false)),
        ];
        let edits: [(&str, Vec<u32>); 9] = [
            ("none", vec![]),
            ("first", vec![0]),
            ("last", vec![n - 1]),
            ("top", (0..50).collect()),
            ("middle", (270..340).collect()),
            ("end", (n - 50..n).collect()),
            ("past the end", (n - 5..n + 40).collect()),
            ("scattered", (0..n + 20).step_by(13).collect()),
            ("every row", (0..n).collect()),
        ];
        for (list, (file, rows)) in &lists {
            for (edit, edited) in &edits {
                let edited = edited.iter().copied().collect();
                let (mut got, mut want) = (rows.clone(), rows.clone());
                restore_rows(&mut got, file, &edited);
                restore_one_by_one(&mut want, file, &edited);
                assert_eq!(got, want, "{list}, edited: {edit}");
            }
        }
    }

    /// Prints the time of [`restore_rows`] and of the reference on 200,000 listed rows.
    #[test]
    #[ignore = "timing, run by hand"]
    fn restored_rows_timing() {
        let (file, rows) = row_lists(200_000, |_| true);
        for (name, edited) in [
            ("1,000 at the top", (0..1_000).collect()),
            ("20,000 at the top", (0..20_000).collect()),
            ("20,000 scattered", (0..200_000).step_by(10).collect()),
        ] {
            let (mut got, mut want) = (rows.clone(), rows.clone());
            let t = std::time::Instant::now();
            restore_rows(&mut got, &file, &edited);
            let new = t.elapsed();
            let t = std::time::Instant::now();
            restore_one_by_one(&mut want, &file, &edited);
            println!("{name}: new {new:?}, one by one {:?}", t.elapsed());
            assert_eq!(got, want);
        }
    }

    #[test]
    fn column_width_rule() {
        assert_eq!(width_from_base_col_width(8, 7.0), 9.140625);
        assert_eq!(col_width_px(width_from_base_col_width(8, 7.0), 7.0), 64);
        assert_eq!(col_width_px(super::super::DEFAULT_COL_WIDTH, 7.0), 64);
        // 8.43 is the dialog figure without padding; as a stored width it is 59 px.
        assert_eq!(col_width_px(8.43, 7.0), 59);
        // 10 × 7 + 5 = 75 → 80 px.
        assert_eq!(col_width_px(width_from_base_col_width(10, 7.0), 7.0), 80);
        assert_eq!(col_width_px(0.0, 7.0), 0);
        assert_eq!(col_width_px(20.0, 7.0), 140);
        // Arial 11 (MDW 8): 8 × 8 + 5 = 69 → 72 px, Excel's default column for that font.
        assert_eq!(col_width_px(width_from_base_col_width(8, 8.0), 8.0), 72);
        assert_eq!(col_width_px(20.0, 8.0), 160);
    }

    #[test]
    fn line_heights_follow_excel_for_calibri() {
        for (size, pt) in [
            (11.0, 15.0),
            (14.0, 18.75),
            (18.0, 23.25),
            (10.0, 12.75),
            (8.0, 11.25),
            (72.0, 93.75),
        ] {
            assert_eq!(line_height_pt(size), pt, "{size} pt");
        }
        // Between table sizes: interpolated, whole pixels.
        let h13 = line_height_pt(13.0);
        assert!(
            h13 > 15.75 && h13 < 18.75 && (h13 / 0.75).fract() == 0.0,
            "{h13}"
        );
        assert!(line_height_pt(6.0) < 11.25 && line_height_pt(0.0) == 15.0);
        assert!(line_height_pt(400.0) <= MAX_ROW_HEIGHT);
    }

    #[test]
    fn metric_rule_reproduces_excels_calibri_table_up_to_22_pt() {
        for &(size, pt) in LINE_HEIGHTS
            .iter()
            .filter(|(s, _)| *s <= METRIC_RULE_MAX_PT)
        {
            assert_eq!(gdi_line_px(CALIBRI_METRICS, size) * 0.75, pt, "{size} pt");
            assert_eq!(line_height_pt_for("Calibri", size), pt, "{size} pt");
        }
        // Above 22 pt Excel is taller than the rule: the table is kept.
        for &(size, pt) in LINE_HEIGHTS.iter().filter(|(s, _)| *s > METRIC_RULE_MAX_PT) {
            assert!(gdi_line_px(CALIBRI_METRICS, size) * 0.75 < pt, "{size} pt");
            assert_eq!(line_height_pt_for("calibri", size), pt, "{size} pt");
        }
        // Between table sizes the rule decides (interpolation said 20.25 pt for 15 pt).
        assert_eq!(line_height_pt_for("Calibri", 15.0), 19.5);
        assert_eq!(line_height_pt_for("Calibri", 11.5), 15.0);
        // Cambria by Caladea's metrics; other fonts by the table.
        assert_eq!(line_height_pt_for("Cambria", 11.0), 14.25);
        assert_eq!(line_height_pt_for("Cambria", 14.0), 18.0);
        assert_eq!(line_height_pt_for("Arial", 15.0), line_height_pt(15.0));
        assert_eq!(line_height_pt_for("Calibri", f64::NAN), 15.0);
    }

    #[cfg(feature = "bundled-fonts")]
    #[test]
    fn win_metrics_match_the_bundled_twins() {
        for (data, m) in [
            (crate::fonts::CARLITO_REGULAR_TTF, CALIBRI_METRICS),
            (crate::fonts::CARLITO_BOLD_TTF, CALIBRI_METRICS),
            (crate::fonts::CALADEA_REGULAR_TTF, CAMBRIA_METRICS),
            (crate::fonts::CALADEA_BOLD_TTF, CAMBRIA_METRICS),
        ] {
            let face = ttf_parser::Face::parse(data, 0).unwrap();
            let os2 = face.tables().os2.unwrap();
            let got = WinMetrics {
                ascent: os2.windows_ascender() as f64,
                descent: -(os2.windows_descender() as f64),
                em: face.units_per_em() as f64,
            };
            assert_eq!(got, m);
        }
        // Cambria's own metrics (1946 + 455 per 2048) give the same pixels at every size.
        let cambria = WinMetrics {
            ascent: 1946.0,
            descent: 455.0,
            em: 2048.0,
        };
        for tenth in 60..=720 {
            let size = tenth as f64 / 10.0;
            assert_eq!(
                gdi_line_px(cambria, size),
                gdi_line_px(CAMBRIA_METRICS, size),
                "{size} pt"
            );
        }
    }

    #[test]
    fn wrapped_text_is_measured_with_the_twins() {
        let font = |name: &str, size: f64| Font {
            name: name.into(),
            size,
            ..Font::default()
        };
        // 64 px column, 59 px (44.25 pt) usable.
        assert_eq!(wrapped_lines("short", 9.140625, &font("Calibri", 11.0)), 1);
        // two / words / here and / more: "two words" is 63 px.
        assert_eq!(
            wrapped_lines("two words here and more", 9.140625, &font("Calibri", 11.0)),
            4
        );
        assert_eq!(
            wrapped_lines("dòng một\ndòng hai", 30.0, &font("Calibri", 11.0)),
            2
        );
        assert_eq!(wrapped_lines("", 9.140625, &font("Calibri", 11.0)), 1);
        assert!(
            wrapped_lines(
                "Supercalifragilisticexpialidocious",
                9.140625,
                &font("Calibri", 11.0)
            ) >= 4
        );
        assert_eq!(
            wrapped_lines("two words here and more", 40.0, &font("Cambria", 11.0)),
            1
        );
        // "Báo cáo tài chính": two lines in a 64 px column, one in 140 px.
        assert_eq!(
            wrapped_lines("Báo cáo tài chính", 9.140625, &font("Calibri", 11.0)),
            2
        );
        assert_eq!(
            wrapped_lines("Báo cáo tài chính", 20.0, &font("Calibri", 11.0)),
            1
        );
        // Arial, Times New Roman and Courier New are measured with Liberation.
        assert_eq!(
            wrapped_lines("two words here and more", 40.0, &font("Arial", 11.0)),
            1
        );
        // two / words / here and / more: "two words" is 49.5 pt in Arial, 46.1 pt in Times.
        assert_eq!(
            wrapped_lines("two words here and more", 9.140625, &font("Arial", 11.0)),
            4
        );
        assert_eq!(
            wrapped_lines(
                "two words here and more",
                9.140625,
                &font("Times New Roman", 11.0)
            ),
            4
        );
        // Courier New: 0.6 em per character, 6.6 pt at 11 pt, so 6 characters fit in 44.25 pt.
        assert_eq!(
            wrapped_lines(
                "two words here and more",
                9.140625,
                &font("Courier New", 11.0)
            ),
            5
        );
        // Other fonts keep the estimate.
        assert_eq!(
            wrapped_lines("two words here and more", 9.140625, &font("Verdana", 11.0)),
            3
        );
    }

    /// The lines a build without the font files counts, against the text engine's.
    #[cfg(all(feature = "bundled-fonts", feature = "fallback-fonts"))]
    #[test]
    fn the_tables_break_text_as_the_engine_does() {
        const TEXTS: [&str; 14] = [
            "two words here and more",
            "Supercalifragilisticexpialidocious",
            "The office staff filed fifty different traffic offers, in triplicate, on Tuesday.",
            "Total amount (excluding tax): 1,234,567.89 USD - due 31/12/2026",
            "Delivered in full; invoice no. INV-2026/00123-A attached, see C:\\files\\2026\\q4.xlsx",
            "https://example.com/reports/2026/quarterly?region=north&format=wide",
            "Báo cáo tài chính hợp nhất quý III năm 2026 của toàn hệ thống",
            "Người lập biểu phải ký và ghi rõ họ tên trước khi nộp về phòng kế toán",
            "CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM - Độc lập - Tự do - Hạnh phúc",
            "Đơn giá chưa gồm VAT 10%;\nthanh toán trong 30 ngày\r\nkể từ ngày giao hàng",
            "Größe, façade, coöperation, naïve, señor, Łódź, Ærø, “quoted” – and… done",
            "tie\u{302}\u{301}ng Vie\u{323}\u{302}t vie\u{302}\u{301}t ba\u{300}ng da\u{302}\u{301}u to\u{302}\u{309} ho\u{31b}\u{323}p",
            "first\tsecond\tthird column\tfourth",
            "  leading and trailing spaces   in   between   ",
        ];
        for name in [
            "Calibri",
            "Cambria",
            "Arial",
            "Times New Roman",
            "Courier New",
        ] {
            let (mut all, mut same) = (0u32, 0u32);
            for style in 0..4 {
                for size in [8.0, 10.0, 11.0, 12.0, 14.0, 20.0] {
                    let font = Font {
                        name: name.into(),
                        size,
                        bold: style & 1 == 1,
                        italic: style & 2 == 2,
                        ..Font::default()
                    };
                    for px in (24..600).step_by(7) {
                        for text in TEXTS {
                            let engine = measured_lines(text, px, &font);
                            let table = table_lines(text, px, &font).unwrap();
                            all += 1;
                            same += u32::from(engine == table);
                        }
                    }
                }
            }
            // Only Calibri's twin has ligatures (ti, tt, ft) that are not as wide as their letters.
            let least = if name == "Calibri" { 0.99 } else { 1.0 };
            assert!(
                f64::from(same) >= least * f64::from(all),
                "{name}: {same} of {all}"
            );
        }
    }

    #[cfg(feature = "bundled-fonts")]
    #[test]
    fn liberation_has_the_office_fonts_win_metrics() {
        // Arial, Times New Roman and Courier New (read from the Office fonts) share
        // these win metrics with their twins, yet stay on the Calibri table: see the module docs.
        for (data, m) in [
            (crate::fonts::LIBERATION_SANS_REGULAR_TTF, (1854.0, 434.0)),
            (crate::fonts::LIBERATION_SANS_BOLD_TTF, (1854.0, 434.0)),
            (crate::fonts::LIBERATION_SERIF_REGULAR_TTF, (1825.0, 443.0)),
            (crate::fonts::LIBERATION_MONO_REGULAR_TTF, (1705.0, 615.0)),
        ] {
            let face = ttf_parser::Face::parse(data, 0).unwrap();
            let os2 = face.tables().os2.unwrap();
            let got = WinMetrics {
                ascent: os2.windows_ascender() as f64,
                descent: -(os2.windows_descender() as f64),
                em: face.units_per_em() as f64,
            };
            assert_eq!(
                got,
                WinMetrics {
                    ascent: m.0,
                    descent: m.1,
                    em: 2048.0
                }
            );
        }
        // Arial 10 (Excel: 12.75 pt) comes out right from the table.
        assert_eq!(line_height_pt_for("Arial", 10.0), 12.75);
        assert_eq!(
            line_height_pt_for("Times New Roman", 12.0),
            line_height_pt(12.0)
        );
    }

    #[test]
    fn wrapped_line_estimate() {
        // 9.140625 → 64 px, 59 px usable: about 9 lowercase letters of Calibri 11.
        assert_eq!(estimated_lines("short", 9.140625, 11.0), 1);
        assert_eq!(
            estimated_lines("two words here and more", 9.140625, 11.0),
            3
        );
        assert_eq!(estimated_lines("a\nb\r\nc", 30.0, 11.0), 3);
        assert_eq!(estimated_lines("", 9.140625, 11.0), 1);
        assert!(estimated_lines("Supercalifragilisticexpialidocious", 9.140625, 11.0) >= 4);
        assert_eq!(estimated_lines("two words here and more", 40.0, 11.0), 1);
    }
}
