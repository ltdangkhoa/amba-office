//! Formatting properties read from WordprocessingML (`w:rPr`, `w:pPr`, `w:tblPr`, `w:trPr`,
//! `w:tcPr`) and applied in inheritance order. Every length is converted to points here:
//! twips (1/20 pt) for indents, spacing and widths, half-points for font sizes, eighths of a
//! point for border widths.

use crate::verifier::xml::El;

use super::doc_fonts::DocTheme;
use crate::color::Rgba;
use crate::text::{Align, TabKind, TabLeader};
use crate::xlsx::style_table::Theme;

/// Attribute by local name (`w:val`, `w:id`, ...).
pub(crate) fn attr<'a>(e: &'a El, name: &str) -> Option<&'a str> {
    crate::docx::attr(e, name)
}

/// `w:val` of a child element.
pub(crate) fn child_val<'a>(e: &'a El, child: &str) -> Option<&'a str> {
    e.child(child).and_then(|c| attr(c, "val"))
}

/// A twips attribute in points.
pub(crate) fn twips(e: &El, name: &str) -> Option<f32> {
    attr(e, name).and_then(num).map(|v| v / 20.0)
}

/// A number attribute value (Word sometimes writes decimals where integers are specified).
pub(crate) fn num(s: &str) -> Option<f32> {
    s.trim().parse::<f32>().ok().filter(|v| v.is_finite())
}

/// An OOXML on/off value: present without `w:val`, or `true`, `1`, `on`.
pub(crate) fn on_off(e: &El) -> bool {
    !matches!(attr(e, "val"), Some("0" | "false" | "off" | "none"))
}

/// A colour as a DrawingML theme resolves it, from `w:val` / `w:fill` hex plus an optional
/// theme slot with tint or shade. `None` is `auto`.
pub(crate) fn color_of(e: &El, val_attr: &str, theme: &Theme) -> Option<Rgba> {
    let theme_attr = if val_attr == "fill" {
        "themeFill"
    } else {
        "themeColor"
    };
    if let Some(slot) = attr(e, theme_attr).and_then(theme_slot) {
        let mut c = theme.color(slot)?;
        let (tint_attr, shade_attr) = if val_attr == "fill" {
            ("themeFillTint", "themeFillShade")
        } else {
            ("themeTint", "themeShade")
        };
        if let Some(t) = attr(e, tint_attr).and_then(|v| u8::from_str_radix(v, 16).ok()) {
            c = c.tinted(1.0 - f64::from(t) / 255.0);
        } else if let Some(s) = attr(e, shade_attr).and_then(|v| u8::from_str_radix(v, 16).ok()) {
            c = c.tinted(f64::from(s) / 255.0 - 1.0);
        }
        return Some(c);
    }
    match attr(e, val_attr) {
        None | Some("auto") => None,
        Some(v) => Rgba::from_hex(v),
    }
}

/// Index into [`Theme::colors`] for a WordprocessingML theme colour name.
fn theme_slot(name: &str) -> Option<u32> {
    Some(match name {
        "light1" | "background1" => 0,
        "dark1" | "text1" => 1,
        "light2" | "background2" => 2,
        "dark2" | "text2" => 3,
        "accent1" => 4,
        "accent2" => 5,
        "accent3" => 6,
        "accent4" => 7,
        "accent5" => 8,
        "accent6" => 9,
        "hyperlink" => 10,
        "followedHyperlink" => 11,
        _ => return None,
    })
}

fn highlight(name: &str) -> Option<Rgba> {
    let rgb = match name {
        "yellow" => 0xFFFF00,
        "green" => 0x00FF00,
        "cyan" => 0x00FFFF,
        "magenta" => 0xFF00FF,
        "blue" => 0x0000FF,
        "red" => 0xFF0000,
        "darkBlue" => 0x000080,
        "darkCyan" => 0x008080,
        "darkGreen" => 0x008000,
        "darkMagenta" => 0x800080,
        "darkRed" => 0x800000,
        "darkYellow" => 0x808000,
        "darkGray" => 0x808080,
        "lightGray" => 0xC0C0C0,
        "black" => 0x000000,
        "white" => 0xFFFFFF,
        _ => return None,
    };
    Some(Rgba((rgb << 8) | 0xFF))
}

