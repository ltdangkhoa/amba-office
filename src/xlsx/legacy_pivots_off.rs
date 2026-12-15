//! Without the `legacy` feature no binary converter writes a pivot list into a twin, so an
//! xlsx has no legacy pivots to describe or move.

use crate::verifier::refs::RefEdit;
use serde_json::Value;

use super::{EResult, Workbook};

impl Workbook {
    /// No legacy pivots without the `legacy` feature.
    pub(super) fn describe_legacy_pivots(&mut self) -> EResult<Vec<Value>> {
        Ok(Vec::new())
    }

    /// Nothing to move without the `legacy` feature.
    pub(super) fn move_legacy_pivots(&mut self, _edit: &RefEdit) -> EResult<()> {
        Ok(())
    }
}
