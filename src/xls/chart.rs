//! BIFF8 chart substreams ([MS-XLS] 2.4, the records of a `BOF` of type chart) read into a
//! small model for the xlsx twin (X2P-F4c): chart groups with their type, series with their
//! name, category and value references (and the cached `SIIndex` data), axes with titles and
//! ranges, the chart title, the legend and the basic fills and lines. [`super::chart_out`]
//! writes it as a DrawingML chart part, so [`crate::chart`] draws it like any xlsx chart.
//! The `.xls` itself keeps its chart records unchanged on save; the model is display only.
//!
//! Records are read in stream order, keeping the stack of records that opened each
//! `Begin`/`End` block, so a record is read by the block it sits in (a `LineFormat` under a
//! series' `DataFormat` is the series line, under an `AxisLine` a gridline, and so on).

use super::globals::Book;
use super::records::{Cursor, Record, Records};

/// Most series and cached points kept per chart.
const MAX_SERIES: usize = 255;
const MAX_POINTS: usize = 32_000;

mod id {
    pub const CHART: u16 = 0x1002;
    pub const SERIES: u16 = 0x1003;
    pub const DATA_FORMAT: u16 = 0x1006;
    pub const LINE_FORMAT: u16 = 0x1007;
    pub const MARKER_FORMAT: u16 = 0x1009;
    pub const AREA_FORMAT: u16 = 0x100A;
    pub const ATTACHED_LABEL: u16 = 0x100C;
    pub const SERIES_TEXT: u16 = 0x100D;
    pub const CHART_FORMAT: u16 = 0x1014;
    pub const LEGEND: u16 = 0x1015;
    pub const BAR: u16 = 0x1017;
    pub const LINE: u16 = 0x1018;
    pub const PIE: u16 = 0x1019;
    pub const AREA: u16 = 0x101A;
    pub const SCATTER: u16 = 0x101B;
    pub const AXIS: u16 = 0x101D;
    pub const TICK: u16 = 0x101E;
    pub const VALUE_RANGE: u16 = 0x101F;
    pub const CAT_SER_RANGE: u16 = 0x1020;
    pub const AXIS_LINE: u16 = 0x1021;
    pub const TEXT: u16 = 0x1025;
    pub const OBJECT_LINK: u16 = 0x1027;
    pub const FRAME: u16 = 0x1032;
    pub const BEGIN: u16 = 0x1033;
    pub const END: u16 = 0x1034;
    pub const PLOT_AREA: u16 = 0x1035;
    pub const RADAR: u16 = 0x103E;
    pub const SURF: u16 = 0x103F;
    pub const RADAR_AREA: u16 = 0x1040;
    pub const AXIS_PARENT: u16 = 0x1041;
    pub const SER_TO_CRT: u16 = 0x1045;
    pub const SER_PARENT: u16 = 0x104A;
    pub const BRAI: u16 = 0x1051;
    pub const BOP_POP: u16 = 0x1061;
    pub const SI_INDEX: u16 = 0x1065;
    pub const NUMBER: u16 = 0x0203;
    pub const LABEL: u16 = 0x0204;
}

/// How the series of a bar, line or area group pile up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Grouping {
    #[default]
    Standard,
    Stacked,
    Percent,
}

impl Grouping {
    fn of(stacked: bool, percent: bool) -> Self {
        match (stacked, percent) {
            (_, true) => Grouping::Percent,
            (true, false) => Grouping::Stacked,
            _ => Grouping::Standard,
        }
    }
}

/// A chart group's type.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Kind {
    Bar {
        horizontal: bool,
        grouping: Grouping,
        gap: u16,
        overlap: i16,
    },
    Line(Grouping),
    Area(Grouping),
    Pie {
        start: u16,
        hole: u16,
    },
    Scatter {
        bubble: bool,
    },
    Radar {
        filled: bool,
    },
    /// A type with no DrawingML equivalent drawn here (surface, pie of pie, a group with no type).
    #[default]
    Other,
}

/// A chart group (`ChartFormat`): one plot type on the primary or secondary axes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Group {
    pub kind: Kind,
    pub secondary: bool,
    /// Each point its own colour (`fVaried`).
    pub varied: bool,
}

/// An RGB colour, `None` when the format is automatic.
pub type Rgb = Option<u32>;

