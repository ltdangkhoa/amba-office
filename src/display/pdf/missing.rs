//! The scripts a PDF draws as `.notdef` (no loaded face covers them), handed to the caller of
//! an export through a per-thread collector (TASK-871).

use std::cell::RefCell;
use std::collections::BTreeSet;

thread_local! {
    static MISSING: RefCell<Option<BTreeSet<&'static str>>> = const { RefCell::new(None) };
}

/// Runs `f` and returns, with its result, the scripts that every [`super::render_pdf`] call it made
/// on this thread drew as `.notdef` because no loaded face covers them (names of
/// [`crate::text::script_name`]: `japanese`, `korean`, `cjk`, `thai`, `arabic`, …), sorted.
/// Exports call it around the whole document so the UI can name the missing fonts.
pub fn collect_missing_scripts<R>(f: impl FnOnce() -> R) -> (R, Vec<String>) {
    let outer = MISSING.with(|m| m.borrow_mut().replace(BTreeSet::new()));
    let out = f();
    let found = MISSING.with(|m| {
        let mut slot = m.borrow_mut();
        let found = slot.take().unwrap_or_default();
        if let Some(mut outer) = outer {
            outer.extend(found.iter().copied());
            *slot = Some(outer);
        }
        found
    });
    (out, found.into_iter().map(String::from).collect())
}

/// Adds the missing scripts of one PDF to the active collector, if any.
pub(super) fn record(found: &BTreeSet<&'static str>) {
    MISSING.with(|m| {
        if let Some(set) = m.borrow_mut().as_mut() {
            set.extend(found.iter().copied());
        }
    });
}
