//! Encrypted packages this crate did not make.
//!
//! `vectors/*.bin` were made by `vectors/make.py`, which shares no code with this module: the
//! hashes are those of Python's hashlib and AES is that of OpenSSL. The password and the content
//! are made up: a small document with 9,000 bytes of filler, and a workbook with one number.

pub(crate) use super::test_writer::{file_of, streams, SHA512, STANDARD};

pub(crate) const PASSWORD: &str = "Mật khẩu 12";
pub(crate) const SHA1: &[u8] = include_bytes!("vectors/agile_sha1.bin");
pub(crate) const MIXED: &[u8] = include_bytes!("vectors/agile_mixed.bin");
pub(crate) const STANDARD_256: &[u8] = include_bytes!("vectors/standard_256.bin");

pub(crate) fn file(vector: &[u8]) -> Vec<u8> {
    let (info, package) = streams(vector);
    file_of(&info, &package)
}
