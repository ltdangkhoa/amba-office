//! The `EncryptionInfo` stream. Every length that comes from the file is checked here, so the
//! rest of the module can take slices.

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use super::cipher::{HashAlg, BLOCK};
use super::{damaged, unsupported, Error};

/// The longest header that is read. Real ones have about a kilobyte, more with certificates.
pub(super) const MAX_BYTES: u64 = 1024 * 1024;
/// Rounds of a password in standard encryption (2.3.4.7).
pub(super) const STANDARD_SPIN: u32 = 50_000;
/// The longest salt that is read. Real ones have 16 bytes.
const LONGEST_SALT: u32 = 64;
/// The longest encrypted hash, key or verifier: a SHA-512, a salt.
const LONGEST_FIELD: usize = 64;

const F_CRYPTO_API: u32 = 0x04;
const F_EXTERNAL: u32 = 0x10;
const F_AES: u32 = 0x20;

pub(super) enum Info {
    Agile(Agile),
    Standard(Standard),
}

/// Agile encryption (2.3.4.10).
pub(super) struct Agile {
    pub content: Content,
    pub password: Password,
    pub hmac_key: Vec<u8>,
    pub hmac_value: Vec<u8>,
    /// Something else than the password opens the file too, such as a certificate.
    pub opens_otherwise: bool,
}

/// How the content is encrypted.
pub(super) struct Content {
    pub salt: Vec<u8>,
    pub hash: HashAlg,
    pub key_bytes: usize,
}

/// How the key of the content is encrypted with the password.
pub(super) struct Password {
    pub salt: Vec<u8>,
    pub hash: HashAlg,
    pub key_bytes: usize,
    pub spin_count: u32,
    /// Random bytes, as many as the salt has, and their hash: whether the password is right.
    pub verifier: Vec<u8>,
    pub verifier_hash: Vec<u8>,
    pub content_key: Vec<u8>,
}

/// Standard encryption (2.3.4.5).
pub(super) struct Standard {
    pub salt: [u8; 16],
    pub key_bytes: usize,
    pub verifier: [u8; 16],
    pub verifier_hash: [u8; 32],
}

pub(super) fn parse(bytes: &[u8]) -> Result<Info, Error> {
    let Some((head, rest)) = bytes.split_first_chunk::<8>() else {
        return Err(damaged("a header without a version"));
    };
    let word = |i: usize| u16::from_le_bytes([head[i], head[i + 1]]);
    match (word(0), word(2)) {
        (4, 4) => agile(rest).map(Info::Agile),
        (2..=4, 2) => standard(rest).map(Info::Standard),
        (3 | 4, 3) => Err(unsupported("extensible encryption")),
        (1, 1) => Err(unsupported("RC4")),
        (major, minor) => Err(unsupported(format!("version {major}.{minor}"))),
    }
}

fn standard(bytes: &[u8]) -> Result<Standard, Error> {
    let short = || damaged("a header that ends too early");
    let number = |b: &[u8], i: usize| {
        let four = b.get(i * 4..)?.first_chunk::<4>()?;
        Some(u32::from_le_bytes(*four))
    };
    let size = number(bytes, 0).ok_or_else(short)? as usize;
    let (header, rest) = bytes[4..].split_at_checked(size).ok_or_else(short)?;
    let field = |i| number(header, i).ok_or_else(short);
    let (flags, algorithm, hash, key_bits) = (field(0)?, field(2)?, field(3)?, field(4)?);
    if flags & F_EXTERNAL != 0 {
        return Err(unsupported("a cipher from elsewhere"));
    }
    if flags & F_AES == 0 || flags & F_CRYPTO_API == 0 {
        return Err(unsupported("RC4"));
    }
    let key_bytes = match (algorithm, key_bits) {
        (0 | 0x660E, 128) => 16,
        (0 | 0x660F, 192) => 24,
        (0 | 0x6610, 256) => 32,
        _ => {
            let what = format!("cipher {algorithm:#x} with {key_bits} bits");
            return Err(unsupported(what));
        }
    };
    if !matches!(hash, 0 | 0x8004) {
        return Err(unsupported(format!("hash {hash:#x}")));
    }
    if number(rest, 0).ok_or_else(short)? != 16 {
        return Err(damaged("a header with an odd salt"));
    }
    if number(rest, 9).ok_or_else(short)? != 20 {
        return Err(damaged("a header with an odd hash"));
    }
    let salt = rest.get(4..).and_then(|b| b.first_chunk());
    let verifier = rest.get(20..).and_then(|b| b.first_chunk());
    let verifier_hash = rest.get(40..).and_then(|b| b.first_chunk());
    Ok(Standard {
        salt: *salt.ok_or_else(short)?,
        key_bytes,
        verifier: *verifier.ok_or_else(short)?,
        verifier_hash: *verifier_hash.ok_or_else(short)?,
    })
}

fn unreadable() -> Error {
    damaged("a header that does not read")
}

/// The attributes of one element.
struct Fields(Vec<(String, String)>);

impl Fields {
    fn of(e: &BytesStart<'_>) -> Result<Fields, Error> {
        let mut fields = Vec::new();
        for a in e.attributes() {
            let a = a.map_err(|_| unreadable())?;
            fields.push((a.key.local_name().as_ref().to_string(), a.value.to_string()));
        }
        Ok(Fields(fields))
    }

    fn text(&self, name: &str) -> Result<&str, Error> {
        let found = self.0.iter().find(|(n, _)| n == name);
        found
            .map(|(_, v)| v.as_str())
            .ok_or_else(|| damaged(format!("a header without {name}")))
    }

    fn number(&self, name: &str) -> Result<u32, Error> {
        self.text(name)?.parse().map_err(|_| odd(name))
    }

