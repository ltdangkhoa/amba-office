//! Binary tiles of a worksheet for viewers (ADR-092).
//!
//! A tile is a rectangular window of a sheet with everything needed to paint it: the
//! formatted text of each cell, a style table already resolved to RGBA, merges, row heights,
//! column widths and hidden rows and columns. [`encode_tile`] writes one; [`decode_tile`]
//! reads it back (the viewer has its own decoder in TypeScript).
//!
//! # Format, version 1
//!
//! All integers and floats are **little-endian**. There is no padding or alignment.
//! Coordinates are 0-based. `str` is a `u32` index into the tile's string table.
//!
//! ## Header (44 bytes)
//!
//! | Offset | Type | Field |
//! |---|---|---|
//! | 0 | `[u8; 4]` | magic `AMBT` |
//! | 4 | `u16` | version (`1`) |
//! | 6 | `u16` | flags: bit 0 the workbook uses the 1904 date system, bit 1 gridlines shown, bit 2 frozen pane present, bit 3 the cells are of another file version than asked for ([`mark_other_version`]) |
//! | 8 | `u32` | sheet index (tab order) |
//! | 12 | `u32` | first row of the tile (`row0`) |
//! | 16 | `u32` | first column (`col0`) |
//! | 20 | `u32` | row count |
//! | 24 | `u32` | column count |
//! | 28 | `u32` | frozen rows (0 without a frozen pane) |
//! | 32 | `u32` | frozen columns |
//! | 36 | `f32` | default row height, points |
//! | 40 | `f32` | default column width, characters |
//!
//! ## Sections, in this order
//!
//! 1. **Strings**: `u32` count, then per string `u32` byte length and that many UTF-8
//!    bytes. Strings are deduplicated within the tile.
//! 2. **Styles**: `u32` count, then 44-byte records. Only the styles the tile's cells use are
//!    present; a cell whose conditional formats apply gets its own resolved record.
//!    | Offset | Type | Field |
//!    |---|---|---|
//!    | 0 | `str` | font name |
//!    | 4 | `f32` | font size, points |
//!    | 8 | `u8` | font flags: bit 0 bold, bit 1 italic, bit 2 strike, bits 3–5 underline (0 none, 1 single, 2 double, 3 single accounting, 4 double accounting), bits 6–7 vertical align (0 baseline, 1 superscript, 2 subscript) |
//!    | 9 | `u8` | horizontal alignment: 0 general, 1 left, 2 center, 3 right, 4 fill, 5 justify, 6 center across selection, 7 distributed |
//!    | 10 | `u8` | vertical alignment: 0 top, 1 center, 2 bottom, 3 justify, 4 distributed |
//!    | 11 | `u8` | alignment flags: bit 0 wrap, bit 1 shrink to fit |
//!    | 12 | `u8` | indent level |
//!    | 13 | `u8` | number flags: bit 0 the format is `General`, so the viewer may shorten numbers to the cell width (added in X2P-F12 in the byte that was reserved; older tiles carry 0); other bits 0 |
//!    | 14 | `u16` | text rotation (degrees as in SpreadsheetML; 255 = stacked) |
//!    | 16 | `u32` | font colour, `0xRRGGBBAA`; 0 = automatic |
//!    | 20 | `u32` | fill colour; 0 = no fill |
//!    | 24 | 4 × (`u8`, `u32`) | borders top, right, bottom, left: line style (0 none, 1 thin, 2 medium, 3 dashed, 4 dotted, 5 thick, 6 double, 7 hair, 8 medium dashed, 9 dash dot, 10 medium dash dot, 11 dash dot dot, 12 medium dash dot dot, 13 slant dash dot) and colour (0 = automatic) |
//!
//!    Colours resolved from a workbook are always opaque (alpha `FF`), so 0 never collides
//!    with a real colour. Diagonal borders are not carried.
//! 3. **Cells**: `u32` count, then row-major records:
//!    `u16` row delta (rows since the previous cell; the first is relative to `row0`),
//!    `u16` column (relative to `col0`), `u8` kind, `u8` flags, `u16` style (index into the
//!    style section), then:
//!    - kind 0 empty (a styled cell without a value): nothing;
//!    - kind 1 number: `f64` value;
//!    - kind 2 text: `str` value;
//!    - kind 3 boolean: nothing (the value is flag bit 5);
//!    - kind 4 error: `str` literal such as `#DIV/0!`;
//!    - for kinds 1–4, `str` display text (the number format applied);
//!    - flag bit 2: `str` formula (without `=`);
//!    - flag bit 4: `u32` text colour from the number format (`[Red]`), overriding the font colour;
//!    - flag bit 6: a `*x` fill of the number format: `u32` position in the display text in
//!      UTF-16 code units (where the viewer repeats the character) and `u32` the character's
//!      code point. The character is not in the display text;
//!    - flag bit 7: `str` editor text of a number, what the in-cell editor and the formula
//!      bar show instead of the raw value (a date in the locale's short date, `12.5%`, a
//!      number with decimals where the decimal sign is a comma; see
//!      `numfmt::NumFormat::edit_text`), and the plain digits in a text cell. Without it the
//!      editor shows the raw number.
//!
//!    Flags: bits 0–1 alignment of the value when the style says `general` (0 left, 1 right,
//!    2 center), bit 2 has formula, bit 3 a conditional format applied (the style record is
//!    the resolved one), bit 4 has colour, bit 5 boolean true (in a text cell: the text reads as
//!    a number, see [`ViewSheet::number_stored_as_text`]; a renderer that looks at it only for
//!    booleans draws the cell as before), bit 6 has fill, bit 7 has
//!    editor text.
//! 4. **Merges**: `u32` count, then four `u32` per merge: first row, first column, last
//!    row, last column (inclusive, sheet coordinates). Every merge touching the tile is
//!    listed whole.
//! 5. **Rows**: row count × `f32` height in points, then `ceil(row count / 8)` bytes of
//!    hidden bits (bit `i % 8` of byte `i / 8`, least significant first).
//! 6. **Columns**: column count × `f32` width in characters, then the hidden bits likewise.
//! 7. **Computed** (may be absent at the end of a tile): `u32` count, then per cell
//!    `u32` row, `u32` column (sheet coordinates) and `str` note: formula cells whose value
//!    AMBA computed because the file stored none. The note is empty when the value was
//!    computed, else why it could not be (the cell then shows `#AMBA?`).
//!    A row with its top bit set ([`COMPUTED_OUTDATED`]) is a third kind: the value the cell
//!    shows may be out of date ([`crate::xlsx::view::ViewSheet::is_outdated`]); its note is
//!    empty. It is the value saved in the file, unless an entry of the first kind for the same
//!    cell comes just before: then it was computed from such a value. No row is that large,
//!    so a renderer that does not know the kind finds no cell for the entry, skips it and shows
//!    the value like any other. The kind therefore did not change [`TILE_FORMAT_VERSION`].
//!
//! 8–10. **Patterns**, **cell graphics** (X2P-F3) and **cell pads** (0.9.0), optional,
//!    after section 7: see [`crate::xlsx::tile_extras`].
//!
//! A reader must reject a different magic or a higher version. Version 1 tiles hold at most
//! 65 535 rows and 65 535 columns ([`MAX_TILE_ROWS`], [`MAX_TILE_COLS`]).
//!
//! # Pairing with a renderer: [`TILE_FORMAT_VERSION`]
//!
//! The header's `version` stays `1`: a renderer that knows version 1 must keep reading the
//! tiles of every crate release, and the optional sections 7–10 were added without changing
//! it. What a renderer may rely on beyond that (which optional sections and flag bits exist,
//! the layout JSON's fields) is [`TILE_FORMAT_VERSION`], which the sheet layout JSON carries
//! as `formatVersion` ([`crate::preview::Document::sheet_layout_json`]). Hosts fetch the
//! layout before any tile, so a renderer checks it there; the tile header has no spare field
//! for it, and writing it into one would break the decoders of older renderers.
//!
//! Header flag bit 3 did not change it: a renderer that does not know the bit reads and draws
//! the tile as before.

