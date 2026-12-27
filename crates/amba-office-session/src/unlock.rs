//! Files with a password: the keys of the files unlocked since the app started, until [`forget`].
//!
//! The password is never kept. A key is derived from it, stays in memory only (found by the
//! file's encryption header), and nothing here logs or writes it. A file nobody has unlocked is
//! [`OpenError::Locked`] (`.xls`, `.doc`, `.ppt`) or [`OpenError::LockedPackage`] (`.xlsx`,
//! `.docx`, `.pptx`, `.xlsb`).
//!
//! Passwords of `.xlsx`, `.docx`, `.pptx` and `.xlsb` files need the feature `encryption`, those of
//! `.xls`, `.doc` and `.ppt` files the feature `legacy`. Without it the file still counts as protected,
//! and to open it is refused with the code `encryption_not_in_build` or `legacy_not_in_build`.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, OnceLock};

pub use crate::encrypted::Limits;
pub use crate::older::offcrypto::{Format, Key};

use crate::encrypted;
use crate::older::{offcrypto, readable};
use crate::{OpenError, SessionError};
use offcrypto::CryptoError;

/// The key of an older binary file, or of an encrypted package.
#[derive(Clone)]
enum Known {
    Binary(Key),
    Package(encrypted::Key),
}

fn keys() -> MutexGuard<'static, HashMap<[u8; 32], Known>> {
    static KEYS: OnceLock<Mutex<HashMap<[u8; 32], Known>>> = OnceLock::new();
    let keys = KEYS.get_or_init(|| Mutex::new(HashMap::new()));
    keys.lock().unwrap_or_else(|e| e.into_inner())
}

/// The key that opens the `.xls`, `.doc` or `.ppt` file `bytes`: one unlocked with a password, or
/// Excel's default password. `Ok(None)` for an unprotected file.
///
/// An encrypted package has no such key and is an error, code `package_key`: [`plain`] opens it and
/// [`relock`] saves it.
pub fn key_for(bytes: &[u8]) -> Result<Option<Key>, OpenError> {
    if is_package(bytes) {
        return Err(OpenError::refused(
            "package_key",
            "an encrypted package is opened with unlock::plain and saved with unlock::relock",
        ));
    }
    readable(bytes)?;
    let Some(lock) = offcrypto::lock_of(bytes) else {
        return Ok(None);
    };
    if let Some(id) = offcrypto::header_id(bytes) {
        if let Some(Known::Binary(k)) = keys().get(&id) {
            return Ok(Some(k.clone()));
        }
    }
    offcrypto::unlock_default(bytes)
        .map(|u| Some(u.key))
        .ok_or(OpenError::Locked(lock.format))
}

/// Whether `bytes` start like a compound file.
pub(crate) fn is_compound(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0])
}

/// Whether `bytes` are an encrypted package. Cheap for any other file but a compound one.
pub(crate) fn is_package(bytes: &[u8]) -> bool {
    is_compound(bytes) && encrypted::is_encrypted(bytes)
}

/// The most rounds a file may ask for when nobody typed a password: what Office writes.
const UNASKED_ROUNDS: u32 = 100_000;
/// Files remembered as not opened by the default password. A forgotten one is only tried again.
const MAX_ASKED: usize = 1024;

/// The files, by header, that the password of a workbook nobody chose one for does not open.
fn asked() -> MutexGuard<'static, HashSet<[u8; 32]>> {
    static ASKED: OnceLock<Mutex<HashSet<[u8; 32]>>> = OnceLock::new();
    let asked = ASKED.get_or_init(Default::default);
    asked.lock().unwrap_or_else(|e| e.into_inner())
}

/// The key that opens the encrypted package `bytes`. The password of a workbook nobody chose one
/// for is tried, once for each file.
fn package_key(bytes: &[u8]) -> Result<encrypted::Key, OpenError> {
    let limits = Limits::default();
    let id = encrypted::header_id(bytes, &limits).map_err(refused)?;
    if let Some(Known::Package(k)) = keys().get(&id) {
        return Ok(k.clone());
    }
    if asked().contains(&id) {
        return Err(OpenError::LockedPackage);
    }
    let few = limits.with_max_spin_count(UNASKED_ROUNDS);
    match encrypted::unlock(bytes, encrypted::DEFAULT_WORKBOOK_PASSWORD, &few) {
        Ok(open) => {
            keys().insert(id, Known::Package(open.key.clone()));
            Ok(open.key)
        }
        Err(encrypted::Error::WrongPassword | encrypted::Error::Limit(_)) => {
            let mut asked = asked();
            if asked.len() >= MAX_ASKED {
                asked.clear();
            }
            asked.insert(id);
            Err(OpenError::LockedPackage)
        }
        Err(e) => Err(refused(e)),
    }
}

fn refused(e: encrypted::Error) -> OpenError {
    OpenError::refused(e.code(), &e)
}

/// `bytes` as a plain file the readers open: unchanged when unprotected, decrypted with a
/// known key, otherwise [`OpenError::Locked`] or [`OpenError::LockedPackage`].
pub fn plain(bytes: &[u8]) -> Result<Cow<'_, [u8]>, OpenError> {
    if is_package(bytes) {
        let key = package_key(bytes)?;
        let package = encrypted::unlock_with(bytes, &key, &Limits::default());
        return package.map(Cow::Owned).map_err(refused);
    }
    match key_for(bytes)? {
        None => Ok(Cow::Borrowed(bytes)),
        Some(k) => offcrypto::unlock_with(bytes, &k)
            .map(Cow::Owned)
            .map_err(|e| OpenError::refused(e.code(), &e)),
    }
}

