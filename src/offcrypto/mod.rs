//! Password-protected Office 97–2003 files ([MS-OFFCRYPTO]): `.xls`, `.doc` and `.ppt` opened
//! with the owner's password and locked again on save with the same password and method
//! (BIN9, maintainer decision: read yes, re-encrypt yes, never create new encryption).
//!
//! Methods: XOR obfuscation (`.xls`, `.doc`), Office binary RC4 (`.xls`, `.doc`) and RC4
//! CryptoAPI (all three). AES (OOXML "agile"/"standard") is refused with
//! [`CryptoError::Unsupported`].
//!
//! [`unlock`] returns the plain file, which the format readers and writers handle like any
//! unprotected file, and a [`Key`]: the secret the password derives plus the original
//! encryption header. The password itself is not kept. [`relock`] turns a plain file (the
//! original or a save of it) back into a protected one with that key, and
//! `relock(unlock(x).plain) == x` byte for byte.
//!
//! The plain form, per format:
//! - `.xls`: the `Workbook` stream decrypted per MS-XLS 2.2.10 and its `FILEPASS` record
//!   removed; the absolute stream offsets behind it (BOUNDSHEET `lbPlyPos`, INDEX `rgibRw`,
//!   EXTSST `ib`) move with it. The workbook default password "VelvetSweatshop" opens without
//!   a prompt ([`unlock_default`]), as in Excel.
//! - `.doc`: `WordDocument` (after the 68-byte FIB base), the table stream (after the
//!   encryption header) and `Data` decrypted, and `fEncrypted`/`fObfuscated` cleared.
//! - `.ppt`: every live persist object except the `CryptSession10Container` decrypted (key
//!   block = persist id), every picture record of `Pictures` decrypted, the `Current User`
//!   token set to the plain value and `encryptSessionPersistIdRef` cleared.
//!
//! Limits: input up to [`MAX_INPUT`]; every offset is bounds-checked and errors are values,
//! never panics. Verifier hashes are compared in constant time.

mod cipher;
mod doc;
mod ppt;
#[cfg(test)]
mod tests;
mod xls;

use cipher::{Header, Secret};
use sha2::{Digest, Sha256};

/// Largest input accepted (the binary readers' cap).
pub const MAX_INPUT: usize = 200 * 1024 * 1024;

/// The Excel workbook default password: a file "protected" with it opens without a prompt.
pub const DEFAULT_XLS_PASSWORD: &str = "VelvetSweatshop";

/// The file kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Excel 97–2003 workbook.
    Xls,
    /// Word 97–2003 document.
    Doc,
    /// PowerPoint 97–2003 presentation.
    Ppt,
}

/// The encryption method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// XOR obfuscation method 1.
    Xor,
    /// Office binary document RC4.
    Rc4,
    /// RC4 CryptoAPI.
    CryptoApi,
}

impl Method {
    /// Stable lower-case name (`xor`, `rc4`, `rc4_cryptoapi`).
    pub fn name(self) -> &'static str {
        match self {
            Method::Xor => "xor",
            Method::Rc4 => "rc4",
            Method::CryptoApi => "rc4_cryptoapi",
        }
    }
}

/// Why a file could not be unlocked or locked. [`CryptoError::code`] is a stable key.
#[derive(Debug, Clone, PartialEq)]
pub enum CryptoError {
    /// The password does not match the file's verifier.
    WrongPassword,
    /// The file is not protected (nothing to unlock).
    NotEncrypted,
    /// An encryption this module does not read (AES, unknown versions).
    Unsupported(String),
    /// The structure is damaged.
    Corrupt(String),
    /// Over [`MAX_INPUT`] or another documented limit.
    Limit(String),
    /// The key does not belong to this file (its encryption header differs).
    KeyMismatch,
}

impl CryptoError {
    /// Stable key for a localized message.
    pub fn code(&self) -> &'static str {
        match self {
            CryptoError::WrongPassword => "crypto_wrong_password",
            CryptoError::NotEncrypted => "crypto_not_encrypted",
            CryptoError::Unsupported(_) => "crypto_unsupported",
            CryptoError::Corrupt(_) => "crypto_corrupt",
            CryptoError::Limit(_) => "crypto_limit",
            CryptoError::KeyMismatch => "crypto_key_mismatch",
        }
    }
}