/// Shading fill (`w:shd/@w:fill`, theme fill included); `None` for none, `auto` or `clear`
/// without a fill.
pub(crate) fn shading(e: &El, theme: &Theme) -> Option<Rgba> {
    color_of(e, "fill", theme)
}

/// Superscript or subscript.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum VertAlign {
    #[default]
    Baseline,
    Super,
    Sub,
}

/// Character formatting after inheritance.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RunFmt {
    /// Font family (theme fonts already resolved).
    pub font: String,
    /// Size in points.
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// `None` is automatic (black on white).
    pub color: Option<Rgba>,
    pub highlight: Option<Rgba>,
    pub caps: bool,
    pub small_caps: bool,
    pub hidden: bool,
    pub vert: VertAlign,
    /// Character spacing in points.
    pub spacing: f32,
    pub kern: bool,
    pub lang: Option<String>,
    /// `w:lang w:eastAsia`: picks the Han fallback faces (Japanese, Chinese or Korean).
    pub east_asian_lang: Option<String>,
    /// Hyperlink around the run: `#bookmark` or an address (see `links`).
    pub link: Option<std::sync::Arc<str>>,
}

impl Default for RunFmt {
    /// The values ECMA-376 specifies when nothing is set: Times New Roman 10 pt.
    fn default() -> RunFmt {
        RunFmt {
            font: "Times New Roman".into(),
            size: 10.0,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            color: None,
            highlight: None,
            caps: false,
            small_caps: false,
            hidden: false,
            vert: VertAlign::Baseline,
            spacing: 0.0,
            kern: false,
            lang: None,
            east_asian_lang: None,
            link: None,
        }
    }
}

impl RunFmt {
    /// Applies a `w:rPr` on top of these values.
    pub(crate) fn apply(&mut self, rpr: &El, theme: &DocTheme) {
        for e in rpr.els() {
            match e.local() {
                "rFonts" => {
                    let theme_font = |a: &str| {
                        attr(e, a).map(|t| {
                            if t.starts_with("major") {
                                theme.major_font.clone()
                            } else {
                                theme.minor_font.clone()
                            }
                        })
                    };
                    if let Some(f) = theme_font("asciiTheme").or_else(|| theme_font("hAnsiTheme")) {
                        self.font = f;
                    } else if let Some(f) = attr(e, "ascii")
                        .or_else(|| attr(e, "hAnsi"))
                        .filter(|f| !f.is_empty())
                    {
                        self.font = theme.font(f);
                    }
                }
                "sz" => {
                    if let Some(v) = attr(e, "val").and_then(num).filter(|v| *v > 0.0) {
                        self.size = (v / 2.0).min(1638.0);
                    }
                }
                "b" => self.bold = on_off(e),
                "i" => self.italic = on_off(e),
                "u" => self.underline = !matches!(attr(e, "val"), Some("none" | "0" | "false")),
                "strike" | "dstrike" => self.strike = on_off(e),
                "caps" => self.caps = on_off(e),
                "smallCaps" => self.small_caps = on_off(e),
                "vanish" => self.hidden = on_off(e),
                "color" => self.color = color_of(e, "val", theme),
                "highlight" => self.highlight = attr(e, "val").and_then(highlight),
                "shd" => {
                    if let Some(c) = shading(e, theme) {
                        self.highlight = Some(c);
                    }
                }
                "vertAlign" => {
                    self.vert = match attr(e, "val") {
                        Some("superscript") => VertAlign::Super,
                        Some("subscript") => VertAlign::Sub,
                        _ => VertAlign::Baseline,
                    }
                }
                "spacing" => self.spacing = twips(e, "val").unwrap_or(0.0).clamp(-100.0, 100.0),
                "kern" => self.kern = attr(e, "val").and_then(num).is_some_and(|v| v > 0.0),
                "lang" => {
                    self.lang = attr(e, "val").map(String::from);
                    if let Some(ea) = attr(e, "eastAsia").filter(|v| !v.is_empty()) {
                        self.east_asian_lang = Some(ea.to_string());
                    }
                }
                _ => {}
            }
        }
    }
}

