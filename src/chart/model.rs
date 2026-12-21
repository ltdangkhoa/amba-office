//! The chart model: what a chart part shows, with colours and fonts already resolved.

use serde::Serialize;

use crate::color::Rgba;

/// A chart ready to draw: plot groups with their series, axes, title and legend.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Chart {
    /// The chart title, if one is shown.
    pub title: Option<Title>,
    /// The plot groups (one per `c:barChart`, `c:lineChart`, … of the plot area; a combo
    /// chart has several), in drawing order.
    pub groups: Vec<PlotGroup>,
    /// Axes of the plot area (none for pie and doughnut charts).
    pub axes: Vec<Axis>,
    /// The legend, if one is shown.
    pub legend: Option<Legend>,
    /// The plot area's manual layout (`c:plotArea/c:layout`), if any.
    pub plot_layout: Option<ManualLayout>,
    /// Chart and plot area paint and the default text style.
    pub style: ChartStyle,
    /// How empty cells are drawn (`c:dispBlanksAs`).
    pub blanks: Blanks,
}

/// Paint of the chart area, the plot area and the default text.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ChartStyle {
    /// Chart area fill (`c:chartSpace/c:spPr`); `None` when transparent.
    pub area_fill: Option<Rgba>,
    /// Chart area outline.
    pub area_line: Option<Line>,
    /// Plot area fill.
    pub plot_fill: Option<Rgba>,
    /// Plot area outline.
    pub plot_line: Option<Line>,
    /// Default text (`c:chartSpace/c:txPr`).
    pub text: TextStyle,
}

/// A text style: family, size and colour.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TextStyle {
    /// Font family (theme fonts already resolved).
    pub family: String,
    /// Size in points.
    pub size: f32,
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Colour.
    pub color: Rgba,
}

/// A stroke: width in points, colour and an optional dash pattern (in multiples of the width).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Line {
    /// Width in points.
    pub width: f32,
    /// Colour.
    pub color: Rgba,
    /// Dash pattern as multiples of the width; empty for solid.
    pub dash: Vec<f32>,
}

/// The chart title or an axis title.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Title {
    /// The text (paragraphs joined with line breaks).
    pub text: String,
    /// Drawn over the plot area instead of taking space from it (`c:overlay`).
    pub overlay: bool,
    /// Text style.
    pub style: TextStyle,
}

/// How empty cells are drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum Blanks {
    /// Left out (a line breaks).
    #[default]
    Gap,
    /// As zero.
    Zero,
    /// A line connects its neighbours.
    Span,
}

/// A plot type.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub enum Kind {
    /// Columns (`horizontal == false`) or horizontal bars.
    Bar {
        /// `c:barDir val="bar"`: categories run down the vertical axis.
        horizontal: bool,
        /// Gap between clusters, percent of a bar's width (`c:gapWidth`).
        gap: f32,
        /// Overlap of bars in a cluster, percent (`c:overlap`, -100..=100).
        overlap: f32,
    },
    /// Lines through the category points.
    Line,
    /// Filled areas.
    Area,
    /// A pie, or a doughnut with a hole.
    Pie {
        /// Angle of the first slice, degrees clockwise from 12 o'clock.
        first_angle: f32,
        /// Hole size, percent of the radius; `None` for a pie.
        hole: Option<f32>,
    },
    /// Points at numeric (x, y) positions on two value axes (`c:scatterChart`), joined by
    /// straight or smoothed lines unless a series' line is `a:noFill`.
    Scatter,
    /// Circles at (x, y) sized by a third value (`c:bubbleChart`).
    Bubble {
        /// Size of the largest bubble, percent of the default (`c:bubbleScale`, 0..=300).
        scale: f32,
        /// Bubbles with a negative size are drawn (`c:showNegBubbles`), as outlines.
        show_negative: bool,
        /// The size sets the bubble's width (`c:sizeRepresents val="w"`) instead of its area.
        size_is_width: bool,
    },
    /// Values on spokes around a circle (`c:radarChart`), the first spoke at 12 o'clock and
    /// the others clockwise.
    Radar {
        /// Filled polygons (`c:radarStyle val="filled"`) instead of lines.
        filled: bool,
    },
    /// A surface chart (`c:surfaceChart`, and `c:surface3DChart` seen from the top): each
    /// series is a row of a grid of values over the categories, drawn as a contour map whose
    /// bands follow the value axis' major unit, filled in [`PlotGroup::bands`] colours or, for
    /// a wireframe, as contour lines in them.
    Surface {
        /// Contour lines only (`c:wireframe val="1"`).
        wireframe: bool,
    },
    /// A stock chart (`c:stockChart`): high-low-close or open-high-low-close series on
    /// categories (usually dates). The first series is the open (with four series) and the
    /// last the close; a volume chart is a column group combined with it.
    Stock {
        /// A line from each category's lowest to its highest value (`c:hiLowLines`).
        hi_low: Option<StockLine>,
        /// Boxes from the open (first series) to the close (last series), in the up colour
        /// when the close is higher (`c:upDownBars`).
        up_down: Option<UpDownBars>,
    },
}

