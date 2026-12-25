//! Where ↑ and ↓ go, found without the caret model and without the links: from the grid of the
//! tables in the file, the cells' boxes and the lines. Written by someone else than the model, so
//! that a fault of the model is not the measure of itself.
//!
//! What a person expects of a text page is the measure: the next line of the same cell; under its last one
//! the first line of the cell below in the same grid column, on whatever page it is. A cell that is
//! merged downwards is one cell. A row that a page's end cuts is one row.

use std::collections::{HashMap, HashSet};

use amba_office::docx_layout::{StoryKind, TableCellMap, STORY_BASE};
use amba_office_view::{Line, Piece, Rect, Story};

use crate::docs::Laid;

/// A text of its own, which a key by character or line does not leave.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Text {
    Body,
    /// All footnotes are one text, in the order they stand on the pages.
    Footnotes,
    Endnotes,
    /// A header, a footer or a text box on one page.
    OnPage(Story, u32),
}

/// A line that has a place.
pub struct Row<'a> {
    pub page: u32,
    pub piece: u32,
    pub line: u32,
    pub text: Text,
    pub of: &'a Piece,
    pub is: &'a Line,
    /// Its cell of a table the file's map has.
    pub cell: Option<usize>,
    /// It stands in a table inside that cell.
    pub inner: bool,
}

pub struct Cell {
    table: usize,
    row: u32,
    /// How many rows it covers, merged ones counted.
    pub rows: u32,
    col: u32,
    cols: u32,
    first: u32,
    last: u32,
    /// Its lines on all pages, top to bottom.
    pub lines: Vec<usize>,
}

/// A line a step can end on, and from where to where it takes the caret's x.
#[derive(Clone, Copy, Debug)]
pub struct Way {
    pub line: usize,
    left: f32,
    right: f32,
}

/// Where a step by line has to end.
pub enum Want {
    /// On that one of these the x is in.
    Ways(Vec<Way>),
    /// In the first of `column` the x is in. Where the grid of the file and the drawn cells do not
    /// agree, the cell of `row` that stands there is right too.
    Column { column: Vec<Way>, row: Vec<Way> },
    /// Nothing is that way: the end of the own line.
    Edge,
    /// A table in a cell, or one in a box or a note, whose grid the layout does not tell: any line
    /// that way that is not in another cell of the row.
    Onward,
    /// The rule does not say.
    Open(&'static str),
}

/// What is open by decision: how the model answers there is known not to be what the rule wants.
pub const COLUMNS: &str = "open: to the part of a table in another text column";
pub const COLUMNS_AGAIN: &str =
    "open: from a header row drawn again to the part in another text column";
pub const WIDER: &str = "open: at a table wider than the cell it is in";

pub struct Grid<'a> {
    pub lines: Vec<Row<'a>>,
    /// The lines of each text as it is read, header rows that are drawn again left out.
    pub texts: HashMap<Text, Vec<usize>>,
    /// Where a line stands in its text.
    pub order: HashMap<usize, usize>,
    pub cells: Vec<Cell>,
    pub index: HashMap<(u32, u32, u32), usize>,
}

fn key(r: &Row) -> (u32, u32, u32) {
    (r.of.paragraph, r.is.start, r.line)
}

/// Two lengths are the same.
const SAME: f32 = 0.5;

/// Two boxes have no x in common.
fn are_apart(a: &Rect, b: &Rect) -> bool {
    a.x + a.w <= b.x + SAME || b.x + b.w <= a.x + SAME
}

fn text_of(doc: &Laid, page: u32, piece: &Piece) -> Text {
    let own = piece.paragraph.checked_sub(STORY_BASE);
    match own.map(|i| doc.laid.doc.stories[i as usize].kind) {
        None => Text::Body,
        Some(StoryKind::Footnote) => Text::Footnotes,
        Some(StoryKind::Endnote) => Text::Endnotes,
        Some(_) => Text::OnPage(piece.story, page),
    }
}

