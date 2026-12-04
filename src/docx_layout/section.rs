//! Section properties (`w:sectPr`): page size and margins, header and footer references,
//! text columns, page numbering and footnote and endnote numbering.

use crate::verifier::xml::El;

use super::props::{attr, child_val, num, twips, Borders};
use super::styles::flag;
use crate::opc::Rel;

/// How a section starts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SectionStart {
    #[default]
    NextPage,
    Continuous,
    EvenPage,
    OddPage,
}

/// Header or footer type, as an index into [`Section::headers`].
pub(crate) const HF_DEFAULT: usize = 0;
pub(crate) const HF_FIRST: usize = 1;
pub(crate) const HF_EVEN: usize = 2;

/// Text columns of a section (`w:cols`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Columns {
    /// Number of columns (1 to 45).
    pub num: u32,
    /// Space between equal columns, points.
    pub space: f32,
    /// Explicit widths and the space after each column (`w:equalWidth="0"`).
    pub explicit: Vec<(f32, f32)>,
    /// A line between columns (`w:sep`).
    pub sep: bool,
}

impl Default for Columns {
    fn default() -> Columns {
        Columns {
            num: 1,
            space: 36.0,
            explicit: Vec::new(),
            sep: false,
        }
    }
}

/// Where endnotes are collected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum EndnotePos {
    #[default]
    DocEnd,
    SectEnd,
}

/// When footnote or endnote numbers restart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum NoteRestart {
    #[default]
    Continuous,
    EachSect,
    /// Restarts on each page (footnotes only); numbers are assigned in reading order, so this
    /// counts per section.
    EachPage,
}

/// Note numbering (`w:footnotePr`, `w:endnotePr`), from settings and section properties.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NotePr {
    pub fmt: String,
    pub start: i64,
    pub restart: NoteRestart,
    pub endnote_pos: EndnotePos,
}

impl NotePr {
    /// Word's defaults: decimal footnotes, lower-roman endnotes, at the document end.
    pub(crate) fn new(endnote: bool) -> NotePr {
        NotePr {
            fmt: if endnote { "lowerRoman" } else { "decimal" }.into(),
            start: 1,
            restart: NoteRestart::Continuous,
            endnote_pos: EndnotePos::DocEnd,
        }
    }

    /// Applies a section's or the settings' overrides.
    pub(crate) fn apply(&mut self, p: &NotePatch) {
        if let Some(v) = &p.fmt {
            self.fmt = v.clone();
        }
        if let Some(v) = p.start {
            self.start = v;
        }
        if let Some(v) = p.restart {
            self.restart = v;
        }
        if let Some(v) = p.pos {
            self.endnote_pos = v;
        }
    }
}

/// The note numbering properties a `w:footnotePr` or `w:endnotePr` element sets.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct NotePatch {
    pub fmt: Option<String>,
    pub start: Option<i64>,
    pub restart: Option<NoteRestart>,
    pub pos: Option<EndnotePos>,
}

impl NotePatch {
    pub(crate) fn of(e: &El) -> NotePatch {
        NotePatch {
            fmt: child_val(e, "numFmt").map(String::from),
            start: child_val(e, "numStart").and_then(num).map(|v| v as i64),
            restart: match child_val(e, "numRestart") {
                Some("eachSect") => Some(NoteRestart::EachSect),
                Some("eachPage") => Some(NoteRestart::EachPage),
                Some("continuous") => Some(NoteRestart::Continuous),
                _ => None,
            },
            pos: match child_val(e, "pos") {
                Some("sectEnd") => Some(EndnotePos::SectEnd),
                Some("docEnd") => Some(EndnotePos::DocEnd),
                _ => None,
            },
        }
    }
}

