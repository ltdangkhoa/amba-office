//! `.doc`: the FIB `fEncrypted` flag (MS-DOC 2.2.6).
//!
//! RC4 and RC4 CryptoAPI: the encryption header (`lKey` bytes) opens the table stream; the
//! `WordDocument` stream after the 68-byte FIB base, the table stream after the header and the
//! whole `Data` stream are encrypted, the RC4 key changing every 512 stream bytes.
//! XOR obfuscation (`fObfuscated`): `lKey` holds the password verifier and the same ranges
//! (the whole table stream) use XOR array entry `p % 16`. No public sample of a Word
//! XOR-obfuscated file was available, so that method is checked by round trip only.

use super::cipher::{self, Header, Secret};
use super::{Cipher, CryptoError, Direction, Format, Found, Key, Lock, Method};

const FIB_BASE: usize = 68;
const ENCRYPTED: u16 = 0x0100;
const OBFUSCATED: u16 = 0x8000;
const BLOCK: usize = 512;

fn u16_at(b: &[u8], at: usize) -> Result<u16, CryptoError> {
    b.get(at..at + 2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or_else(|| CryptoError::Corrupt("short FIB".into()))
}
fn u32_at(b: &[u8], at: usize) -> Result<u32, CryptoError> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
        .ok_or_else(|| CryptoError::Corrupt("short FIB".into()))
}

fn stream(file: &crate::cfb::Compound<'_>, name: &str) -> Result<Vec<u8>, CryptoError> {
    file.stream(name)
        .map_err(|e| CryptoError::Corrupt(format!("{name}: {e}")))
}

fn table_name(flags: u16) -> &'static str {
    if flags & 0x0200 != 0 {
        "1Table"
    } else {
        "0Table"
    }
}

/// Whether the FIB has the flag of an encrypted file.
pub(super) fn says_encrypted(file: &crate::cfb::Compound<'_>) -> bool {
    let flags = stream(file, "WordDocument").and_then(|wd| u16_at(&wd, 0x0A));
    flags.is_ok_and(|flags| flags & ENCRYPTED != 0)
}

pub(super) fn find(file: &crate::cfb::Compound<'_>) -> Result<Found, CryptoError> {
    let wd = stream(file, "WordDocument")?;
    let flags = u16_at(&wd, 0x0A)?;
    if flags & ENCRYPTED == 0 {
        return Err(CryptoError::NotEncrypted);
    }
    let lkey = u32_at(&wd, 0x0E)?;
    let (method, header, cipher) = if flags & OBFUSCATED != 0 {
        (
            Method::Xor,
            lkey.to_le_bytes().to_vec(),
            Cipher::Xor {
                verifier: lkey as u16,
            },
        )
    } else {
        let table = stream(file, table_name(flags))?;
        let header = table
            .get(..lkey as usize)
            .ok_or_else(|| CryptoError::Corrupt("encryption header past the table".into()))?
            .to_vec();
        let (h, _) = Header::parse(&header)?;
        let m = if matches!(h, Header::Rc4 { .. }) {
            Method::Rc4
        } else {
            Method::CryptoApi
        };
        (m, header, Cipher::Rc4(h))
    };
    Ok(Found {
        lock: Lock {
            format: Format::Doc,
            method,
        },
        header,
        extra: flags as u32,
        cipher,
    })
}

fn apply(data: &mut [u8], from: usize, secret: &Secret, dir: Direction) {
    match secret {
        Secret::Xor(arr) => {
            for p in from..data.len() {
                data[p] = match dir {
                    Direction::Decrypt => cipher::xor_decrypt(data[p], arr[p % 16]),
                    Direction::Encrypt => cipher::xor_encrypt(data[p], arr[p % 16]),
                };
            }
        }
        _ => cipher::rc4_positions(data, &[(from, data.len())], secret, BLOCK),
    }
}

