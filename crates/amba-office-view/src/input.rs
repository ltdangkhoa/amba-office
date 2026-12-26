//! What the model is told of a page. All of it comes from the layout; the model measures nothing.

/// A box on a page, points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    /// The left edge.
    pub x: f32,
    /// The top edge.
    pub y: f32,
    /// The width.
    pub w: f32,
    /// The height.
    pub h: f32,
}

impl Rect {
    /// The box with this left and top edge, width and height.
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    pub(crate) fn right(&self) -> f32 {
        self.x + self.w
    }

    pub(crate) fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub(crate) fn holds(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.right() && y >= self.y && y <= self.bottom()
    }

    /// How far `x` is from the box, 0 inside it.
    pub(crate) fn beside(&self, x: f32) -> f32 {
        (self.x - x).max(x - self.right()).max(0.0)
    }

    pub(crate) fn area(&self) -> f32 {
        self.w * self.h
    }

    /// What both boxes cover; `None` when that is nothing.
    pub(crate) fn common(&self, other: &Rect) -> Option<Rect> {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let w = self.right().min(other.right()) - x;
        let h = self.bottom().min(other.bottom()) - y;
        (w > 0.0 && h > 0.0).then_some(Rect { x, y, w, h })
    }
}

/// The text a paragraph belongs to. Steps stay in it, but for those by line while headers and
/// footers are edited ([`Area`](crate::Area)). All footnotes are one text to a step, and so are all
/// endnotes.
///
/// The number tells two of a kind apart, whatever the caller counts: two notes, two text boxes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Story {
    /// The document's own text, on all its pages.
    #[default]
    Body,
    /// A header. The same one is drawn on many pages, and each is a text of its own.
    Header(u32),
    /// A footer, as a header.
    Footer(u32),
    /// A text box, on one page.
    TextBox(u32),
    /// A footnote. It can go on on the next page.
    Footnote(u32),
    /// An endnote, as a footnote.
    Endnote(u32),
}

impl Story {
    /// Whether it is drawn whole on each page that has it.
    pub(crate) fn on_one_page(self) -> bool {
        matches!(
            self,
            Story::Header(_) | Story::Footer(_) | Story::TextBox(_)
        )
    }

    pub(crate) fn is_note(self) -> bool {
        matches!(self, Story::Footnote(_) | Story::Endnote(_))
    }

    /// One name for the texts a step goes on in: notes of a kind are one text to it.
    pub(crate) fn steps_as(self) -> Story {
        match self {
            Story::Footnote(_) => Story::Footnote(0),
            Story::Endnote(_) => Story::Endnote(0),
            other => other,
        }
    }

    /// Whether a step goes from one to the other: they are the same, or two notes of a kind.
    pub(crate) fn goes_on_in(self, other: Story) -> bool {
        self.steps_as() == other.steps_as()
    }

    pub(crate) fn is_header_or_footer(self) -> bool {
        matches!(self, Story::Header(_) | Story::Footer(_))
    }
}

/// A page: its height and the paragraphs on it.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Page {
    /// The height of the sheet, points.
    pub height: f32,
    /// The paragraphs, or the parts of them that are on this page, in any order.
    pub pieces: Vec<Piece>,
}

/// The lines of a paragraph, or of the part of it in one column of one page.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Piece {
    /// The paragraph's number. In a story it grows in reading order: a table's cells one after
    /// the other, row by row, and what stands after a table in a cell after the inner table.
    pub paragraph: u32,
    /// The text it belongs to.
    pub story: Story,
    /// A table's header row, drawn again on a later page or column. Steps from other lines pass
    /// over it.
    pub repeated: bool,
    /// The box of the lines: the width of the column or the cell.
    pub rect: Rect,
    /// In a table: the innermost cell's box on this page.
    pub cell: Option<Rect>,
    /// In a text box: the box on this page. What reaches out of it is not drawn.
    pub clip: Option<Rect>,
    /// The characters from the first line's `start` to the last line's `end`, as the offsets
    /// count them (Unicode scalar values).
    pub text: String,
    /// The lines, top to bottom.
    pub lines: Vec<Line>,
}

/// Why a line ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LineEnding {
    /// The next word did not fit. The offset at the end is also the first one of the next line.
    Wrap,
    /// A line break. It is the line's last character; the last place is before it.
    Break,
    /// A page or column break inside the paragraph. It is no character of the text.
    PageBreak,
    /// The end of the paragraph.
    #[default]
    End,
}

/// A drawn line.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Line {
    /// The offset of the first character in the paragraph's text, a list label not counted.
    pub start: u32,
    /// The offset after the last one (spaces at a wrap and a line break included).
    pub end: u32,
    /// Why it ends.
    pub ending: LineEnding,
    /// The top of the line, spacing included.
    pub top: f32,
    /// The bottom of the line.
    pub bottom: f32,
    /// The baseline.
    pub baseline: f32,
    /// How far the text reaches above the baseline.
    pub ascent: f32,
    /// How far it reaches below it.
    pub descent: f32,
    /// Every place a caret can take, by offset. The x never gets smaller, but for the places inside
    /// `turned`. A line without places is passed over.
    pub places: Vec<CaretPlace>,
    /// Text on the line is drawn from right to left, and the places between its letters are
    /// missing, or put in with [`turn`](Line::turn).
    pub gaps: bool,
    /// Text drawn from right to left whose letters have places, left to right.
    pub turned: Vec<crate::Turned>,
}

/// A place a caret can take: before the character at `offset`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CaretPlace {
    /// The offset in the paragraph's text.
    pub offset: u32,
    /// The x on the page.
    pub x: f32,
}

impl CaretPlace {
    /// The place before the character at `offset`, at `x`.
    pub fn new(offset: u32, x: f32) -> CaretPlace {
        CaretPlace { offset, x }
    }
}
