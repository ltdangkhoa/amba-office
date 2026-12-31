//! Workbooks that are calculated by hand (`calcPr calcMode="manual"`), as a spreadsheet treats them: an
//! edit calculates the formulas it writes and those without a value, and every other one keeps its value
//! until [`Op::Calculate`](super::ops::Op::Calculate).
//!
//! That values wait is kept in the file, as `calcCompleted="0"`: "not calculated completely before it
//! was saved". It is set by the first edit after which a formula could have another value.

use super::{EResult, Workbook, WORKBOOK};
use crate::verifier::xml::{self, El};

fn is_off(calc: &El, name: &str) -> bool {
    matches!(calc.get(name), Some("0" | "false"))
}

/// Whether a workbook with these settings is calculated by hand.
pub(crate) fn by_hand(calc: Option<&El>) -> bool {
    calc.is_some_and(|c| c.get("calcMode") == Some("manual"))
}

/// Whether the only difference of the two is what an edit may change: that the workbook is calculated
/// when it is opened, and in one calculated by hand, that values wait.
pub(crate) fn same_settings(old: &El, new: &El) -> bool {
    let hand = by_hand(Some(old));
    let rest = |e: &El| {
        let mut e = e.clone();
        (e.attrs).retain(|(k, _)| k != "fullCalcOnLoad" && !(hand && k == "calcCompleted"));
        let mut out = String::new();
        xml::write_el(&e, &mut out);
        out
    };
    rest(old) == rest(new)
}

impl Workbook {
    /// The workbook is calculated by hand.
    pub(super) fn calculates_by_hand(&mut self) -> EResult<bool> {
        Ok(by_hand(self.doc(WORKBOOK)?.root.child("calcPr")))
    }

    /// Values wait for a calculation.
    pub(super) fn values_wait(&mut self) -> EResult<bool> {
        let calc = self.doc(WORKBOOK)?.root.child("calcPr");
        Ok(calc.is_some_and(|c| is_off(c, "calcCompleted")))
    }

    /// Says in the file whether values wait.
    pub(super) fn set_values_wait(&mut self, wait: bool) -> EResult<()> {
        if self.values_wait()? == wait {
            return Ok(());
        }
        if let Some(calc) = self.doc(WORKBOOK)?.root.child_mut("calcPr") {
            match wait {
                true => calc.set("calcCompleted", "0"),
                false => calc.remove("calcCompleted"),
            }
            self.touch(WORKBOOK);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "manual_tests.rs"]
mod tests;
