//! The number check: the saved results of the formulas against a fresh calculation.

use amba_office::xlsx::number_check::NumberCheck;
use amba_office_session::{Actor, Version, WriteMeta};
use serde::Serialize;

use crate::changes::Saved;
use crate::edits::{writing, TOOL};
use crate::{blocking, App, Office, Result};

/// What a check found. Nothing was written.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Checked {
    /// The version that was checked: values are taken over on this one.
    pub file_version: String,
    #[serde(flatten)]
    pub check: NumberCheck,
}

pub fn check(s: &Office, id: &str) -> Result<Checked> {
    let done = s.session.check_numbers(&s.files.target(id)?.path)?;
    Ok(Checked {
        file_version: done.version.to_string(),
        check: done.check,
    })
}

/// Saves the calculated results of `cells` (`Sheet!A1`), or of every cell that differs when
/// there are none.
pub fn accept(s: &Office, id: &str, cells: &[String], base: &str) -> Result<Saved> {
    let t = s.files.writable(id)?;
    let base = Version::from(base);
    let out = writing(s, &t, &base, || {
        let meta = WriteMeta::new(&Actor::Owner, TOOL);
        s.session.accept_recalculated(&t, cells, &base, &meta)
    })?;
    Ok(Saved::from(&out))
}

#[tauri::command(async, rename = "check_numbers")]
pub async fn check_numbers_command(app: App<'_>, id: String) -> Result<Checked> {
    blocking(app, move |s| check(s, &id)).await
}

#[tauri::command(async, rename = "accept_numbers")]
pub async fn accept_numbers_command(
    app: App<'_>,
    id: String,
    cells: Vec<String>,
    base: String,
) -> Result<Saved> {
    blocking(app, move |s| accept(s, &id, &cells, &base)).await
}
