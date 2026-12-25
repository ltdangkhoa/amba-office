//! What is under a point of a page.

use crate::answer::{Area, NoAnswer, Place};
use crate::input::Rect;
use crate::model::{At, TextModel};

impl TextModel {
    /// The place nearest to a point of page `page`: a click. Beside a line it is the line's start
    /// or end, below a cell's text the cell's last line.
    ///
    /// Inside text drawn from right to left it is [`NoAnswer::RightToLeft`] with both ends.
    pub fn hit(&self, page: u32, x: f32, y: f32, area: Area) -> Result<Place, NoAnswer> {
        let at = self.line_at(page, x, y, area)?;
        if let Some(i) = self.step_under(at, x).filter(|i| self.is_turned(at, *i)) {
            return Err(self.turned(at, i));
        }
        Ok(self.place_at((at, self.nearest_place(at, x))))
    }

    /// The place before the character under a point, to pick its word or its paragraph: a double
    /// click. Past the end of a line it is the one before its last character.
    pub fn under(&self, page: u32, x: f32, y: f32, area: Area) -> Result<Place, NoAnswer> {
        let at = self.line_at(page, x, y, area)?;
        let i = match self.step_under(at, x) {
            Some(i) if self.is_turned(at, i) => return Err(self.turned(at, i)),
            Some(i) => i,
            None if x < self.line(at).places[0].x => 0,
            None => self.last(at).saturating_sub(1),
        };
        Ok(self.place_at((at, i)))
    }

    fn line_at(&self, page: u32, x: f32, y: f32, area: Area) -> Result<At, NoAnswer> {
        if let Some(e) = self.missing(Some(page), crate::Edge::First) {
            return Err(e);
        }
        let at = self.nearest_line(page, x, y, |a| {
            let bands = self.piece(a).story.is_header_or_footer();
            bands == (area == Area::HeadersAndFooters)
        });
        at.ok_or(NoAnswer::Nowhere)
    }

    /// The line of those that are `asked` for whose text a point belongs to: of the text box or
    /// the table cell it is in, else the nearest one.
    pub(crate) fn nearest_line(
        &self,
        page: u32,
        x: f32,
        y: f32,
        asked: impl Fn(At) -> bool,
    ) -> Option<At> {
        let mut lines: Vec<At> = self.lines_of(page).filter(|a| asked(*a)).collect();
        // A line that its text box cuts off is not there.
        lines.retain(|a| {
            let l = self.line(*a);
            let clip = self.piece(*a).clip;
            clip.is_none_or(|c| l.bottom > c.y && l.top < c.bottom())
        });
        let smallest = |boxes: &mut dyn Iterator<Item = Rect>| {
            let around = boxes.filter(|b| b.holds(x, y));
            around.min_by(|a, b| a.area().total_cmp(&b.area()))
        };
        match smallest(&mut lines.iter().filter_map(|a| self.piece(*a).clip)) {
            Some(own) => lines.retain(|a| self.piece(*a).clip == Some(own)),
            None if lines.iter().any(|a| self.piece(*a).clip.is_none()) => {
                lines.retain(|a| self.piece(*a).clip.is_none());
            }
            None => {}
        }
        if let Some(own) = smallest(&mut lines.iter().filter_map(|a| self.piece(*a).cell)) {
            lines.retain(|a| self.piece(*a).cell == Some(own));
        }
        let far = |a: &At| {
            let l = self.line(*a);
            let rect = self.piece(*a).rect;
            let beside = (l.top - y).max(y - l.bottom).max(0.0);
            (beside + rect.beside(x), rect.w)
        };
        lines.into_iter().min_by(|a, b| {
            let (a, b) = (far(a), far(b));
            a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
        })
    }

    /// The index of the place before the character that is under `x`.
    fn step_under(&self, at: At, x: f32) -> Option<usize> {
        let line = self.line(at);
        if !line.turned.is_empty() {
            return line.letter_at(x);
        }
        let i = line.places.partition_point(|p| p.x <= x).checked_sub(1)?;
        (i + 1 < line.places.len()).then_some(i)
    }

    /// The index of the place of a line nearest to `x`.
    pub(crate) fn nearest_place(&self, at: At, x: f32) -> usize {
        let places = &self.line(at).places;
        if !self.line(at).turned.is_empty() {
            return self.line(at).place_near(x);
        }
        match self.step_under(at, x) {
            Some(i) if x < (places[i].x + places[i + 1].x) / 2.0 => i,
            Some(i) => i + 1,
            None if x < places[0].x => 0,
            None => self.last(at),
        }
    }
}