/// The number of each note by where it begins: page, column, height.
fn notes(doc: &Laid, lines: &[Row]) -> HashMap<u32, usize> {
    let mut first: HashMap<_, (u32, u32, i64, i64)> = HashMap::new();
    // The first paragraph of its note. The file's `w:id` does not tell notes apart: a note that is
    // referred to several times is drawn as often. A box in a note has paragraphs of another kind.
    let id = |paragraph: u32| {
        let all = &doc.laid.doc.stories;
        let i = (paragraph - STORY_BASE) as usize;
        let is_first = |n: &usize| all[*n].index == 0 && all[*n].kind == all[i].kind;
        (0..=i).rev().find(is_first)
    };
    let is_note = |r: &&Row| matches!(r.text, Text::Footnotes | Text::Endnotes);
    let own: Vec<&Row> = lines.iter().filter(is_note).collect();
    for r in &own {
        let place = (r.of.rect.x.round() as i64, (r.is.top * 8.0) as i64);
        let place = (r.page, r.of.paragraph, place.0, place.1);
        let known = first.entry(id(r.of.paragraph)).or_insert(place);
        // Its first paragraph, there where it begins.
        if (place.1, place.0, place.2, place.3) < (known.1, known.0, known.2, known.3) {
            *known = place;
        }
    }
    let mut all: Vec<_> = first.into_iter().collect();
    all.sort_by_key(|(_, p)| (p.0, p.2, p.3));
    let ids: Vec<_> = all.into_iter().map(|n| n.0).collect();
    let number = |p: u32| ids.iter().position(|i| *i == id(p)).unwrap_or_default();
    let own = own.iter().map(|r| r.of.paragraph);
    own.map(|p| (p, number(p))).collect()
}

