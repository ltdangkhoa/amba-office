//! What the edits of [`document_text`](crate::document_text),
//! [`document_format`](crate::document_format), [`document_objects`](crate::document_objects) and
//! [`document_review`](crate::document_review) share: the answer, the error, and the one way to
//! [`Session::edit_document`].

use std::fmt;

use amba_office::docx::para_edit::{ParaError, ParaRefusal};
use amba_office::edit_docx::DocEdited;

use crate::{
    DocumentOptions, DocumentOutcome, Precondition, Session, SessionError, Target, WriteMeta,
};

/// An edit of a document, saved.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct DocumentEdit<T> {
    /// The write.
    pub document: DocumentOutcome,
    /// What the edit says of itself, such as where the caret goes. It serializes to JSON in camel
    /// case.
    pub done: T,
}

/// Why a document was not edited, or not read. The file is unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DocumentEditError {
    /// The document has something there that this edit does not change, or the edit would change
    /// nothing. [`ParaRefusal::code`] names the reason.
    Refused(ParaRefusal),
    /// Anything else. An edit that cannot be made as asked is an
    /// [`Invalid`](SessionError::Invalid) with the code `edit`.
    Session(SessionError),
}

impl fmt::Display for DocumentEditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DocumentEditError::Refused(r) => f.write_str(r.message()),
            DocumentEditError::Session(e) => fmt::Display::fmt(e, f),
        }
    }
}

impl std::error::Error for DocumentEditError {}

impl From<SessionError> for DocumentEditError {
    fn from(e: SessionError) -> DocumentEditError {
        DocumentEditError::Session(e)
    }
}

impl From<ParaError> for DocumentEditError {
    fn from(e: ParaError) -> DocumentEditError {
        match e {
            ParaError::Refused(r) => DocumentEditError::Refused(r),
            ParaError::Failed(m) => DocumentEditError::Session(SessionError::invalid("edit", m)),
        }
    }
}

/// A refusal becomes an [`Invalid`](SessionError::Invalid) with its code and text.
impl From<DocumentEditError> for SessionError {
    fn from(e: DocumentEditError) -> SessionError {
        match e {
            DocumentEditError::Refused(r) => SessionError::invalid(r.code(), r.message()),
            DocumentEditError::Session(e) => e,
        }
    }
}

impl Session {
    /// Writes what the engine's `edit` makes of the document, and answers what it returns beside
    /// the package.
    pub(crate) fn write_document_edit<T: Default>(
        &self,
        t: &Target,
        base: &Precondition,
        o: DocumentOptions<'_>,
        m: &WriteMeta<'_>,
        edit: impl FnOnce(&[u8]) -> Result<(DocEdited, T), ParaError>,
    ) -> Result<DocumentEdit<T>, DocumentEditError> {
        let mut done = T::default();
        let mut refusal = None;
        let written = self.edit_document(t, base, o, m, |package| match edit(package) {
            Ok((edited, more)) => {
                done = more;
                Ok(edited)
            }
            Err(e) => {
                if let ParaError::Refused(r) = &e {
                    refusal = Some(*r);
                }
                Err(DocumentEditError::from(e).into())
            }
        });
        let document = written.map_err(|e| match refusal {
            Some(r) => DocumentEditError::Refused(r),
            None => DocumentEditError::Session(e),
        })?;
        Ok(DocumentEdit { document, done })
    }
}

#[cfg(test)]
#[path = "document_edit_tests.rs"]
mod tests;