/// A border line (`w:top`, `w:insideH`, ...).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Border {
    /// Line width in points.
    pub width: f32,
    pub color: Rgba,
    pub style: BorderStyle,
    /// Distance from the text in points (paragraph borders).
    pub space: f32,
}

/// How a border line is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BorderStyle {
    Single,
    Double,
    Dotted,
    Dashed,
}

/// Reads a border element; `None` for `none`/`nil` (which also clears an inherited border).
pub(crate) fn border(e: &El, theme: &Theme) -> Option<Border> {
    let style = match attr(e, "val").unwrap_or("single") {
        "none" | "nil" => return None,
        "double" | "triple" | "thinThickSmallGap" | "thickThinSmallGap" | "thinThickMediumGap"
        | "thickThinMediumGap" => BorderStyle::Double,
        "dotted" => BorderStyle::Dotted,
        "dashed" | "dashSmallGap" | "dotDash" | "dotDotDash" => BorderStyle::Dashed,
        _ => BorderStyle::Single,
    };
    let width = (attr(e, "sz").and_then(num).unwrap_or(4.0) / 8.0).clamp(0.25, 12.0);
    let color = color_of(e, "color", theme).unwrap_or(Rgba::BLACK);
    let space = attr(e, "space")
        .and_then(num)
        .unwrap_or(0.0)
        .clamp(0.0, 31.0);
    Some(Border {
        width,
        color,
        style,
        space,
    })
}

/// The four sides plus the inside lines of a box.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Borders {
    pub top: Option<Border>,
    pub left: Option<Border>,
    pub bottom: Option<Border>,
    pub right: Option<Border>,
    /// Between rows (tables) or between paragraphs with the same borders.
    pub inside_h: Option<Border>,
    pub inside_v: Option<Border>,
}

impl Borders {
    /// Applies a `w:pBdr` / `w:tblBorders` / `w:tcBorders`: each side present replaces the
    /// inherited one.
    pub(crate) fn apply(&mut self, e: &El, theme: &Theme) {
        for s in e.els() {
            let b = border(s, theme);
            match s.local() {
                "top" => self.top = b,
                "left" | "start" => self.left = b,
                "bottom" => self.bottom = b,
                "right" | "end" => self.right = b,
                "insideH" | "between" => self.inside_h = b,
                "insideV" => self.inside_v = b,
                _ => {}
            }
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.top.is_none() && self.left.is_none() && self.bottom.is_none() && self.right.is_none()
    }
}

/// Line spacing rule (`w:spacing/@w:lineRule`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum LineRule {
    /// Multiple of single spacing (240 = single).
    Auto(f32),
    Exact(f32),
    AtLeast(f32),
}

/// A tab stop definition; `clear` removes an inherited stop at the same position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TabDef {
    pub pos: f32,
    pub kind: TabKind,
    pub leader: TabLeader,
}

