//! Optional tail sections of a binary tile (X2P-F3): pattern fills of the style records and
//! drawn cell graphics (data bars, icon sets) of conditional formats.
//!
//! They follow section 7 of [`crate::xlsx::tile_codec`]; when either is present, section 7
//! is written too (with a count of 0 when no cell was computed).
//!
//! 8. **Patterns**: `u32` count, then per entry `u16` style index, `u8` pattern code (the
//!    order of [`Pattern`]: 2 mediumGray, 3 darkGray, 4 lightGray, 5 darkHorizontal,
//!    6 darkVertical, 7 darkDown, 8 darkUp, 9 darkGrid, 10 darkTrellis, 11 lightHorizontal,
//!    12 lightVertical, 13 lightDown, 14 lightUp, 15 lightGrid, 16 lightTrellis, 17 gray125,
//!    18 gray0625), `u32` pattern colour and `u32` background colour (`0xRRGGBBAA`). The style
//!    record's fill colour stays the blended approximation.
//! 9. **Cell graphics**: `u32` count, then per entry `u32` row, `u32` column (sheet
//!    coordinates), `u8` kind and three payload words:
//!    - kind 1, data bar: `f32` start and `f32` end of the bar as fractions of the cell
//!      width, `u32` bar colour;
//!    - kind 2, icon: `u32` icon set code (the order of [`crate::xlsx::cf_graphics::ICON_SETS`]),
//!      `u32` icon index (0 = the lowest band), `u32` 0.

use crate::color::Rgba;
use crate::xlsx::style_table::{Fill, Pattern};
use crate::xlsx::tile_codec::Rd;

/// A style whose fill is a pattern (section 8).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StylePattern {
    /// Index into the tile's style section.
    pub style: u16,
    /// The pattern.
    pub pattern: Pattern,
    /// Pattern (foreground) colour.
    pub fg: Rgba,
    /// Background colour behind the pattern.
    pub bg: Rgba,
}

/// What section 9 draws in a cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Graphic {
    /// A data bar from `start` to `end` (fractions of the cell width) in `color`.
    DataBar {
        /// Left end of the bar, 0–1.
        start: f32,
        /// Right end of the bar, 0–1.
        end: f32,
        /// Bar colour.
        color: Rgba,
    },
    /// Icon `index` of icon set `set`.
    Icon {
        /// Icon set code.
        set: u32,
        /// Icon index, 0 = the lowest band.
        index: u32,
    },
}

/// One cell graphic (section 9), sheet coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellGraphic {
    /// Row, 0-based.
    pub row: u32,
    /// Column, 0-based.
    pub col: u32,
    /// What to draw.
    pub graphic: Graphic,
}

/// Sections 8 and 9 of a tile.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct TileExtras {
    /// Pattern fills by style.
    pub patterns: Vec<StylePattern>,
    /// Data bars and icons.
    pub graphics: Vec<CellGraphic>,
}

const PATTERNS: [Pattern; 19] = [
    Pattern::None,
    Pattern::Solid,
    Pattern::MediumGray,
    Pattern::DarkGray,
    Pattern::LightGray,
    Pattern::DarkHorizontal,
    Pattern::DarkVertical,
    Pattern::DarkDown,
    Pattern::DarkUp,
    Pattern::DarkGrid,
    Pattern::DarkTrellis,
    Pattern::LightHorizontal,
    Pattern::LightVertical,
    Pattern::LightDown,
    Pattern::LightUp,
    Pattern::LightGrid,
    Pattern::LightTrellis,
    Pattern::Gray125,
    Pattern::Gray0625,
];

impl TileExtras {
    /// True when neither section has an entry.
    pub fn is_empty(&self) -> bool {
        self.patterns.is_empty() && self.graphics.is_empty()
    }

    /// Records the pattern of style record `style` when its fill is a real pattern.
    pub fn add_pattern(&mut self, style: u16, fill: &Fill) {
        if matches!(
            fill.pattern,
            Pattern::None | Pattern::Solid | Pattern::Gradient
        ) {
            return;
        }
        self.patterns.push(StylePattern {
            style,
            pattern: fill.pattern,
            // Excel draws a pattern without colours in black on white.
            fg: fill.fg.unwrap_or(Rgba::BLACK),
            bg: fill.bg.unwrap_or(Rgba::WHITE),
        });
    }

    /// Appends sections 8 and 9.
    pub fn write(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&(self.patterns.len() as u32).to_le_bytes());
        for p in &self.patterns {
            let code = PATTERNS.iter().position(|&x| x == p.pattern).unwrap_or(0) as u8;
            out.extend_from_slice(&p.style.to_le_bytes());
            out.push(code);
            out.extend_from_slice(&p.fg.0.to_le_bytes());
            out.extend_from_slice(&p.bg.0.to_le_bytes());
        }
        out.extend_from_slice(&(self.graphics.len() as u32).to_le_bytes());
        for g in &self.graphics {
            out.extend_from_slice(&g.row.to_le_bytes());
            out.extend_from_slice(&g.col.to_le_bytes());
            let (kind, a, b, c) = match g.graphic {
                Graphic::DataBar { start, end, color } => {
                    (1u8, start.to_bits(), end.to_bits(), color.0)
                }
                Graphic::Icon { set, index } => (2, set, index, 0),
            };
            out.push(kind);
            for v in [a, b, c] {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
    }

    /// Reads sections 8 and 9.
    pub(super) fn read(r: &mut Rd<'_>) -> Result<TileExtras, String> {
        let mut x = TileExtras::default();
        for _ in 0..r.u32()? {
            let style = r.u16()?;
            let code = r.u8()?;
            let pattern = *PATTERNS
                .get(code as usize)
                .ok_or_else(|| format!("bad pattern {code}"))?;
            x.patterns.push(StylePattern {
                style,
                pattern,
                fg: Rgba(r.u32()?),
                bg: Rgba(r.u32()?),
            });
        }
        for _ in 0..r.u32()? {
            let (row, col, kind) = (r.u32()?, r.u32()?, r.u8()?);
            let (a, b, c) = (r.u32()?, r.u32()?, r.u32()?);
            let graphic = match kind {
                1 => Graphic::DataBar {
                    start: f32::from_bits(a),
                    end: f32::from_bits(b),
                    color: Rgba(c),
                },
                2 => Graphic::Icon { set: a, index: b },
                k => return Err(format!("bad cell graphic kind {k}")),
            };
            x.graphics.push(CellGraphic { row, col, graphic });
        }
        Ok(x)
    }
}

#[cfg(test)]
#[path = "tile_extras_tests.rs"]
mod tests;
