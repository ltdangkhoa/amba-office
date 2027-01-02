//! Resolved cell styles of a workbook, for painting cells.
//!
//! [`StyleTable::parse`] reads `xl/styles.xml` (and the theme, for theme colours) and
//! resolves every `cellXfs` entry into a self-contained [`CellStyle`]: font, fill, borders,
//! alignment and number format, with every colour already turned into RGBA. A cell's `s`
//! attribute indexes [`StyleTable::styles`] directly.
//!
//! ```no_run
//! use amba_office::numfmt::{Locale, Value};
//! use amba_office::xlsx::style_table::StyleTable;
//!
//! let bytes = std::fs::read("book.xlsx").unwrap();
//! let table = StyleTable::from_xlsx(&bytes, Locale::ViVn).unwrap();
//! // A cell `<c r="B2" s="3"><v>1234.5</v></c>`:
//! let style = table.style(3);
//! let shown = table.format_cell(3, Value::Number(1234.5));
//! println!("{} in {} {}pt", shown.text, style.font.name, style.font.size);
//! ```
//!
//! Differential formats (`dxfs`, used by conditional formatting) are in
//! [`StyleTable::dxfs`]; [`CellStyle::with_diff`] layers one over a cell style.
//!
//! Resolution rules:
//! - A `cellXfs` entry always renders its own font, fill, border, number format and
//!   alignment. `applyFont="0"` and the other apply flags only say whether a later change to
//!   the cell style (`cellStyleXfs[xfId]`) propagates, as Excel, LibreOffice and x2t read them.
//! - Theme colour index 0/1/2/3 is lt1/dk1/lt2/dk2 (SpreadsheetML swaps light and dark).
//! - Built-in number formats (ids without a `<numFmt>`) resolve through
//!   [`crate::numfmt::builtin_code`] for the table's locale.
//! - Protection, cell style names and `extLst` are ignored.

mod parse;
mod theme;

use serde::{Deserialize, Serialize};

use crate::color::Rgba;
use crate::numfmt::{FormatOptions, Formatted, Locale, NumFormat, Value};

pub use theme::Theme;

/// Font underline (`<u val>`; a bare `<u/>` is single). JSON values are camelCase.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Underline {
    /// No underline (the default).
    #[default]
    None,
    /// One line under the text.
    Single,
    /// Two lines under the text.
    Double,
    /// One line spanning the whole cell width.
    SingleAccounting,
    /// Two lines spanning the whole cell width.
    DoubleAccounting,
}

/// Font baseline position (`<vertAlign val>`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VertAlign {
    /// Normal text (the default).
    #[default]
    Baseline,
    /// Raised, smaller text.
    Superscript,
    /// Lowered, smaller text.
    Subscript,
}

/// A resolved font. The default is Excel's: Calibri 11 pt, automatic colour.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Font {
    /// Family name; a `scheme` font without a name gets the theme's major/minor font.
    pub name: String,
    /// Points.
    pub size: f64,
    /// Bold weight.
    pub bold: bool,
    /// Italic style.
    pub italic: bool,
    /// Underline kind.
    pub underline: Underline,
    /// Strikethrough.
    pub strike: bool,
    /// `None` = automatic (black).
    pub color: Option<Rgba>,
    /// Superscript / subscript.
    pub vert_align: VertAlign,
}

impl Default for Font {
    fn default() -> Self {
        Font {
            name: "Calibri".into(),
            size: 11.0,
            bold: false,
            italic: false,
            underline: Underline::None,
            strike: false,
            color: None,
            vert_align: VertAlign::Baseline,
        }
    }
}