/// Paragraph formatting after inheritance.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ParaFmt {
    pub align: Align,
    pub ind_left: f32,
    pub ind_right: f32,
    /// Positive: first-line indent; negative: hanging indent.
    pub first_line: f32,
    pub line: LineRule,
    pub before: f32,
    pub after: f32,
    pub keep_next: bool,
    pub keep_lines: bool,
    pub page_break_before: bool,
    pub widow_control: bool,
    pub contextual: bool,
    pub outline: Option<u32>,
    /// `(numId, ilvl)`; numId `"0"` removes inherited numbering.
    pub num: Option<(String, u32)>,
    pub tabs: Vec<TabDef>,
    pub shading: Option<Rgba>,
    pub borders: Borders,
    /// Justified lines may shrink their spaces (documents in Word 2013+ compatibility mode).
    pub justify_shrink: bool,
    /// A frame (`w:framePr`): the paragraph is laid out as a floating box.
    pub frame: Option<Box<super::frames::Anchor>>,
    /// `before` / `after` come from HTML auto spacing (`w:beforeAutospacing`), which Word
    /// drops at the start of the document and at the edges of a table cell.
    pub before_auto: bool,
    pub after_auto: bool,
}

impl Default for ParaFmt {
    /// ECMA-376 defaults, except widow control, which Word turns on unless a document turns
    /// it off.
    fn default() -> ParaFmt {
        ParaFmt {
            align: Align::Left,
            ind_left: 0.0,
            ind_right: 0.0,
            first_line: 0.0,
            line: LineRule::Auto(1.0),
            before: 0.0,
            after: 0.0,
            keep_next: false,
            keep_lines: false,
            page_break_before: false,
            widow_control: true,
            contextual: false,
            outline: None,
            num: None,
            tabs: Vec::new(),
            shading: None,
            borders: Borders::default(),
            justify_shrink: false,
            frame: None,
            before_auto: false,
            after_auto: false,
        }
    }
}

impl ParaFmt {
    /// Applies a `w:pPr` on top of these values (its `w:rPr`, the paragraph mark's run
    /// properties, is not applied here).
    pub(crate) fn apply(&mut self, ppr: &El, theme: &Theme) {
        for e in ppr.els() {
            match e.local() {
                "jc" => {
                    self.align = match attr(e, "val").unwrap_or("left") {
                        "center" => Align::Center,
                        "right" | "end" => Align::Right,
                        "both" | "lowKashida" | "mediumKashida" | "highKashida"
                        | "thaiDistribute" => Align::Justify,
                        "distribute" => Align::Distributed,
                        _ => Align::Left,
                    }
                }
                "ind" => self.apply_ind(e),
                "spacing" => {
                    if let Some(v) = twips(e, "before") {
                        self.before = v.max(0.0);
                        self.before_auto = false;
                    }
                    if let Some(v) = twips(e, "after") {
                        self.after = v.max(0.0);
                        self.after_auto = false;
                    }
                    if attr(e, "beforeAutospacing").is_some_and(|v| v != "0" && v != "false") {
                        self.before = 14.0;
                        self.before_auto = true;
                    }
                    if attr(e, "afterAutospacing").is_some_and(|v| v != "0" && v != "false") {
                        self.after = 14.0;
                        self.after_auto = true;
                    }
                    if let Some(v) = attr(e, "line").and_then(num) {
                        self.line = match attr(e, "lineRule").unwrap_or("auto") {
                            "exact" => LineRule::Exact((v.abs() / 20.0).max(1.0)),
                            "atLeast" => LineRule::AtLeast(v.max(0.0) / 20.0),
                            _ => LineRule::Auto((v / 240.0).clamp(0.06, 20.0)),
                        };
                    }
                }
                "keepNext" => self.keep_next = on_off(e),
                "keepLines" => self.keep_lines = on_off(e),
                "pageBreakBefore" => self.page_break_before = on_off(e),
                "widowControl" => self.widow_control = on_off(e),
                "contextualSpacing" => self.contextual = on_off(e),
                "outlineLvl" => {
                    self.outline = attr(e, "val")
                        .and_then(|v| v.parse().ok())
                        .filter(|v: &u32| *v < 9)
                }
                "numPr" => {
                    let id = child_val(e, "numId").map(String::from);
                    let lvl = child_val(e, "ilvl")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0u32)
                        .min(8);
                    match id {
                        Some(id) => self.num = Some((id, lvl)),
                        None => {
                            if let Some((_, l)) = &mut self.num {
                                *l = lvl;
                            }
                        }
                    }
                }
                "tabs" => self.apply_tabs(e),
                "shd" => self.shading = shading(e, theme),
                "pBdr" => self.borders.apply(e, theme),
                "framePr" => self.frame = super::frames::frame_pr(e).map(Box::new),
                _ => {}
            }
        }
    }

    fn apply_ind(&mut self, e: &El) {
        if let Some(v) = twips(e, "left").or_else(|| twips(e, "start")) {
            self.ind_left = v;
        }
        if let Some(v) = twips(e, "right").or_else(|| twips(e, "end")) {
            self.ind_right = v;
        }
        if let Some(v) = twips(e, "hanging") {
            self.first_line = -v;
        } else if let Some(v) = twips(e, "firstLine") {
            self.first_line = v;
        }
    }

    fn apply_tabs(&mut self, e: &El) {
        for t in e.els().filter(|t| t.local() == "tab") {
            let Some(pos) = twips(t, "pos") else { continue };
            let val = attr(t, "val").unwrap_or("left");
            self.tabs.retain(|d| (d.pos - pos).abs() > 0.05);
            let kind = match val {
                "clear" | "bar" => continue,
                "center" => TabKind::Center,
                "right" | "end" => TabKind::Right,
                "decimal" => TabKind::Decimal,
                _ => TabKind::Left,
            };
            let leader = match attr(t, "leader").unwrap_or("none") {
                "dot" | "middleDot" => TabLeader::Dot,
                "hyphen" => TabLeader::Hyphen,
                "underscore" | "heavy" => TabLeader::Underscore,
                _ => TabLeader::None,
            };
            if pos >= 0.0 {
                self.tabs.push(TabDef { pos, kind, leader });
            }
        }
        self.tabs.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    }
}

