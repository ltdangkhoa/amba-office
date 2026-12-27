use std::fmt;

use crate::lock::LockError;
use crate::older::offcrypto::Format;
use crate::{held, Holder, Version};

/// The step at which a [`SessionError::Failed`] operation stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Stage {
    /// Taking the file's lock.
    Lock,
    /// Reading the file.
    Read,
    /// Recording the revision.
    Record,
    /// Writing the file.
    Write,
}

/// Why the session did not do what it was asked. After any of these the file is unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SessionError {
    /// The file is not in the state the change was made for. Read it again.
    #[non_exhaustive]
    Conflict {
        /// The file's version now, when known.
        current: Option<Version>,
        /// What differs, for a log.
        reason: String,
    },
    /// Someone else is working on the file. Keep the input and try again later.
    #[non_exhaustive]
    Busy {
        /// Who. [`Holder::is_another_program`] tells a file that is open in another program,
        /// which happens on Windows, from one that is being written or worked on.
        holder: Holder,
    },
    /// The change itself is refused. Trying again will not help.
    #[non_exhaustive]
    Invalid {
        /// A stable code to choose a message by.
        code: String,
        /// The reason in English.
        message: String,
        /// The numbers, when the file is over one of the [`Limits`](crate::Limits).
        over: Option<OverLimit>,
    },
    /// The disk or the revision store failed. Trying again is safe.
    #[non_exhaustive]
    Failed {
        /// Where it stopped.
        stage: Stage,
        /// The reason in English.
        message: String,
    },
    /// The file or the revision does not exist.
    NotFound,
    /// The file cannot be opened: it has a password, or it is damaged or not supported.
    Open(OpenError),
    /// The search was stopped with [`Session::cancel_find`](crate::Session::cancel_find), or the
    /// read with [`Session::cancel_reads`](crate::Session::cancel_reads).
    Cancelled,
}

/// How far a file is over a limit: in bytes, pages or slides, as the limit counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct OverLimit {
    /// The limit.
    pub max: u64,
    /// What the file has, when it was counted to its end or declares it.
    pub found: Option<u64>,
}

impl SessionError {
    /// The file is over a limit.
    pub(crate) fn over(
        code: &str,
        message: impl Into<String>,
        max: u64,
        found: Option<u64>,
    ) -> SessionError {
        SessionError::Invalid {
            code: code.into(),
            message: message.into(),
            over: Some(OverLimit { max, found }),
        }
    }

    /// The file is no longer in the expected state.
    pub fn conflict(current: Option<Version>, reason: impl Into<String>) -> SessionError {
        SessionError::Conflict {
            current,
            reason: reason.into(),
        }
    }

    /// `holder` is working on the file.
    pub fn busy(holder: Holder) -> SessionError {
        SessionError::Busy { holder }
    }

    /// The change is refused.
    pub fn invalid(code: impl Into<String>, message: impl Into<String>) -> SessionError {
        SessionError::Invalid {
            code: code.into(),
            message: message.into(),
            over: None,
        }
    }

