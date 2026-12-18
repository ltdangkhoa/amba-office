//! Input model: a paragraph is styled runs plus paragraph properties. All lengths are points.

use serde::{Deserialize, Serialize};

use crate::color::Rgba;

/// Font size scale of superscript and subscript runs (relative to the run's `size_pt`).
pub const SCRIPT_SCALE: f32 = 0.65;
/// How far a superscript run's baseline is raised, as a fraction of the run's `size_pt`.
pub const SUPERSCRIPT_RISE: f32 = 0.33;
/// How far a subscript run's baseline is lowered, as a fraction of the run's `size_pt`.
pub const SUBSCRIPT_DROP: f32 = 0.14;

/// One paragraph to lay out: styled runs and the paragraph's properties.
///
/// The text of all runs is concatenated (after NFC normalisation) into one paragraph string;
/// every byte offset the engine reports refers to that string ([`super::LaidParagraph::text`]).
/// A `'\n'`, `"\r\n"`, `'\r'` or U+2028 inside a run is a line break within the paragraph
/// (Word's `<w:br/>`); a `'\t'` advances to the next tab stop.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Paragraph {
    /// The styled pieces of text, in order.
    pub runs: Vec<Run>,
    /// Alignment, indents, spacing and tab stops.
    pub props: ParagraphProps,
}

impl Paragraph {
    /// A paragraph with one run of `text` in `style` and default properties.
    pub fn plain(text: impl Into<String>, style: RunStyle) -> Paragraph {
        Paragraph {
            runs: vec![Run::new(text, style)],
            props: ParagraphProps::default(),
        }
    }

    /// Replaces the paragraph properties (builder style).
    pub fn with_props(mut self, props: ParagraphProps) -> Paragraph {
        self.props = props;
        self
    }

    /// Appends a run (builder style).
    pub fn with_run(mut self, text: impl Into<String>, style: RunStyle) -> Paragraph {
        self.runs.push(Run::new(text, style));
        self
    }
}

/// A piece of text with one character style.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Run {
    /// The text, in any Unicode normalisation form (the engine normalises to NFC).
    pub text: String,
    /// The character style of the whole run.
    pub style: RunStyle,
}

impl Run {
    /// A run of `text` in `style`.
    pub fn new(text: impl Into<String>, style: RunStyle) -> Run {
        Run {
            text: text.into(),
            style,
        }
    }
}

/// Character style of a [`Run`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunStyle {
    /// Requested font family, e.g. `"Calibri"`. Resolved through the
    /// [`super::FontLibrary`] (exact name, then its alias table, then the fallback families).
    pub family: String,
    /// Font size in points (before the superscript/subscript scale).
    pub size_pt: f32,
    /// Bold: a bold face, the variable `wght` axis at 700, or synthetic emboldening.
    pub bold: bool,
    /// Italic: an italic face, or a synthetic 12° oblique.
    pub italic: bool,
    /// Single underline.
    pub underline: bool,
    /// Single strike-through.
    pub strike: bool,
    /// Text colour.
    pub color: Rgba,
    /// Extra space in points added after every grapheme (Word's character spacing; may be
    /// negative). Ligatures are disabled when it is not zero, as browsers do.
    pub letter_spacing: f32,
    /// Normal, superscript or subscript position.
    pub baseline: Baseline,
    /// Background highlight colour behind the run, if any.
    pub highlight: Option<Rgba>,
    /// BCP 47 language tag for shaping (`"vi"` selects Vietnamese `locl` forms where the font
    /// has them). `None` lets the shaper use its default.
    pub lang: Option<String>,
    /// BCP 47 tag of the run's East Asian language (Word's `w:lang w:eastAsia`): picks the
    /// Japanese, Chinese or Korean fallback faces for Han characters when the paragraph has
    /// no kana or Hangul to tell (see [`super::FallbackScript`]). `None`: Japanese first.
    #[serde(default)]
    pub east_asian_lang: Option<String>,
    /// Pair kerning from the font (`kern`). Off by default, as in Word, which kerns a run only
    /// when it has `w:kern`: with kerning on, our lines of Word text came out 0.6 pt narrower
    /// on average than a reference renderer's and broke in other places (text calibration).
    pub kerning: bool,
}