/// A fill: none, or solid with a colour (automatic when `None`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fill {
    None,
    Solid(Rgb),
}

/// A line: none, or a pattern (`lns`: 0 solid … 4 dash-dot-dot) with a weight and colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    pub none: bool,
    pub dash: u16,
    /// −1 hairline, 0 thin, 1 medium, 2 thick.
    pub weight: i16,
    pub color: Rgb,
}

/// A cached point of a series.
#[derive(Debug, Clone, PartialEq)]
pub enum Cached {
    Num(f64),
    Text(String),
}

/// A series' name, categories, values or bubble sizes: a reference, else the cached points.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Data {
    /// The reference as A1 text without `=` (`Sheet1!$A$1:$A$3`).
    pub formula: Option<String>,
    pub cache: Vec<Option<Cached>>,
}

/// One series.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Series {
    pub name: Data,
    /// The literal name (`SeriesText`).
    pub name_text: Option<String>,
    pub categories: Data,
    pub values: Data,
    pub bubbles: Data,
    /// Index into [`BiffChart::groups`].
    pub group: usize,
    pub fill: Option<Fill>,
    pub line: Option<Line>,
    /// `Some(false)`: markers hidden.
    pub markers: Option<bool>,
    /// A trendline or error bars of another series (`SerParent`), not drawn.
    pub aux: bool,
    /// Data labels of the whole series (`AttachedLabel`, or a linked `Text`).
    pub labels: Option<DataLabels>,
    /// Fills of single points (`DataFormat` with a point index).
    pub points: Vec<(u16, Fill)>,
}

/// What a series' data labels show, and where (`dLblPos` value, `None` for the default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DataLabels {
    pub value: bool,
    pub percent: bool,
    pub category: bool,
    pub series: bool,
    pub position: Option<&'static str>,
}

impl DataLabels {
    fn any(&self) -> bool {
        self.value || self.percent || self.category || self.series
    }
}

/// A text: literal or from a cell, `None` for both when automatic.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Label {
    pub text: Option<String>,
    pub formula: Option<String>,
}

/// An axis of the primary or secondary axis group.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Axis {
    pub secondary: bool,
    /// 0 category (or X), 1 value, 2 series.
    pub kind: u16,
    pub title: Option<Label>,
    /// `ValueRange`: min, max, major unit, each `None` when automatic.
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub major: Option<f64>,
    pub reversed: bool,
    pub gridlines: bool,
    /// Tick label position (`tlt`): 0 none, 1 low, 2 high, 3 next to the axis.
    pub labels: u8,
}

/// Where the legend sits: `b`, `tr`, `t`, `r` or `l`.
pub type LegendPos = &'static str;

/// A chart read from its substream.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BiffChart {
    pub title: Option<Label>,
    pub groups: Vec<Group>,
    pub series: Vec<Series>,
    pub axes: Vec<Axis>,
    pub legend: Option<LegendPos>,
    pub plot_fill: Option<Fill>,
    pub chart_fill: Option<Fill>,
}