use std::collections::HashMap;
use std::ops::Range;

use crate::color::Rgba;
use crate::numfmt::{AlignHint, InputClass, NumFormat};
use crate::xlsx::paint::paint_cell;
use crate::xlsx::style_table::{
    BorderStyle, CellStyle, Edge, HAlign, StyleTable, Underline, VAlign, VertAlign,
};
use crate::xlsx::table_style::with_area_cells;
use crate::xlsx::tile_extras::{CellGraphic, TileExtras};
use crate::xlsx::view::{CellRange, CellValue, ViewSheet};

/// The four bytes every tile starts with.
pub const MAGIC: [u8; 4] = *b"AMBT";
/// The format version this module writes and reads.
pub const VERSION: u16 = 1;
/// The version of the tile and sheet layout wire format as a whole, which a renderer checks
/// against its own (the layout JSON's `formatVersion`; see the module docs). Unlike
/// [`VERSION`], which stays 1, this one moves when a renderer that does not know a change would
/// misread a tile or the layout JSON, or draw it wrong: a new section, a new or changed layout
/// field or style byte, a flag bit that announces more bytes or changes how a cell looks.
/// **Bump it in the same change**, and the renderer's `TILE_FORMAT_VERSION`
/// (`render-ts/src/grid/formatVersion.ts`) with it, so a crate and a renderer that do not match
/// fail with a clear message instead of misreading a tile.
///
/// A flag bit that a renderer may ignore, with every byte read and drawn as before, needs no new
/// number: a new one would only make older renderers refuse the sheet ([`FLAG_OTHER_VERSION`]).
pub const TILE_FORMAT_VERSION: u32 = 1;
/// Size of the header in bytes.
pub const HEADER_LEN: usize = 44;
/// Size of one style record in bytes.
pub const STYLE_LEN: usize = 44;
/// Most rows one tile can hold (row deltas are `u16`).
pub const MAX_TILE_ROWS: u32 = u16::MAX as u32;
/// Most columns one tile can hold (column offsets are `u16`).
pub const MAX_TILE_COLS: u32 = u16::MAX as u32;

