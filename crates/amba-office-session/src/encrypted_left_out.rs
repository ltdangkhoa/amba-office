//! Encrypted packages in a build without the feature `encryption`: they are recognised, so that none is
//! written over without its password, and not opened.

use std::fmt;

use amba_office::cfb::Compound;
use amba_office::preview::Cancel;

use crate::left_out::LeftOut;

const LEFT_OUT: LeftOut = LeftOut {
    code: "encryption_not_in_build",
    why: "the file has a password, and this build opens no such file (feature `encryption`)",
};

pub const DEFAULT_WORKBOOK_PASSWORD: &str = "";

/// Limits of [`try_password_with`](crate::unlock::try_password_with). Without the feature `encryption`
/// nothing reads them.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct Limits {}

impl Limits {
    /// With another size of the largest file.
    pub fn with_max_input_bytes(self, _: u64) -> Limits {
        self
    }

    /// With another number of rounds a file may ask for.
    pub fn with_max_spin_count(self, _: u32) -> Limits {
        self
    }

    /// With a token that stops the work.
    pub fn with_cancel(self, _: Cancel) -> Limits {
        self
    }
}

#[derive(Debug)]
// The callers tell the first two from the rest.
#[allow(dead_code)]
pub enum Error {
    WrongPassword,
    Limit(String),
    LeftOut,
}

impl Error {
    pub fn code(&self) -> &'static str {
        LEFT_OUT.code
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        LEFT_OUT.fmt(f)
    }
}

/// There is none.
#[derive(Clone)]
pub struct Key(Never);

#[derive(Clone, Copy)]
enum Never {}

impl Key {
    pub fn header_id(&self) -> [u8; 32] {
        match self.0 {}
    }

    pub fn is_default_password(&self) -> bool {
        match self.0 {}
    }
}

pub struct Unlocked {
    pub key: Key,
}

pub fn is_encrypted(bytes: &[u8]) -> bool {
    Compound::open(bytes, &Default::default())
        .is_ok_and(|file| file.contains("EncryptionInfo") && file.contains("EncryptedPackage"))
}

pub fn header_id(_: &[u8], _: &Limits) -> Result<[u8; 32], Error> {
    Err(Error::LeftOut)
}

pub fn unlock(_: &[u8], _: &str, _: &Limits) -> Result<Unlocked, Error> {
    Err(Error::LeftOut)
}

pub fn unlock_with(_: &[u8], key: &Key, _: &Limits) -> Result<Vec<u8>, Error> {
    match key.0 {}
}

pub fn relock(_: &[u8], _: &[u8], key: &Key, _: &Limits) -> Result<Vec<u8>, Error> {
    match key.0 {}
}
