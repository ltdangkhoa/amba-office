//! Password-protected `.xls`, `.doc` and `.ppt` files: the keys of the files unlocked since the
//! app started, until [`forget`].
//!
//! The password is never kept. [`amba_office::offcrypto::unlock`] derives a key from it, the key
//! stays in memory only (found by the file's encryption header), and nothing here logs or
//! writes it. A file nobody has unlocked is [`OpenError::Locked`].

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use amba_office::offcrypto::{self, CryptoError, Key};

use crate::OpenError;

fn keys() -> &'static Mutex<HashMap<[u8; 32], Key>> {
    static KEYS: OnceLock<Mutex<HashMap<[u8; 32], Key>>> = OnceLock::new();
    KEYS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The key that opens `bytes`: one unlocked with a password, or Excel's default password.
/// `Ok(None)` for an unprotected file.
pub fn key_for(bytes: &[u8]) -> Result<Option<Key>, OpenError> {
    let Some(lock) = offcrypto::lock_of(bytes) else {
        return Ok(None);
    };
    if let Some(id) = offcrypto::header_id(bytes) {
        if let Some(k) = keys().lock().unwrap_or_else(|e| e.into_inner()).get(&id) {
            return Ok(Some(k.clone()));
        }
    }
    offcrypto::unlock_default(bytes)
        .map(|u| Some(u.key))
        .ok_or(OpenError::Locked(lock.format))
}

/// `bytes` as a plain file the readers open: unchanged when unprotected, decrypted with a
/// known key, otherwise [`OpenError::Locked`].
pub fn plain(bytes: &[u8]) -> Result<Cow<'_, [u8]>, OpenError> {
    match key_for(bytes)? {
        None => Ok(Cow::Borrowed(bytes)),
        Some(k) => offcrypto::unlock_with(bytes, &k)
            .map(Cow::Owned)
            .map_err(|e| OpenError::refused(e.code(), &e)),
    }
}

/// Whether `bytes` is a protected file (whatever its key state).
pub fn is_protected(bytes: &[u8]) -> bool {
    offcrypto::lock_of(bytes).is_some()
}

/// Tries `password` on `bytes` and keeps the key on success. The codes of a refusal are
/// `crypto_wrong_password`, `crypto_unsupported` and the like.
pub fn try_password(bytes: &[u8], password: &str) -> Result<(), OpenError> {
    match offcrypto::unlock(bytes, password) {
        Ok(u) => {
            keys()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(u.key.header_id(), u.key);
            Ok(())
        }
        Err(CryptoError::NotEncrypted) => Ok(()),
        Err(e) => Err(OpenError::refused(e.code(), &e)),
    }
}

/// Drops the key of the files with this encryption header
/// ([`offcrypto::header_id`]). They are [`OpenError::Locked`] again until their password is given.
///
/// The key opens every copy of such a file, so ask this when none of them is open any more.
pub fn forget(header_id: &[u8; 32]) {
    let mut keys = keys().lock().unwrap_or_else(|e| e.into_inner());
    keys.remove(header_id);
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
