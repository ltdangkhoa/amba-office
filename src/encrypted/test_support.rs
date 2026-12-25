//! Encrypted packages this crate did not make.
//!
//! `vectors/*.bin` were made by `vectors/make.py`, which shares no code with this module: the
//! hashes are those of Python's hashlib and AES is that of OpenSSL. The password and the content
//! are made up: a small document with 9,000 bytes of filler, and a workbook with one number.

use super::{INFO, PACKAGE};
use crate::cfb::Writer;

pub(crate) const PASSWORD: &str = "Mật khẩu 12";
pub(crate) const SHA512: &[u8] = include_bytes!("vectors/agile_sha512.bin");
pub(crate) const SHA1: &[u8] = include_bytes!("vectors/agile_sha1.bin");
pub(crate) const MIXED: &[u8] = include_bytes!("vectors/agile_mixed.bin");
pub(crate) const STANDARD: &[u8] = include_bytes!("vectors/standard_128.bin");
pub(crate) const STANDARD_256: &[u8] = include_bytes!("vectors/standard_256.bin");

/// The two streams of a vector.
pub(crate) fn streams(vector: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let (n, rest) = vector.split_first_chunk::<4>().unwrap();
    let (info, package) = rest.split_at(u32::from_le_bytes(*n) as usize);
    (info.to_vec(), package.to_vec())
}

pub(crate) fn file_of(info: &[u8], package: &[u8]) -> Vec<u8> {
    let mut w = Writer::new();
    w.stream(INFO, info.to_vec());
    w.stream(PACKAGE, package.to_vec());
    w.finish().unwrap()
}

pub(crate) fn file(vector: &[u8]) -> Vec<u8> {
    let (info, package) = streams(vector);
    file_of(&info, &package)
}
