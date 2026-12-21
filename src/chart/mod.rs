//! Native chart rendering: a DrawingML chart part (`c:chartSpace`) parsed into a [`Chart`]
//! model and drawn into a [`crate::display::DisplayList`] at any rectangle, for slides,
//! worksheets and documents alike.
//!
//! # Cached values only
//!
//! A chart part stores a copy of its data next to each reference (`c:numCache`, `c:strCache`)
//! or as literals (`c:numLit`, `c:strLit`). The renderer draws those copies: it never opens
//! the embedded workbook and never evaluates a formula, so what it shows is what the file
//! last saved. A part written without caches (or with empty ones) can still be drawn when the
//! caller passes a [`DataSource`] that reads stored cells: the canvas grid passes the
//! workbook the chart lives in, a slide the chart's embedded workbook
//! ([`needs_source`] tells whether one is needed); without one such series are empty.
//!
//! # What is drawn
//!
//! * **Types:** clustered, stacked and 100 % stacked columns and bars (`gapWidth`,
//!   `overlap`); lines (standard, stacked, 100 %) with markers and smoothing; areas
//!   (standard, stacked, 100 %); pies and doughnuts (`firstSliceAng`, `holeSize`, one ring
//!   per series); combinations of these with a secondary value axis. 3D bar, line, area and
//!   pie charts draw as their 2D equivalent.
//! * **Scatter:** two value axes with automatic scales; markers (each series' symbol, size
//!   and colours, else Office's automatic cycle of shapes), straight or smoothed lines
//!   (`c:smooth`, `c:scatterStyle`), no line when the series' line is `a:noFill`; a series
//!   without numeric `c:xVal` uses 1, 2, 3…
//! * **Bubble:** circles whose area (or width, `c:sizeRepresents val="w"`) follows
//!   `c:bubbleSize`, the largest 25 % of the plot's smaller side at `c:bubbleScale` 100;
//!   semi-transparent series colours by default; negative sizes only with
//!   `c:showNegBubbles` (as outlines).
//! * **Radar:** one spoke per category from 12 o'clock clockwise, the value axis as
//!   concentric polygons labelled along the first spoke, series as lines (markers with
//!   `c:radarStyle val="marker"`) or filled polygons (`filled`), category labels outside.
//! * **Stock:** high-low lines from each category's lowest to its highest value, up and down
//!   bars from the first series (open) to the last (close), then the series' lines and markers;
//!   a volume column group can share the plot on its own axis.
//! * **Surface:** a top-down contour map (3D surfaces too): series are grid rows over the
//!   categories, bands follow the value axis' major unit in `c:bandFmts` or automatic colours,
//!   contour lines only for `c:wireframe`; the legend lists the band ranges.
//! * **Pies with axes:** a pie or doughnut combined with bars, lines or areas is drawn over
//!   the plot area, ignoring the axes.
//! * **Colours:** each series' `c:spPr` (solid fills, a gradient's first stop, outlines with
//!   dashes) and `c:dPt` points; otherwise Office's automatic colours from the caller's
//!   theme: the six accents, then darker and lighter variations of them (`lumMod`/`lumOff`)
//!   for series 7 and on; varied colours per point for pies and single-series bars with
//!   `c:varyColors`.
//! * **Axes:** category, date (shown as categories) and value axes; automatic scales after
//!   Excel's rules ([`nice_scale`]) unless `c:min`, `c:max` and `c:majorUnit` are set;
//!   logarithmic value axes (`c:logBase`: one step per power, minor ticks at the multiples);
//!   reversed orientation; deleted axes; where axes cross (`c:crosses`, `c:crossesAt`);
//!   tick label position; number formats (the axis' own or the source's, through
//!   [`crate::numfmt`]); major gridlines; major and minor tick marks; axis titles. Category
//!   labels that do not fit turn 45° and skip by an interval.
//! * **Title, legend, labels:** the chart title (rich text, a cached cell, or the series name
//!   when the chart shows an automatic title), overlay; the legend at the right, left, top,
//!   bottom or top right, overlay, deleted entries; data labels with value, percentage,
//!   category and series name, their number format and position.
//! * **Trendlines and error bars:** linear, exponential, logarithmic, polynomial (order 2–6),
//!   power and moving-average trendlines ([`Fit`]) with `c:forward`, `c:backward`,
//!   `c:intercept` and the equation and R² labels, on column, bar, line, area (standard
//!   grouping) and scatter series; error bars of a fixed amount, a percentage, standard
//!   deviations (around the series' mean), the standard error or custom amounts, plus,
//!   minus or both, with or without end caps (scatter: X and Y).
//! * **Layout:** the plot area's manual layout (edge mode, inner or outer), else an automatic
//!   one. All text goes through [`crate::text`], so the result is the same on every machine.
//!
//! # Not drawn
//!
//! Pie-of-pie charts, the newer chartex types (waterfall, treemap, …), and scatter, bubble,
//! radar or surface groups combined with other types or on a secondary axis return
//! [`ChartError::Unsupported`], so a caller keeps its placeholder or the file's stored
//! picture. Minor gridlines, date axis
//! base units, 3D bubbles, axis padding for bubbles that overhang the plot, picture and
//! pattern fills, shadows and 3D effects are not drawn.

#![warn(missing_docs)]