    /// Something outside the change failed at `stage`.
    pub fn failed(stage: Stage, message: impl Into<String>) -> SessionError {
        SessionError::Failed {
            stage,
            message: message.into(),
        }
    }
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SessionError::Conflict { reason, .. } => write!(f, "the file changed: {reason}"),
            SessionError::Busy { holder } if holder.is_another_program() => {
                f.write_str("another program has the file open")
            }
            SessionError::Busy {
                holder: Holder {
                    label: Some(who), ..
                },
            } => write!(f, "{who} is working on the file"),
            SessionError::Busy { .. } => f.write_str("the file is busy"),
            // The engine's own texts may start with their code.
            SessionError::Invalid { code, message, .. } if message.starts_with(code) => {
                f.write_str(message)
            }
            SessionError::Invalid { code, message, .. } => write!(f, "{code}: {message}"),
            SessionError::Failed { message, .. } => f.write_str(message),
            SessionError::NotFound => f.write_str("not found"),
            SessionError::Open(e) => e.fmt(f),
            SessionError::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl std::error::Error for SessionError {}

/// A lock not freed in time is [`SessionError::Busy`]. A lock this thread already holds is a bug
/// in the caller, which waiting would not solve: [`SessionError::Failed`].
impl From<LockError> for SessionError {
    fn from(e: LockError) -> SessionError {
        match e {
            LockError::TimedOut(_) => SessionError::busy(Holder::default()),
            LockError::SameThread(_) => SessionError::failed(Stage::Lock, e.to_string()),
        }
    }
}

impl From<OpenError> for SessionError {
    fn from(e: OpenError) -> SessionError {
        SessionError::Open(e)
    }
}

/// A file that could not be read.
pub(crate) fn read_error(e: std::io::Error) -> SessionError {
    if e.kind() == std::io::ErrorKind::NotFound {
        SessionError::NotFound
    } else if held::refuses_sharing(&e) {
        held::busy()
    } else {
        SessionError::failed(Stage::Read, e.to_string())
    }
}

/// Why a [`RevisionStore`](crate::RevisionStore) failed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum StoreError {
    /// There is no such revision.
    NotFound,
    /// The revision is there but its bytes are not the ones recorded.
    Damaged,
    /// Anything else, with the reason in English.
    Failed(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::NotFound => f.write_str("no such revision"),
            StoreError::Damaged => f.write_str("the revision is damaged"),
            StoreError::Failed(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for StoreError {}

/// Why a file could not be opened ([`crate::legacy_sheet`], [`crate::unlock`]).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum OpenError {
    /// The file has a password and nobody has unlocked it. Ask for the password, then call
    /// [`crate::unlock::try_password`].
    Locked(Format),
    /// The same for an encrypted `.xlsx`, `.docx`, `.pptx` or `.xlsb` file.
    LockedPackage,
    /// The file or the password is refused, with a stable code to choose a message by.
    #[non_exhaustive]
    Refused {
        /// The code, such as `ods_flat_xml` or `crypto_wrong_password`.
        code: &'static str,
        /// The reason in English.
        message: String,
    },
    /// The file could not be read, with the reason in English.
    Unreadable(String),
}

impl OpenError {
    pub(crate) fn refused(code: &'static str, e: impl fmt::Display) -> OpenError {
        OpenError::Refused {
            code,
            message: e.to_string(),
        }
    }

    /// The stable code; `None` for [`Unreadable`](OpenError::Unreadable).
    pub fn code(&self) -> Option<&'static str> {
        match self {
            OpenError::Locked(Format::Xls) => Some("xls_encrypted"),
            OpenError::Locked(Format::Doc) => Some("doc_encrypted"),
            OpenError::Locked(Format::Ppt) => Some("ppt_encrypted"),
            OpenError::LockedPackage => Some("package_encrypted"),
            OpenError::Refused { code, .. } => Some(code),
            OpenError::Unreadable(_) => None,
        }
    }
}

/// `<code>: <reason>`, or the reason alone when there is no code.
impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(code) = self.code() {
            write!(f, "{code}: ")?;
        }
        match self {
            OpenError::Locked(_) | OpenError::LockedPackage => {
                f.write_str("the file has a password, unlock it first")
            }
            OpenError::Refused { message, .. } | OpenError::Unreadable(message) => {
                f.write_str(message)
            }
        }
    }
}

impl std::error::Error for OpenError {}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn a_lock_timeout_is_busy_and_a_relock_is_a_failure() {
        let p = PathBuf::from("a.xlsx");
        assert_eq!(
            SessionError::from(LockError::TimedOut(p.clone())),
            SessionError::busy(Holder::default())
        );
        assert!(matches!(
            SessionError::from(LockError::SameThread(p)),
            SessionError::Failed {
                stage: Stage::Lock,
                ..
            }
        ));
    }

    #[test]
    fn a_file_open_in_another_program_is_told_from_another_write_and_an_agent() {
        let said = |holder| {
            let e = SessionError::busy(holder);
            let SessionError::Busy { holder } = &e else {
                unreachable!()
            };
            (holder.is_another_program(), e.to_string())
        };
        assert_eq!(
            said(Holder::another_program()),
            (true, "another program has the file open".into())
        );
        assert_eq!(said(Holder::default()), (false, "the file is busy".into()));
        // The label is for people and decides nothing.
        assert_eq!(
            said(Holder::named("another program")),
            (false, "another program is working on the file".into())
        );
        // What the session itself says after the wait.
        assert_eq!(held::busy(), SessionError::busy(Holder::another_program()));
    }

    #[test]
    fn open_errors_start_with_their_code() {
        assert!(OpenError::Locked(Format::Doc)
            .to_string()
            .starts_with("doc_encrypted: "));
        assert_eq!(
            OpenError::refused("ods_flat_xml", "flat").to_string(),
            "ods_flat_xml: flat"
        );
        assert_eq!(
            OpenError::Unreadable("no such file".into()).to_string(),
            "no such file"
        );
    }
}