impl<'a> Grid<'a> {
    pub fn new(doc: &'a Laid) -> Grid<'a> {
        let mut lines = Vec::new();
        for (page, p) in doc.pages.iter().enumerate() {
            for (piece, of) in p.pieces.iter().enumerate() {
                for (line, is) in of.lines.iter().enumerate() {
                    if is.places.is_empty() {
                        continue;
                    }
                    lines.push(Row {
                        page: page as u32,
                        piece: piece as u32,
                        line: line as u32,
                        text: text_of(doc, page as u32, of),
                        of,
                        is,
                        cell: None,
                        inner: false,
                    });
                }
            }
        }
        let notes = notes(doc, &lines);
        let mut texts: HashMap<Text, Vec<usize>> = HashMap::new();
        for (i, r) in lines.iter().enumerate().filter(|(_, r)| !r.of.repeated) {
            texts.entry(r.text).or_default().push(i);
        }
        for own in texts.values_mut() {
            own.sort_by_key(|i| {
                let r = &lines[*i];
                let note = notes.get(&r.of.paragraph).copied().unwrap_or_default();
                let place = (r.page, r.piece, r.line);
                (note, r.of.paragraph, r.is.start, place)
            });
        }
        let order = texts.values().flat_map(|t| t.iter().enumerate());
        let order = order.map(|(n, i)| (*i, n)).collect();
        let index = lines.iter().enumerate();
        let index = index.map(|(i, r)| ((r.page, r.piece, r.line), i)).collect();
        let mut grid = Grid {
            lines,
            texts,
            order,
            cells: Vec::new(),
            index,
        };
        grid.tables(doc);
        grid
    }

    fn tables(&mut self, doc: &Laid) {
        let (body, bands) = (&doc.laid.doc.tables, &doc.laid.doc.story_tables);
        let texts: Vec<Text> = self.texts.keys().copied().collect();
        let mut number = 0;
        for text in texts {
            let maps: Vec<&[TableCellMap]> = match text {
                Text::Body => body.iter().map(|t| t.cells.as_slice()).collect(),
                Text::OnPage(..) => bands.iter().map(|t| t.cells.as_slice()).collect(),
                _ => Vec::new(),
            };
            for map in maps {
                self.table(text, number, map);
                number += 1;
            }
        }
        // Header rows that are drawn again belong to the same cells.
        let again = (0..self.lines.len()).filter(|i| self.lines[*i].of.repeated);
        for i in again.collect::<Vec<_>>() {
            let (paragraph, text) = (self.lines[i].of.paragraph, self.lines[i].text);
            let own = |c: &Cell| {
                let text_of = |i: &usize| self.lines[*i].text == text;
                (c.first..=c.last).contains(&paragraph) && c.lines.first().is_some_and(text_of)
            };
            let cell = self.cells.iter().position(own);
            self.lines[i].inner = cell.is_some_and(|c| self.is_inner(i, c));
            self.lines[i].cell = cell;
        }
    }

    fn table(&mut self, text: Text, table: usize, map: &[TableCellMap]) {
        let own = &self.texts[&text];
        let lines_of = |c: &TableCellMap| -> Vec<usize> {
            let paragraph = |i: &usize| self.lines[*i].of.paragraph;
            let from = own.partition_point(|i| paragraph(i) < c.first);
            let to = own.partition_point(|i| paragraph(i) <= c.last);
            own[from..to].to_vec()
        };
        let lines: Vec<Vec<usize>> = map.iter().map(lines_of).collect();
        if lines.iter().all(Vec::is_empty) {
            return;
        }
        // Cells that only continue the one above are not drawn.
        let both = || map.iter().zip(&lines);
        let under = both().filter(|(c, l)| c.v_merge == 2 && l.is_empty());
        let under: HashSet<(u32, u32)> = under.map(|(c, _)| (c.row, c.col)).collect();
        let cells = both().filter(|(c, _)| !under.contains(&(c.row, c.col)));
        let cells: Vec<Cell> = cells
            .map(|(c, lines)| {
                let mut rows = 1;
                while c.v_merge == 1 && under.contains(&(c.row + rows, c.col)) {
                    rows += 1;
                }
                Cell {
                    table,
                    row: c.row,
                    rows,
                    col: c.col,
                    cols: c.col_span.max(1),
                    first: c.first,
                    last: c.last,
                    lines: lines.clone(),
                }
            })
            .collect();
        let from = self.cells.len();
        self.cells.extend(cells);
        for c in from..self.cells.len() {
            for i in self.cells[c].lines.clone() {
                self.lines[i].inner = self.is_inner(i, c);
                self.lines[i].cell = Some(c);
            }
        }
    }

    /// A box narrower than the widest one in the cell is that of a cell in it.
    fn is_inner(&self, line: usize, cell: usize) -> bool {
        let width = |i: &usize| self.lines[*i].of.cell.map_or(0.0, |r| r.w);
        let widest = self.cells[cell].lines.iter().map(width);
        width(&line) < widest.fold(0.0, f32::max) - 2.0 * SAME
    }

    /// Where a step up or down from a line has to end.
    pub fn want(&self, i: usize, down: bool) -> Want {
        let r = &self.lines[i];
        if r.of.repeated {
            return match down {
                true => self.below_drawn_again(i),
                false => Want::Open("up from a header row that is drawn again"),
            };
        }
        if r.inner || (r.of.cell.is_some() && r.cell.is_none()) {
            return Want::Onward;
        }
        let text = &self.texts[&r.text];
        let Some(c) = r.cell else {
            return match self.next(text, i, down) {
                Some(to) => self.enter(to, down),
                None => Want::Edge,
            };
        };
        let own = &self.cells[c];
        if let Some(to) = self.next(&own.lines, i, down) {
            return match self.lines[to].inner {
                true => Want::Onward,
                false => Want::Ways(self.parts(to)),
            };
        }
        let table = self.cells.iter().filter(|c| c.table == own.table);
        let table: Vec<&Cell> = table.collect();
        let rows = table.iter().map(|c| c.row + c.rows).max().unwrap_or(0);
        let mut row = match down {
            true => Some(own.row + own.rows),
            false => own.row.checked_sub(1),
        };
        while let Some(r) = row.filter(|r| *r < rows) {
            let there = self.row(own.table, r);
            if !there.is_empty() {
                let below = |c: &usize| {
                    let c = &self.cells[*c];
                    c.col < own.col + own.cols && own.col < c.col + c.cols
                };
                let column: Vec<usize> = there.iter().copied().filter(below).collect();
                if column.is_empty() {
                    return Want::Open("no cell in this column of the next row");
                }
                return self.cells_at(&column, &there, down);
            }
            // A row with all its text deleted is not drawn.
            row = match down {
                true => Some(r + 1),
                false => r.checked_sub(1),
            };
        }
        let first = table.iter().map(|c| c.first).min().unwrap_or(0);
        let last = table.iter().map(|c| c.last).max().unwrap_or(0);
        let paragraph = |i: &usize| self.lines[*i].of.paragraph;
        let out = match down {
            true => text.get(text.partition_point(|i| paragraph(i) <= last)),
            false => {
                let before = text.partition_point(|i| paragraph(i) < first);
                before.checked_sub(1).map(|n| &text[n])
            }
        };
        out.map_or(Want::Edge, |to| self.enter(*to, down))
    }

    /// The cells with text that a row has, one that is merged into it too.
    fn row(&self, table: usize, row: u32) -> Vec<usize> {
        let all = self.cells.iter().enumerate();
        let own = all.filter(|(_, c)| {
            c.table == table && (c.row..c.row + c.rows).contains(&row) && !c.lines.is_empty()
        });
        own.map(|(i, _)| i).collect()
    }

    /// The nearest line after or before `i`, not one beside it.
    fn next(&self, lines: &[usize], i: usize, down: bool) -> Option<usize> {
        let own = &self.lines[i];
        // Both are parts of the text, in its order.
        let at = self.order[&i] - self.order[lines.first()?];
        let is_next = |l: &&usize| {
            let r = &self.lines[**l];
            if (r.page, r.piece) != (own.page, own.piece) {
                return true;
            }
            match down {
                true => r.is.top > own.is.top + SAME,
                false => r.is.top < own.is.top - SAME,
            }
        };
        match down {
            true => lines[at + 1..].iter().find(is_next).copied(),
            false => lines[..at].iter().rev().find(is_next).copied(),
        }
    }

    /// The parts of a line that a picture cuts.
    fn parts(&self, i: usize) -> Vec<Way> {
        let own = &self.lines[i];
        let beside = |n: &usize| {
            let r = &self.lines[*n];
            let same = (r.page, r.piece) == (own.page, own.piece);
            same && (r.is.top - own.is.top).abs() < SAME
        };
        let near = i.saturating_sub(8)..(i + 9).min(self.lines.len());
        let parts: Vec<usize> = near.filter(beside).collect();
        let one = parts.len() == 1;
        let way = |line: usize| {
            let xs = || self.lines[line].is.places.iter().map(|p| p.x);
            let (left, right) = match one {
                true => (f32::MIN, f32::MAX),
                false => (xs().fold(f32::MAX, f32::min), xs().fold(f32::MIN, f32::max)),
            };
            Way { line, left, right }
        };
        parts.into_iter().map(way).collect()
    }

    /// Into what stands there: a line, or the first or last row of a table.
    fn enter(&self, to: usize, down: bool) -> Want {
        let r = &self.lines[to];
        let Some(c) = r.cell else {
            return match r.of.cell {
                Some(_) => Want::Onward,
                None => Want::Ways(self.parts(to)),
            };
        };
        let table = self.cells[c].table;
        let own = self.cells.iter();
        let own = own.filter(|c| c.table == table && !c.lines.is_empty());
        let row = match down {
            true => own.map(|c| c.row).min(),
            false => own.map(|c| c.row + c.rows - 1).max(),
        };
        let there = self.row(table, row.unwrap_or(0));
        self.cells_at(&there, &there, down)
    }

    fn cells_at(&self, column: &[usize], row: &[usize], down: bool) -> Want {
        let line = |c: &usize| {
            let lines = &self.cells[*c].lines;
            let line = if down { lines.first() } else { lines.last() };
            line.copied()
        };
        let ways = |cells: &[usize]| -> Vec<Way> {
            let lines = cells.iter().filter_map(line);
            lines.map(|l| self.in_cell(l)).collect()
        };
        let (column, row) = (ways(column), ways(row));
        match column.iter().chain(&row).any(|w| self.lines[w.line].inner) {
            true => Want::Onward,
            false => Want::Column { column, row },
        }
    }

    fn in_cell(&self, line: usize) -> Way {
        let cell = self.lines[line].of.cell;
        let (left, right) = cell.map_or((f32::MIN, f32::MAX), |c| (c.x, c.x + c.w));
        Way { line, left, right }
    }

    /// From a header row that is drawn again ↓ goes on on that page: in the row, then to the next
    /// line below in the same grid column.
    fn below_drawn_again(&self, i: usize) -> Want {
        let own = &self.lines[i];
        let (Some(cell), Some(c), false) = (own.of.cell, own.cell, own.inner) else {
            return Want::Open("down from a table in a header row that is drawn again");
        };
        let on_page = || {
            let all = self.lines.iter().enumerate();
            all.filter(move |(_, r)| r.page == own.page && r.text == own.text)
        };
        let rest = on_page().filter(|(_, r)| {
            let beside = r.piece == own.piece && r.is.top <= own.is.top + SAME;
            r.of.repeated && r.cell == own.cell && r.of.cell == Some(cell) && !beside
        });
        let rest = rest.filter(|(_, r)| key(r) > key(own));
        if let Some((to, r)) = rest.min_by_key(|(_, r)| key(r)) {
            return match r.inner {
                true => Want::Open("down in a table in a header row that is drawn again"),
                false => Want::Ways(self.parts(to)),
            };
        }
        // The topmost line of each cell that is below.
        let mut below: HashMap<usize, (usize, Rect)> = HashMap::new();
        for (n, r) in on_page() {
            let (Some(k), Some(rect)) = (r.cell, r.of.cell) else {
                continue;
            };
            let (from, to) = (&self.cells[c], &self.cells[k]);
            let column = to.col < from.col + from.cols && from.col < to.col + to.cols;
            let above = rect.x < cell.x + cell.w - SAME && cell.x < rect.x + rect.w - SAME;
            let lower = r.is.top >= cell.y + cell.h - 2.0 * SAME;
            if from.table != to.table || !column || !above || !lower {
                continue;
            }
            let known = below.entry(k).or_insert((n, rect));
            if r.is.top < self.lines[known.0].is.top - SAME {
                *known = (n, rect);
            }
        }
        if below.values().any(|(n, _)| self.lines[*n].inner) {
            return Want::Open("down from a header row that is drawn again to a table in a cell");
        }
        let top = below.values().map(|(_, r)| r.y).fold(f32::MAX, f32::min);
        let first = below.iter().filter(|(_, (_, r))| r.y < top + 2.0 * SAME);
        let first: Vec<(&usize, &(usize, Rect))> = first.collect();
        if first.is_empty() {
            return Want::Open("nothing below a header row that is drawn again");
        }
        let columns: u32 = first.iter().map(|(k, _)| self.cells[**k].cols).sum();
        if columns < self.cells[c].cols {
            return Want::Open("only a part of the cells below a wide header cell is here");
        }
        Want::Ways(first.iter().map(|(_, (n, _))| self.in_cell(*n)).collect())
    }

    /// The lines that are right for a caret at `x`: two where it stands on the border.
    pub fn at(&self, ways: &[Way], x: f32) -> Vec<usize> {
        let gap = |w: &Way| (w.left - x).max(x - w.right).max(0.0);
        let least = ways.iter().map(gap).fold(f32::MAX, f32::min);
        let near = ways.iter().filter(|w| gap(w) <= least + SAME);
        near.map(|w| w.line).collect()
    }

    /// Whether the file's grid leads to a cell that does not stand at `x`, though another one does.
    pub fn is_askew(&self, column: &[Way], row: &[Way], x: f32) -> bool {
        let holds = |w: &Way| w.left - SAME <= x && x <= w.right + SAME;
        !column.iter().any(holds) && row.iter().any(holds)
    }

    /// Whether [`Want::Onward`] lets a step from line `i` end on line `to`.
    pub fn is_onward(&self, i: usize, to: usize, down: bool) -> bool {
        let (from, there) = (&self.lines[i], &self.lines[to]);
        if from.text != there.text || there.of.repeated {
            return false;
        }
        let ahead = match down {
            true => self.order[&to] > self.order[&i],
            false => self.order[&to] < self.order[&i],
        };
        ahead && !self.is_beside(i, to)
    }

    /// Which open case an answer that the rule does not want belongs to: a step at `x` from line
    /// `i` that ends on line `to`.
    pub fn open(&self, i: usize, to: usize, x: f32) -> Option<&'static str> {
        if self.is_in_other_column(i, to, x) {
            return Some(match self.lines[i].of.repeated {
                true => COLUMNS_AGAIN,
                false => COLUMNS,
            });
        }
        let mut cells = [i, to].into_iter().filter_map(|l| self.lines[l].cell);
        cells.any(|c| self.has_wider_table(c)).then_some(WIDER)
    }