/// Section properties (`w:sectPr`) in points.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Section {
    pub page_w: f32,
    pub page_h: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
    pub header: f32,
    pub footer: f32,
    /// A negative top or bottom margin in the file: the body edge stays there however tall
    /// the header or footer is (top, bottom).
    pub fixed_edges: (bool, bool),
    pub title_page: bool,
    pub start: SectionStart,
    /// Header parts: default, first, even.
    pub headers: [Option<String>; 3],
    pub footers: [Option<String>; 3],
    pub columns: Columns,
    pub page_start: Option<i64>,
    pub page_fmt: String,
    /// The section's own `w:footnotePr` and `w:endnotePr` (applied over the settings').
    pub foot_pr: NotePatch,
    pub end_pr: NotePatch,
    pub page_borders: Option<PageBorders>,
}

/// Page borders of a section (`w:pgBorders`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PageBorders {
    /// The sides; each side's `space` is its distance, points.
    pub sides: Borders,
    /// The distance is measured from the page edge (`offsetFrom="page"`), else from the text.
    pub from_page: bool,
    /// Pages of the section they are drawn on.
    pub display: PageBorderPages,
}

/// Which pages of a section show its page borders (`w:pgBorders/@w:display`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PageBorderPages {
    All,
    First,
    NotFirst,
}

impl PageBorders {
    fn of(e: &El) -> Option<PageBorders> {
        let mut sides = Borders::default();
        sides.apply(e, &crate::xlsx::style_table::Theme::office());
        let from_page = attr(e, "offsetFrom") == Some("page");
        // The distance from the page edge is up to 31 pt in Word; from the text it is too.
        (!sides.is_empty()).then_some(PageBorders {
            sides,
            from_page,
            display: match attr(e, "display") {
                Some("firstPage") => PageBorderPages::First,
                Some("notFirstPage") => PageBorderPages::NotFirst,
                _ => PageBorderPages::All,
            },
        })
    }

    /// Whether the borders show on the section's page `n` (0-based).
    pub(crate) fn on_page(&self, n: usize) -> bool {
        match self.display {
            PageBorderPages::All => true,
            PageBorderPages::First => n == 0,
            PageBorderPages::NotFirst => n > 0,
        }
    }
}

impl Default for Section {
    /// US Letter with one-inch margins, Word's built-in default.
    fn default() -> Section {
        Section {
            page_w: 612.0,
            page_h: 792.0,
            top: 72.0,
            right: 72.0,
            bottom: 72.0,
            left: 72.0,
            header: 36.0,
            footer: 36.0,
            fixed_edges: (false, false),
            title_page: false,
            start: SectionStart::NextPage,
            headers: Default::default(),
            footers: Default::default(),
            columns: Columns::default(),
            page_start: None,
            page_fmt: "decimal".into(),
            foot_pr: NotePatch::default(),
            end_pr: NotePatch::default(),
            page_borders: None,
        }
    }
}

/// Narrowest text column, points.
const MIN_COLUMN: f32 = 18.0;