impl std::fmt::Display for CryptoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CryptoError::WrongPassword => f.write_str("wrong password"),
            CryptoError::NotEncrypted => f.write_str("the file has no password"),
            CryptoError::Unsupported(w) => write!(f, "unsupported encryption: {w}"),
            CryptoError::Corrupt(w) => write!(f, "damaged encrypted file: {w}"),
            CryptoError::Limit(w) => write!(f, "over a limit: {w}"),
            CryptoError::KeyMismatch => f.write_str("the key belongs to another file"),
        }
    }
}

impl std::error::Error for CryptoError {}

/// How a file is protected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lock {
    /// The file kind.
    pub format: Format,
    /// The method.
    pub method: Method,
}

/// What a password unlocks: the secret, never the password. `Debug` shows no secret.
#[derive(Clone)]
pub struct Key {
    lock: Lock,
    secret: Secret,
    /// The original encryption header bytes (FILEPASS body, table-stream header, or the
    /// `CryptSession10Container` record), written back as they were.
    header: Vec<u8>,
    /// Format detail needed to lock again (xls: records before FILEPASS; doc: FIB flag
    /// word; ppt: persist id of the crypt session).
    extra: u32,
    default_password: bool,
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Key")
            .field("lock", &self.lock)
            .finish_non_exhaustive()
    }
}

impl Key {
    /// How the file is protected.
    pub fn lock(&self) -> Lock {
        self.lock
    }

    /// Whether the key is of a workbook with Excel's default password, which nobody chose.
    pub fn is_default_password(&self) -> bool {
        self.default_password
    }

    /// Identifies the encryption header this key opens (see [`header_id`]).
    pub fn header_id(&self) -> [u8; 32] {
        id_of(self.lock.format, &self.header)
    }
}

/// A file opened with its password.
pub struct Unlocked {
    /// The plain file (a valid unprotected `.xls`/`.doc`/`.ppt`).
    pub plain: Vec<u8>,
    /// The key to lock it again.
    pub key: Key,
}

fn id_of(format: Format, header: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update([format as u8]);
    h.update(header);
    h.finalize().into()
}

/// A parsed protected file: its lock, encryption header and the method header.
pub(crate) struct Found {
    pub lock: Lock,
    pub header: Vec<u8>,
    pub extra: u32,
    pub cipher: Cipher,
}

/// What the header says about deriving the secret.
pub(crate) enum Cipher {
    /// XOR obfuscation with the stored verifier.
    Xor { verifier: u16 },
    /// RC4 or RC4 CryptoAPI.
    Rc4(Header),
}

fn open(bytes: &[u8]) -> Result<crate::cfb::Compound<'_>, CryptoError> {
    if bytes.len() > MAX_INPUT {
        return Err(CryptoError::Limit(format!("file over {MAX_INPUT} bytes")));
    }
    crate::cfb::Compound::open(bytes, &crate::cfb::Limits::default()).map_err(|e| match e {
        crate::cfb::CfbError::NotCfb => CryptoError::NotEncrypted,
        crate::cfb::CfbError::Limit(m) => CryptoError::Limit(m),
        other => CryptoError::Corrupt(other.to_string()),
    })
}

fn find(file: &crate::cfb::Compound<'_>) -> Result<Found, CryptoError> {
    if file.contains("Workbook") {
        xls::find(file)
    } else if file.contains("WordDocument") {
        doc::find(file)
    } else if file.contains("PowerPoint Document") {
        ppt::find(file)
    } else {
        Err(CryptoError::NotEncrypted)
    }
}

/// How `bytes` is protected; `None` for unprotected, non-Office or unreadable files.
pub fn lock_of(bytes: &[u8]) -> Option<Lock> {
    let file = open(bytes).ok()?;
    find(&file).ok().map(|f| f.lock)
}

/// Whether an `.xls`, `.doc` or `.ppt` file says that it is encrypted, also where [`lock_of`] has no
/// answer: with an encryption this module does not read, or damage behind the place that says so.
///
/// `false` is no promise for a file that cannot be read that far: one over [`MAX_INPUT`], or one
/// with damaged tables.
pub fn is_protected(bytes: &[u8]) -> bool {
    let Ok(file) = open(bytes) else {
        return false;
    };
    ["Workbook", "Book"]
        .iter()
        .any(|name| xls::says_encrypted(&file, name))
        || doc::says_encrypted(&file)
        || ppt::says_encrypted(&file)
}

/// The id of the file's encryption header: two files share it only when they share the
/// header (a save locked with [`relock`] keeps it), so a key found by id fits the file.
pub fn header_id(bytes: &[u8]) -> Option<[u8; 32]> {
    let file = open(bytes).ok()?;
    find(&file).ok().map(|f| id_of(f.lock.format, &f.header))
}

