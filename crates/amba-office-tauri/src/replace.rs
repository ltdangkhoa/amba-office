//! Find and replace: `.xlsx`, `.xlsm` and delimited text files only, which is asked before anything else.

use amba_office::numfmt::Locale;
use amba_office::xlsx::replace::Options;
use amba_office_session::plan_replace::{
    check_replaceable, plan_replace, replace_matches, ReplaceAsk, ReplaceMatches,
};
use amba_office_session::{SessionError, TextEdit};
use serde::{Deserialize, Serialize};

use crate::changes::{change, Saved};
use crate::views::Cell;
use crate::{blocking, text, App, Office, Result};

/// What to replace, and where.
#[derive(Debug, Clone, Deserialize)]
pub struct Replace {
    pub find: String,
    pub with: String,
    pub options: Options,
    /// Only this cell of the shown sheet; `None`: every match.
    pub cell: Option<Cell>,
}

/// A replace that has ended.
#[derive(Debug, Clone, Serialize)]
pub struct Replaced {
    /// Without a revision when no cell changed: then nothing was written.
    #[serde(flatten)]
    pub saved: Saved,
    #[serde(flatten)]
    pub count: Count,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Count {
    pub replaced: usize,
    /// Formulas left alone because their new text would be none.
    pub skipped: usize,
    /// More cells match than one replace changes.
    pub capped: bool,
}

/// The cells a replace with the same options would visit.
pub fn matches(
    s: &Office,
    id: &str,
    sheet: &str,
    find: &str,
    options: &Options,
    locale: Locale,
) -> Result<ReplaceMatches> {
    let t = s.files.target(id)?;
    if text::is_text(&t.path) {
        return Ok(s.session.text_matches(&t, find, options)?);
    }
    check_replaceable(&t.path)?;
    s.session.with_workbook(&t, |wb| {
        Ok(replace_matches(wb, sheet, find, options, locale)?)
    })
}

pub fn replace(
    s: &Office,
    id: &str,
    sheet: &str,
    r: &Replace,
    base: &str,
    locale: Locale,
) -> Result<Replaced> {
    let path = s.files.target(id)?.path;
    if text::is_text(&path) {
        let edit = TextEdit::Replace {
            find: r.find.clone(),
            with: r.with.clone(),
            options: r.options,
            cell: r.cell.map(|c| (c.row, c.col)),
        };
        let out = text::edit(s, id, &[edit], base)?;
        let count = Count {
            replaced: out.replaced,
            ..Count::default()
        };
        let saved = Saved::from(&out.write);
        return Ok(Replaced { saved, count });
    }
    check_replaceable(&path)?;
    let ask = ReplaceAsk::new(sheet, &r.find, &r.with, &r.options)
        .with_cell(r.cell.map(|c| (c.row, c.col)));
    let mut nothing = None;
    let done = change(s, id, base, |wb| {
        let plan = plan_replace(wb, &ask, locale)?;
        let count = Count {
            replaced: plan.replaced,
            skipped: plan.skipped,
            capped: plan.capped,
        };
        if plan.ops.is_empty() {
            nothing = Some(count);
            // Ends the write before the file is touched.
            return Err(SessionError::invalid("nothing", "no cell changes"));
        }
        Ok((plan.ops, count))
    });
    if let Some(count) = nothing {
        let saved = Saved {
            file_version: base.to_string(),
            revision_id: None,
            recalculated: 0,
        };
        return Ok(Replaced { saved, count });
    }
    let (saved, count) = done?;
    Ok(Replaced { saved, count })
}

#[tauri::command(async, rename = "replace_find")]
pub async fn replace_find_command(
    app: App<'_>,
    id: String,
    sheet: String,
    find: String,
    options: Options,
    locale: Option<Locale>,
) -> Result<ReplaceMatches> {
    blocking(app, move |s| {
        matches(s, &id, &sheet, &find, &options, s.locale(locale))
    })
    .await
}

#[tauri::command(async, rename = "replace")]
pub async fn replace_command(
    app: App<'_>,
    id: String,
    sheet: String,
    replace: Replace,
    base: String,
    locale: Option<Locale>,
) -> Result<Replaced> {
    blocking(app, move |s| {
        self::replace(s, &id, &sheet, &replace, &base, s.locale(locale))
    })
    .await
}
