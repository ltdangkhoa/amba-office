//! Copies of older documents and decks: [`Session::copy_as_docx`] and [`Session::copy_as_pptx`].

use crate::xlsx_copy::source_of;
use crate::{
    deck, document, CopyOptions, Precondition, Session, SessionError, Target, WriteMeta,
    WriteOutcome,
};

impl Session {
    /// Saves a copy of `from`, a `.doc` file, as the `.docx` file `to`.
    ///
    /// The rules are those of [`copy_as_xlsx`](Session::copy_as_xlsx): `from` is only read, a file
    /// that is at `to` is a [`Conflict`](SessionError::Conflict) and stays as it is, a password is
    /// lost only with [`CopyOptions::unprotected`], and after an error there is no new file. A file
    /// that is there is seen before the work, so a caller may try one name after another.
    pub fn copy_as_docx(
        &self,
        from: &Target,
        to: &Target,
        o: CopyOptions,
        m: &WriteMeta<'_>,
    ) -> Result<WriteOutcome, SessionError> {
        let (_, bytes) = source_of(from, to, &["doc"], "docx", o)?;
        let docx = document::package_of(&from.path, bytes)?;
        self.replace(to, docx, &Precondition::MustNotExist, m)
    }

    /// Saves a copy of `from`, a `.ppt` file, as the `.pptx` file `to`, by the rules of
    /// [`copy_as_docx`](Session::copy_as_docx).
    pub fn copy_as_pptx(
        &self,
        from: &Target,
        to: &Target,
        o: CopyOptions,
        m: &WriteMeta<'_>,
    ) -> Result<WriteOutcome, SessionError> {
        let (_, bytes) = source_of(from, to, &["ppt"], "pptx", o)?;
        let pptx = deck::package_of(&from.path, bytes)?;
        self.replace(to, pptx, &Precondition::MustNotExist, m)
    }
}

#[cfg(test)]
#[path = "newer_copy_tests.rs"]
mod tests;