impl Default for RunStyle {
    /// Noto Sans 11 pt, black, no decoration.
    fn default() -> RunStyle {
        RunStyle {
            family: "Noto Sans".to_string(),
            size_pt: 11.0,
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            color: Rgba::BLACK,
            letter_spacing: 0.0,
            baseline: Baseline::Normal,
            highlight: None,
            lang: None,
            east_asian_lang: None,
            kerning: false,
        }
    }
}

impl RunStyle {
    /// The default style with another family and size.
    pub fn new(family: impl Into<String>, size_pt: f32) -> RunStyle {
        RunStyle {
            family: family.into(),
            size_pt,
            ..RunStyle::default()
        }
    }

    /// The same style in bold (builder style).
    pub fn bold(mut self) -> RunStyle {
        self.bold = true;
        self
    }

    /// The same style in italic (builder style).
    pub fn italic(mut self) -> RunStyle {
        self.italic = true;
        self
    }

    /// The font size actually shaped: `size_pt`, scaled by [`SCRIPT_SCALE`] for super/subscript.
    pub fn effective_size(&self) -> f32 {
        match self.baseline {
            Baseline::Normal => self.size_pt,
            Baseline::Super | Baseline::Sub => self.size_pt * SCRIPT_SCALE,
        }
    }

    /// Baseline shift in points, positive upward ([`SUPERSCRIPT_RISE`], [`SUBSCRIPT_DROP`]).
    pub fn rise(&self) -> f32 {
        match self.baseline {
            Baseline::Normal => 0.0,
            Baseline::Super => self.size_pt * SUPERSCRIPT_RISE,
            Baseline::Sub => -self.size_pt * SUBSCRIPT_DROP,
        }
    }
}

/// Vertical position of a run relative to the line's baseline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Baseline {
    /// On the baseline.
    #[default]
    Normal,
    /// Smaller and raised.
    Super,
    /// Smaller and lowered.
    Sub,
}

/// Horizontal alignment of a paragraph's lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Align {
    /// Lines start at the left indent.
    #[default]
    Left,
    /// Lines are centred between the indents.
    Center,
    /// Lines end at the right indent.
    Right,
    /// Every line except the paragraph's last is stretched to both indents by widening the
    /// spaces after the line's last tab.
    Justify,
    /// Every line, the last included, is stretched by spreading the extra space between all
    /// graphemes after the line's last tab (Word's "Distributed").
    Distributed,
}

/// How tall each line of a paragraph is.
///
/// The natural height of a line is the largest `ascent + descent + line gap` of the fonts on
/// it (scaled to their sizes). Extra height is added above the text: the baseline always sits
/// at `y_top + height - descent`, so text is bottom-aligned in a taller line (as Word does).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum LineSpacing {
    /// The natural height.
    #[default]
    Single,
    /// The natural height times this factor (1.5, 2.0, ...).
    Multiple(f32),
    /// Exactly this many points, whatever the fonts (text may overflow the line box).
    Exact(f32),
    /// The natural height, but at least this many points.
    AtLeast(f32),
}

/// One tab stop of a paragraph.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabStop {
    /// Position in points from the left edge of the layout box (Word measures tab stops from
    /// the text margin, not from the paragraph's indent).
    pub pos: f32,
    /// How the text after the tab aligns to `pos`.
    pub kind: TabKind,
    /// Characters that fill the gap before the stop.
    pub leader: TabLeader,
}

impl TabStop {
    /// A stop with no leader.
    pub fn new(pos: f32, kind: TabKind) -> TabStop {
        TabStop {
            pos,
            kind,
            leader: TabLeader::None,
        }
    }

    /// The same stop with a leader (builder style).
    pub fn with_leader(mut self, leader: TabLeader) -> TabStop {
        self.leader = leader;
        self
    }
}

/// Alignment of the text segment that follows a tab (up to the next tab or line end).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TabKind {
    /// The segment starts at the stop.
    #[default]
    Left,
    /// The segment is centred on the stop.
    Center,
    /// The segment ends at the stop.
    Right,
    /// The segment's first [`ParagraphProps::decimal_separator`] sits at the stop (a segment
    /// without one ends at the stop, like `Right`).
    Decimal,
}

/// Fill drawn in the gap before a tab stop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TabLeader {
    /// Empty gap.
    #[default]
    None,
    /// `.....` (tables of contents).
    Dot,
    /// `-----`.
    Hyphen,
    /// `_____`.
    Underscore,
}