fn derive(found: &Found, password: &str) -> Result<Secret, CryptoError> {
    match &found.cipher {
        Cipher::Xor { verifier } => {
            let ok = cipher::ct_eq(
                &cipher::xor_verifier(password).to_le_bytes(),
                &verifier.to_le_bytes(),
            );
            if ok && password.encode_utf16().count() <= 15 {
                Ok(Secret::Xor(cipher::xor_array(password)))
            } else {
                Err(CryptoError::WrongPassword)
            }
        }
        Cipher::Rc4(h) => h.unlock(password),
    }
}

/// Opens a protected file with `password`.
pub fn unlock(bytes: &[u8], password: &str) -> Result<Unlocked, CryptoError> {
    let file = open(bytes)?;
    let found = find(&file)?;
    let secret = derive(&found, password)?;
    let key = Key {
        lock: found.lock,
        secret,
        header: found.header,
        extra: found.extra,
        default_password: found.lock.format == Format::Xls && password == DEFAULT_XLS_PASSWORD,
    };
    let plain = transform(&file, &key, Direction::Decrypt)?;
    Ok(Unlocked { plain, key })
}

/// Opens a workbook protected with Excel's default password; `None` for any other file.
pub fn unlock_default(bytes: &[u8]) -> Option<Unlocked> {
    if lock_of(bytes)?.format != Format::Xls {
        return None;
    }
    unlock(bytes, DEFAULT_XLS_PASSWORD).ok()
}

/// Opens a protected file with a key from an earlier [`unlock`] of the same file.
pub fn unlock_with(bytes: &[u8], key: &Key) -> Result<Vec<u8>, CryptoError> {
    let file = open(bytes)?;
    let found = find(&file)?;
    if found.lock != key.lock || !cipher::ct_eq(&found.header, &key.header) {
        return Err(CryptoError::KeyMismatch);
    }
    transform(&file, key, Direction::Decrypt)
}

/// Locks a plain file again with the key it was opened with: same method, same header.
pub fn relock(plain: &[u8], key: &Key) -> Result<Vec<u8>, CryptoError> {
    let file = open(plain)?;
    if find(&file).is_ok() {
        return Err(CryptoError::Corrupt("the file is already protected".into()));
    }
    transform(&file, key, Direction::Encrypt)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Direction {
    Decrypt,
    Encrypt,
}

fn transform(
    file: &crate::cfb::Compound<'_>,
    key: &Key,
    dir: Direction,
) -> Result<Vec<u8>, CryptoError> {
    let mut out =
        crate::cfb::Writer::copy_of(file).map_err(|e| CryptoError::Corrupt(e.to_string()))?;
    match key.lock.format {
        Format::Xls => xls::transform(file, key, dir, &mut out)?,
        Format::Doc => doc::transform(file, key, dir, &mut out)?,
        Format::Ppt => ppt::transform(file, key, dir, &mut out)?,
    }
    out.finish()
        .map_err(|e| CryptoError::Corrupt(e.to_string()))
}

/// Protects a plain file with a new password (test fixtures only: the app never creates new
/// encryption, decision D2c).
#[cfg(any(test, feature = "test-support", debug_assertions))]
#[doc(hidden)]
pub fn lock_new(plain: &[u8], method: Method, password: &str) -> Result<Vec<u8>, CryptoError> {
    let file = open(plain)?;
    let format = if file.contains("Workbook") {
        Format::Xls
    } else if file.contains("WordDocument") {
        Format::Doc
    } else {
        Format::Ppt
    };
    let (header, extra) = match format {
        Format::Xls => xls::new_header(method, password),
        Format::Doc => doc::new_header(&file, method, password)?,
        Format::Ppt => (cipher::new_header(true, password), 0),
    };
    let lock = Lock { format, method };
    let cipher = match method {
        Method::Xor => Cipher::Xor {
            verifier: cipher::xor_verifier(password),
        },
        _ => {
            let at = if format == Format::Xls { 2 } else { 0 };
            Cipher::Rc4(Header::parse(&header[at..])?.0)
        }
    };
    let found = Found {
        lock,
        header,
        extra,
        cipher,
    };
    let secret = derive(&found, password)?;
    let key = Key {
        lock,
        secret,
        header: found.header,
        extra: found.extra,
        default_password: false,
    };
    match format {
        Format::Ppt => ppt::lock_new(&file, &key),
        _ => {
            let staged = if format == Format::Doc {
                doc::stage(&file, &key)?
            } else {
                plain.to_vec()
            };
            relock(&staged, &key)
        }
    }
}
