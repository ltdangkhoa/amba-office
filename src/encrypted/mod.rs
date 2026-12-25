//! Password-protected Office Open XML files (`.docx`, `.xlsx`, `.pptx` and their kin), as
//! \[MS-OFFCRYPTO\] describes them: a compound file with an `EncryptionInfo` stream, which says
//! how, and an `EncryptedPackage` stream, which holds the package.
//!
//! Read are *agile* encryption (AES-CBC with SHA-1, SHA-256, SHA-384 or SHA-512) and *standard*
//! encryption (AES with SHA-1). Every other one is [`Error::Unsupported`], with its name: RC4,
//! the extensible form, other ciphers and chainings, a file that opens with a certificate alone,
//! and an agile file without the checksum of its content.
//!
//! [`unlock`] checks the password first and the content after it, so [`Error::WrongPassword`]
//! and [`Error::Damaged`] are never mixed up. It answers the package, to be read like that of any
//! file and under the same limits, and a [`Key`] which opens the file again without the password.
//! The password is not kept, and is in no error and no `Debug` text; neither is a key.
//!
//! [`relock`] encrypts an edited package again for the file it came from, so that the same
//! password opens it. The password is not there to be hashed again, so its salt stays: an agile
//! file gets a new content key, new salt and IVs of the content and a new checksum, a standard
//! file, which has one salt and no IV, keeps all but the content.
//!
//! Standard encryption has no checksum of the content. Whoever can write to such a file can change
//! it without knowing the password: what comes out is then a broken package, found by whoever
//! reads it, or one with wrong bytes in it.
//!
//! How often a password is hashed, how long its salt is and how large the package is, all come
//! from the file. [`Limits`] bounds them before anything is hashed or allocated.
//!
//! ```no_run
//! use amba_office::encrypted::{unlock, Error, Limits};
//!
//! let bytes = std::fs::read("budget.xlsx").unwrap();
//! match unlock(&bytes, "secret", &Limits::default()) {
//!     Ok(open) => println!("{} bytes", open.package.len()),
//!     Err(Error::WrongPassword) => println!("try another password"),
//!     Err(e) => println!("{e}"),
//! }
//! ```

mod cipher;
mod info;
mod relock;
#[cfg(test)]
pub(crate) mod test_support;
#[cfg(any(test, feature = "test-support", debug_assertions))]
#[doc(hidden)]
pub mod test_writer;
#[cfg(test)]
mod tests;

use sha2::{Digest, Sha256};

use crate::cfb::{self, CfbError, Compound};
use crate::preview::Cancel;
use cipher::{Chain, HashAlg, Secret};
use info::{Agile, Info, Standard};

const INFO: &str = "EncryptionInfo";
const PACKAGE: &str = "EncryptedPackage";
/// The longest password an Office file has, in UTF-16 units.
const MAX_PASSWORD: usize = 255;
/// Bytes of the package that have an IV of their own (agile).
const SEGMENT: usize = 4096;

/// The password of a workbook that is protected without anyone having chosen a password.
/// Programs open such a file without asking.
pub const DEFAULT_WORKBOOK_PASSWORD: &str = "VelvetSweatshop";

/// Bounds on what a file may ask for.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct Limits {
    /// The largest file, in bytes. Default 200 MB. The package is never larger than the file.
    pub max_input_bytes: u64,
    /// The most rounds a password is hashed. Default 10,000,000, the most the format allows,
    /// which takes a few seconds. Office writes 100,000. Lower it to open files of strangers.
    pub max_spin_count: u32,
    /// Stops the hashing of the password.
    pub cancel: Option<Cancel>,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            max_input_bytes: cfb::Limits::default().max_input_bytes,
            max_spin_count: 10_000_000,
            cancel: None,
        }
    }
}

impl Limits {
    /// With another [`Limits::max_input_bytes`].
    pub fn with_max_input_bytes(mut self, n: u64) -> Limits {
        self.max_input_bytes = n;
        self
    }

    /// With another [`Limits::max_spin_count`].
    pub fn with_max_spin_count(mut self, n: u32) -> Limits {
        self.max_spin_count = n;
        self
    }

    /// With a token that stops the hashing of the password.
    pub fn with_cancel(mut self, cancel: Cancel) -> Limits {
        self.cancel = Some(cancel);
        self
    }

