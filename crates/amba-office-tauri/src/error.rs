//! What the page reads when something was refused or failed.

use std::collections::BTreeMap;

use amba_office::docx::para_edit::ParaRefusal;
use amba_office::xlsx::pivot::PivotRefusal;
use amba_office_session::{DocumentEditError, OpenError, SessionError, Stage};
use serde::Serialize;

/// The ways a call fails, in the words `amba-office-render` and `amba-office-vue` read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub enum Kind {
    /// The file changed: read it again.
    Conflict,
    /// Another write is going on, or another program has the file open. The `code` says which.
    Busy,
    /// A document has something there that the edit does not change: a field, a note and the
    /// like. The `reason` says what.
    Refused,
    /// Refused. Trying again does not help.
    Invalid,
    /// The disk failed. Trying again is safe.
    Failed,
}

/// Why a call failed. After any of these the file is unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct OfficeError {
    pub kind: Kind,
    /// The page chooses its text by this.
    pub code: String,
    /// The reason in English. A refused binary save starts with its code.
    pub message: String,
    /// The file's version now, for a conflict.
    pub current_version: Option<String>,
    /// The values the sentence for the `code` names: those of a refused pivot, or `max` and `found` of
    /// a file over a limit (bytes, pages or slides; `found` only when it is known).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<BTreeMap<String, String>>,
    /// Why an edit of a document was [`Refused`](Kind::Refused). Its fields stand beside `code`.
    #[serde(flatten)]
    pub refusal: Option<Box<Refusal>>,
}

/// Why a document does not take an edit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Refusal {
    /// The `code`, under the name the document editor reads.
    pub reason: String,
    /// The rule behind it, for logs. Not for people.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl OfficeError {
    fn new(kind: Kind, code: impl Into<String>, message: impl Into<String>) -> OfficeError {
        OfficeError {
            kind,
            code: code.into(),
            message: message.into(),
            current_version: None,
            params: None,
            refusal: None,
        }
    }

    pub fn invalid(code: impl Into<String>, message: impl Into<String>) -> OfficeError {
        OfficeError::new(Kind::Invalid, code, message)
    }

    pub fn failed(code: impl Into<String>, message: impl Into<String>) -> OfficeError {
        OfficeError::new(Kind::Failed, code, message)
    }

    pub fn refused(
        code: impl Into<String>,
        message: impl Into<String>,
        detail: Option<String>,
    ) -> OfficeError {
        let reason: String = code.into();
        OfficeError {
            refusal: Some(Box::new(Refusal {
                reason: reason.clone(),
                detail,
            })),
            ..OfficeError::new(Kind::Refused, reason, message)
        }
    }
}

/// The values of the sentence that says why a pivot was not written.
fn values_of(refusal: &PivotRefusal) -> BTreeMap<String, String> {
    let values = refusal.params().into_iter();
    values.map(|(k, v)| (k.into(), v.into())).collect()
}

impl From<SessionError> for OfficeError {
    fn from(e: SessionError) -> OfficeError {
        let message = e.to_string();
        let new = |kind, code: &str| OfficeError::new(kind, code, message.clone());
        match e {
            SessionError::Conflict { current, .. } => OfficeError {
                current_version: current.map(|v| v.to_string()),
                ..new(Kind::Conflict, "conflict")
            },
            SessionError::Busy { holder, .. } if holder.is_another_program() => {
                new(Kind::Busy, "open_elsewhere")
            }
            SessionError::Busy { .. } => new(Kind::Busy, "busy"),
            SessionError::Invalid {
                code,
                over: Some(over),
                ..
            } => {
                let max = ("max".to_string(), over.max.to_string());
                let found = over.found.map(|n| ("found".to_string(), n.to_string()));
                OfficeError {
                    params: Some([max].into_iter().chain(found).collect()),
                    ..new(Kind::Invalid, &code)
                }
            }
            SessionError::Invalid { code, .. } => match PivotRefusal::read(&message) {
                Some((_, refusal)) => OfficeError {
                    params: Some(values_of(&refusal)),
                    ..new(Kind::Invalid, refusal.code())
                },
                None => new(Kind::Invalid, &code),
            },
            SessionError::Failed { stage, .. } => new(
                Kind::Failed,
                match stage {
                    Stage::Read => "read",
                    Stage::Record => "record",
                    Stage::Write => "write",
                    _ => "internal",
                },
            ),
            SessionError::NotFound => new(Kind::Failed, "not_found"),
            SessionError::Open(OpenError::Locked(_) | OpenError::LockedPackage) => {
                new(Kind::Invalid, "password")
            }
            SessionError::Open(e) => new(Kind::Failed, e.code().unwrap_or("unreadable")),
            SessionError::Cancelled => new(Kind::Failed, "cancelled"),
            _ => new(Kind::Failed, "internal"),
        }
    }
}

impl From<ParaRefusal> for OfficeError {
    fn from(r: ParaRefusal) -> OfficeError {
        OfficeError::refused(r.code(), r.message(), r.detail().map(Into::into))
    }
}

impl From<DocumentEditError> for OfficeError {
    fn from(e: DocumentEditError) -> OfficeError {
        match e {
            DocumentEditError::Refused(r) => r.into(),
            DocumentEditError::Session(e) => e.into(),
            e => OfficeError::failed("edit", e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use amba_office_session::Holder;

    #[test]
    fn a_file_open_in_another_program_has_a_code_of_its_own() {
        for (holder, code) in [
            (Holder::another_program(), "open_elsewhere"),
            (Holder::named("another program"), "busy"),
            (Holder::default(), "busy"),
        ] {
            let e = OfficeError::from(SessionError::busy(holder));
            assert_eq!((e.kind, &*e.code), (Kind::Busy, code));
        }
    }
}