    /// Whether `to` is in a row of the same table that stands in another text column, on this page
    /// or another one, and there in the cell nearest to `x`: the row's cell in the grid column of
    /// `i` has no x in common with the cell of `i`.
    fn is_in_other_column(&self, i: usize, to: usize, x: f32) -> bool {
        let (from, there) = (&self.lines[i], &self.lines[to]);
        let (Some(a), Some(b), Some(own), Some(end)) =
            (from.cell, there.cell, from.of.cell, there.of.cell)
        else {
            return false;
        };
        let (a, b) = (&self.cells[a], &self.cells[b]);
        if a.table != b.table || from.inner || there.inner {
            return false;
        }
        let gap = |r: &Rect| (r.x - x).max(x - r.x - r.w).max(0.0);
        let (mut beside, mut nearest) = (false, true);
        for c in self.row(a.table, b.row) {
            let c = &self.cells[c];
            let lines = c.lines.iter().map(|l| &self.lines[*l]);
            let lines = lines.filter(|r| r.page == there.page && !r.inner);
            for r in lines.filter_map(|r| r.of.cell) {
                nearest &= gap(&end) <= gap(&r) + SAME;
                if c.col < a.col + a.cols && a.col < c.col + c.cols {
                    if !are_apart(&r, &own) {
                        return false;
                    }
                    beside = true;
                }
            }
        }
        beside && nearest
    }