/// A stock chart's high-low line.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct StockLine {
    /// Width in points.
    pub width: f32,
    /// Colour.
    pub color: Rgba,
}

/// A stock chart's up and down bars (`c:upDownBars`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct UpDownBars {
    /// Gap between bars, percent of a bar's width (`c:gapWidth`).
    pub gap: f32,
    /// Fill of a bar whose close is above its open (`c:upBars`); `None` for `a:noFill`.
    pub up: Option<Rgba>,
    /// Fill of a bar whose close is below its open (`c:downBars`); `None` for `a:noFill`.
    pub down: Option<Rgba>,
    /// Outline of both kinds of bar.
    pub outline: Option<StockLine>,
}

impl Kind {
    /// Scatter and bubble charts: both axes are value axes.
    pub fn is_xy(&self) -> bool {
        matches!(self, Kind::Scatter | Kind::Bubble { .. })
    }
}

/// How the series of a group combine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum Grouping {
    /// Side by side (bars) or independent (lines, areas).
    #[default]
    Standard,
    /// Stacked on each other.
    Stacked,
    /// Stacked and scaled to 100 %.
    PercentStacked,
}

/// One plot type with its series (`c:barChart`, `c:lineChart`, …).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub struct PlotGroup {
    /// What it draws.
    pub kind: Kind,
    /// How its series combine.
    pub grouping: Grouping,
    /// The series, in `c:order`.
    pub series: Vec<Series>,
    /// Ids of its category and value axes (`c:axId`); `None` for pies. Signed: writers
    /// such as python-pptx store negative ids (`-2068027336`).
    pub axes: Option<(i64, i64)>,
    /// Surface charts: the colour of each band from the lowest up (`c:bandFmts`, else
    /// Office's automatic colours), repeated when there are more bands; empty for other
    /// types.
    pub bands: Vec<Rgba>,
}

/// One data series.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Series {
    /// Name (`c:tx`); empty when it has none.
    pub name: String,
    /// Category labels, already formatted (the x values of scatter and bubble series).
    pub categories: Vec<String>,
    /// Values (the y values of scatter and bubble series); `None` for empty points.
    pub values: Vec<Option<f64>>,
    /// X values of scatter and bubble series (`c:xVal`; 1, 2, 3… when absent or text);
    /// empty for other types.
    pub x_values: Vec<Option<f64>>,
    /// Bubble sizes (`c:bubbleSize`); empty for other types.
    pub sizes: Vec<Option<f64>>,
    /// Number format of the values (the cache's `c:formatCode`).
    pub format: String,
    /// Fill (bars, areas, pie slices of a series without varied colours).
    pub fill: Rgba,
    /// Outline of bars and slices, or the line of a line series.
    pub line: Option<Line>,
    /// Marker of a line, scatter or radar series.
    pub marker: Option<Marker>,
    /// Fills of single points (`c:dPt`, and varied colours of pie slices), by point index.
    pub point_fills: Vec<(usize, Rgba)>,
    /// Data labels.
    pub labels: Option<DataLabels>,
    /// A smoothed line (`c:smooth`).
    pub smooth: bool,
    /// Trendlines (`c:trendline`).
    pub trendlines: Vec<Trendline>,
    /// Error bars (`c:errBars`; a scatter series may have one set per direction).
    pub error_bars: Vec<ErrorBars>,
}

/// The fit of a trendline (`c:trendlineType`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub enum TrendKind {
    /// `y = a·x + b`.
    Linear,
    /// `y = c·e^(b·x)` (positive values only).
    Exponential,
    /// `y = c·ln(x) + b` (positive x only).
    Logarithmic,
    /// A polynomial of order 2 to 6 (`c:order`).
    Polynomial(u8),
    /// `y = c·x^b` (positive x and y only).
    Power,
    /// The average of the last `period` points (`c:period`, 2 or more).
    MovingAverage(u8),
}

