//! A copy of an older spreadsheet or a delimited file as `.xlsx` ([`Session::copy_as_xlsx`]), and of a
//! delimited file as `.ods` ([`Session::copy_as_ods`]).

use amba_office::delimited::{self, Typing};
use amba_office::numfmt::{DateOrder, NumberLocale};

use crate::csv_view;
use crate::error::read_error;
use crate::held::there;
use crate::older;
use crate::write::{exists, unprotected};
use crate::{
    legacy_sheet, unlock, Precondition, Session, SessionError, Stage, Target, Version, WriteMeta,
    WriteOutcome, MAX_ROWS,
};

/// How [`Session::copy_as_xlsx`], [`copy_as_docx`](Session::copy_as_docx) and
/// [`copy_as_pptx`](Session::copy_as_pptx) make their copy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct CopyOptions {
    /// The person agreed that the copy of a file with a password has none.
    pub unprotected: bool,
    /// The signs that numbers and dates in a delimited file are read by. `None`: only plain numbers
    /// (`1234.5`) and ISO dates become values, the rest stays text.
    pub numbers: Option<NumberLocale>,
}

impl CopyOptions {
    /// With these [`numbers`](CopyOptions::numbers).
    pub fn with_numbers(mut self, numbers: Option<NumberLocale>) -> Self {
        self.numbers = numbers;
        self
    }

    /// With [`unprotected`](CopyOptions::unprotected) on or off.
    pub fn with_unprotected(mut self, unprotected: bool) -> Self {
        self.unprotected = unprotected;
        self
    }
}

/// A finished copy.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct XlsxCopy {
    /// The write of the new file.
    pub written: WriteOutcome,
    /// The original has macros. The copy has none.
    pub macros_dropped: bool,
}

fn ext(t: &Target) -> String {
    let e = t.path.extension().and_then(|e| e.to_str()).unwrap_or("");
    e.to_ascii_lowercase()
}

/// The type and the bytes of `from` for a copy of type `made` at `to`: `from` is of one of the
/// types `sources`, nothing is at `to`, and a file with a password is unlocked and may lose it.
pub(crate) fn source_of(
    from: &Target,
    to: &Target,
    sources: &[&str],
    made: &str,
    o: CopyOptions,
) -> Result<(String, Vec<u8>), SessionError> {
    let unsupported = |message: String| Err(SessionError::invalid("unsupported_type", message));
    let source = ext(from);
    if !sources.contains(&source.as_str()) {
        let sources: Vec<String> = sources.iter().map(|s| format!(".{s}")).collect();
        let sources = match sources.split_last() {
            Some((last, more)) if !more.is_empty() => format!("{} and {last}", more.join(", ")),
            _ => sources.concat(),
        };
        return unsupported(format!(
            "only {sources} files are copied as .{made}, not .{source}"
        ));
    }
    if ext(to) != made {
        return unsupported(format!("the copy is a .{made} file, not .{}", ext(to)));
    }
    // Before the work. The write asks again, with the file's lock held.
    if to.path.symlink_metadata().is_ok() {
        return Err(exists(Version::of_file(&to.path).ok()));
    }
    // Without the lock: a writer replaces a file in one step, so this is one whole version.
    let bytes = there(|| std::fs::read(&from.path)).map_err(read_error)?;
    older::readable(&bytes)?;
    if unlock::is_protected(&bytes) {
        if !o.unprotected && unlock::has_chosen_password(&bytes) {
            return Err(unprotected("the copy will have no password"));
        }
        unlock::plain(&bytes)?;
    }
    Ok((source, bytes))
}

impl Session {
    /// Saves a copy of `from`, an `.xls`, `.xlsb` or `.ods` file, as the `.xlsx` file `to`.
    ///
    /// `to` must not exist yet: a file that is there is a [`Conflict`](SessionError::Conflict) and
    /// stays as it is. `from` is only read. After an error there is no new file.
    ///
    /// The copy of a file with a password has no password, so it is refused with the code
    /// `crypto_copy_unprotected` until [`CopyOptions::unprotected`] says that this is wanted. The
    /// file must also be unlocked ([`crate::unlock`]).
    pub fn copy_as_xlsx(
        &self,
        from: &Target,
        to: &Target,
        o: CopyOptions,
        m: &WriteMeta<'_>,
    ) -> Result<XlsxCopy, SessionError> {
        let sources = ["xls", "xlsb", "ods", "csv", "tsv"];
        let (source, bytes) = source_of(from, to, &sources, "xlsx", o)?;
        let (xlsx, macros_dropped) = match source.as_str() {
            "csv" | "tsv" => {
                let view = self.typed_view(from, bytes, o.numbers)?;
                (delimited::to_xlsx(&view).map_err(not_read)?, false)
            }
            _ => legacy_sheet::convert(&source, &bytes)?,
        };
        let written = self.replace(to, xlsx, &Precondition::MustNotExist, m)?;
        Ok(XlsxCopy {
            written,
            macros_dropped,
        })
    }

    /// Saves `from`, a `.csv` or `.tsv` file, as the new `.ods` file `to`, with values, dates and column
    /// widths as [`copy_as_xlsx`](Session::copy_as_xlsx) makes them.
    ///
    /// `to` must not exist yet: a file that is there is a [`Conflict`](SessionError::Conflict) and
    /// stays as it is. `from` is only read. After an error there is no new file.
    pub fn copy_as_ods(
        &self,
        from: &Target,
        to: &Target,
        o: CopyOptions,
        m: &WriteMeta<'_>,
    ) -> Result<WriteOutcome, SessionError> {
        let (_, bytes) = source_of(from, to, &["csv", "tsv"], "ods", o)?;
        let view = self.typed_view(from, bytes, o.numbers)?;
        let ods = delimited::to_ods(&view, None).map_err(not_read)?;
        self.replace(to, ods, &Precondition::MustNotExist, m)
    }

    /// The delimited `bytes` of `from` with the values that a workbook made of it has.
    fn typed_view(
        &self,
        from: &Target,
        bytes: Vec<u8>,
        numbers: Option<NumberLocale>,
    ) -> Result<csv_view::CsvView, SessionError> {
        csv_view::check_size(&from.path, self.limits().csv_bytes)?;
        let mut typing = Typing::plain();
        if let Some(n) = numbers {
            typing.decimal = n.decimal();
            typing.thousands = n.group();
            typing.dates = match n.date_order() {
                DateOrder::Dmy => delimited::DateOrder::Dmy,
                DateOrder::Mdy => delimited::DateOrder::Mdy,
                DateOrder::Ymd => delimited::DateOrder::IsoOnly,
            };
        }
        let o = self.views().choices.options(&from.path).with_typing(typing);
        let view = csv_view::CsvView::open(bytes, &o);
        if view.cuts_columns() || view.row_count() > MAX_ROWS {
            return Err(SessionError::invalid(
                "too_large_for_xlsx",
                "a sheet has 1,048,576 rows and 16,384 columns, the file has more",
            ));
        }
        Ok(view)
    }
}

fn not_read(e: impl ToString) -> SessionError {
    SessionError::failed(Stage::Read, e.to_string())
}

#[cfg(test)]
#[path = "xlsx_copy_tests.rs"]
mod tests;