/// A table width: points, a fraction of the available width, or automatic.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Width {
    #[default]
    Auto,
    Pt(f32),
    /// 0..=1 of the available width.
    Pct(f32),
}

pub(crate) fn width_of(e: &El) -> Width {
    let w = attr(e, "w").and_then(num).unwrap_or(0.0);
    match attr(e, "type").unwrap_or("dxa") {
        "pct" => {
            // Either fiftieths of a percent ("5000") or a percentage string ("100%").
            let raw = attr(e, "w").unwrap_or("");
            let pct = match raw.strip_suffix('%') {
                Some(p) => num(p).unwrap_or(0.0) / 100.0,
                None => w / 5000.0,
            };
            if pct > 0.0 {
                Width::Pct(pct.min(10.0))
            } else {
                Width::Auto
            }
        }
        "dxa" if w > 0.0 => Width::Pt(w / 20.0),
        _ => Width::Auto,
    }
}

/// Cell margins in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Margins {
    pub top: f32,
    pub left: f32,
    pub bottom: f32,
    pub right: f32,
}

impl Default for Margins {
    /// Word's default cell margins: 0.08 in (5.4 pt) left and right.
    fn default() -> Margins {
        Margins {
            top: 0.0,
            left: 5.4,
            bottom: 0.0,
            right: 5.4,
        }
    }
}

impl Margins {
    pub(crate) fn apply(&mut self, e: &El) {
        for s in e.els() {
            let Some(v) = twips(s, "w").map(|v| v.clamp(0.0, 200.0)) else {
                continue;
            };
            match s.local() {
                "top" => self.top = v,
                "left" | "start" => self.left = v,
                "bottom" => self.bottom = v,
                "right" | "end" => self.right = v,
                _ => {}
            }
        }
    }
}