/// `patternType` of a fill, plus `gradient` for `<gradientFill>`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Pattern {
    /// No fill (the default).
    #[default]
    None,
    /// The foreground colour everywhere.
    Solid,
    /// 50 % dots.
    MediumGray,
    /// 75 % dots.
    DarkGray,
    /// 25 % dots.
    LightGray,
    /// Thick horizontal stripes.
    DarkHorizontal,
    /// Thick vertical stripes.
    DarkVertical,
    /// Thick diagonal stripes, top-left to bottom-right.
    DarkDown,
    /// Thick diagonal stripes, bottom-left to top-right.
    DarkUp,
    /// Thick horizontal and vertical crosshatch.
    DarkGrid,
    /// Thick diagonal crosshatch.
    DarkTrellis,
    /// Thin horizontal stripes.
    LightHorizontal,
    /// Thin vertical stripes.
    LightVertical,
    /// Thin diagonal stripes, top-left to bottom-right.
    LightDown,
    /// Thin diagonal stripes, bottom-left to top-right.
    LightUp,
    /// Thin horizontal and vertical crosshatch.
    LightGrid,
    /// Thin diagonal crosshatch.
    LightTrellis,
    /// 12.5 % dots.
    Gray125,
    /// 6.25 % dots.
    Gray0625,
    /// A `<gradientFill>`; only its first and last stops are kept.
    Gradient,
}

impl Pattern {
    /// Share of the area the foreground colour covers, to approximate a pattern by one
    /// colour.
    pub fn coverage(self) -> f64 {
        use Pattern::*;
        match self {
            None => 0.0,
            Solid | Gradient => 1.0,
            DarkGray => 0.75,
            MediumGray | DarkHorizontal | DarkVertical | DarkDown | DarkUp | DarkGrid
            | DarkTrellis => 0.5,
            LightGray | LightHorizontal | LightVertical | LightDown | LightUp | LightGrid
            | LightTrellis => 0.25,
            Gray125 => 0.125,
            Gray0625 => 0.0625,
        }
    }
}

/// A resolved cell fill. The default is no fill.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fill {
    /// The pattern type.
    pub pattern: Pattern,
    /// Pattern colour (for `solid`, the fill colour; for a gradient, the first stop).
    pub fg: Option<Rgba>,
    /// Background behind the pattern (for a gradient, the last stop).
    pub bg: Option<Rgba>,
    /// One colour to paint the cell with, or `None` for no fill: the solid colour, the
    /// first gradient stop, or the pattern blended over its background.
    pub color: Option<Rgba>,
}

/// Line style of a border edge, named after the `style` attribute (`thin`, `mediumDashed`,
/// …). [`BorderStyle::width`] gives the drawn width; the name gives the dash pattern.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BorderStyle {
    /// No line (the default).
    #[default]
    None,
    /// Solid, 1 px.
    Thin,
    /// Solid, 2 px.
    Medium,
    /// Dashes, 1 px.
    Dashed,
    /// Dots, 1 px.
    Dotted,
    /// Solid, 3 px.
    Thick,
    /// Two thin lines with a gap, 3 px in all.
    Double,
    /// Finely dotted, 1 px.
    Hair,
    /// Dashes, 2 px.
    MediumDashed,
    /// Dash-dot, 1 px.
    DashDot,
    /// Dash-dot, 2 px.
    MediumDashDot,
    /// Dash-dot-dot, 1 px.
    DashDotDot,
    /// Dash-dot-dot, 2 px.
    MediumDashDotDot,
    /// Slanted dash-dot, 2 px.
    SlantDashDot,
}

impl BorderStyle {
    /// Line width in device-independent pixels at 100% zoom, as Excel draws it.
    pub fn width(self) -> f32 {
        use BorderStyle::*;
        match self {
            None => 0.0,
            Hair | Thin | Dashed | Dotted | DashDot | DashDotDot => 1.0,
            Medium | MediumDashed | MediumDashDot | MediumDashDotDot | SlantDashDot => 2.0,
            Thick | Double => 3.0,
        }
    }
}

/// One edge of a [`Border`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Edge {
    /// Line style; [`BorderStyle::None`] means no edge.
    pub style: BorderStyle,
    /// `None` = automatic (black).
    pub color: Option<Rgba>,
}