    /// Whether to stop: cancelled, or the preview this runs in is out of time.
    fn stop(&self) -> bool {
        self.cancel.as_ref().is_some_and(Cancel::is_cancelled) || crate::preview::guard::expired()
    }
}

/// Why a file was not opened. [`Error::code`] is a stable key for a message.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The file is not an encrypted package.
    NotEncrypted,
    /// The password is not the one of the file.
    WrongPassword,
    /// The file is encrypted in a way this module does not read.
    Unsupported(String),
    /// The file is damaged, or was changed after it was encrypted.
    Damaged(String),
    /// The file asks for more than [`Limits`] allows.
    Limit(String),
    /// The key is not one of this file.
    KeyMismatch,
    /// The token of [`Limits::cancel`] was cancelled.
    Cancelled,
}

impl Error {
    /// Stable key for a localized message.
    pub fn code(&self) -> &'static str {
        match self {
            Error::NotEncrypted => "crypto_not_encrypted",
            Error::WrongPassword => "crypto_wrong_password",
            Error::Unsupported(_) => "crypto_unsupported",
            Error::Damaged(_) => "crypto_corrupt",
            Error::Limit(_) => "crypto_limit",
            Error::KeyMismatch => "crypto_key_mismatch",
            Error::Cancelled => "crypto_cancelled",
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NotEncrypted => f.write_str("the file has no password"),
            Error::WrongPassword => f.write_str("wrong password"),
            Error::Unsupported(w) => write!(f, "unsupported encryption: {w}"),
            Error::Damaged(w) => write!(f, "damaged encrypted file: {w}"),
            Error::Limit(w) => write!(f, "over a limit: {w}"),
            Error::KeyMismatch => f.write_str("the key belongs to another file"),
            Error::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl std::error::Error for Error {}

fn damaged(what: impl Into<String>) -> Error {
    Error::Damaged(what.into())
}

fn unsupported(what: impl Into<String>) -> Error {
    Error::Unsupported(what.into())
}

impl From<CfbError> for Error {
    fn from(e: CfbError) -> Error {
        match e {
            CfbError::NotCfb | CfbError::NotFound(_) => Error::NotEncrypted,
            CfbError::Limit(m) => Error::Limit(m),
            e => Error::Damaged(e.to_string()),
        }
    }
}

/// What a password unlocks. It opens the file, and later versions of it with the same password,
/// without the password, which it does not hold. `Debug` shows no secret, and the memory of the
/// secret is overwritten when the key is dropped.
#[derive(Clone)]
pub struct Key {
    header_id: [u8; 32],
    /// Agile: the hashed password. Standard: the key of the content.
    secret: Secret,
    default_password: bool,
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Key").finish_non_exhaustive()
    }
}

impl Key {
    /// The [`header_id`] of the files this key opens.
    pub fn header_id(&self) -> [u8; 32] {
        self.header_id
    }

