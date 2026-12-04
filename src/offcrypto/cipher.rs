//! The ciphers and key derivations of [MS-OFFCRYPTO] for binary documents: RC4, the RC4 key
//! of "Office binary document RC4" (2.3.6) and of "RC4 CryptoAPI" (2.3.5), and XOR
//! obfuscation method 1 (2.3.7).

use md5::{Digest, Md5};
use sha1::Sha1;

use super::CryptoError;

/// The RC4 stream cipher.
pub(crate) struct Rc4 {
    s: [u8; 256],
    i: u8,
    j: u8,
}

impl Rc4 {
    pub fn new(key: &[u8]) -> Rc4 {
        let mut s = [0u8; 256];
        for (k, v) in s.iter_mut().enumerate() {
            *v = k as u8;
        }
        let mut j = 0u8;
        for i in 0..256 {
            j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
            s.swap(i, j as usize);
        }
        Rc4 { s, i: 0, j: 0 }
    }

    pub fn apply(&mut self, data: &mut [u8]) {
        for b in data {
            self.i = self.i.wrapping_add(1);
            self.j = self.j.wrapping_add(self.s[self.i as usize]);
            self.s.swap(self.i as usize, self.j as usize);
            let k =
                self.s[(self.s[self.i as usize].wrapping_add(self.s[self.j as usize])) as usize];
            *b ^= k;
        }
    }
}