/// Table-level formatting (`w:tblPr`).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct TblFmt {
    pub width: Width,
    pub align: Align,
    pub indent: f32,
    pub fixed: bool,
    pub borders: Borders,
    pub margins: Margins,
    pub shading: Option<Rgba>,
    /// A positioned table (`w:tblpPr`): laid out as a floating box.
    pub float: Option<Box<super::frames::Anchor>>,
}

impl TblFmt {
    pub(crate) fn apply(&mut self, tpr: &El, theme: &Theme) {
        for e in tpr.els() {
            match e.local() {
                "tblW" => self.width = width_of(e),
                "jc" => {
                    self.align = match attr(e, "val") {
                        Some("center") => Align::Center,
                        Some("right" | "end") => Align::Right,
                        _ => Align::Left,
                    }
                }
                "tblInd" => self.indent = twips(e, "w").unwrap_or(0.0).clamp(-500.0, 500.0),
                "tblLayout" => self.fixed = attr(e, "type") == Some("fixed"),
                "tblpPr" => self.float = super::frames::tblp_pr(e).map(Box::new),
                "tblBorders" => self.borders.apply(e, theme),
                "tblCellMar" => self.margins.apply(e),
                "shd" => self.shading = shading(e, theme),
                _ => {}
            }
        }
    }
}

/// Vertical alignment of a cell's content.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum VAlign {
    #[default]
    Top,
    Center,
    Bottom,
}

/// Vertical merge state of a cell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum VMerge {
    #[default]
    None,
    Restart,
    Continue,
}

/// Cell-level formatting (`w:tcPr`).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct CellFmt {
    pub width: Width,
    pub span: u32,
    pub vmerge: VMerge,
    pub borders: Borders,
    pub shading: Option<Rgba>,
    pub valign: VAlign,
    pub margins: Option<Margins>,
}

impl CellFmt {
    pub(crate) fn apply(&mut self, tcpr: &El, theme: &Theme) {
        for e in tcpr.els() {
            match e.local() {
                "tcW" => self.width = width_of(e),
                "gridSpan" => {
                    self.span = attr(e, "val")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(1u32)
                        .clamp(1, 64)
                }
                "vMerge" => {
                    self.vmerge = if attr(e, "val") == Some("restart") {
                        VMerge::Restart
                    } else {
                        VMerge::Continue
                    }
                }
                "tcBorders" => self.borders.apply(e, theme),
                "shd" => self.shading = shading(e, theme),
                "vAlign" => {
                    self.valign = match attr(e, "val") {
                        Some("center") => VAlign::Center,
                        Some("bottom") => VAlign::Bottom,
                        _ => VAlign::Top,
                    }
                }
                "tcMar" => {
                    let mut m = self.margins.unwrap_or_default();
                    m.apply(e);
                    self.margins = Some(m);
                }
                _ => {}
            }
        }
    }
}

/// Row height rule.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum RowHeight {
    #[default]
    Auto,
    AtLeast(f32),
    Exact(f32),
}

/// Row-level formatting (`w:trPr`).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct RowFmt {
    pub height: RowHeight,
    pub header: bool,
    pub cant_split: bool,
    pub grid_before: u32,
}

impl RowFmt {
    pub(crate) fn apply(&mut self, trpr: &El) {
        for e in trpr.els() {
            match e.local() {
                "trHeight" => {
                    let v = attr(e, "val").and_then(num).unwrap_or(0.0).max(0.0) / 20.0;
                    self.height = match attr(e, "hRule") {
                        Some("exact") if v > 0.0 => RowHeight::Exact(v.min(2000.0)),
                        Some("auto") => RowHeight::Auto,
                        _ if v > 0.0 => RowHeight::AtLeast(v.min(2000.0)),
                        _ => RowHeight::Auto,
                    }
                }
                "tblHeader" => self.header = on_off(e),
                "cantSplit" => self.cant_split = on_off(e),
                "gridBefore" => {
                    self.grid_before = attr(e, "val")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0u32)
                        .min(64)
                }
                _ => {}
            }
        }
    }
}