    /// Whether a table in the cell is as wide as the cell or wider: then [`Row::inner`] does not
    /// tell its cells. Two boxes beside each other at one height are not both the cell's own.
    fn has_wider_table(&self, cell: usize) -> bool {
        let lines = self.cells[cell].lines.iter().map(|l| &self.lines[*l]);
        let own = lines.filter(|r| !r.inner);
        let boxes = own.filter_map(|r| r.of.cell.map(|c| (r.page, c)));
        let boxes: Vec<(u32, Rect)> = boxes.collect();
        boxes.iter().any(|(p, a)| {
            let mut others = boxes.iter().filter(|(q, _)| p == q);
            others.any(|(_, b)| (a.y - b.y).abs() < 2.0 * SAME && are_apart(a, b))
        })
    }

    /// Another cell of the same row.
    fn is_beside(&self, i: usize, to: usize) -> bool {
        let (Some(a), Some(b)) = (self.lines[i].cell, self.lines[to].cell) else {
            return false;
        };
        let (p, q) = (&self.cells[a], &self.cells[b]);
        a != b && p.table == q.table && p.row < q.row + q.rows && q.row < p.row + p.rows
    }

    /// Whether [`Want::Onward`] lets a step stay on line `i`.
    pub fn is_last(&self, i: usize, down: bool) -> bool {
        let mut all = self.texts[&self.lines[i].text].iter();
        // Of a table that is not in the map the cells of the last row are not known.
        let unknown = self.lines[i].cell.is_none();
        unknown || !all.any(|to| self.is_onward(i, *to, down))
    }
}
