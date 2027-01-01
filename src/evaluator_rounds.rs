//! Calculating some formulas of a workbook again, a few at a time, where all others have their values.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use super::{share_left_out, sheet_key, ExternalSheet, SheetGrid};

/// A formula: the index of its sheet, and its row and column from 1.
pub(crate) type At = (usize, (usize, usize));

/// A workbook that is calculated in rounds. No formula in it fills other cells.
pub(crate) struct Rounds<'a> {
    sheets: &'a mut [SheetGrid],
    /// What the other sheets see of each.
    seen: Vec<Arc<ExternalSheet>>,
    deadline: Instant,
}

impl<'a> Rounds<'a> {
    pub(crate) fn new(sheets: &'a mut [SheetGrid], deadline: Instant) -> Rounds<'a> {
        share_left_out(sheets);
        let seen = sheets.iter().map(|g| Arc::new(g.snapshot())).collect();
        Rounds {
            sheets,
            seen,
            deadline,
        }
    }

    /// Whether the time was over before every formula had its turn.
    pub(crate) fn out_of_time(&self) -> bool {
        self.sheets.iter().any(SheetGrid::out_of_time)
    }

    /// Calculates `formulas` again and says which have come to something else.
    pub(crate) fn calculate(&mut self, formulas: &[At]) -> Vec<At> {
        let mut of: Vec<Vec<(usize, usize)>> = vec![vec![]; self.sheets.len()];
        for (sheet, at) in formulas {
            of[*sheet].push(*at);
        }
        let mut before = Vec::with_capacity(formulas.len());
        for (g, cells) in self.sheets.iter_mut().zip(&mut of) {
            // Top-down order keeps running-total chains shallow.
            cells.sort_unstable();
            for at in cells.iter() {
                before.push(g.outcome(*at));
                g.forget(*at);
            }
        }
        self.show(&of);
        let mut open = formulas.len();
        // A formula that waits for one of another sheet has its value in another pass.
        for _ in 0..=self.sheets.len() {
            for (g, cells) in self.sheets.iter_mut().zip(&of) {
                if !cells.is_empty() {
                    g.evaluate_these(cells, self.deadline);
                }
            }
            self.show(&of);
            let waiting = |(g, cells): (&SheetGrid, &Vec<(usize, usize)>)| {
                cells.iter().filter(|at| !g.has_value(at)).count()
            };
            let now: usize = self.sheets.iter().zip(&of).map(waiting).sum();
            if now == 0 || now == open || self.out_of_time() {
                break;
            }
            open = now;
        }
        let cells = of
            .iter()
            .enumerate()
            .flat_map(|(i, cells)| cells.iter().map(move |at| (i, *at)));
        cells
            .zip(before)
            .filter(|((i, at), before)| self.sheets[*i].outcome(*at) != *before)
            .map(|(at, _)| at)
            .collect()
    }

    /// Takes the values of `formulas` away: there is no time to calculate them.
    pub(crate) fn give_up(&mut self, formulas: &[At]) {
        for (sheet, at) in formulas {
            self.sheets[*sheet].forget(*at);
        }
    }

    /// Shows the other sheets what the cells `of` each sheet hold now.
    fn show(&mut self, of: &[Vec<(usize, usize)>]) {
        // Nobody else has them while they change, or each would be copied.
        for g in self.sheets.iter_mut() {
            g.external = HashMap::new();
        }
        for ((g, seen), cells) in self.sheets.iter().zip(&mut self.seen).zip(of) {
            if !cells.is_empty() {
                g.show_again(cells, Arc::make_mut(seen));
            }
        }
        let names = self.sheets.iter().map(|g| g.name.as_deref().map(sheet_key));
        let all = names.zip(&self.seen);
        let all: HashMap<String, Arc<ExternalSheet>> = all
            .filter_map(|(name, seen)| Some((name?, seen.clone())))
            .collect();
        let circles = self.sheets.iter().filter(|g| g.circular);
        let circles: HashSet<String> = circles
            .filter_map(|g| g.name.as_deref().map(sheet_key))
            .collect();
        for g in self.sheets.iter_mut() {
            g.external = all.clone();
            g.circles_outside = circles.clone();
        }
    }
}