/// The package of an encrypted one; any other file as it is, a protected `.xls` too.
pub(crate) fn package(bytes: Vec<u8>) -> Result<Vec<u8>, OpenError> {
    match is_package(&bytes) {
        true => Ok(plain(&bytes)?.into_owned()),
        false => Ok(bytes),
    }
}

/// [`package`] of borrowed bytes.
pub(crate) fn package_in(bytes: &[u8]) -> Result<Cow<'_, [u8]>, OpenError> {
    match is_package(bytes) {
        true => plain(bytes),
        false => Ok(Cow::Borrowed(bytes)),
    }
}

/// `package`, an edited form of the one in the encrypted `.xlsx`, `.docx`, `.pptx` or `.xlsb` file
/// `original`, under the password `original` has, for a host that writes files itself. `original`
/// must be unlocked. What comes out was opened again and compared.
pub fn relock(package: &[u8], original: &[u8]) -> Result<Vec<u8>, SessionError> {
    let key = package_key(original)?;
    let limits = Limits::default();
    let locked = encrypted::relock(package, original, &key, &limits).map_err(refused)?;
    let again = encrypted::unlock_with(&locked, &key, &limits).map_err(refused)?;
    if again != package {
        return Err(SessionError::invalid(
            "verification",
            "verification failed, nothing was written: the encrypted file does not open to what \
             was saved",
        ));
    }
    Ok(locked)
}

/// Whether `bytes` is a protected file, whatever its key state and also when its encryption cannot
/// be read. A compound file that is too large or too damaged to tell counts as unprotected. Without the
/// feature `legacy` every `.xls`, `.doc` and `.ppt` file counts as protected: nobody can tell there.
pub fn is_protected(bytes: &[u8]) -> bool {
    is_package(bytes) || offcrypto::is_protected(bytes)
}

/// Whether `bytes` is a protected file with a password that somebody chose: not the default one of
/// a workbook, which opens without a question. A write takes such a password off only when
/// [`WriteMeta::unprotected`](crate::WriteMeta::unprotected) says so.
pub fn has_chosen_password(bytes: &[u8]) -> bool {
    let default = || match is_package(bytes) {
        true => package_key(bytes).is_ok_and(|k| k.is_default_password()),
        false => key_for(bytes).is_ok_and(|k| k.is_some_and(|k| k.is_default_password())),
    };
    is_protected(bytes) && !default()
}

/// Identifies the password of the file, for [`forget`]. `None` for an unprotected file.
pub fn header_id(bytes: &[u8]) -> Option<[u8; 32]> {
    if is_package(bytes) {
        return encrypted::header_id(bytes, &Limits::default()).ok();
    }
    offcrypto::header_id(bytes)
}

/// Tries `password` on `bytes` and keeps the key on success. The codes of a refusal are
/// `crypto_wrong_password`, `crypto_unsupported` and the like.
///
/// A file can ask for seconds of work: [`try_password_with`] can be cancelled.
pub fn try_password(bytes: &[u8], password: &str) -> Result<(), OpenError> {
    try_password_with(bytes, password, &Limits::default())
}

/// [`try_password`] with limits of the caller for an encrypted package, and a token to cancel it
/// (the code is then `crypto_cancelled`).
pub fn try_password_with(bytes: &[u8], password: &str, limits: &Limits) -> Result<(), OpenError> {
    if is_package(bytes) {
        let open = encrypted::unlock(bytes, password, limits).map_err(refused)?;
        keys().insert(open.key.header_id(), Known::Package(open.key));
        return Ok(());
    }
    match offcrypto::unlock(bytes, password) {
        Ok(u) => {
            keys().insert(u.key.header_id(), Known::Binary(u.key));
            Ok(())
        }
        Err(CryptoError::NotEncrypted) => Ok(()),
        Err(e) => Err(OpenError::refused(e.code(), &e)),
    }
}

/// Drops the key of the files with this encryption header ([`header_id`]). They are locked again
/// until their password is given.
///
/// The key opens every copy of such a file, so ask this when none of them is open any more.
pub fn forget(header_id: &[u8; 32]) {
    keys().remove(header_id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use amba_office::offcrypto::{lock_new, Format, Method};

    #[test]
    fn locked_until_the_password_is_given() {
        let plain_book = amba_office::xls::test_writer::sample_book();
        let locked = lock_new(&plain_book, Method::CryptoApi, "khoá-test-1").unwrap();
        let err = plain(&locked).unwrap_err();
        assert_eq!(err, OpenError::Locked(Format::Xls));
        assert_eq!(err.code(), Some("xls_encrypted"));
        let wrong = try_password(&locked, "sai").unwrap_err();
        assert_eq!(wrong.code(), Some("crypto_wrong_password"));
        try_password(&locked, "khoá-test-1").unwrap();
        assert!(amba_office::xls::convert(&plain(&locked).unwrap()).is_ok());
        assert!(matches!(plain(&plain_book).unwrap(), Cow::Borrowed(_)));
    }

    #[test]
    fn a_forgotten_key_leaves_the_file_locked() {
        let book = amba_office::xls::test_writer::sample_book();
        let locked = lock_new(&book, Method::CryptoApi, "khoá-test-2").unwrap();
        try_password(&locked, "khoá-test-2").unwrap();
        assert!(plain(&locked).is_ok());
        forget(&offcrypto::header_id(&locked).unwrap());
        assert_eq!(plain(&locked).unwrap_err(), OpenError::Locked(Format::Xls));
    }
}