/// The borders of a cell. The default has no edges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Border {
    /// Left edge (`<left>`, or `<start>`).
    pub left: Edge,
    /// Right edge (`<right>`, or `<end>`).
    pub right: Edge,
    /// Top edge.
    pub top: Edge,
    /// Bottom edge.
    pub bottom: Edge,
    /// The diagonal line; drawn only in the directions `diagonal_up` / `diagonal_down` set.
    pub diagonal: Edge,
    /// `diagonalUp`: draw the diagonal from bottom-left to top-right.
    pub diagonal_up: bool,
    /// `diagonalDown`: draw the diagonal from top-left to bottom-right.
    pub diagonal_down: bool,
}

/// Horizontal alignment (`<alignment horizontal>`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HAlign {
    /// Text left, numbers right, booleans and errors centred (see
    /// [`crate::numfmt::Formatted::align`]).
    #[default]
    General,
    /// Left, honouring [`Alignment::indent`].
    Left,
    /// Centred in the cell.
    Center,
    /// Right, honouring [`Alignment::indent`].
    Right,
    /// The text repeated to fill the cell width.
    Fill,
    /// Wrapped, with lines stretched to both edges.
    Justify,
    /// Centred across this cell and the empty cells to its right with the same alignment.
    CenterContinuous,
    /// Wrapped, with words spread evenly across the width.
    Distributed,
}

/// Vertical alignment (`<alignment vertical>`); Excel's default is bottom.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VAlign {
    /// Top of the cell.
    Top,
    /// Vertically centred.
    Center,
    /// Bottom of the cell (the default).
    #[default]
    Bottom,
    /// Lines spread to fill the height.
    Justify,
    /// Lines spread evenly over the height.
    Distributed,
}

/// Text layout inside a cell (`<alignment>`). The default is general / bottom, no wrap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Alignment {
    /// Horizontal alignment.
    pub horizontal: HAlign,
    /// Vertical alignment.
    pub vertical: VAlign,
    /// `wrapText`: wrap lines at the cell width.
    pub wrap: bool,
    /// Indent level; Excel indents by three spaces' width of the default font per level.
    pub indent: u32,
    /// Degrees: 0–90 counter-clockwise, 91–180 clockwise (`90 + n` = `-n`), 255 = vertical
    /// stacked text.
    pub rotation: u32,
    /// `shrinkToFit`: scale the font down so the text fits the cell width.
    pub shrink_to_fit: bool,
}

/// A number format: its id and the resolved code. The default is id 0, `General`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NumFmt {
    /// `numFmtId`; ids below 164 are Excel's built-in formats.
    pub id: u32,
    /// The format code: the workbook's `<numFmt formatCode>`, else the built-in code for
    /// the table's locale, else `General`.
    pub code: String,
}

impl Default for NumFmt {
    fn default() -> Self {
        NumFmt {
            id: 0,
            code: "General".into(),
        }
    }
}

/// A fully resolved `cellXfs` entry: everything needed to paint a cell.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CellStyle {
    /// Text font.
    pub font: Font,
    /// Background fill.
    pub fill: Fill,
    /// Cell borders.
    pub border: Border,
    /// Text alignment.
    pub alignment: Alignment,
    /// Number format.
    pub num_fmt: NumFmt,
    /// The value was typed with a leading `'` (text that looks like a number).
    pub quote_prefix: bool,
}

/// Font changes of a differential format: only the set fields apply.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffFont {
    /// Sets bold on or off; `None` keeps the cell's.
    pub bold: Option<bool>,
    /// Sets italic on or off; `None` keeps the cell's.
    pub italic: Option<bool>,
    /// Replaces the underline; `None` keeps the cell's.
    pub underline: Option<Underline>,
    /// Sets strikethrough on or off; `None` keeps the cell's.
    pub strike: Option<bool>,
    /// Replaces the font colour; `None` keeps the cell's.
    pub color: Option<Rgba>,
}

