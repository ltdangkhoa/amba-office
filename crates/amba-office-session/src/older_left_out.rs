//! The older binary formats in a build without the feature `legacy`: refused, whatever is asked.
//!
//! Whether such a file has a password is not known here, so it counts as protected and is not written
//! over.

use amba_office::cfb::Compound;
use amba_office::clock::LocalTime;
use amba_office::edit::Edited;
use amba_office::gate::GateReport;
use amba_office::pptx::ops::DeckScope;
use amba_office::xlsx::ops::Op;
use amba_office::xlsx::{EResult, Workbook};

use crate::left_out::LeftOut;
use crate::OpenError;

const LEFT_OUT: LeftOut = LeftOut {
    code: "legacy_not_in_build",
    why: "this build does not read .xls, .xlsb, .doc and .ppt files (feature `legacy`)",
};

impl LeftOut {
    pub fn code(&self) -> &'static str {
        self.code
    }
}

/// Whether `bytes` are an `.xls`, `.doc` or `.ppt` file.
fn is_older(bytes: &[u8]) -> bool {
    const STREAMS: [&str; 4] = ["Workbook", "Book", "WordDocument", "PowerPoint Document"];
    crate::unlock::is_compound(bytes)
        && Compound::open(bytes, &Default::default())
            .is_ok_and(|file| STREAMS.iter().any(|s| file.contains(s)))
}

/// Refuses `bytes` when they are of a format this build does not read.
pub fn readable(bytes: &[u8]) -> Result<(), OpenError> {
    match is_older(bytes) {
        true => Err(OpenError::refused(LEFT_OUT.code, LEFT_OUT)),
        false => Ok(()),
    }
}

/// Why a file was not saved.
#[derive(Debug, Clone, PartialEq)]
pub struct SaveError {
    /// A stable code.
    pub code: &'static str,
    /// The reason in English.
    pub reason: String,
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.reason)
    }
}

impl std::error::Error for SaveError {}

fn not_saved() -> SaveError {
    SaveError {
        code: LEFT_OUT.code,
        reason: LEFT_OUT.why.into(),
    }
}

/// A saved `.xls`. There is none without the feature `legacy`.
#[non_exhaustive]
pub struct EditedXls {
    /// The file.
    pub bytes: Vec<u8>,
    /// The edit as it ran on the `.xlsx` form.
    pub twin: Edited,
    /// The check of that.
    pub gate: GateReport,
}

pub struct EditedPpt {
    pub bytes: Vec<u8>,
    pub scope: DeckScope,
}

pub fn edit_xls_at(
    _: &[u8],
    _: &[Op],
    _: Option<LocalTime>,
    _: impl FnOnce(&mut Workbook) -> EResult<()>,
    _: impl FnOnce(&mut Vec<u8>),
) -> Result<EditedXls, SaveError> {
    Err(not_saved())
}

pub fn edit_xlsb_at(
    _: &[u8],
    _: &[Op],
    _: Option<LocalTime>,
    _: impl FnOnce(&mut Workbook) -> EResult<()>,
    _: impl FnOnce(&mut Vec<u8>),
) -> Result<EditedXls, SaveError> {
    Err(not_saved())
}

pub fn edit_locked_xls_at(
    _: &[u8],
    key: &offcrypto::Key,
    _: &[Op],
    _: Option<LocalTime>,
    _: impl FnOnce(&mut Workbook) -> EResult<()>,
) -> Result<EditedXls, SaveError> {
    key.never()
}

pub fn edit_ppt_with(
    _: &[u8],
    _: impl FnOnce(&[u8]) -> EResult<(Vec<u8>, DeckScope)>,
    _: impl FnOnce(&mut Vec<u8>),
) -> Result<EditedPpt, SaveError> {
    Err(not_saved())
}

pub fn edit_locked_ppt_with(
    _: &[u8],
    key: &offcrypto::Key,
    _: impl FnOnce(&[u8]) -> EResult<(Vec<u8>, DeckScope)>,
) -> Result<EditedPpt, SaveError> {
    key.never()
}

pub mod offcrypto {
    use super::{is_older, LeftOut, LEFT_OUT};

