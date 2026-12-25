//! The hashes and the cipher of an encrypted package.

use aes::cipher::{
    Array, BlockCipherDecrypt, BlockCipherEncrypt, BlockModeDecrypt, BlockModeEncrypt, KeyInit,
    KeyIvInit,
};
use aes::{Aes128, Aes192, Aes256};
use hmac::{Hmac, Mac};
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha384, Sha512};

use super::Error;

/// The block of AES.
pub(super) const BLOCK: usize = 16;
/// Rounds of a password between two looks at whether to stop.
const ROUNDS: u32 = 4096;

/// What a derived key is for (2.3.4.13 and 2.3.4.14).
pub(super) const VERIFIER: [u8; 8] = [0xFE, 0xA7, 0xD2, 0x76, 0x3B, 0x4B, 0x9E, 0x79];
pub(super) const VERIFIER_HASH: [u8; 8] = [0xD7, 0xAA, 0x0F, 0x6D, 0x30, 0x61, 0x34, 0x4E];
pub(super) const CONTENT_KEY: [u8; 8] = [0x14, 0x6E, 0x0B, 0xE7, 0xAB, 0xAC, 0xD0, 0xD6];
pub(super) const HMAC_KEY: [u8; 8] = [0x5F, 0xB2, 0xAD, 0x01, 0x0C, 0xB9, 0xE1, 0xF6];
pub(super) const HMAC_VALUE: [u8; 8] = [0xA0, 0x67, 0x7F, 0x02, 0xB2, 0x2C, 0x84, 0x33];

/// Bytes nobody else should read. They are overwritten when dropped, and `Debug` hides them.
#[derive(Clone)]
pub(super) struct Secret(Vec<u8>);

impl Secret {
    pub fn new(bytes: Vec<u8>) -> Secret {
        Secret(bytes)
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn shorten(&mut self, len: usize) {
        self.0[len..].fill(0);
        self.0.truncate(len);
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.fill(0);
        // So that the compiler does not leave the line above out.
        std::hint::black_box(&self.0);
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret")
    }
}

/// Compares without telling by the time it takes where the difference is.
pub(super) fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// `bytes` cut or filled up to `N` bytes the way of 2.3.4.12.
pub(super) fn fit<const N: usize>(bytes: &[u8]) -> [u8; N] {
    let mut out = [0x36; N];
    let n = bytes.len().min(N);
    out[..n].copy_from_slice(&bytes[..n]);
    out
}

/// A hash function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HashAlg {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

/// Runs `$run` with `$D` as the hash function.
macro_rules! with_hash {
    ($alg:expr, $D:ident => $run:expr) => {
        match $alg {
            HashAlg::Sha1 => {
                type $D = Sha1;
                $run
            }
            HashAlg::Sha256 => {
                type $D = Sha256;
                $run
            }
            HashAlg::Sha384 => {
                type $D = Sha384;
                $run
            }
            HashAlg::Sha512 => {
                type $D = Sha512;
                $run
            }
        }
    };
}

impl HashAlg {
    /// The length of a hash, bytes.
    pub fn size(self) -> usize {
        match self {
            HashAlg::Sha1 => 20,
            HashAlg::Sha256 => 32,
            HashAlg::Sha384 => 48,
            HashAlg::Sha512 => 64,
        }
    }

    pub fn of(self, parts: &[&[u8]]) -> Secret {
        with_hash!(self, D => {
            let mut h = D::new();
            parts.iter().for_each(|p| h.update(p));
            Secret(h.finalize().to_vec())
        })
    }

    pub fn hmac(self, key: &[u8], bytes: &[u8]) -> Secret {
        with_hash!(self, D => {
            let mut mac = <Hmac<D> as Mac>::new_from_slice(key).expect("a key of any length");
            mac.update(bytes);
            Secret(mac.finalize().into_bytes().to_vec())
        })
    }

    /// The hash of `salt` and `password`, hashed `rounds` times more with the number of the round.
    pub fn spin(
        self,
        salt: &[u8],
        password: &[u8],
        rounds: u32,
        stop: &dyn Fn() -> bool,
    ) -> Result<Secret, Error> {
        with_hash!(self, D => {
            let mut h = D::new().chain_update(salt).chain_update(password).finalize();
            for i in 0..rounds {
                if i % ROUNDS == 0 && stop() {
                    return Err(Error::Cancelled);
                }
                h = D::new().chain_update(i.to_le_bytes()).chain_update(h).finalize();
            }
            Ok(Secret(h.to_vec()))
        })
    }

    /// The key of `len` bytes, at most 32, that the hashed password `spun` gives for `purpose`.
    pub fn key(self, spun: &Secret, purpose: &[u8; 8], len: usize) -> Secret {
        let hash = self.of(&[spun.bytes(), purpose]);
        Secret(fit::<32>(hash.bytes())[..len].to_vec())
    }

    /// The IV that `salt` gives for a purpose or the number of a segment.
    pub fn iv(self, salt: &[u8], of: &[u8]) -> [u8; BLOCK] {
        fit(self.of(&[salt, of]).bytes())
    }
}

/// How the blocks of a run of bytes hang together.
pub(super) enum Chain {
    /// Each one by itself.
    Ecb,
    /// Each one mixed with the one before it, the first with these bytes.
    Cbc([u8; BLOCK]),
}

/// Runs `$run` of a cipher and of a chain of it over the blocks of `$bytes`.
macro_rules! over_blocks {
    ($chain:expr, $key:expr, $bytes:expr, $run:ident, $Chained:ident) => {{
        let key = $key.bytes();
        let (blocks, rest) = Array::slice_as_chunks_mut($bytes);
        let bad = |_| super::damaged("a key of an odd length");
        if !rest.is_empty() {
            return Err(super::damaged("a part of a block"));
        }
        macro_rules! with {
            ($Aes:ty) => {
                match $chain {
                    Chain::Ecb => <$Aes>::new_from_slice(key).map_err(bad)?.$run(blocks),
                    Chain::Cbc(iv) => cbc::$Chained::<$Aes>::new_from_slices(key, iv)
                        .map_err(bad)?
                        .$run(blocks),
                }
            };
        }
        match key.len() {
            16 => with!(Aes128),
            24 => with!(Aes192),
            _ => with!(Aes256),
        }
        Ok(())
    }};
}

impl Chain {
    /// Decrypts `bytes`, whole blocks, where they are.
    pub fn decrypt(&self, key: &Secret, bytes: &mut [u8]) -> Result<(), Error> {
        over_blocks!(self, key, bytes, decrypt_blocks, Decryptor)
    }

    /// Encrypts `bytes`, whole blocks, where they are.
    pub fn encrypt(&self, key: &Secret, bytes: &mut [u8]) -> Result<(), Error> {
        over_blocks!(self, key, bytes, encrypt_blocks, Encryptor)
    }

    /// `bytes` decrypted.
    pub fn opened(&self, key: &Secret, bytes: &[u8]) -> Result<Secret, Error> {
        let mut out = Secret(bytes.to_vec());
        self.decrypt(key, &mut out.0)?;
        Ok(out)
    }

    /// `bytes`, filled up with zeros to whole blocks, encrypted.
    pub fn closed(&self, key: &Secret, bytes: &[u8]) -> Result<Vec<u8>, Error> {
        let mut out = bytes.to_vec();
        out.resize(bytes.len().next_multiple_of(BLOCK), 0);
        self.encrypt(key, &mut out)?;
        Ok(out)
    }
}