/// A `Text` block being read: its link (`ObjectLink`) and text.
#[derive(Default)]
struct TextBlock {
    link: Option<u16>,
    /// `wLinkVar1` of a data label's link: the series.
    series: u16,
    /// The `Text` flags and label position (`dlp`).
    flags: u16,
    dlp: u8,
    label: Label,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FrameOf {
    Chart,
    Plot,
}

/// LongRGB: red, green, blue, reserved.
fn rgb(c: &mut Cursor<'_>) -> u32 {
    let (r, g, b) = (c.u8(), c.u8(), c.u8());
    c.u8();
    u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
}

fn line(body: &[u8]) -> Line {
    let mut c = Cursor::new(body);
    let color = rgb(&mut c);
    let dash = c.u16();
    let weight = c.i16();
    let auto = c.u16() & 1 == 1;
    Line {
        none: dash == 5,
        dash,
        weight,
        color: (!auto).then_some(color),
    }
}

fn area(body: &[u8]) -> Fill {
    let mut c = Cursor::new(body);
    let fore = rgb(&mut c);
    rgb(&mut c);
    let pattern = c.u16();
    let auto = c.u16() & 1 == 1;
    match (auto, pattern) {
        (true, _) => Fill::Solid(None),
        (false, 0) => Fill::None,
        _ => Fill::Solid(Some(fore)),
    }
}

fn put(cache: &mut Vec<Option<Cached>>, at: usize, v: Cached) {
    if at < MAX_POINTS {
        if cache.len() <= at {
            cache.resize(at + 1, None);
        }
        cache[at] = Some(v);
    }
}

/// Reads one chart substream's records (BOF to EOF); `formula` turns a reference's `rgce`
/// into A1 text.
pub fn read(recs: &[Record<'_>], formula: &dyn Fn(&[u8]) -> Option<String>) -> BiffChart {
    let mut chart = BiffChart::default();
    let mut stack: Vec<u16> = Vec::new();
    let mut last = 0u16;
    let mut secondary = false;
    let mut text: Option<TextBlock> = None;
    let mut whole_series = false;
    let mut point: Option<u16> = None;
    let mut frame: Option<FrameOf> = None;
    let mut si_index = 0u16;
    for rec in recs {
        let body: &[u8] = &rec.data;
        let mut c = Cursor::of(rec);
        let top = stack.last().copied();
        let in_series = stack.contains(&id::SERIES);
        match rec.id {
            id::BEGIN => {
                stack.push(last);
                continue;
            }
            id::END => {
                match stack.pop() {
                    Some(id::TEXT) => {
                        if let Some(t) = text.take() {
                            chart.text(t, secondary);
                        }
                    }
                    Some(id::AXIS_PARENT) => secondary = false,
                    _ => {}
                }
                continue;
            }
            id::SERIES if chart.series.len() < MAX_SERIES => {
                chart.series.push(Series::default());
            }
            id::SER_TO_CRT if in_series => {
                if let Some(s) = chart.series.last_mut() {
                    s.group = usize::from(c.u16());
                }
            }
            id::SER_PARENT if in_series => {
                if let Some(s) = chart.series.last_mut() {
                    s.aux = true;
                }
            }
            id::TEXT => {
                text = Some(TextBlock {
                    flags: u16::from_le_bytes([
                        body.get(24).copied().unwrap_or(0),
                        body.get(25).copied().unwrap_or(0),
                    ]),
                    dlp: body.get(28).map_or(0, |b| b & 0x0F),
                    ..TextBlock::default()
                })
            }
            id::OBJECT_LINK => {
                if let Some(t) = text.as_mut() {
                    t.link = Some(c.u16());
                    t.series = c.u16();
                }
            }
            id::BRAI => {
                let (which, kind) = (c.u8(), c.u8());
                c.skip(4);
                let cce = usize::from(c.u16());
                let refs = (kind == 2 && cce > 0)
                    .then(|| formula(c.bytes(cce)))
                    .flatten();
                if let Some(t) = text.as_mut() {
                    t.label.formula = t.label.formula.take().or(refs);
                } else if let (true, Some(s)) = (in_series, chart.series.last_mut()) {
                    match which {
                        0 => s.name.formula = refs,
                        1 => s.values.formula = refs,
                        2 => s.categories.formula = refs,
                        3 => s.bubbles.formula = refs,
                        _ => {}
                    }
                }
            }
            id::SERIES_TEXT => {
                c.skip(2);
                let s = c.short_string();
                if let Some(t) = text.as_mut() {
                    t.label.text = Some(s);
                } else if let (true, Some(series)) = (in_series, chart.series.last_mut()) {
                    series.name_text = Some(s);
                }
            }
            id::DATA_FORMAT => {
                let xi = c.u16();
                whole_series = in_series && xi == 0xFFFF;
                point = (in_series && xi != 0xFFFF).then_some(xi);
            }
            id::ATTACHED_LABEL if top == Some(id::DATA_FORMAT) && whole_series => {
                let f = c.u16();
                let l = DataLabels {
                    value: f & 0x01 != 0,
                    percent: f & 0x06 != 0,
                    category: f & 0x14 != 0,
                    series: f & 0x40 != 0,
                    position: None,
                };
                if let (true, Some(s)) = (l.any(), chart.series.last_mut()) {
                    s.labels = Some(DataLabels {
                        position: s.labels.and_then(|o| o.position),
                        ..l
                    });
                }
            }
            id::LINE_FORMAT if top == Some(id::DATA_FORMAT) && whole_series => {
                if let Some(s) = chart.series.last_mut() {
                    s.line = Some(line(body));
                }
            }
            id::AXIS_LINE => {
                // The next LineFormat is this axis line (0), or its major gridlines (1).
                if top == Some(id::AXIS) && c.u16() == 1 {
                    if let Some(a) = chart.axes.last_mut() {
                        a.gridlines = true;
                    }
                }
            }
            id::AREA_FORMAT => {
                let f = area(body);
                match (top, frame) {
                    (Some(id::DATA_FORMAT), _) if whole_series => {
                        if let Some(s) = chart.series.last_mut() {
                            s.fill = Some(f);
                        }
                    }
                    (Some(id::DATA_FORMAT), _) => {
                        if let (Some(i), Some(s)) = (point, chart.series.last_mut()) {
                            if s.points.len() < MAX_POINTS {
                                s.points.push((i, f));
                            }
                        }
                    }
                    (Some(id::FRAME), Some(FrameOf::Plot)) => chart.plot_fill = Some(f),
                    (Some(id::FRAME), Some(FrameOf::Chart)) => chart.chart_fill = Some(f),
                    _ => {}
                }
            }
            id::MARKER_FORMAT if top == Some(id::DATA_FORMAT) && whole_series => {
                c.skip(8);
                let symbol = c.u16();
                let auto = c.u16() & 1 == 1;
                if let Some(s) = chart.series.last_mut() {
                    s.markers = Some(auto || symbol != 0);
                }
            }
            id::FRAME => {
                frame = if last == id::PLOT_AREA {
                    Some(FrameOf::Plot)
                } else if top == Some(id::CHART) {
                    Some(FrameOf::Chart)
                } else {
                    None
                };
            }
            id::AXIS_PARENT => secondary = c.u16() == 1,
            id::AXIS => chart.axes.push(Axis {
                secondary,
                kind: c.u16(),
                labels: 3,
                ..Axis::default()
            }),
            id::VALUE_RANGE if top == Some(id::AXIS) => {
                let (min, max, major) = (c.f64(), c.f64(), c.f64());
                c.skip(16);
                let flags = c.u16();
                if let Some(a) = chart.axes.last_mut() {
                    a.min = (flags & 1 == 0).then_some(min);
                    a.max = (flags & 2 == 0).then_some(max);
                    a.major = (flags & 4 == 0 && major > 0.0).then_some(major);
                    a.reversed = flags & 0x40 != 0;
                }
            }
            id::CAT_SER_RANGE if top == Some(id::AXIS) => {
                c.skip(6);
                let flags = c.u16();
                if let Some(a) = chart.axes.last_mut() {
                    a.reversed = flags & 4 != 0;
                }
            }
            id::TICK if top == Some(id::AXIS) => {
                c.skip(2);
                let tlt = c.u8();
                if let Some(a) = chart.axes.last_mut() {
                    a.labels = tlt.min(3);
                }
            }
            id::CHART_FORMAT => {
                c.skip(16);
                chart.groups.push(Group {
                    kind: Kind::Other,
                    secondary,
                    varied: c.u16() & 1 == 1,
                });
            }
            id::BAR
            | id::LINE
            | id::AREA
            | id::PIE
            | id::SCATTER
            | id::RADAR
            | id::RADAR_AREA
            | id::SURF
            | id::BOP_POP
                if top == Some(id::CHART_FORMAT) =>
            {
                if let Some(g) = chart.groups.last_mut() {
                    g.kind = kind(rec.id, &mut c);
                }
            }
            id::LEGEND if top == Some(id::CHART_FORMAT) && chart.legend.is_none() => {
                c.skip(16);
                chart.legend = Some(match c.u8() {
                    0 => "b",
                    1 => "tr",
                    2 => "t",
                    4 => "l",
                    _ => "r",
                });
            }
            id::SI_INDEX => si_index = c.u16(),
            id::NUMBER | id::LABEL if si_index > 0 => {
                let (row, col) = (usize::from(c.u16()), usize::from(c.u16()));
                c.skip(2);
                let v = if rec.id == id::NUMBER {
                    Cached::Num(c.f64())
                } else {
                    Cached::Text(c.string16())
                };
                if let Some(s) = chart.series.get_mut(col) {
                    let data = match si_index {
                        1 => &mut s.values,
                        2 => &mut s.categories,
                        _ => &mut s.bubbles,
                    };
                    put(&mut data.cache, row, v);
                }
            }
            _ => {}
        }
        last = rec.id;
    }
    chart
}

/// The group type of a `Bar`, `Line`, `Area`, `Pie`, `Scatter`, `Radar` or `RadarArea` record.
fn kind(rec: u16, c: &mut Cursor<'_>) -> Kind {
    match rec {
        id::BAR => {
            let overlap = c.i16();
            let gap = c.u16();
            let f = c.u16();
            Kind::Bar {
                horizontal: f & 1 != 0,
                grouping: Grouping::of(f & 2 != 0, f & 4 != 0),
                gap,
                overlap,
            }
        }
        id::LINE | id::AREA => {
            let f = c.u16();
            let g = Grouping::of(f & 1 != 0, f & 2 != 0);
            if rec == id::LINE {
                Kind::Line(g)
            } else {
                Kind::Area(g)
            }
        }
        id::PIE => Kind::Pie {
            start: c.u16(),
            hole: c.u16(),
        },
        id::SCATTER => {
            c.skip(4);
            Kind::Scatter {
                bubble: c.u16() & 1 != 0,
            }
        }
        id::RADAR | id::RADAR_AREA => Kind::Radar {
            filled: rec == id::RADAR_AREA,
        },
        _ => Kind::Other,
    }
}

impl BiffChart {
    /// A finished `Text` block: the chart title (link 1) or an axis title (2 value, 3 category).
    fn text(&mut self, t: TextBlock, secondary: bool) {
        match t.link {
            Some(1) => self.title = Some(t.label),
            Some(link @ (2 | 3 | 7)) => {
                let kind = match link {
                    2 => 1,
                    3 => 0,
                    _ => 2,
                };
                if let Some(a) = self
                    .axes
                    .iter_mut()
                    .rev()
                    .find(|a| a.kind == kind && a.secondary == secondary)
                {
                    a.title = Some(t.label);
                }
            }
            // A series' data labels: where they sit, and what they show when no
            // `AttachedLabel` said it.
            Some(4) if t.flags & 0x40 == 0 => {
                let Some(s) = self.series.get_mut(usize::from(t.series)) else {
                    return;
                };
                let f = t.flags;
                let from_text = DataLabels {
                    value: f & 0x0004 != 0,
                    percent: f & 0x1800 != 0,
                    category: f & 0x4800 != 0,
                    series: false,
                    position: None,
                };
                let mut l = s.labels.unwrap_or(from_text);
                l.position = match t.dlp {
                    1 => Some("outEnd"),
                    2 => Some("inEnd"),
                    3 => Some("ctr"),
                    4 => Some("inBase"),
                    5 => Some("t"),
                    6 => Some("b"),
                    7 => Some("l"),
                    8 => Some("r"),
                    9 => Some("bestFit"),
                    _ => None,
                };
                s.labels = l.any().then_some(l);
            }
            _ => {}
        }
    }

    /// The chart's title text when it is literal, for a frame name or a stand-in.
    pub fn title_text(&self) -> Option<&str> {
        self.title.as_ref()?.text.as_deref()
    }
}

/// A chart from its substream's records, references decoded against the workbook.
pub fn chart_of(recs: &[Record<'_>], book: &Book, names: &[String]) -> BiffChart {
    let ctx = super::formula::Ctx {
        book,
        sheet_names: names,
        base: (0, 0),
    };
    read(recs, &|rgce| super::formula::decode(rgce, &[], &ctx).ok())
}

/// A chart sheet: the chart substream whose BOF is at `offset` in `stream`.
pub fn chart_sheet(stream: &[u8], offset: usize, book: &Book, names: &[String]) -> BiffChart {
    let mut recs = Vec::new();
    let mut depth = 0usize;
    for rec in Records::new(stream, offset).map_while(Result::ok) {
        match rec.id {
            0x0809 => depth += 1,
            0x000A => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 {
            break;
        }
        recs.push(rec);
    }
    chart_of(recs.get(1..).unwrap_or_default(), book, names)
}