    /// Whether the password was [`DEFAULT_WORKBOOK_PASSWORD`], which nobody chose.
    pub fn is_default_password(&self) -> bool {
        self.default_password
    }
}

/// A file opened with its password.
#[non_exhaustive]
pub struct Unlocked {
    /// The package, a zip file. Not checked further: read it like any other.
    pub package: Vec<u8>,
    /// Opens the file again without the password.
    pub key: Key,
}

/// Whether `bytes` are an encrypted package. Whether it can be opened, [`unlock`] says.
pub fn is_encrypted(bytes: &[u8]) -> bool {
    Compound::open(bytes, &cfb::Limits::default())
        .is_ok_and(|file| file.contains(INFO) && file.contains(PACKAGE))
}

/// Identifies the password part of the header: the files that one [`Key`] opens have the same,
/// whatever their content.
pub fn header_id(bytes: &[u8], limits: &Limits) -> Result<[u8; 32], Error> {
    Ok(id_of(&read_info(&open(bytes, limits)?, limits)?))
}

/// Opens `bytes` with `password`.
pub fn unlock(bytes: &[u8], password: &str, limits: &Limits) -> Result<Unlocked, Error> {
    let file = open(bytes, limits)?;
    let info = read_info(&file, limits)?;
    if password.encode_utf16().count() > MAX_PASSWORD {
        return Err(Error::WrongPassword);
    }
    let default_password = password == DEFAULT_WORKBOOK_PASSWORD;
    let password: Vec<u8> = password.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let password = Secret::new(password);
    let stop = || limits.stop();
    let secret = match &info {
        Info::Agile(a) => {
            let p = &a.password;
            (p.hash).spin(&p.salt, password.bytes(), p.spin_count, &stop)?
        }
        Info::Standard(s) => s.key_of(password.bytes(), &stop)?,
    };
    let key = Key {
        header_id: id_of(&info),
        secret,
        default_password,
    };
    let package = decrypt(&file, &info, &key)?;
    Ok(Unlocked { package, key })
}

/// Opens `bytes` with the key of an earlier [`unlock`].
pub fn unlock_with(bytes: &[u8], key: &Key, limits: &Limits) -> Result<Vec<u8>, Error> {
    let file = open(bytes, limits)?;
    let info = read_info(&file, limits)?;
    if id_of(&info) != key.header_id {
        return Err(Error::KeyMismatch);
    }
    decrypt(&file, &info, key)
}

/// Encrypts `package`, an edited form of the package in `original`, with the password and in the
/// way `original` has. What else is in `original` stays as it is. `key` is the one that opened it.
pub fn relock(
    package: &[u8],
    original: &[u8],
    key: &Key,
    limits: &Limits,
) -> Result<Vec<u8>, Error> {
    let file = open(original, limits)?;
    let info = read_info(&file, limits)?;
    if id_of(&info) != key.header_id {
        return Err(Error::KeyMismatch);
    }
    if !package.starts_with(b"PK") {
        return Err(damaged("the content is no package"));
    }
    let header = file.stream(INFO)?;
    let (header, stream) = relock::streams(header, &info, &key.secret, package)?;
    let mut out = cfb::Writer::copy_of(&file)?;
    out.replace(INFO, header).replace(PACKAGE, stream);
    Ok(out.finish()?)
}

fn open<'a>(bytes: &'a [u8], limits: &Limits) -> Result<Compound<'a>, Error> {
    let limits = cfb::Limits {
        max_input_bytes: limits.max_input_bytes,
        ..cfb::Limits::default()
    };
    let file = Compound::open(bytes, &limits)?;
    if !file.contains(INFO) || !file.contains(PACKAGE) {
        return Err(Error::NotEncrypted);
    }
    Ok(file)
}

fn read_info(file: &Compound<'_>, limits: &Limits) -> Result<Info, Error> {
    let size = file.entry(INFO).map_or(0, |e| e.size);
    if size > info::MAX_BYTES {
        return Err(Error::Limit(format!("a header of {size} bytes")));
    }
    let info = info::parse(&file.stream(INFO)?)?;
    if let Info::Agile(a) = &info {
        let n = a.password.spin_count;
        if n > limits.max_spin_count {
            return Err(Error::Limit(format!("a password hashed {n} times")));
        }
    }
    Ok(info)
}

/// What the password is checked with, and nothing of the content.
fn id_of(info: &Info) -> [u8; 32] {
    let mut h = Sha256::new();
    let mut add = |part: &[u8]| {
        h.update((part.len() as u64).to_le_bytes());
        h.update(part);
    };
    match info {
        Info::Agile(a) => {
            let p = &a.password;
            add(b"agile");
            add(&p.spin_count.to_le_bytes());
            add(&[p.hash as u8, p.key_bytes as u8]);
            add(&p.salt);
            add(&p.verifier);
            add(&p.verifier_hash);
        }
        Info::Standard(s) => {
            add(b"standard");
            add(&[s.key_bytes as u8]);
            add(&s.salt);
            add(&s.verifier);
            add(&s.verifier_hash);
        }
    }
    h.finalize().into()
}

/// Checks the key, then the content, and answers the package.
fn decrypt(file: &Compound<'_>, info: &Info, key: &Key) -> Result<Vec<u8>, Error> {
    match info {
        Info::Agile(a) => {
            let content_key = a.content_key(&key.secret)?;
            let stream = file.stream(PACKAGE)?;
            a.check_content(&content_key, &stream)?;
            let c = &a.content;
            let segment = |n: u32| Chain::Cbc(c.hash.iv(&c.salt, &n.to_le_bytes()));
            package(stream, &content_key, segment)
        }
        Info::Standard(s) => {
            s.check_key(&key.secret)?;
            package(file.stream(PACKAGE)?, &key.secret, |_| Chain::Ecb)
        }
    }
}