/// Equality that takes the same time whatever the inputs hold.
pub(crate) fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn utf16(password: &str) -> Vec<u8> {
    password.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// Longest password Office accepts (255 characters).
pub(crate) const MAX_PASSWORD: usize = 255;

/// The secret a password derives, kept per open file instead of the password itself.
#[derive(Clone)]
pub(crate) enum Secret {
    /// XOR obfuscation: the 16-byte XOR array.
    Xor([u8; 16]),
    /// Office binary RC4: the truncated second hash.
    Rc4([u8; 5]),
    /// RC4 CryptoAPI: the base hash and the key length in bytes.
    CryptoApi([u8; 20], usize),
}

impl Drop for Secret {
    fn drop(&mut self) {
        match self {
            Secret::Xor(a) => a.fill(0),
            Secret::Rc4(a) => a.fill(0),
            Secret::CryptoApi(a, _) => a.fill(0),
        }
    }
}

impl Secret {
    /// The RC4 key of block `block`.
    pub fn block_key(&self, block: u32) -> Vec<u8> {
        match self {
            Secret::Rc4(h1) => {
                let mut m = Md5::new();
                m.update(h1);
                m.update(block.to_le_bytes());
                m.finalize().to_vec()
            }
            Secret::CryptoApi(h0, len) => {
                let mut m = Sha1::new();
                m.update(h0);
                m.update(block.to_le_bytes());
                let h = m.finalize();
                let mut key = h[..*len].to_vec();
                if *len == 5 {
                    key.resize(16, 0);
                }
                key
            }
            Secret::Xor(_) => Vec::new(),
        }
    }
}

/// The RC4 encryption header of a binary document: the version and what follows it.
#[derive(Clone)]
pub(crate) enum Header {
    /// Office binary RC4 (version 1.1).
    Rc4 { salt: [u8; 16], verifier: [u8; 32] },
    /// RC4 CryptoAPI (version 2.2, 3.2 or 4.2).
    CryptoApi {
        salt: [u8; 16],
        verifier: [u8; 36],
        key_len: usize,
    },
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

impl Header {
    /// Parses the header at the start of `b`; returns it and its length.
    pub fn parse(b: &[u8]) -> Result<(Header, usize), CryptoError> {
        let bad = |why: &str| CryptoError::Corrupt(format!("encryption header: {why}"));
        let (major, minor) = (
            u16_at(b, 0).ok_or_else(|| bad("short"))?,
            u16_at(b, 2).unwrap_or(0),
        );
        match (major, minor) {
            (1, 1) => {
                let body = b.get(4..52).ok_or_else(|| bad("short"))?;
                let mut salt = [0; 16];
                salt.copy_from_slice(&body[..16]);
                let mut verifier = [0; 32];
                verifier.copy_from_slice(&body[16..]);
                Ok((Header::Rc4 { salt, verifier }, 52))
            }
            (2..=4, 2) => {
                let size = u32_at(b, 8).ok_or_else(|| bad("short"))? as usize;
                if !(32..=1024).contains(&size) {
                    return Err(bad("header size"));
                }
                let h = b.get(12..12 + size).ok_or_else(|| bad("short"))?;
                let (alg, bits) = (u32_at(h, 8).unwrap_or(0), u32_at(h, 16).unwrap_or(0));
                if alg != 0x6801 && alg != 0 {
                    return Err(CryptoError::Unsupported(format!("algorithm 0x{alg:04X}")));
                }
                let bits = if bits == 0 { 40 } else { bits as usize };
                if !(40..=128).contains(&bits) || bits % 8 != 0 {
                    return Err(bad("key size"));
                }
                let v = 12 + size;
                if u32_at(b, v) != Some(16) || u32_at(b, v + 36) != Some(20) {
                    return Err(bad("verifier sizes"));
                }
                let mut salt = [0; 16];
                salt.copy_from_slice(b.get(v + 4..v + 20).ok_or_else(|| bad("short"))?);
                let mut verifier = [0; 36];
                verifier[..16].copy_from_slice(b.get(v + 20..v + 36).ok_or_else(|| bad("short"))?);
                verifier[16..].copy_from_slice(b.get(v + 40..v + 60).ok_or_else(|| bad("short"))?);
                Ok((
                    Header::CryptoApi {
                        salt,
                        verifier,
                        key_len: bits / 8,
                    },
                    v + 60,
                ))
            }
            _ => Err(CryptoError::Unsupported(format!(
                "encryption version {major}.{minor}"
            ))),
        }
    }

    /// The secret of `password`, or [`CryptoError::WrongPassword`].
    pub fn unlock(&self, password: &str) -> Result<Secret, CryptoError> {
        if password.chars().count() > MAX_PASSWORD {
            return Err(CryptoError::WrongPassword);
        }
        let pw = utf16(password);
        let (secret, mut check, digest_len): (Secret, Vec<u8>, usize) = match self {
            Header::Rc4 { salt, verifier } => {
                let h0 = Md5::digest(&pw);
                let mut m = Md5::new();
                for _ in 0..16 {
                    m.update(&h0[..5]);
                    m.update(salt);
                }
                let mut h1 = [0; 5];
                h1.copy_from_slice(&m.finalize()[..5]);
                (Secret::Rc4(h1), verifier.to_vec(), 16)
            }
            Header::CryptoApi {
                salt,
                verifier,
                key_len,
            } => {
                let mut m = Sha1::new();
                m.update(salt);
                m.update(&pw);
                let mut h0 = [0; 20];
                h0.copy_from_slice(&m.finalize());
                (Secret::CryptoApi(h0, *key_len), verifier.to_vec(), 20)
            }
        };
        Rc4::new(&secret.block_key(0)).apply(&mut check);
        let (plain, hash) = check.split_at(16);
        let ok = match self {
            Header::Rc4 { .. } => ct_eq(&Md5::digest(plain), &hash[..digest_len]),
            Header::CryptoApi { .. } => ct_eq(&Sha1::digest(plain), &hash[..digest_len]),
        };
        check.fill(0);
        if ok {
            Ok(secret)
        } else {
            Err(CryptoError::WrongPassword)
        }
    }
}

// --- XOR obfuscation method 1 (MS-OFFCRYPTO 2.3.7) ---

const INITIAL_CODE: [u16; 15] = [
    0xE1F0, 0x1D0F, 0xCC9C, 0x84C0, 0x110C, 0x0E10, 0xF1CE, 0x313E, 0x1872, 0xE139, 0xD40F, 0x84F9,
    0x280C, 0xA96A, 0x4EC3,
];

const XOR_MATRIX: [u16; 105] = [
    0xAEFC, 0x4DD9, 0x9BB2, 0x2745, 0x4E8A, 0x9D14, 0x2A09, 0x7B61, 0xF6C2, 0xFDA5, 0xEB6B, 0xC6F7,
    0x9DCF, 0x2BBF, 0x4563, 0x8AC6, 0x05AD, 0x0B5A, 0x16B4, 0x2D68, 0x5AD0, 0x0375, 0x06EA, 0x0DD4,
    0x1BA8, 0x3750, 0x6EA0, 0xDD40, 0xD849, 0xA0B3, 0x5147, 0xA28E, 0x553D, 0xAA7A, 0x44D5, 0x6F45,
    0xDE8A, 0xAD35, 0x4A4B, 0x9496, 0x390D, 0x721A, 0xEB23, 0xC667, 0x9CEF, 0x29FF, 0x53FE, 0xA7FC,
    0x5FD9, 0x47D3, 0x8FA6, 0x0F6D, 0x1EDA, 0x3DB4, 0x7B68, 0xF6D0, 0xB861, 0x60E3, 0xC1C6, 0x93AD,
    0x377B, 0x6EF6, 0xDDEC, 0x45A0, 0x8B40, 0x06A1, 0x0D42, 0x1A84, 0x3508, 0x6A10, 0xAA51, 0x4483,
    0x8906, 0x022D, 0x045A, 0x08B4, 0x1168, 0x76B4, 0xED68, 0xCAF1, 0x85C3, 0x1BA7, 0x374E, 0x6E9C,
    0x3730, 0x6E60, 0xDCC0, 0xA9A1, 0x4363, 0x86C6, 0x1DAD, 0x3331, 0x6662, 0xCCC4, 0x89A9, 0x0373,
    0x06E6, 0x0DCC, 0x1021, 0x2042, 0x4084, 0x8108, 0x1231, 0x2462, 0x48C4,
];

const PAD: [u8; 15] = [
    0xBB, 0xFF, 0xFF, 0xBA, 0xFF, 0xFF, 0xB9, 0x80, 0x00, 0xBE, 0x0F, 0x00, 0xBF, 0x0F, 0x00,
];

/// The password as the single-byte array XOR obfuscation uses (at most 15 bytes): the low
/// byte of each UTF-16 unit, or its high byte when the low one is zero.
fn xor_bytes(password: &str) -> Vec<u8> {
    password
        .encode_utf16()
        .take(15)
        .map(|u| {
            if u & 0xFF != 0 {
                u as u8
            } else {
                (u >> 8) as u8
            }
        })
        .collect()
}

/// The 16-bit password verifier (CreatePasswordVerifier_Method1).
pub(crate) fn xor_verifier(password: &str) -> u16 {
    let pw = xor_bytes(password);
    let mut v: u16 = 0;
    for &b in pw.iter().rev().chain(std::iter::once(&(pw.len() as u8))) {
        let high = if v & 0x4000 == 0 { 0 } else { 1 };
        v = (high | ((v << 1) & 0x7FFF)) ^ b as u16;
    }
    v ^ 0xCE4B
}

/// The 16-bit XOR key (CreateXorKey_Method1).
pub(crate) fn xor_key(password: &str) -> u16 {
    let pw = xor_bytes(password);
    if pw.is_empty() {
        return 0;
    }
    let mut key = INITIAL_CODE[pw.len() - 1];
    let mut element = XOR_MATRIX.len();
    for &c in pw.iter().rev() {
        let mut c = c;
        for _ in 0..7 {
            element -= 1;
            if c & 0x40 != 0 {
                key ^= XOR_MATRIX[element];
            }
            c = c.wrapping_mul(2);
        }
    }
    key
}

/// The 16-byte XOR array (CreateXorArray_Method1).
pub(crate) fn xor_array(password: &str) -> [u8; 16] {
    let pw = xor_bytes(password);
    let key = xor_key(password);
    let (hi, lo) = ((key >> 8) as u8, key as u8);
    let ror = |a: u8, b: u8| (a ^ b).rotate_right(1);
    let mut out = [0u8; 16];
    let mut i = pw.len();
    if pw.is_empty() {
        return out;
    }
    if i % 2 == 1 {
        out[i] = ror(PAD[0], hi);
        i -= 1;
        out[i] = ror(pw[pw.len() - 1], lo);
    }
    while i > 0 {
        i -= 1;
        out[i] = ror(pw[i], hi);
        i -= 1;
        out[i] = ror(pw[i], lo);
    }
    let mut i = 15usize;
    let mut pad = 15 - pw.len() as isize;
    while pad > 0 {
        out[i] = ror(PAD[pad as usize], hi);
        i -= 1;
        pad -= 1;
        out[i] = ror(PAD[pad as usize], lo);
        i = i.wrapping_sub(1);
        pad -= 1;
    }
    out
}

/// Decrypts one XOR-obfuscated byte with array entry `k`.
pub(crate) fn xor_decrypt(b: u8, k: u8) -> u8 {
    (b ^ k).rotate_right(5)
}

/// Encrypts one byte with array entry `k` (the inverse of [`xor_decrypt`]).
pub(crate) fn xor_encrypt(b: u8, k: u8) -> u8 {
    b.rotate_left(5) ^ k
}

/// Applies the RC4 keystream of `secret` to `data[range]` for every range in `ranges`, where
/// byte `p` of `data` uses byte `p % block` of the keystream of block `p / block`.
pub(crate) fn rc4_positions(
    data: &mut [u8],
    ranges: &[(usize, usize)],
    secret: &Secret,
    block: usize,
) {
    let mut current: Option<(usize, Vec<u8>)> = None;
    for &(start, end) in ranges {
        let mut p = start;
        while p < end.min(data.len()) {
            let n = p / block;
            if current.as_ref().map(|c| c.0) != Some(n) {
                let mut ks = vec![0u8; block];
                Rc4::new(&secret.block_key(n as u32)).apply(&mut ks);
                current = Some((n, ks));
            }
            let ks = &current.as_ref().map(|c| &c.1).expect("set above");
            let stop = end.min(data.len()).min((n + 1) * block);
            for q in p..stop {
                data[q] ^= ks[q % block];
            }
            p = stop;
        }
    }
}

/// The salt and encrypted verifier for a new RC4 header (fixtures only): deterministic per
/// password so test files are reproducible.
#[cfg(any(test, feature = "test-support", debug_assertions))]
pub(crate) fn new_header(crypto_api: bool, password: &str) -> Vec<u8> {
    use sha2::Sha256;
    let seed = Sha256::digest(format!("amba offcrypto fixture {password}").as_bytes());
    let mut salt = [0u8; 16];
    salt.copy_from_slice(&seed[..16]);
    let plain: Vec<u8> = seed[16..32].to_vec();
    let mut out = Vec::new();
    if crypto_api {
        let mut m = Sha1::new();
        m.update(salt);
        m.update(utf16(password));
        let mut h0 = [0; 20];
        h0.copy_from_slice(&m.finalize());
        let secret = Secret::CryptoApi(h0, 16);
        let mut v = plain.clone();
        v.extend(Sha1::digest(&plain));
        Rc4::new(&secret.block_key(0)).apply(&mut v);
        let csp: Vec<u8> = utf16("Microsoft Enhanced Cryptographic Provider v1.0\0");
        let mut h = Vec::new();
        for x in [0x04u32, 0, 0x6801, 0x8004, 128, 1, 0, 0] {
            h.extend(x.to_le_bytes());
        }
        h.extend(csp);
        out.extend([2, 0, 2, 0]);
        out.extend(0x04u32.to_le_bytes());
        out.extend((h.len() as u32).to_le_bytes());
        out.extend(h);
        out.extend(16u32.to_le_bytes());
        out.extend(salt);
        out.extend(&v[..16]);
        out.extend(20u32.to_le_bytes());
        out.extend(&v[16..]);
    } else {
        let h0 = Md5::digest(utf16(password));
        let mut m = Md5::new();
        for _ in 0..16 {
            m.update(&h0[..5]);
            m.update(salt);
        }
        let mut h1 = [0; 5];
        h1.copy_from_slice(&m.finalize()[..5]);
        let mut v = plain.clone();
        v.extend(Md5::digest(&plain));
        Rc4::new(&Secret::Rc4(h1).block_key(0)).apply(&mut v);
        out.extend([1, 0, 1, 0]);
        out.extend(salt);
        out.extend(v);
    }
    out
}