/// Header flag: the workbook uses the 1904 date system.
pub const FLAG_DATE1904: u16 = 1;
/// Header flag: the sheet shows gridlines.
pub const FLAG_GRIDLINES: u16 = 2;
/// Header flag: the sheet has a frozen pane.
pub const FLAG_FROZEN: u16 = 4;
/// Header flag: the file is no longer the version the tile was asked for
/// ([`mark_other_version`]).
pub const FLAG_OTHER_VERSION: u16 = 8;

/// Cell kind: a styled cell without a value.
pub const KIND_EMPTY: u8 = 0;
/// Cell kind: a number (`f64` payload).
pub const KIND_NUMBER: u8 = 1;
/// Cell kind: text (`str` payload).
pub const KIND_TEXT: u8 = 2;
/// Cell kind: a boolean (value in [`CELL_TRUE`]).
pub const KIND_BOOL: u8 = 3;
/// Cell kind: an error literal (`str` payload).
pub const KIND_ERROR: u8 = 4;

/// Cell flags bits 0–1: general alignment of the value (0 left, 1 right, 2 center).
pub const CELL_ALIGN_MASK: u8 = 0b11;
/// Cell flag: a formula string follows.
pub const CELL_FORMULA: u8 = 1 << 2;
/// Cell flag: a conditional format applied; the style record is the resolved one.
pub const CELL_CF: u8 = 1 << 3;
/// Cell flag: a number-format colour (`u32`) follows.
pub const CELL_COLOR: u8 = 1 << 4;
/// Cell flag: the boolean value is true.
pub const CELL_TRUE: u8 = 1 << 5;
/// Cell flag, the same bit in a text cell: the text reads as a number.
pub const CELL_NUMBER_TEXT: u8 = CELL_TRUE;
/// Cell flag: a `*x` fill (position and character) follows.
pub const CELL_FILL: u8 = 1 << 6;
/// Cell flag: the editor text of a number (`str`) follows.
pub const CELL_EDIT: u8 = 1 << 7;

/// Bit of a row in section 7 (computed cells): the cell's value may be out of date. The other bits
/// are the row.
pub const COMPUTED_OUTDATED: u32 = 1 << 31;