/// A differential format (`<dxf>`): the parts a conditional format changes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffStyle {
    /// Font changes.
    pub font: DiffFont,
    /// Replaces the whole fill; `None` keeps the cell's.
    pub fill: Option<Fill>,
    /// Only edges with a style replace the cell's edges (left, right, top, bottom).
    pub border: Option<Border>,
    /// Replaces the number format; `None` keeps the cell's.
    pub num_fmt: Option<NumFmt>,
}

impl CellStyle {
    /// Whether an empty cell of this style draws anything: a fill or a border line.
    pub fn draws(&self) -> bool {
        let b = &self.border;
        let none = BorderStyle::None;
        self.fill.color.is_some()
            || [b.left.style, b.right.style, b.top.style, b.bottom.style]
                .iter()
                .any(|e| *e != none)
            || (b.diagonal.style != none && (b.diagonal_up || b.diagonal_down))
    }

    /// This style with a differential format layered on top.
    pub fn with_diff(&self, d: &DiffStyle) -> CellStyle {
        let mut s = self.clone();
        let f = &d.font;
        if let Some(v) = f.bold {
            s.font.bold = v;
        }
        if let Some(v) = f.italic {
            s.font.italic = v;
        }
        if let Some(v) = f.underline {
            s.font.underline = v;
        }
        if let Some(v) = f.strike {
            s.font.strike = v;
        }
        if f.color.is_some() {
            s.font.color = f.color;
        }
        if let Some(fill) = &d.fill {
            s.fill = fill.clone();
        }
        if let Some(b) = &d.border {
            for (dst, src) in [
                (&mut s.border.left, b.left),
                (&mut s.border.right, b.right),
                (&mut s.border.top, b.top),
                (&mut s.border.bottom, b.bottom),
            ] {
                if src.style != BorderStyle::None {
                    *dst = src;
                }
            }
        }
        if let Some(n) = &d.num_fmt {
            s.num_fmt = n.clone();
        }
        s
    }
}

/// A named cell style of the workbook (`<cellStyle>`), resolved from its `cellStyleXfs` entry.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamedStyle {
    /// The style's name as the file stores it (`Normal`, `Good`, `Heading 1`, a custom name).
    pub name: String,
    /// Its `cellStyleXfs` index (a cell format's `xfId`).
    pub xf_id: u32,
    /// Excel's built-in style id (`builtinId`), `None` for a custom style.
    pub builtin_id: Option<u32>,
    /// The style's format.
    pub style: CellStyle,
}

/// Every cell format of a workbook, indexed by the cell's style index (`cellXfs`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleTable {
    /// Resolved `cellXfs`, indexed by a cell's `s` attribute; never empty once built by
    /// [`StyleTable::parse`] (a workbook without `cellXfs` gets one default style).
    pub styles: Vec<CellStyle>,
    /// Differential formats (`<dxfs>`), indexed by a conditional format rule's `dxfId`.
    pub dxfs: Vec<DiffStyle>,
    /// The workbook uses the 1904 date system (set by [`StyleTable::from_xlsx`]).
    pub date1904: bool,
    /// Locale used for built-in formats and separators.
    pub locale: Locale,
    /// The cell style (`cellStyleXfs` index, `xfId`) of each `cellXfs` entry, parallel to
    /// `styles` (missing entries are 0, `Normal`).
    #[serde(default)]
    pub style_ids: Vec<u32>,
    /// The workbook's named cell styles (`cellStyles`), in file order.
    #[serde(default)]
    pub named: Vec<NamedStyle>,
    /// The theme, for the colours of built-in table styles (X2P-F3).
    #[serde(default)]
    pub theme: Theme,
    /// Custom table and pivot styles (`tableStyles`).
    #[serde(default)]
    pub table_styles: Vec<crate::xlsx::table_style::CustomStyle>,
    /// `tableStyles defaultTableStyle`: the style of a table without a `tableStyleInfo` name.
    #[serde(default)]
    pub default_table_style: Option<String>,
    /// Parsed number formats, parallel to `styles` (rebuilt on demand after deserialising).
    #[serde(skip)]
    formats: Vec<NumFormat>,
}

