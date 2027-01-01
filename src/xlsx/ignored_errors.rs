//! `<ignoredErrors>`: the cells for which a spreadsheet draws no error mark. Here, those whose text
//! reads as a number and is meant as a text ([`crate::xlsx::ops::Op::IgnoreNumberText`]).

use crate::verifier::xml::{El, Node};

use super::objects::AFTER_CF;
use super::{insert_ordered, parse_range, EResult, Workbook};

const NUMBER_TEXT: &str = "numberStoredAsText";

impl Workbook {
    /// Adds `range` to the cells of worksheet `part` whose numbers stored as text are not marked.
    pub fn ignore_number_text(&mut self, part: &str, range: &str) -> EResult<()> {
        let range = range.trim().replace('$', "").to_ascii_uppercase();
        parse_range(&range)?;
        let d = self.doc(part)?;
        if d.root.child("ignoredErrors").is_none() {
            let at = AFTER_CF.iter().position(|n| *n == "ignoredErrors");
            let after = at.map_or(AFTER_CF, |i| &AFTER_CF[i + 1..]);
            insert_ordered(&mut d.root, El::new("ignoredErrors"), after);
        }
        let all = d.root.child_mut("ignoredErrors").expect("just added");
        // An entry for this alone takes the range; one that ignores more stays as it is.
        let own = all.children.iter_mut().find_map(|n| match n {
            Node::El(e) if e.local() == "ignoredError" && only_number_text(e) => Some(e),
            _ => None,
        });
        match own {
            Some(e) => {
                let old = e.get("sqref").unwrap_or_default().to_string();
                if !old.split_whitespace().any(|r| r == range) {
                    e.set("sqref", format!("{old} {range}").trim());
                }
            }
            None => insert_ordered(
                all,
                El::new("ignoredError")
                    .with_attr("sqref", &range)
                    .with_attr(NUMBER_TEXT, "1"),
                &["extLst"],
            ),
        }
        self.touch(part);
        Ok(())
    }
}

/// Whether `e` ignores numbers stored as text and nothing else.
fn only_number_text(e: &El) -> bool {
    let on = |v: &str| matches!(v, "1" | "true");
    e.get(NUMBER_TEXT).is_some_and(on)
        && [
            "evalError",
            "twoDigitTextYear",
            "formula",
            "formulaRange",
            "unlockedFormula",
            "emptyCellReference",
            "listDataValidation",
            "calculatedColumn",
        ]
        .iter()
        .all(|a| !e.get(a).is_some_and(on))
}

#[cfg(test)]
#[path = "ignored_errors_tests.rs"]
mod tests;