    /// The kinds of older files that can have a password.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Format {
        /// Excel 97–2003 workbook.
        Xls,
        /// Word 97–2003 document.
        Doc,
        /// PowerPoint 97–2003 presentation.
        Ppt,
    }

    pub struct Lock {
        pub format: Format,
    }

    /// What a password unlocks. There is none without the feature `legacy`.
    #[derive(Debug, Clone)]
    pub struct Key(Never);

    #[derive(Debug, Clone, Copy)]
    enum Never {}

    impl Key {
        /// Whether nobody chose the password.
        pub fn is_default_password(&self) -> bool {
            self.never()
        }

        /// What a call with a key answers: there is no such call.
        pub(crate) fn never<T>(&self) -> T {
            match self.0 {}
        }

        /// Identifies the files this key opens.
        pub fn header_id(&self) -> [u8; 32] {
            self.never()
        }
    }

    pub struct Unlocked {
        pub key: Key,
    }

    #[derive(Debug)]
    pub enum CryptoError {
        NotEncrypted,
        LeftOut,
    }

    impl CryptoError {
        pub fn code(&self) -> &'static str {
            LEFT_OUT.code
        }
    }

    impl std::fmt::Display for CryptoError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            LeftOut::fmt(&LEFT_OUT, f)
        }
    }

    pub fn is_protected(bytes: &[u8]) -> bool {
        is_older(bytes)
    }

    pub fn lock_of(_: &[u8]) -> Option<Lock> {
        None
    }

    pub fn header_id(_: &[u8]) -> Option<[u8; 32]> {
        None
    }

    pub fn unlock_default(_: &[u8]) -> Option<Unlocked> {
        None
    }

    pub fn unlock(bytes: &[u8], _: &str) -> Result<Unlocked, CryptoError> {
        match is_older(bytes) {
            true => Err(CryptoError::LeftOut),
            false => Err(CryptoError::NotEncrypted),
        }
    }

    pub fn unlock_with(_: &[u8], key: &Key) -> Result<Vec<u8>, CryptoError> {
        key.never()
    }

    pub fn relock(_: &[u8], key: &Key) -> Result<Vec<u8>, CryptoError> {
        key.never()
    }
}

/// What a conversion says it lost.
pub struct Report {
    pub macros_dropped: bool,
}

pub struct Xlsx {
    pub xlsx: Vec<u8>,
    pub report: Report,
}

pub mod xls {
    pub use super::SaveError;
    use super::{LeftOut, Xlsx, LEFT_OUT};

    pub fn convert(_: &[u8]) -> Result<Xlsx, LeftOut> {
        Err(LEFT_OUT)
    }

    pub fn to_xlsx(_: &[u8]) -> Result<Vec<u8>, LeftOut> {
        Err(LEFT_OUT)
    }

    pub mod drawing_edit {
        use amba_office::xlsx::drawing_edit::Placement;

        use super::super::{not_saved, EditedXls, SaveError};

        #[allow(dead_code)] // Nothing here looks at the box.
        pub enum DrawingEdit<'p> {
            Move(&'p Placement),
            Delete,
        }

        pub fn edit_drawing(
            _: &[u8],
            _: &str,
            _: u32,
            _: DrawingEdit<'_>,
        ) -> Result<EditedXls, SaveError> {
            Err(not_saved())
        }
    }
}

pub mod xlsb {
    pub use super::xls::{convert, to_xlsx};
}

pub mod ppt {
    use super::{LeftOut, LEFT_OUT};

    pub struct Pptx {
        pub pptx: Vec<u8>,
    }

    pub fn convert(_: &[u8]) -> Result<Pptx, LeftOut> {
        Err(LEFT_OUT)
    }

    pub fn repairs(_: &[u8]) -> Vec<&'static str> {
        Vec::new()
    }
}

pub mod doc {
    pub use super::SaveError;
    use super::{not_saved, LeftOut, LEFT_OUT};

    pub struct Docx {
        pub docx: Vec<u8>,
    }

    pub struct SaveReport {
        pub unchanged: bool,
    }

    pub struct Saved {
        pub bytes: Vec<u8>,
        pub report: SaveReport,
    }

    pub fn convert(_: &[u8]) -> Result<Docx, LeftOut> {
        Err(LEFT_OUT)
    }

    pub fn save_with_base(_: &[u8], _: &[u8], _: &[u8]) -> Result<Saved, SaveError> {
        Err(not_saved())
    }
}

/// The checks of a saved file, of which there is none: they let nothing through.
pub mod gate_bin {
    use amba_office::gate::GateReport;

    use super::offcrypto::Key;

    pub fn verify_doc_save(_: &[u8], _: &[u8], _: &[u8]) -> GateReport {
        GateReport::default()
    }

    pub fn verify_relock(_: &[u8], _: &[u8], key: &Key) -> GateReport {
        key.never()
    }
}