impl Section {
    pub(crate) fn of(e: &El, rels: &[Rel]) -> Section {
        let mut s = Section::default();
        if let Some(sz) = e.child("pgSz") {
            s.page_w = twips(sz, "w").unwrap_or(s.page_w).clamp(36.0, 1584.0);
            s.page_h = twips(sz, "h").unwrap_or(s.page_h).clamp(36.0, 1584.0);
        }
        if let Some(m) = e.child("pgMar") {
            let get = |n: &str, d: f32| twips(m, n).map(f32::abs).unwrap_or(d).min(1000.0);
            s.top = get("top", s.top);
            s.right = get("right", s.right);
            s.bottom = get("bottom", s.bottom);
            s.left = get("left", s.left) + get("gutter", 0.0);
            s.header = get("header", s.header);
            s.footer = get("footer", s.footer);
            let negative = |n: &str| twips(m, n).is_some_and(|v| v < 0.0);
            s.fixed_edges = (negative("top"), negative("bottom"));
        }
        // Keep at least a sliver of body on every page.
        let min_body = 18.0;
        if s.left + s.right > s.page_w - min_body {
            let k = (s.page_w - min_body) / (s.left + s.right);
            s.left *= k;
            s.right *= k;
        }
        if s.top + s.bottom > s.page_h - min_body {
            let k = (s.page_h - min_body) / (s.top + s.bottom);
            s.top *= k;
            s.bottom *= k;
        }
        s.title_page = flag(e, "titlePg");
        s.page_borders = e.child("pgBorders").and_then(PageBorders::of);
        s.start = match child_val(e, "type") {
            Some("continuous") => SectionStart::Continuous,
            Some("evenPage") => SectionStart::EvenPage,
            Some("oddPage") => SectionStart::OddPage,
            _ => SectionStart::NextPage,
        };
        for r in e
            .els()
            .filter(|r| matches!(r.local(), "headerReference" | "footerReference"))
        {
            let slot = match attr(r, "type") {
                Some("first") => HF_FIRST,
                Some("even") => HF_EVEN,
                _ => HF_DEFAULT,
            };
            let rid = crate::opc::rid_attr(r).unwrap_or_default();
            let part = rels
                .iter()
                .find(|x| x.id == rid && !x.external)
                .map(|x| x.target.clone());
            if r.local() == "headerReference" {
                s.headers[slot] = part;
            } else {
                s.footers[slot] = part;
            }
        }
        if let Some(c) = e.child("cols") {
            s.columns = columns_of(c);
        }
        if let Some(p) = e.child("pgNumType") {
            s.page_start = attr(p, "start").and_then(num).map(|v| v as i64);
            s.page_fmt = attr(p, "fmt").unwrap_or("decimal").to_string();
        }
        s.foot_pr = e.child("footnotePr").map(NotePatch::of).unwrap_or_default();
        s.end_pr = e.child("endnotePr").map(NotePatch::of).unwrap_or_default();
        s
    }

    /// Width between the left and right margins.
    pub(crate) fn text_width(&self) -> f32 {
        (self.page_w - self.left - self.right).max(MIN_COLUMN)
    }

    /// The text columns: left edge from the left margin and width of each, in points.
    pub(crate) fn column_boxes(&self) -> Vec<(f32, f32)> {
        let total = self.text_width();
        let c = &self.columns;
        if c.num <= 1 && c.explicit.len() <= 1 {
            return vec![(0.0, total)];
        }
        let mut out = Vec::new();
        if c.explicit.len() >= 2 {
            let sum: f32 = c.explicit.iter().map(|(w, _)| *w).sum::<f32>()
                + c.explicit[..c.explicit.len() - 1]
                    .iter()
                    .map(|(_, s)| *s)
                    .sum::<f32>();
            // Explicit widths are written for the section's text width; scale if they differ.
            let k = if sum > 1.0 { total / sum } else { 1.0 };
            let mut x = 0.0;
            for (w, sp) in &c.explicit {
                out.push((x, (w * k).max(MIN_COLUMN.min(total))));
                x += (w + sp) * k;
            }
        } else {
            let n = c.num as f32;
            let space = c.space.min(total / n).max(0.0);
            let w = ((total - space * (n - 1.0)) / n).max(MIN_COLUMN.min(total / n));
            for i in 0..c.num {
                out.push((i as f32 * (w + space), w));
            }
        }
        out
    }
}

fn columns_of(c: &El) -> Columns {
    let mut cols = Columns {
        num: attr(c, "num")
            .and_then(|v| v.parse().ok())
            .unwrap_or(1u32)
            .clamp(1, 45),
        space: twips(c, "space").unwrap_or(36.0).clamp(0.0, 1000.0),
        explicit: Vec::new(),
        sep: attr(c, "sep").is_some_and(|v| matches!(v, "1" | "true" | "on")),
    };
    let equal = !matches!(attr(c, "equalWidth"), Some("0" | "false" | "off"));
    if !equal {
        cols.explicit = c
            .els()
            .filter(|e| e.local() == "col")
            .take(45)
            .map(|e| {
                (
                    twips(e, "w").unwrap_or(0.0).clamp(0.0, 1584.0),
                    twips(e, "space").unwrap_or(0.0).clamp(0.0, 1000.0),
                )
            })
            .collect();
        if cols.explicit.iter().all(|(w, _)| *w <= 0.0) {
            cols.explicit.clear();
        } else {
            cols.num = cols.explicit.len().max(1) as u32;
        }
    }
    cols
}