/// Encodes the window `rows` × `cols` of `sheet` (tab index `sheet_index`), with cell text
/// and styles from `table`. Windows larger than [`MAX_TILE_ROWS`] × [`MAX_TILE_COLS`] are cut.
pub fn encode_tile(
    sheet: &ViewSheet,
    table: &StyleTable,
    sheet_index: u32,
    rows: Range<u32>,
    cols: Range<u32>,
) -> Vec<u8> {
    let rows = rows.start
        ..rows
            .end
            .max(rows.start)
            .min(rows.start.saturating_add(MAX_TILE_ROWS));
    let cols = cols.start
        ..cols
            .end
            .max(cols.start)
            .min(cols.start.saturating_add(MAX_TILE_COLS));
    let mut strings = Strings::default();
    let mut styles: Vec<[u8; STYLE_LEN]> = Vec::new();
    let mut style_ids: HashMap<(u32, Vec<u32>), u16> = HashMap::new();
    // Cells under a table style resolve per position, so they share records by content.
    let mut area_ids: HashMap<[u8; STYLE_LEN], u16> = HashMap::new();
    let mut cells = Vec::with_capacity(16 * 1024);
    let mut count = 0u32;
    let mut prev_row = rows.start;
    let mut computed: Vec<(u32, u32, u32)> = Vec::new();
    let mut extras = TileExtras::default();
    let options = table.format_options();

    for cell in with_area_cells(sheet, table, rows.clone(), cols.clone()) {
        let p = paint_cell(table, sheet, &cell);
        let key = (cell.style, p.dxfs.clone());
        let record = (p.area || p.scaled).then(|| style_record(&p.style, &mut strings));
        // The icon last: a renderer that knows only one for a cell shows that.
        for graphic in p.bar.into_iter().chain(p.graphic) {
            extras.graphics.push(CellGraphic {
                row: cell.row,
                col: cell.col,
                graphic,
            });
        }
        let found = match &record {
            Some(r) => area_ids.get(r).copied(),
            None => style_ids.get(&key).copied(),
        };
        let style = match found {
            Some(i) => i,
            None if record.is_some() => {
                let i = styles.len().min(u16::MAX as usize) as u16;
                if styles.len() < u16::MAX as usize {
                    styles.push(record.unwrap());
                    extras.add_pattern(i, &p.style.fill);
                }
                area_ids.insert(record.unwrap(), i);
                i
            }
            None => {
                let i = styles.len().min(u16::MAX as usize) as u16;
                if styles.len() < u16::MAX as usize {
                    styles.push(style_record(&p.style, &mut strings));
                    extras.add_pattern(i, &p.style.fill);
                }
                style_ids.insert(key, i);
                i
            }
        };
        let (kind, payload) = match cell.value {
            CellValue::Empty => (KIND_EMPTY, Payload::None),
            CellValue::Number(n) => (KIND_NUMBER, Payload::Num(n)),
            CellValue::Text(t) => (KIND_TEXT, Payload::Str(strings.id(t))),
            CellValue::Bool(_) => (KIND_BOOL, Payload::None),
            CellValue::Error(e) => (KIND_ERROR, Payload::Str(strings.id(e))),
        };
        let mut flags = match p.formatted.as_ref().map(|f| f.align) {
            Some(AlignHint::Right) => 1,
            Some(AlignHint::Center) => 2,
            _ => 0,
        };
        if cell.formula.is_some() {
            flags |= CELL_FORMULA;
        }
        if !p.dxfs.is_empty() {
            flags |= CELL_CF;
        }
        let color = p.formatted.as_ref().and_then(|f| f.color);
        if color.is_some() {
            flags |= CELL_COLOR;
        }
        if cell.value == CellValue::Bool(true) {
            flags |= CELL_TRUE;
        }
        if sheet.number_stored_as_text(&cell, &options).is_some() {
            flags |= CELL_NUMBER_TEXT;
        }
        let fill = p.formatted.as_ref().and_then(|f| {
            let at = f.text.get(..f.fill?.at)?.encode_utf16().count() as u32;
            Some((at, f.fill?.ch as u32))
        });
        if fill.is_some() {
            flags |= CELL_FILL;
        }
        let edit = match cell.value {
            // A number in a text cell has its plain digits: an editor knows by them that what is
            // typed there stays text.
            CellValue::Number(n) => table.edit_text(cell.style, n).or_else(|| {
                let text = table.num_format(cell.style).input_class() == InputClass::Text;
                text.then(|| format!("{n}"))
            }),
            _ => None,
        };
        if edit.is_some() {
            flags |= CELL_EDIT;
        }
        cells.extend_from_slice(&((cell.row - prev_row) as u16).to_le_bytes());
        cells.extend_from_slice(&((cell.col - cols.start) as u16).to_le_bytes());
        cells.push(kind);
        cells.push(flags);
        cells.extend_from_slice(&style.to_le_bytes());
        match payload {
            Payload::None => {}
            Payload::Num(n) => cells.extend_from_slice(&n.to_le_bytes()),
            Payload::Str(s) => cells.extend_from_slice(&s.to_le_bytes()),
        }
        if kind != KIND_EMPTY {
            let text = p.formatted.as_ref().map(|f| f.text.as_str()).unwrap_or("");
            cells.extend_from_slice(&strings.id(text).to_le_bytes());
        }
        if let Some(f) = &cell.formula {
            cells.extend_from_slice(&strings.id(f).to_le_bytes());
        }
        if let Some(c) = color {
            cells.extend_from_slice(&c.0.to_le_bytes());
        }
        if let Some((at, ch)) = fill {
            cells.extend_from_slice(&at.to_le_bytes());
            cells.extend_from_slice(&ch.to_le_bytes());
        }
        if let Some(e) = &edit {
            cells.extend_from_slice(&strings.id(e).to_le_bytes());
        }
        if let Some(f) = p.formatted.as_ref().filter(|_| kind != KIND_EMPTY) {
            extras.add_pads(cell.row, cell.col, &f.text, &f.pads);
        }
        if let Some(k) = cell
            .formula
            .as_ref()
            .and(sheet.computed_cell(cell.row, cell.col))
        {
            computed.push((
                cell.row,
                cell.col,
                strings.id(k.note.as_deref().unwrap_or("")),
            ));
        }
        if sheet.is_outdated(cell.row, cell.col) {
            computed.push((cell.row | COMPUTED_OUTDATED, cell.col, strings.id("")));
        }
        prev_row = cell.row;
        count += 1;
    }

    let frozen = sheet.frozen();
    let mut flags = 0u16;
    if table.date1904 {
        flags |= FLAG_DATE1904;
    }
    if sheet.show_grid_lines() {
        flags |= FLAG_GRIDLINES;
    }
    if frozen.is_some() {
        flags |= FLAG_FROZEN;
    }
    let mut out = Vec::with_capacity(
        HEADER_LEN + strings.bytes.len() + styles.len() * STYLE_LEN + cells.len() + 1024,
    );
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    for v in [
        sheet_index,
        rows.start,
        cols.start,
        rows.len() as u32,
        cols.len() as u32,
        frozen.map_or(0, |f| f.rows),
        frozen.map_or(0, |f| f.cols),
    ] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&(sheet.default_row_height() as f32).to_le_bytes());
    out.extend_from_slice(&(sheet.default_col_width() as f32).to_le_bytes());

    out.extend_from_slice(&strings.count.to_le_bytes());
    out.extend_from_slice(&strings.bytes);
    out.extend_from_slice(&(styles.len() as u32).to_le_bytes());
    for s in &styles {
        out.extend_from_slice(s);
    }
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cells);

    let merges: Vec<&CellRange> = sheet
        .merges()
        .iter()
        .filter(|m| m.intersects(&rows, &cols))
        .collect();
    out.extend_from_slice(&(merges.len() as u32).to_le_bytes());
    for m in merges {
        for v in [m.first_row, m.first_col, m.last_row, m.last_col] {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    for r in rows.clone() {
        out.extend_from_slice(&(sheet.row_height(r) as f32).to_le_bytes());
    }
    push_bits(&mut out, rows.clone().map(|r| sheet.row_hidden(r)));
    for c in cols.clone() {
        out.extend_from_slice(&(sheet.col_width(c) as f32).to_le_bytes());
    }
    push_bits(&mut out, cols.map(|c| sheet.col_hidden(c)));
    if !computed.is_empty() || !extras.is_empty() {
        out.extend_from_slice(&(computed.len() as u32).to_le_bytes());
        for (r, c, note) in computed {
            for v in [r, c, note] {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
    if !extras.is_empty() {
        extras.write(&mut out);
    }
    out
}

enum Payload {
    None,
    Num(f64),
    Str(u32),
}

#[derive(Default)]
pub(super) struct Strings {
    ids: HashMap<String, u32>,
    pub(super) bytes: Vec<u8>,
    pub(super) count: u32,
}

impl Strings {
    pub(super) fn id(&mut self, s: &str) -> u32 {
        if let Some(&i) = self.ids.get(s) {
            return i;
        }
        let i = self.count;
        self.bytes
            .extend_from_slice(&(s.len() as u32).to_le_bytes());
        self.bytes.extend_from_slice(s.as_bytes());
        self.ids.insert(s.to_string(), i);
        self.count += 1;
        i
    }
}

pub(super) fn push_bits(out: &mut Vec<u8>, bits: impl Iterator<Item = bool>) {
    let mut byte = 0u8;
    let mut n = 0;
    for b in bits {
        if b {
            byte |= 1 << (n % 8);
        }
        n += 1;
        if n % 8 == 0 {
            out.push(byte);
            byte = 0;
        }
    }
    if n % 8 != 0 {
        out.push(byte);
    }
}

fn color(c: Option<Rgba>) -> u32 {
    c.map_or(0, |c| c.0)
}

pub(super) fn style_record(s: &CellStyle, strings: &mut Strings) -> [u8; STYLE_LEN] {
    let mut r = [0u8; STYLE_LEN];
    r[0..4].copy_from_slice(&strings.id(&s.font.name).to_le_bytes());
    r[4..8].copy_from_slice(&(s.font.size as f32).to_le_bytes());
    let underline = match s.font.underline {
        Underline::None => 0,
        Underline::Single => 1,
        Underline::Double => 2,
        Underline::SingleAccounting => 3,
        Underline::DoubleAccounting => 4,
    };
    let vert = match s.font.vert_align {
        VertAlign::Baseline => 0,
        VertAlign::Superscript => 1,
        VertAlign::Subscript => 2,
    };
    r[8] = u8::from(s.font.bold)
        | u8::from(s.font.italic) << 1
        | u8::from(s.font.strike) << 2
        | underline << 3
        | vert << 6;
    let a = &s.alignment;
    r[9] = match a.horizontal {
        HAlign::General => 0,
        HAlign::Left => 1,
        HAlign::Center => 2,
        HAlign::Right => 3,
        HAlign::Fill => 4,
        HAlign::Justify => 5,
        HAlign::CenterContinuous => 6,
        HAlign::Distributed => 7,
    };
    r[10] = match a.vertical {
        VAlign::Top => 0,
        VAlign::Center => 1,
        VAlign::Bottom => 2,
        VAlign::Justify => 3,
        VAlign::Distributed => 4,
    };
    r[11] = u8::from(a.wrap) | u8::from(a.shrink_to_fit) << 1;
    r[12] = a.indent.min(255) as u8;
    r[13] = u8::from(NumFormat::parse(&s.num_fmt.code).is_general());
    r[14..16].copy_from_slice(&(a.rotation.min(u16::MAX as u32) as u16).to_le_bytes());
    r[16..20].copy_from_slice(&color(s.font.color).to_le_bytes());
    r[20..24].copy_from_slice(&color(s.fill.color).to_le_bytes());
    let b = &s.border;
    for (i, e) in [b.top, b.right, b.bottom, b.left].iter().enumerate() {
        let at = 24 + i * 5;
        r[at] = border_code(e.style);
        r[at + 1..at + 5].copy_from_slice(&color(e.color).to_le_bytes());
    }
    r
}

const BORDER_STYLES: [BorderStyle; 14] = [
    BorderStyle::None,
    BorderStyle::Thin,
    BorderStyle::Medium,
    BorderStyle::Dashed,
    BorderStyle::Dotted,
    BorderStyle::Thick,
    BorderStyle::Double,
    BorderStyle::Hair,
    BorderStyle::MediumDashed,
    BorderStyle::DashDot,
    BorderStyle::MediumDashDot,
    BorderStyle::DashDotDot,
    BorderStyle::MediumDashDotDot,
    BorderStyle::SlantDashDot,
];

fn border_code(s: BorderStyle) -> u8 {
    BORDER_STYLES.iter().position(|&b| b == s).unwrap_or(0) as u8
}

/// Marks an encoded tile as cells of another file version than the viewer asked for: it shows
/// them, reads the sheet's layout again, and places nothing by them.
///
/// # Panics
///
/// When `tile` is shorter than a header, so not from [`encode_tile`].
pub fn mark_other_version(tile: &mut [u8]) {
    let flags = u16::from_le_bytes([tile[6], tile[7]]) | FLAG_OTHER_VERSION;
    tile[6..8].copy_from_slice(&flags.to_le_bytes());
}

// ─── Decoder ───

/// A decoded tile ([`decode_tile`]). Strings are resolved; style indexes point into `styles`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct DecodedTile {
    /// Format version (always [`VERSION`]).
    pub version: u16,
    /// Header flags: [`FLAG_DATE1904`], [`FLAG_GRIDLINES`], [`FLAG_FROZEN`],
    /// [`FLAG_OTHER_VERSION`].
    pub flags: u16,
    /// Sheet index in tab order, 0-based.
    pub sheet: u32,
    /// First row of the tile, 0-based.
    pub row0: u32,
    /// First column of the tile, 0-based.
    pub col0: u32,
    /// Number of rows in the tile.
    pub row_count: u32,
    /// Number of columns in the tile.
    pub col_count: u32,
    /// Frozen rows at the top of the sheet; 0 without a frozen pane.
    pub frozen_rows: u32,
    /// Frozen columns at the left of the sheet; 0 without a frozen pane.
    pub frozen_cols: u32,
    /// The sheet's default row height, points.
    pub default_row_height: f32,
    /// The sheet's default column width, characters (padding included).
    pub default_col_width: f32,
    /// The style section; [`DecodedCell::style`] indexes it.
    pub styles: Vec<DecodedStyle>,
    /// The cells, row-major, in sheet coordinates.
    pub cells: Vec<DecodedCell>,
    /// Merges touching the tile, whole, 0-based sheet coordinates.
    pub merges: Vec<CellRange>,
    /// Height in points of each row, `row_count` entries starting at `row0`.
    pub row_heights: Vec<f32>,
    /// Hidden flag of each row, parallel to `row_heights`.
    pub hidden_rows: Vec<bool>,
    /// Width in characters of each column, `col_count` entries starting at `col0`.
    pub col_widths: Vec<f32>,
    /// Hidden flag of each column, parallel to `col_widths`.
    pub hidden_cols: Vec<bool>,
    /// Cells whose value AMBA computed (section 7): row, column and note (empty when computed).
    pub computed: Vec<(u32, u32, String)>,
    /// Cells whose value may be out of date (section 7, [`COMPUTED_OUTDATED`]): row and column.
    /// One that is in `computed` too rests on such a value.
    pub outdated: Vec<(u32, u32)>,
    /// Pattern fills and cell graphics (sections 8 and 9, [`crate::xlsx::tile_extras`]).
    pub extras: TileExtras,
}

/// One decoded style record. Enumerations stay as the raw codes of the module's format
/// table, except the border styles, which are mapped back to [`BorderStyle`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct DecodedStyle {
    /// Font family name.
    pub font_name: String,
    /// Font size, points.
    pub font_size: f32,
    /// Bit 0 bold, bit 1 italic, bit 2 strike, bits 3–5 underline, bits 6–7 vertical align.
    pub font_flags: u8,
    /// Horizontal alignment code (0 general … 7 distributed).
    pub h_align: u8,
    /// Vertical alignment code (0 top, 1 center, 2 bottom, 3 justify, 4 distributed).
    pub v_align: u8,
    /// Bit 0 wrap, bit 1 shrink to fit.
    pub align_flags: u8,
    /// Indent level.
    pub indent: u8,
    /// Bit 0: the number format is `General`.
    pub num_flags: u8,
    /// Text rotation in SpreadsheetML degrees (255 = stacked).
    pub rotation: u16,
    /// Font colour; `None` is automatic.
    pub font_color: Option<Rgba>,
    /// Fill colour; `None` is no fill.
    pub fill: Option<Rgba>,
    /// Top, right, bottom, left; a `None` colour is automatic.
    pub borders: [Edge; 4],
}

/// The stored value of a decoded cell.
#[derive(Clone, Debug, PartialEq)]
pub enum DecodedValue {
    /// Kind 0: a styled cell without a value.
    Empty,
    /// Kind 1: a number (dates as serials).
    Number(f64),
    /// Kind 2: text.
    Text(String),
    /// Kind 3: a boolean.
    Bool(bool),
    /// Kind 4: an error literal such as `#DIV/0!`.
    Error(String),
}

/// One decoded cell record.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct DecodedCell {
    /// Row, 0-based sheet coordinates (not relative to the tile).
    pub row: u32,
    /// Column, 0-based sheet coordinates.
    pub col: u32,
    /// The raw cell flags (`CELL_*` constants).
    pub flags: u8,
    /// Index into [`DecodedTile::styles`].
    pub style: u16,
    /// The stored value.
    pub value: DecodedValue,
    /// Display text with the number format applied; `None` for empty cells.
    pub text: Option<String>,
    /// Formula without `=`; `None` when the cell has none.
    pub formula: Option<String>,
    /// Number-format colour (`[Red]`) overriding the font colour; `None` when absent.
    pub color: Option<Rgba>,
    /// `*x` fill: position in the display text (UTF-16 code units) and character.
    pub fill: Option<(u32, char)>,
    /// Editor text of a number (flag bit 7); `None` when the editor shows the raw number.
    pub edit: Option<String>,
}

pub(super) struct Rd<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let s = self
            .b
            .get(self.at..self.at + n)
            .ok_or_else(|| format!("tile truncated at byte {}", self.at))?;
        self.at += n;
        Ok(s)
    }
    #[cfg(test)]
    pub(super) fn new(b: &'a [u8]) -> Self {
        Rd { b, at: 0 }
    }
    pub(super) fn remaining(&self) -> usize {
        self.b.len().saturating_sub(self.at)
    }
    pub(super) fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    pub(super) fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    pub(super) fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn bits(&mut self, n: u32) -> Result<Vec<bool>, String> {
        let bytes = self.take(n.div_ceil(8) as usize)?;
        Ok((0..n as usize)
            .map(|i| bytes[i / 8] & (1 << (i % 8)) != 0)
            .collect())
    }
}