pub(super) fn transform(
    file: &crate::cfb::Compound<'_>,
    key: &Key,
    dir: Direction,
    out: &mut crate::cfb::Writer,
) -> Result<(), CryptoError> {
    let mut wd = stream(file, "WordDocument")?;
    if wd.len() < FIB_BASE {
        return Err(CryptoError::Corrupt("short FIB".into()));
    }
    let flags = key.extra as u16;
    let tname = table_name(flags);
    let mut table = stream(file, tname)?;
    let xor = key.lock.method == Method::Xor;
    let header_len = if xor { 0 } else { key.header.len() };
    if !xor && table.get(..header_len) != Some(&key.header[..]) {
        return Err(CryptoError::Corrupt(
            "table stream does not start with the header".into(),
        ));
    }
    apply(&mut wd, FIB_BASE, &key.secret, dir);
    apply(&mut table, header_len, &key.secret, dir);
    // The file keeps its own flags (a full save clears `fComplex` and `cQuickSaves`); only the
    // encryption bits change.
    let lock_bits = ENCRYPTED | OBFUSCATED;
    let own = u16_at(&wd, 0x0A)? & !lock_bits;
    let new_flags = match dir {
        Direction::Decrypt => own,
        Direction::Encrypt => own | (flags & lock_bits),
    };
    wd[0x0A..0x0C].copy_from_slice(&new_flags.to_le_bytes());
    if xor && dir == Direction::Encrypt {
        wd[0x0E..0x12].copy_from_slice(&key.header);
    }
    out.replace("WordDocument", wd);
    out.replace(tname, table);
    if file.contains("Data") {
        let mut data = stream(file, "Data")?;
        apply(&mut data, 0, &key.secret, dir);
        out.replace("Data", data);
    }
    Ok(())
}

/// The encryption header and FIB flags for a new password (fixtures only).
#[cfg(any(test, feature = "test-support", debug_assertions))]
pub(super) fn new_header(
    file: &crate::cfb::Compound<'_>,
    method: Method,
    password: &str,
) -> Result<(Vec<u8>, u32), CryptoError> {
    let wd = stream(file, "WordDocument")?;
    let flags = u16_at(&wd, 0x0A)? | ENCRYPTED;
    Ok(match method {
        Method::Xor => (
            (cipher::xor_verifier(password) as u32)
                .to_le_bytes()
                .to_vec(),
            (flags | OBFUSCATED) as u32,
        ),
        _ => (
            cipher::new_header(method == Method::CryptoApi, password),
            flags as u32,
        ),
    })
}

/// A plain file with the new header in place (fixtures only): RC4 headers open the table
/// stream, so every table offset of the FIB moves by the header length.
#[cfg(any(test, feature = "test-support", debug_assertions))]
pub(super) fn stage(file: &crate::cfb::Compound<'_>, key: &Key) -> Result<Vec<u8>, CryptoError> {
    let mut wd = stream(file, "WordDocument")?;
    let flags = key.extra as u16;
    let mut out =
        crate::cfb::Writer::copy_of(file).map_err(|e| CryptoError::Corrupt(e.to_string()))?;
    if key.lock.method == Method::Xor {
        wd[0x0E..0x12].copy_from_slice(&key.header);
    } else {
        let n = key.header.len() as u32;
        let csw = u16_at(&wd, 32)? as usize;
        let cslw = u16_at(&wd, 34 + csw * 2)? as usize;
        let at = 36 + csw * 2 + cslw * 4;
        let pairs = u16_at(&wd, at)? as usize;
        for i in 0..pairs {
            let p = at + 2 + i * 8;
            if u32_at(&wd, p + 4)? != 0 {
                let fc = u32_at(&wd, p)? + n;
                wd[p..p + 4].copy_from_slice(&fc.to_le_bytes());
            }
        }
        wd[0x0E..0x12].copy_from_slice(&n.to_le_bytes());
        let mut table = key.header.clone();
        table.extend(stream(file, table_name(flags))?);
        out.replace(table_name(flags), table);
    }
    out.replace("WordDocument", wd);
    out.finish()
        .map_err(|e| CryptoError::Corrupt(e.to_string()))
}