/// A series' trendline.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Trendline {
    /// The fit.
    pub kind: TrendKind,
    /// Its name (`c:name`), shown in the legend by Excel; `None` for the automatic one.
    pub name: Option<String>,
    /// Its line; `None` when it is not drawn (`a:noFill`).
    pub line: Option<Line>,
    /// How far it extends past the last x (`c:forward`), in x units (categories count 1).
    pub forward: f64,
    /// How far it extends before the first x (`c:backward`).
    pub backward: f64,
    /// A fixed value at x = 0 (`c:intercept`; linear, exponential and polynomial fits).
    pub intercept: Option<f64>,
    /// Show the equation (`c:dispEq`).
    pub show_equation: bool,
    /// Show R² (`c:dispRSqr`).
    pub show_r2: bool,
    /// Style of the equation and R² label (`c:trendlineLbl/c:txPr`).
    pub label_style: TextStyle,
}

/// Which way error bars run (`c:errDir`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum ErrorDir {
    /// Along the value (y) axis.
    Y,
    /// Along the x axis of a scatter chart.
    X,
}

/// Which ends error bars show (`c:errBarType`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum ErrorEnds {
    /// Plus and minus.
    Both,
    /// Plus only.
    Plus,
    /// Minus only.
    Minus,
}

/// How long error bars are (`c:errValType` with `c:val`, or `c:plus` / `c:minus`).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub enum ErrorAmount {
    /// The same amount at every point.
    Fixed(f64),
    /// A percentage of each point's value.
    Percent(f64),
    /// A multiple of the series' standard deviation, drawn around the series' mean.
    StdDev(f64),
    /// The standard error of the series at every point.
    StdErr,
    /// Per-point amounts (missing ones draw nothing).
    Custom {
        /// Amounts above (`c:plus`).
        plus: Vec<Option<f64>>,
        /// Amounts below (`c:minus`).
        minus: Vec<Option<f64>>,
    },
}

/// A series' error bars.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub struct ErrorBars {
    /// Direction.
    pub dir: ErrorDir,
    /// Ends shown.
    pub ends: ErrorEnds,
    /// Length.
    pub amount: ErrorAmount,
    /// No caps at the ends (`c:noEndCap`).
    pub no_end_cap: bool,
    /// Their line.
    pub line: Line,
}

impl Series {
    /// The fill of point `i`.
    pub fn point_fill(&self, i: usize) -> Rgba {
        self.point_fills
            .iter()
            .find(|(k, _)| *k == i)
            .map(|(_, c)| *c)
            .unwrap_or(self.fill)
    }
}

/// A line series' marker.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Marker {
    /// Shape.
    pub symbol: Symbol,
    /// Size in points.
    pub size: f32,
    /// Fill.
    pub fill: Rgba,
    /// Outline colour.
    pub line: Rgba,
}

/// A marker shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Symbol {
    /// Circle.
    Circle,
    /// Square.
    Square,
    /// Diamond.
    Diamond,
    /// Triangle.
    Triangle,
    /// A diagonal cross.
    X,
    /// An asterisk (a diagonal cross with a vertical bar).
    Star,
    /// An upright cross.
    Plus,
    /// A short horizontal bar.
    Dash,
    /// A small dot.
    Dot,
}

impl Symbol {
    /// Office's automatic marker of series number `i` (scatter and radar charts): diamond,
    /// square, triangle, x, star, circle, plus, then again.
    pub fn auto(i: usize) -> Symbol {
        const CYCLE: [Symbol; 7] = [
            Symbol::Diamond,
            Symbol::Square,
            Symbol::Triangle,
            Symbol::X,
            Symbol::Star,
            Symbol::Circle,
            Symbol::Plus,
        ];
        CYCLE[i % CYCLE.len()]
    }
}

/// What data labels show and where.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DataLabels {
    /// The value.
    pub value: bool,
    /// The share of the total (pie and doughnut).
    pub percent: bool,
    /// The category name.
    pub category: bool,
    /// The series name.
    pub series: bool,
    /// Number format of values (`c:numFmt`, else the series' format).
    pub format: Option<String>,
    /// Position (`c:dLblPos`: `ctr`, `inEnd`, `inBase`, `outEnd`, `t`, `b`, `l`, `r`,
    /// `bestFit`); `None` for the type's default.
    pub position: Option<String>,
    /// Separator between parts.
    pub separator: String,
    /// Text style.
    pub style: TextStyle,
}