impl StyleTable {
    /// Parses `xl/styles.xml`, resolving theme colours with `theme_xml`
    /// (`xl/theme/theme1.xml`; `None` uses the default Office theme).
    pub fn parse(
        styles_xml: &[u8],
        theme_xml: Option<&[u8]>,
        locale: Locale,
    ) -> Result<StyleTable, String> {
        let theme = match theme_xml {
            Some(t) => Theme::parse(t)?,
            None => Theme::office(),
        };
        let parsed = parse::parse_styles(styles_xml, &theme, locale)?;
        let mut t = StyleTable {
            styles: parsed.styles,
            dxfs: parsed.dxfs,
            date1904: false,
            locale,
            style_ids: parsed.style_ids,
            named: parsed.named,
            theme,
            table_styles: parsed.table_styles,
            default_table_style: parsed.default_table_style,
            formats: vec![],
        };
        t.compile();
        Ok(t)
    }

    /// Reads the styles, theme and date system of an `.xlsx` package.
    pub fn from_xlsx(bytes: &[u8], locale: Locale) -> Result<StyleTable, String> {
        use crate::zip_limits::{self, Limits};
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
            .map_err(|e| format!("not a zip package: {e}"))?;
        let limits = Limits::default();
        zip_limits::check_archive(&mut zip, &limits)?;
        let mut inflated = 0;
        let mut read = |name: &str| -> Option<Vec<u8>> {
            let mut f = zip.by_name(name).ok()?;
            zip_limits::read_entry_limited(&mut f, &limits, &mut inflated).ok()
        };
        let theme_part = read("xl/_rels/workbook.xml.rels")
            .and_then(|r| theme::theme_target(&r))
            .unwrap_or_else(|| "xl/theme/theme1.xml".into());
        let theme = read(&theme_part);
        let date1904 = read("xl/workbook.xml").is_some_and(|w| date1904(&w));
        let mut t = match read("xl/styles.xml") {
            Some(s) => StyleTable::parse(&s, theme.as_deref(), locale)?,
            None => StyleTable::default_for(locale),
        };
        t.date1904 = date1904;
        Ok(t)
    }

    /// A table with only Excel's default style (for packages without `styles.xml`).
    pub fn default_for(locale: Locale) -> StyleTable {
        let mut t = StyleTable {
            styles: vec![CellStyle::default()],
            locale,
            ..Default::default()
        };
        t.compile();
        t
    }

    fn compile(&mut self) {
        self.formats = self
            .styles
            .iter()
            .map(|s| NumFormat::parse(&s.num_fmt.code))
            .collect();
    }

    /// The style of a cell's style index; unknown indexes fall back to index 0 like Excel.
    pub fn style(&self, xf: u32) -> &CellStyle {
        static DEFAULT: std::sync::OnceLock<CellStyle> = std::sync::OnceLock::new();
        self.styles
            .get(xf as usize)
            .or_else(|| self.styles.first())
            .unwrap_or_else(|| DEFAULT.get_or_init(CellStyle::default))
    }

    /// Format options of this workbook (date system and locale).
    pub fn format_options(&self) -> FormatOptions {
        FormatOptions {
            date1904: self.date1904,
            locale: self.locale,
        }
    }

    /// The text of a value in a cell with style index `xf`.
    pub fn format_cell(&self, xf: u32, value: Value<'_>) -> Formatted {
        let opts = self.format_options();
        let i = if (xf as usize) < self.styles.len() {
            xf as usize
        } else {
            0
        };
        match self.formats.get(i) {
            Some(f) if self.formats.len() == self.styles.len() => f.format(value, &opts),
            _ => NumFormat::parse(&self.style(xf).num_fmt.code).format(value, &opts),
        }
    }

    /// The font of the `Normal` cell style (built-in id 0), else of style index 0: the font
    /// column widths and default rows are measured in.
    pub fn normal_font(&self) -> &Font {
        self.named
            .iter()
            .find(|n| n.builtin_id == Some(0))
            .map_or(&self.style(0).font, |n| &n.style.font)
    }