impl TabLeader {
    /// The character repeated in the gap, if any.
    pub fn char(self) -> Option<char> {
        match self {
            TabLeader::None => None,
            TabLeader::Dot => Some('.'),
            TabLeader::Hyphen => Some('-'),
            TabLeader::Underscore => Some('_'),
        }
    }
}

/// Paragraph-level layout properties. All lengths are points.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ParagraphProps {
    /// Horizontal alignment.
    pub align: Align,
    /// Space between the box's left edge and every line.
    pub indent_left: f32,
    /// Space between every line and the box's right edge.
    pub indent_right: f32,
    /// Extra indent of the first line, added to `indent_left`. Negative values make a hanging
    /// indent (the first line starts left of the others); Word then also puts an implicit
    /// tab stop at `indent_left`, and so does this engine.
    pub first_line: f32,
    /// Line height rule.
    pub line_spacing: LineSpacing,
    /// Space above the first line.
    pub space_before: f32,
    /// Space below the last line.
    pub space_after: f32,
    /// Explicit tab stops (any order; sorted by position when used).
    pub tabs: Vec<TabStop>,
    /// Interval of the default left tab stops after the explicit ones (Word: 36 pt = 0.5 in).
    pub default_tab_interval: f32,
    /// The character a [`TabKind::Decimal`] stop aligns on (`.` in English, `,` in Vietnamese).
    pub decimal_separator: char,
    /// Right-to-left paragraph. Recorded only: this version lays out every line left to right.
    pub rtl: bool,
    /// For [`Align::Justify`]: how much the spaces of a line may shrink (0.2 = to 80 % of
    /// their width) so that one more word fits, as Word 2013 and later justify. 0 keeps the
    /// natural width as the limit.
    #[serde(default)]
    pub justify_shrink: f32,
}

impl Default for ParagraphProps {
    fn default() -> ParagraphProps {
        ParagraphProps {
            align: Align::Left,
            indent_left: 0.0,
            indent_right: 0.0,
            first_line: 0.0,
            line_spacing: LineSpacing::Single,
            space_before: 0.0,
            space_after: 0.0,
            tabs: Vec::new(),
            default_tab_interval: 36.0,
            decimal_separator: '.',
            rtl: false,
            justify_shrink: 0.0,
        }
    }
}

/// Builders: `ParagraphProps` is `#[non_exhaustive]`, so code outside the crate starts from
/// [`ParagraphProps::default`] and sets fields with these (or assigns the pub fields).
impl ParagraphProps {
    /// Sets [`ParagraphProps::align`].
    pub fn with_align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }
    /// Sets [`ParagraphProps::indent_left`].
    pub fn with_indent_left(mut self, points: f32) -> Self {
        self.indent_left = points;
        self
    }
    /// Sets [`ParagraphProps::indent_right`].
    pub fn with_indent_right(mut self, points: f32) -> Self {
        self.indent_right = points;
        self
    }
    /// Sets [`ParagraphProps::first_line`].
    pub fn with_first_line(mut self, points: f32) -> Self {
        self.first_line = points;
        self
    }
    /// Sets [`ParagraphProps::line_spacing`].
    pub fn with_line_spacing(mut self, spacing: LineSpacing) -> Self {
        self.line_spacing = spacing;
        self
    }
    /// Sets [`ParagraphProps::space_before`].
    pub fn with_space_before(mut self, points: f32) -> Self {
        self.space_before = points;
        self
    }
    /// Sets [`ParagraphProps::space_after`].
    pub fn with_space_after(mut self, points: f32) -> Self {
        self.space_after = points;
        self
    }
    /// Sets [`ParagraphProps::tabs`].
    pub fn with_tabs(mut self, tabs: Vec<TabStop>) -> Self {
        self.tabs = tabs;
        self
    }
    /// Sets [`ParagraphProps::default_tab_interval`].
    pub fn with_default_tab_interval(mut self, points: f32) -> Self {
        self.default_tab_interval = points;
        self
    }
    /// Sets [`ParagraphProps::decimal_separator`].
    pub fn with_decimal_separator(mut self, separator: char) -> Self {
        self.decimal_separator = separator;
        self
    }
    /// Sets [`ParagraphProps::rtl`].
    pub fn with_rtl(mut self, rtl: bool) -> Self {
        self.rtl = rtl;
        self
    }
    /// Sets [`ParagraphProps::justify_shrink`].
    pub fn with_justify_shrink(mut self, shrink: f32) -> Self {
        self.justify_shrink = shrink;
        self
    }
}
