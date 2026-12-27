//! Pivot tables: which ones a file has, the fields of one, a new one, a change and a refresh.
//!
//! A refusal of the engine reaches the page with its code and values (`OfficeError`), so that the
//! page words it in the person's language.

use amba_office::xlsx::pivot::{PivotInfo, PivotPanel, PivotWrite};
use amba_office_session::plan_pivots::{
    check_format, create_pivot_op, created_pivot, edit_pivot_op, pivots_supported,
    refresh_pivot_op, PivotCreateInput, PivotEditInput,
};
use amba_office_session::Version;
use serde::Serialize;

use crate::changes::{apply, Saved};
use crate::error::OfficeError;
use crate::views::package;
use crate::{blocking, App, Office, Result};

/// The pivots of a file as of `file_version`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pivots {
    pub file_version: String,
    pub pivots: Vec<PivotInfo>,
}

/// What the field panel shows of a pivot as of `file_version`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fields {
    pub file_version: String,
    pub panel: PivotPanel,
}

/// A new pivot that is on the disk.
#[derive(Debug, Clone, Serialize)]
pub struct Created {
    #[serde(flatten)]
    pub saved: Saved,
    pub sheet: String,
    pub name: String,
}

/// Every pivot of the file. Only the newer formats have any that are read.
pub fn list(s: &Office, id: &str) -> Result<Pivots> {
    let path = s.files.target(id)?.path;
    if !pivots_supported(&path) {
        let version = Version::of_file(&path);
        let version = version.map_err(|e| OfficeError::failed("read", e.to_string()))?;
        return Ok(Pivots {
            file_version: version.to_string(),
            pivots: Vec::new(),
        });
    }
    let (version, mut wb) = package(&path)?;
    let pivots = wb.pivot_list();
    Ok(Pivots {
        file_version: version.to_string(),
        pivots: pivots.map_err(|e| OfficeError::failed("read", e))?,
    })
}

pub fn fields(s: &Office, id: &str, sheet: &str, name: &str) -> Result<Fields> {
    let path = s.files.target(id)?.path;
    check_format(&path, PivotWrite::Edit)?;
    let (version, mut wb) = package(&path)?;
    let panel = wb.pivot_panel(sheet, name);
    Ok(Fields {
        file_version: version.to_string(),
        panel: panel.map_err(|e| OfficeError::invalid("edit", e))?,
    })
}

pub fn create(s: &Office, id: &str, input: &PivotCreateInput, base: &str) -> Result<Created> {
    let op = create_pivot_op(&s.files.target(id)?.path, input)?;
    let out = apply(s, id, &[op], base)?;
    let (sheet, name) = created_pivot(&out.report.applied).unwrap_or_default();
    Ok(Created {
        saved: Saved::from(&out),
        sheet,
        name,
    })
}

pub fn edit(s: &Office, id: &str, input: &PivotEditInput, base: &str) -> Result<Saved> {
    let op = edit_pivot_op(&s.files.target(id)?.path, input)?;
    Ok(Saved::from(&apply(s, id, &[op], base)?))
}

/// Computes the pivot `name` of `sheet` again, or without a name every one of the sheet, or
/// without a sheet every one of the file.
pub fn refresh(s: &Office, id: &str, sheet: &str, name: Option<&str>, base: &str) -> Result<Saved> {
    let op = refresh_pivot_op(&s.files.target(id)?.path, sheet, name)?;
    Ok(Saved::from(&apply(s, id, &[op], base)?))
}

#[tauri::command(async, rename = "pivots")]
pub async fn pivots_command(app: App<'_>, id: String) -> Result<Pivots> {
    blocking(app, move |s| list(s, &id)).await
}

#[tauri::command(async, rename = "pivot_fields")]
pub async fn pivot_fields_command(
    app: App<'_>,
    id: String,
    sheet: String,
    name: String,
) -> Result<Fields> {
    blocking(app, move |s| fields(s, &id, &sheet, &name)).await
}

#[tauri::command(async, rename = "create_pivot")]
pub async fn create_pivot_command(
    app: App<'_>,
    id: String,
    pivot: PivotCreateInput,
    base: String,
) -> Result<Created> {
    blocking(app, move |s| create(s, &id, &pivot, &base)).await
}

#[tauri::command(async, rename = "edit_pivot")]
pub async fn edit_pivot_command(
    app: App<'_>,
    id: String,
    pivot: PivotEditInput,
    base: String,
) -> Result<Saved> {
    blocking(app, move |s| edit(s, &id, &pivot, &base)).await
}

#[tauri::command(async, rename = "refresh_pivot")]
pub async fn refresh_pivot_command(
    app: App<'_>,
    id: String,
    sheet: String,
    name: Option<String>,
    base: String,
) -> Result<Saved> {
    blocking(app, move |s| {
        refresh(s, &id, &sheet, name.as_deref(), &base)
    })
    .await
}