    /// [`Self::format_cell`] for a cell that holds the texts `fits` accepts: `General`
    /// numbers shortened to the width ([`NumFormat::format_fit`]).
    pub fn format_cell_fit(
        &self,
        xf: u32,
        value: Value<'_>,
        fits: &dyn Fn(&str) -> bool,
    ) -> Formatted {
        self.num_format(xf)
            .format_fit(value, &self.format_options(), fits)
    }

    /// The parsed number format of style index `xf` (unknown indexes use index 0).
    pub fn num_format(&self, xf: u32) -> std::borrow::Cow<'_, NumFormat> {
        let i = if (xf as usize) < self.styles.len() {
            xf as usize
        } else {
            0
        };
        match self.formats.get(i) {
            Some(f) if self.formats.len() == self.styles.len() => std::borrow::Cow::Borrowed(f),
            _ => std::borrow::Cow::Owned(NumFormat::parse(&self.style(xf).num_fmt.code)),
        }
    }

    /// The editor text of the number `n` in a cell with style index `xf`
    /// ([`NumFormat::edit_text`]); `None` when the editor shows the raw number.
    pub fn edit_text(&self, xf: u32, n: f64) -> Option<String> {
        self.num_format(xf).edit_text(n, &self.format_options())
    }

    /// The text a search finds the number `n` by in a cell with style index `xf`
    /// ([`NumFormat::find_text`]).
    pub fn find_text(&self, xf: u32, n: f64) -> String {
        self.num_format(xf).find_text(n, &self.format_options())
    }

    /// The text of a value in a cell with style index `xf` and the conditional formats
    /// `dxf_ids` applied (in priority order, as returned by
    /// [`crate::xlsx::cond_format::matching_dxfs`]), with the resulting style.
    pub fn format_cell_with(
        &self,
        xf: u32,
        value: Value<'_>,
        dxf_ids: &[u32],
    ) -> (Formatted, CellStyle) {
        self.format_cell_with_fit(xf, value, dxf_ids, &|_| true)
    }

    /// [`Self::format_cell_with`] for a cell that holds the texts `fits` accepts.
    pub fn format_cell_with_fit(
        &self,
        xf: u32,
        value: Value<'_>,
        dxf_ids: &[u32],
        fits: &dyn Fn(&str) -> bool,
    ) -> (Formatted, CellStyle) {
        let diffs = dxf_ids.iter().filter_map(|id| self.dxfs.get(*id as usize));
        self.format_cell_with_diffs(xf, value, &diffs.collect::<Vec<_>>(), fits)
    }

    /// A `<dxf>` that a rule has itself.
    pub(crate) fn own_diff(&self, dxf: &crate::verifier::xml::El) -> DiffStyle {
        parse::own_diff(dxf, &self.theme, self.locale)
    }

    /// [`Self::format_cell_with_fit`] with the differential formats themselves.
    pub(crate) fn format_cell_with_diffs(
        &self,
        xf: u32,
        value: Value<'_>,
        diffs: &[&DiffStyle],
        fits: &dyn Fn(&str) -> bool,
    ) -> (Formatted, CellStyle) {
        let mut style = self.style(xf).clone();
        // The highest-priority rule wins, so apply the others first.
        for d in diffs.iter().rev() {
            style = style.with_diff(d);
        }
        let text = if style.num_fmt.code == self.style(xf).num_fmt.code {
            self.format_cell_fit(xf, value, fits)
        } else {
            NumFormat::parse(&style.num_fmt.code).format_fit(value, &self.format_options(), fits)
        };
        (text, style)
    }
}

/// Whether `xl/workbook.xml` selects the 1904 date system.
pub fn date1904(workbook_xml: &[u8]) -> bool {
    let Ok(doc) = crate::verifier::xml::parse(workbook_xml) else {
        return false;
    };
    doc.root
        .child("workbookPr")
        .and_then(|p| p.get("date1904"))
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

#[cfg(test)]
mod tests;