fn rgba(v: u32) -> Option<Rgba> {
    (v != 0).then_some(Rgba(v))
}

/// Reads a tile written by [`encode_tile`].
pub fn decode_tile(bytes: &[u8]) -> Result<DecodedTile, String> {
    let mut r = Rd { b: bytes, at: 0 };
    if r.take(4)? != MAGIC {
        return Err("not a tile (bad magic)".into());
    }
    let version = r.u16()?;
    if version != VERSION {
        return Err(format!("unsupported tile version {version}"));
    }
    let flags = r.u16()?;
    let (sheet, row0, col0, row_count, col_count, frozen_rows, frozen_cols) = (
        r.u32()?,
        r.u32()?,
        r.u32()?,
        r.u32()?,
        r.u32()?,
        r.u32()?,
        r.u32()?,
    );
    let (default_row_height, default_col_width) = (r.f32()?, r.f32()?);
    let n = r.u32()?;
    let mut strings = Vec::with_capacity(n as usize);
    for _ in 0..n {
        let len = r.u32()? as usize;
        strings.push(String::from_utf8(r.take(len)?.to_vec()).map_err(|e| e.to_string())?);
    }
    let s = |i: u32| {
        strings
            .get(i as usize)
            .cloned()
            .ok_or_else(|| format!("bad string index {i}"))
    };
    let n = r.u32()?;
    let mut styles = Vec::with_capacity(n as usize);
    for _ in 0..n {
        let font_name = s(r.u32()?)?;
        let font_size = r.f32()?;
        let (font_flags, h_align, v_align, align_flags, indent) =
            (r.u8()?, r.u8()?, r.u8()?, r.u8()?, r.u8()?);
        let num_flags = r.u8()?;
        let rotation = r.u16()?;
        let (font_color, fill) = (rgba(r.u32()?), rgba(r.u32()?));
        let mut borders = [Edge::default(); 4];
        for e in &mut borders {
            let code = r.u8()?;
            e.style = *BORDER_STYLES
                .get(code as usize)
                .ok_or_else(|| format!("bad border style {code}"))?;
            e.color = rgba(r.u32()?);
        }
        styles.push(DecodedStyle {
            font_name,
            font_size,
            font_flags,
            h_align,
            v_align,
            align_flags,
            indent,
            num_flags,
            rotation,
            font_color,
            fill,
            borders,
        });
    }
    let n = r.u32()?;
    let mut cells = Vec::with_capacity(n as usize);
    let mut row = row0;
    for _ in 0..n {
        row += r.u16()? as u32;
        let col = col0 + r.u16()? as u32;
        let (kind, flags, style) = (r.u8()?, r.u8()?, r.u16()?);
        let value = match kind {
            KIND_EMPTY => DecodedValue::Empty,
            KIND_NUMBER => DecodedValue::Number(r.f64()?),
            KIND_TEXT => DecodedValue::Text(s(r.u32()?)?),
            KIND_BOOL => DecodedValue::Bool(flags & CELL_TRUE != 0),
            KIND_ERROR => DecodedValue::Error(s(r.u32()?)?),
            k => return Err(format!("bad cell kind {k}")),
        };
        let text = if kind == KIND_EMPTY {
            None
        } else {
            Some(s(r.u32()?)?)
        };
        let formula = if flags & CELL_FORMULA != 0 {
            Some(s(r.u32()?)?)
        } else {
            None
        };
        let color = if flags & CELL_COLOR != 0 {
            rgba(r.u32()?)
        } else {
            None
        };
        let fill = if flags & CELL_FILL != 0 {
            let at = r.u32()?;
            let ch = char::from_u32(r.u32()?).ok_or("bad fill character")?;
            Some((at, ch))
        } else {
            None
        };
        let edit = if flags & CELL_EDIT != 0 {
            Some(s(r.u32()?)?)
        } else {
            None
        };
        cells.push(DecodedCell {
            row,
            col,
            flags,
            style,
            value,
            text,
            formula,
            color,
            fill,
            edit,
        });
    }
    let n = r.u32()?;
    let mut merges = Vec::with_capacity(n as usize);
    for _ in 0..n {
        merges.push(CellRange {
            first_row: r.u32()?,
            first_col: r.u32()?,
            last_row: r.u32()?,
            last_col: r.u32()?,
        });
    }
    let row_heights = (0..row_count).map(|_| r.f32()).collect::<Result<_, _>>()?;
    let hidden_rows = r.bits(row_count)?;
    let col_widths = (0..col_count).map(|_| r.f32()).collect::<Result<_, _>>()?;
    let hidden_cols = r.bits(col_count)?;
    let mut computed = Vec::new();
    let mut outdated = Vec::new();
    if r.at < bytes.len() {
        for _ in 0..r.u32()? {
            let (row, col, note) = (r.u32()?, r.u32()?, s(r.u32()?)?);
            if row & COMPUTED_OUTDATED != 0 {
                outdated.push((row & !COMPUTED_OUTDATED, col));
            } else {
                computed.push((row, col, note));
            }
        }
    }
    let extras = if r.at < bytes.len() {
        TileExtras::read(&mut r)?
    } else {
        TileExtras::default()
    };
    if r.at != bytes.len() {
        return Err(format!("{} trailing bytes", bytes.len() - r.at));
    }
    Ok(DecodedTile {
        version,
        flags,
        sheet,
        row0,
        col0,
        row_count,
        col_count,
        frozen_rows,
        frozen_cols,
        default_row_height,
        default_col_width,
        styles,
        cells,
        merges,
        row_heights,
        hidden_rows,
        col_widths,
        hidden_cols,
        computed,
        outdated,
        extras,
    })
}

#[cfg(test)]
#[path = "tile_codec_tests.rs"]
mod tests;