    fn bytes(&self, name: &str) -> Result<Vec<u8>, Error> {
        decode_base64(self.text(name)?).ok_or_else(|| odd(name))
    }

    /// Encrypted bytes, whole blocks, that hold at least `len` bytes.
    fn encrypted(&self, name: &str, len: usize) -> Result<Vec<u8>, Error> {
        let bytes = self.bytes(name)?;
        if bytes.len() < len || bytes.len() > LONGEST_FIELD || bytes.len() % BLOCK != 0 {
            return Err(odd(name));
        }
        Ok(bytes)
    }

    /// What the content and the password both have.
    fn content(&self) -> Result<Content, Error> {
        let (cipher, chaining) = (self.text("cipherAlgorithm")?, self.text("cipherChaining")?);
        if (cipher, chaining) != ("AES", "ChainingModeCBC") {
            let what = format!("cipher {} with {}", brief(cipher), brief(chaining));
            return Err(unsupported(what));
        }
        let hash = match self.text("hashAlgorithm")? {
            "SHA1" | "SHA-1" => HashAlg::Sha1,
            "SHA256" | "SHA-256" => HashAlg::Sha256,
            "SHA384" | "SHA-384" => HashAlg::Sha384,
            "SHA512" | "SHA-512" => HashAlg::Sha512,
            other => return Err(unsupported(format!("hash {}", brief(other)))),
        };
        let key_bytes = match self.number("keyBits")? {
            128 => 16,
            192 => 24,
            256 => 32,
            bits => return Err(unsupported(format!("a key of {bits} bits"))),
        };
        if self.number("blockSize")? as usize != BLOCK {
            return Err(odd("blockSize"));
        }
        if self.number("hashSize")? as usize != hash.size() {
            return Err(odd("hashSize"));
        }
        let salt_size = self.number("saltSize")?;
        if salt_size > LONGEST_SALT {
            return Err(Error::Limit(format!("a salt of {salt_size} bytes")));
        }
        let salt = self.bytes("saltValue")?;
        if salt.is_empty() || salt.len() != salt_size as usize {
            return Err(odd("saltValue"));
        }
        Ok(Content {
            salt,
            hash,
            key_bytes,
        })
    }
}

fn odd(name: &str) -> Error {
    damaged(format!("a header with an odd {name}"))
}

/// A name from the file, for an error.
fn brief(name: &str) -> String {
    let plain = |c: &char| c.is_ascii_graphic();
    name.chars().filter(plain).take(40).collect()
}

fn agile(xml: &[u8]) -> Result<Agile, Error> {
    let mut reader = Reader::from_reader(xml);
    let (mut content, mut integrity, mut password) = (None, None, None);
    let mut opens_otherwise = false;
    let mut encryptors = 0u32;
    loop {
        let event = reader.read_event().map_err(|_| unreadable())?;
        let e = match &event {
            Event::Start(e) | Event::Empty(e) => e,
            Event::Eof => break,
            _ => continue,
        };
        // The first of each counts.
        match e.local_name().as_ref() {
            "keyData" if content.is_none() => content = Some(Fields::of(e)?),
            "dataIntegrity" if integrity.is_none() => integrity = Some(Fields::of(e)?),
            // One of a kind this module does not know may hold the key of the content too.
            "keyEncryptor" => {
                encryptors = encryptors.saturating_add(1);
                opens_otherwise |= encryptors > 1;
            }
            "encryptedKey" => {
                let fields = Fields::of(e)?;
                // A certificate has a key of the same name, without rounds.
                if fields.text("spinCount").is_err() {
                    opens_otherwise = true;
                } else if password.is_none() {
                    password = Some(fields);
                } else {
                    opens_otherwise = true;
                }
            }
            _ => {}
        }
    }
    let content = content.ok_or_else(|| damaged("a header without keyData"))?;
    let content = content.content()?;
    let password = match password {
        Some(p) => p,
        None if opens_otherwise => return Err(unsupported("opens with a certificate only")),
        None => return Err(damaged("a header without a password")),
    };
    // Nobody could tell whether the content was changed, and whoever changes it could take the
    // checksum out.
    let integrity = integrity.ok_or_else(|| unsupported("no checksum of the content"))?;
    let of = password.content()?;
    Ok(Agile {
        // The spec gives this key the length of the salt; files have that of the hash.
        hmac_key: integrity.encrypted("encryptedHmacKey", BLOCK)?,
        hmac_value: integrity.encrypted("encryptedHmacValue", content.hash.size())?,
        password: Password {
            spin_count: password.number("spinCount")?,
            verifier: password.encrypted("encryptedVerifierHashInput", of.salt.len())?,
            verifier_hash: password.encrypted("encryptedVerifierHashValue", of.hash.size())?,
            content_key: password.encrypted("encryptedKeyValue", content.key_bytes)?,
            salt: of.salt,
            hash: of.hash,
            key_bytes: of.key_bytes,
        },
        content,
        opens_otherwise,
    })
}

/// Standard base64 with padding. White space may stand in it.
pub(super) fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut held, mut n, mut padding) = (0u32, 0, 0);
    for c in text.bytes().filter(|c| !c.is_ascii_whitespace()) {
        let v = match c {
            b'=' => 0,
            _ if padding > 0 => return None,
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        padding += usize::from(c == b'=');
        held = held << 6 | u32::from(v);
        n += 1;
        if n == 4 {
            out.extend_from_slice(&held.to_be_bytes()[1..]);
            (held, n) = (0, 0);
        }
    }
    if n != 0 || padding > 2 {
        return None;
    }
    out.truncate(out.len() - padding);
    Some(out)
}