/// The stream of the package is its size, eight bytes, and its encrypted bytes. `chain` says how
/// the segment of a number is encrypted.
fn package(
    mut stream: Vec<u8>,
    key: &Secret,
    chain: impl Fn(u32) -> Chain,
) -> Result<Vec<u8>, Error> {
    let Some((size, content)) = stream.split_first_chunk_mut::<8>() else {
        return Err(damaged("the content has no size"));
    };
    let size = u64::from_le_bytes(*size);
    let whole = content.len() / cipher::BLOCK * cipher::BLOCK;
    if size > whole as u64 {
        return Err(damaged("the content is shorter than its size"));
    }
    let size = size as usize;
    // Bytes behind the block the package ends in belong to nobody.
    let content = &mut content[..size.next_multiple_of(cipher::BLOCK)];
    for (n, segment) in (0..).zip(content.chunks_mut(SEGMENT)) {
        chain(n).decrypt(key, segment)?;
    }
    stream.drain(..8);
    stream.truncate(size);
    if !stream.starts_with(b"PK") {
        return Err(damaged("the content is no package"));
    }
    Ok(stream)
}

impl Agile {
    /// The key of the content, once the hashed password `spun` is found to be the right one.
    fn content_key(&self, spun: &Secret) -> Result<Secret, Error> {
        let p = &self.password;
        let open = |purpose: [u8; 8], from: &[u8]| {
            let key = p.hash.key(spun, &purpose, p.key_bytes);
            Chain::Cbc(cipher::fit(&p.salt)).opened(&key, from)
        };
        let verifier = open(cipher::VERIFIER, &p.verifier)?;
        let expected = open(cipher::VERIFIER_HASH, &p.verifier_hash)?;
        let is = p.hash.of(&[&verifier.bytes()[..p.salt.len()]]);
        if !cipher::ct_eq(is.bytes(), &expected.bytes()[..p.hash.size()]) {
            return Err(Error::WrongPassword);
        }
        let key = open(cipher::CONTENT_KEY, &p.content_key)?;
        Ok(Secret::new(key.bytes()[..self.content.key_bytes].to_vec()))
    }

    /// Compares the checksum of the content, which only the holder of the key can make.
    fn check_content(&self, key: &Secret, stream: &[u8]) -> Result<(), Error> {
        let c = &self.content;
        let open = |purpose: [u8; 8], from: &[u8]| {
            Chain::Cbc(c.hash.iv(&c.salt, &purpose)).opened(key, from)
        };
        let hmac_key = open(cipher::HMAC_KEY, &self.hmac_key)?;
        let expected = open(cipher::HMAC_VALUE, &self.hmac_value)?;
        let n = c.hash.size().min(hmac_key.bytes().len());
        let is = c.hash.hmac(&hmac_key.bytes()[..n], stream);
        if cipher::ct_eq(is.bytes(), &expected.bytes()[..c.hash.size()]) {
            Ok(())
        } else {
            Err(damaged("the content is not what was encrypted"))
        }
    }
}

impl Standard {
    /// The key of the content that `password` gives.
    fn key_of(&self, password: &[u8], stop: &dyn Fn() -> bool) -> Result<Secret, Error> {
        let spun = HashAlg::Sha1.spin(&self.salt, password, info::STANDARD_SPIN, stop)?;
        let last = HashAlg::Sha1.of(&[spun.bytes(), &[0; 4]]);
        let half = |with: u8| {
            let mut block = [with; 64];
            for (b, h) in block.iter_mut().zip(last.bytes()) {
                *b ^= h;
            }
            HashAlg::Sha1.of(&[&block])
        };
        let mut key = Secret::new([half(0x36).bytes(), half(0x5C).bytes()].concat());
        key.shorten(self.key_bytes);
        Ok(key)
    }

    fn check_key(&self, key: &Secret) -> Result<(), Error> {
        let verifier = Chain::Ecb.opened(key, &self.verifier)?;
        let expected = Chain::Ecb.opened(key, &self.verifier_hash)?;
        let is = HashAlg::Sha1.of(&[verifier.bytes()]);
        if cipher::ct_eq(is.bytes(), &expected.bytes()[..HashAlg::Sha1.size()]) {
            Ok(())
        } else {
            Err(Error::WrongPassword)
        }
    }
}
