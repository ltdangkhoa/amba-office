//! Where words start and end, written down for a page viewer.

use crate::answer::{Dir, NoAnswer};
use crate::chars::Class;
use crate::model::{At, TextModel};

/// A step by word forward stops here.
pub(crate) const FORWARD: u8 = 1;
/// A step by word back stops here.
pub(crate) const BACK: u8 = 2;
/// A word, a run of spaces or a single sign starts or ends here.
pub(crate) const BORDER: u8 = 4;
/// A double click on the word that ends here takes one place more.
pub(crate) const SPACE: u8 = 8;

impl TextModel {
    /// The marks of a line's places. The last place of a line that wraps has none: the first one of
    /// the next line is the same offset and has them.
    pub(crate) fn marks(&self, at: At) -> Result<Vec<(u32, u8)>, NoAnswer> {
        let last = self.last(at);
        let next = self.line_beside(at, Dir::Forward)?;
        let joined = next.is_some_and(|n| self.wraps_to(at, n));
        let mut out = Vec::new();
        for i in 0..last + usize::from(!joined) {
            let place = (at, i);
            let before = self.class_beside(place, Dir::Back)?;
            let after = self.class_beside(place, Dir::Forward)?;
            let mut bits = match (before == Class::Word, after == Class::Word) {
                (true, false) => FORWARD,
                (false, true) => BACK,
                _ => 0,
            };
            if self.is_empty_paragraph(at)? {
                bits |= FORWARD | BACK;
            }
            let run = |dir| -> Result<Option<Class>, NoAnswer> {
                let beside = self.step_in_text(place, dir)?;
                Ok(beside.map(|p| self.class(p.0, p.1)))
            };
            let (left, right) = (run(Dir::Back)?, run(Dir::Forward)?);
            if left.is_none() || left != right || left == Some(Class::Other) {
                bits |= BORDER;
            }
            if left == Some(Class::Word) && self.takes_space(place)? {
                bits |= SPACE;
            }
            if bits != 0 {
                out.push((i as u32, bits));
            }
        }
        Ok(out)
    }
}