impl DataLabels {
    /// Whether anything is shown.
    pub fn any(&self) -> bool {
        self.value || self.percent || self.category || self.series
    }
}

/// Which side of the plot area an axis sits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Side {
    /// Left.
    Left,
    /// Right.
    Right,
    /// Top.
    Top,
    /// Bottom.
    Bottom,
}

/// What an axis measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum AxisKind {
    /// Categories (`c:catAx`).
    Category,
    /// Dates shown as categories (`c:dateAx`).
    Date,
    /// Values (`c:valAx`).
    Value,
}

/// Where an axis crosses the other one (`c:crosses` / `c:crossesAt`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub enum Crosses {
    /// At zero, or the nearest end of the value range.
    AutoZero,
    /// At the minimum.
    Min,
    /// At the maximum.
    Max,
    /// At a value.
    At(f64),
}

/// Where tick labels sit (`c:tickLblPos`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum TickLabels {
    /// Next to the axis line.
    NextTo,
    /// At the low end of the crossing axis.
    Low,
    /// At the high end of the crossing axis.
    High,
    /// Not shown.
    None,
}

/// An axis.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[non_exhaustive]
pub struct Axis {
    /// `c:axId` (signed, see [`PlotGroup::axes`]).
    pub id: i64,
    /// What it measures.
    pub kind: AxisKind,
    /// Its side (`c:axPos`).
    pub side: Side,
    /// Hidden (`c:delete`): no line and no labels (gridlines still draw).
    pub deleted: bool,
    /// Fixed minimum (`c:scaling/c:min`).
    pub min: Option<f64>,
    /// Fixed maximum.
    pub max: Option<f64>,
    /// Fixed major unit.
    pub major_unit: Option<f64>,
    /// Drawn in reverse (`c:orientation val="maxMin"`).
    pub reversed: bool,
    /// Number format of tick labels: (code, linked to the source).
    pub format: Option<(String, bool)>,
    /// Major gridlines.
    pub gridlines: Option<Line>,
    /// The axis line.
    pub line: Option<Line>,
    /// Tick label position.
    pub labels: TickLabels,
    /// Tick label text style.
    pub text: TextStyle,
    /// Where it crosses the other axis.
    pub crosses: Crosses,
    /// Id of the axis it crosses.
    pub cross_axis: i64,
    /// Value axis: categories sit between tick marks (`between`) rather than on them
    /// (`midCat`).
    pub between: Option<bool>,
    /// Axis title.
    pub title: Option<Title>,
    /// Major tick marks (`c:majorTickMark`; `cross` when the element is missing).
    pub major_ticks: TickMark,
    /// Minor tick marks (`c:minorTickMark`; `cross` when the element is missing), five per
    /// major interval on value axes.
    pub minor_ticks: TickMark,
    /// Logarithmic scale base (`c:scaling/c:logBase`, 2 to 1000) of a value axis; `None` for
    /// a linear one.
    pub log_base: Option<f64>,
}

/// Where tick marks sit across an axis line (`c:majorTickMark`, `c:minorTickMark`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum TickMark {
    /// Outside the plot area.
    Out,
    /// Inside the plot area.
    In,
    /// Across the axis line, both sides (the OOXML default).
    #[default]
    Cross,
    /// No tick marks.
    None,
}

/// Legend position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum LegendPos {
    /// Right.
    Right,
    /// Left.
    Left,
    /// Top.
    Top,
    /// Bottom.
    Bottom,
    /// Top right corner.
    TopRight,
}

/// The legend.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Legend {
    /// Where.
    pub pos: LegendPos,
    /// Drawn over the plot area (`c:overlay`).
    pub overlay: bool,
    /// Text style.
    pub style: TextStyle,
    /// Indexes of entries removed (`c:legendEntry/c:delete`).
    pub hidden: Vec<usize>,
}

/// A manual layout: fractions of the chart area (`c:manualLayout`, edge mode).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct ManualLayout {
    /// Left, fraction of the chart width.
    pub x: f32,
    /// Top, fraction of the chart height.
    pub y: f32,
    /// Width, fraction.
    pub w: f32,
    /// Height, fraction.
    pub h: f32,
    /// The box is the inner plot area (without tick labels) rather than the outer one.
    pub inner: bool,
}
