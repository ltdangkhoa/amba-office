//! Packages encrypted with a new password, for tests. This crate sets no passwords otherwise.

use super::cipher::{self, Chain, HashAlg};
use super::info::{parse, Info};
use super::{relock, Error, INFO, PACKAGE};
use crate::cfb::Writer;

pub(crate) const SHA512: &[u8] = include_bytes!("vectors/agile_sha512.bin");
pub(crate) const STANDARD: &[u8] = include_bytes!("vectors/standard_128.bin");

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

/// `package` under `password`: agile with SHA-512, or standard encryption. Each call has a salt
/// of its own, so no key opens the files of two calls.
pub fn lock_new(package: &[u8], password: &str, agile: bool) -> Result<Vec<u8>, Error> {
    let (header, _) = streams(if agile { SHA512 } else { STANDARD });
    let password: Vec<u8> = password.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let (salt, verifier) = (relock::random(16)?, relock::random(16)?);
    let (header, secret) = match parse(&header)? {
        Info::Agile(a) => {
            let p = &a.password;
            let spun = p.hash.spin(&salt, &password, p.spin_count, &|| false)?;
            let seal = |purpose: [u8; 8], bytes: &[u8]| {
                let key = p.hash.key(&spun, &purpose, p.key_bytes);
                Chain::Cbc(cipher::fit(&salt)).closed(&key, bytes)
            };
            let hash = p.hash.of(&[&verifier]);
            let (input, value) = (
                seal(cipher::VERIFIER, &verifier)?,
                seal(cipher::VERIFIER_HASH, hash.bytes())?,
            );
            let new = vec![
                ("encryptedKey", "saltValue", salt),
                ("encryptedKey", "encryptedVerifierHashInput", input),
                ("encryptedKey", "encryptedVerifierHashValue", value),
            ];
            (relock::header_with(&header, new)?, spun)
        }
        Info::Standard(mut s) => {
            s.salt.copy_from_slice(&salt);
            let key = s.key_of(&password, &|| false)?;
            let hash = HashAlg::Sha1.of(&[&verifier]);
            // The header ends with the salt, the verifier, a length and the hash of the verifier.
            let mut header = header;
            let at = header.len() - 68;
            header[at..at + 16].copy_from_slice(&salt);
            header[at + 16..at + 32].copy_from_slice(&Chain::Ecb.closed(&key, &verifier)?);
            header[at + 36..].copy_from_slice(&Chain::Ecb.closed(&key, hash.bytes())?);
            (header, key)
        }
    };
    let info = parse(&header)?;
    let (header, stream) = relock::streams(header, &info, &secret, package)?;
    Ok(file_of(&header, &stream))
}

/// `file`, encrypted the agile way, asking for `rounds` rounds of hashing. No password opens it: for
/// tests of what happens while it is tried.
pub fn with_rounds(file: &[u8], rounds: u32) -> Result<Vec<u8>, Error> {
    let cfb = crate::cfb::Compound::open(file, &crate::cfb::Limits::default())?;
    let (header, package) = (cfb.stream(INFO)?, cfb.stream(PACKAGE)?);
    let text = String::from_utf8_lossy(&header[8..]).into_owned();
    let (before, rest) = text.split_once("spinCount=\"").unwrap_or_default();
    let after = rest.split_once('"').unwrap_or_default().1;
    let text = format!("{before}spinCount=\"{rounds}\"{after}");
    let header = [&header[..8], text.as_bytes()].concat();
    Ok(file_of(&header, &package))
}