mod axes;
mod data;
mod frame;
mod label;
mod model;
mod parse;
mod pie;
mod plot;
mod radar;
mod scale;
mod stock;
mod style;
mod surface;
mod ticks;
mod trend;
mod xy;

#[cfg(test)]
mod tests;

use crate::verifier::xml::El;

pub use data::{DataSource, SourceCell};

/// Whether some series of a chart part refers to cells without a cached copy, so drawing it
/// needs a [`DataSource`].
pub fn needs_source(root: &El) -> bool {
    data::needs_source(root)
}
pub use model::*;
pub use scale::{nice_scale, nice_unit, Scale};
pub use trend::Fit;

use crate::color::Rgba;
use crate::display::{DisplayList, DisplayListBuilder, Rect};
use crate::numfmt::FormatOptions;
use crate::text::FontLibrary;

/// Theme colours and fonts a chart resolves its scheme colours (`accent1`, `tx1`, …) and
/// theme fonts (`+mn-lt`, `+mj-lt`) with. Slides pass their theme and colour map; a workbook
/// passes its own theme.
pub trait ChartTheme {
    /// A scheme colour by name: a theme slot (`dk1`, `lt1`, `accent1`…`accent6`, …) or a
    /// mapped name (`tx1`, `bg1`, `tx2`, `bg2`).
    fn scheme_color(&self, name: &str) -> Option<Rgba>;
    /// The family of a typeface: a theme font reference (`+mn-lt`, `+mj-ea`, …) resolved, any
    /// other name as it is.
    fn font(&self, typeface: &str) -> String;
}

/// The Office 2013+ default theme (Calibri; blue, orange, grey, gold, blue, green accents).
#[derive(Clone, Copy, Debug, Default)]
pub struct OfficeTheme;

impl ChartTheme for OfficeTheme {
    fn scheme_color(&self, name: &str) -> Option<Rgba> {
        let v: u32 = match name {
            "dk1" | "tx1" => 0x000000,
            "lt1" | "bg1" => 0xFFFFFF,
            "dk2" | "tx2" => 0x44546A,
            "lt2" | "bg2" => 0xE7E6E6,
            "accent1" => 0x4472C4,
            "accent2" => 0xED7D31,
            "accent3" => 0xA5A5A5,
            "accent4" => 0xFFC000,
            "accent5" => 0x5B9BD5,
            "accent6" => 0x70AD47,
            "hlink" => 0x0563C1,
            "folHlink" => 0x954F72,
            _ => return None,
        };
        Some(Rgba((v << 8) | 0xFF))
    }

    fn font(&self, typeface: &str) -> String {
        match typeface {
            t if t.starts_with("+mj") => "Calibri Light".into(),
            t if t.starts_with('+') => "Calibri".into(),
            t => t.to_string(),
        }
    }
}

/// Why a chart part is not drawn natively.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChartError {
    /// A chart type or combination the renderer does not draw (the message names it).
    Unsupported(String),
    /// No series has a value to draw.
    Empty,
    /// The part is not a chart, or lacks its plot area.
    Malformed(String),
}

impl std::fmt::Display for ChartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ChartError::Unsupported(what) => write!(f, "unsupported chart: {what}"),
            ChartError::Empty => write!(f, "chart has no data"),
            ChartError::Malformed(e) => write!(f, "malformed chart part: {e}"),
        }
    }
}

impl std::error::Error for ChartError {}

/// Settings of one drawing.
#[derive(Clone, Copy, Debug, Default)]
pub struct DrawOptions {
    /// Chart area fill when the part sets none (worksheets draw charts on white; slides
    /// leave the slide visible).
    pub background: Option<Rgba>,
    /// Chart area outline when the part sets none.
    pub border: Option<Rgba>,
    /// Number formatting (date system, locale) of labels.
    pub format: FormatOptions,
}

/// Parses a chart part's root element into a [`Chart`], resolving colours and fonts with
/// `theme`. `data` supplies stored cell values for series without a cache.
pub fn parse(
    root: &El,
    theme: &dyn ChartTheme,
    data: Option<&dyn DataSource>,
    format: &FormatOptions,
) -> Result<Chart, ChartError> {
    parse::parse(root, theme, data, format)
}

/// Parses a chart part's bytes (see [`parse`]).
pub fn parse_xml(
    xml: &[u8],
    theme: &dyn ChartTheme,
    data: Option<&dyn DataSource>,
    format: &FormatOptions,
) -> Result<Chart, ChartError> {
    let doc = crate::verifier::xml::parse(xml).map_err(ChartError::Malformed)?;
    parse(&doc.root, theme, data, format)
}

/// Draws `chart` into `rect` (points) of a display list being built. Everything drawn stays
/// inside `rect`.
pub fn draw(
    b: &mut DisplayListBuilder,
    fonts: &FontLibrary,
    chart: &Chart,
    rect: Rect,
    opts: &DrawOptions,
) {
    frame::draw(b, fonts, chart, rect, opts);
}

/// A display list `width` × `height` points holding only `chart`.
pub fn render(
    chart: &Chart,
    fonts: &FontLibrary,
    width: f32,
    height: f32,
    opts: &DrawOptions,
) -> DisplayList {
    let mut b = DisplayListBuilder::new(width, height);
    draw(
        &mut b,
        fonts,
        chart,
        Rect::new(0.0, 0.0, width, height),
        opts,
    );
    b.finish()
}
