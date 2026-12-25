//! A package encrypted again for the file it came from.

use quick_xml::events::Event;
use quick_xml::Reader;

use super::cipher::{self, Chain, Secret, BLOCK};
use super::info::{parse, Agile, Info};
use super::{damaged, Error, SEGMENT};

/// Random bytes of the system.
#[cfg(not(all(target_family = "wasm", target_os = "unknown")))]
pub(super) fn random(len: usize) -> Result<Vec<u8>, Error> {
    let mut bytes = vec![0; len];
    match getrandom::fill(&mut bytes) {
        Ok(()) => Ok(bytes),
        Err(e) => Err(super::unsupported(format!("no random numbers: {e}"))),
    }
}

/// A page has no random numbers without its host.
#[cfg(all(target_family = "wasm", target_os = "unknown"))]
pub(super) fn random(_: usize) -> Result<Vec<u8>, Error> {
    Err(super::unsupported("no random numbers on this system"))
}

/// The two streams for `package`, encrypted as `info`, read from `header`, says and opened by
/// `secret`.
pub(super) fn streams(
    header: Vec<u8>,
    info: &Info,
    secret: &Secret,
    package: &[u8],
) -> Result<(Vec<u8>, Vec<u8>), Error> {
    match info {
        Info::Agile(a) => agile(header, a, secret, package),
        Info::Standard(s) => {
            s.check_key(secret)?;
            // One salt and no IV: all that is new is the content.
            let stream = encrypted(package, secret, |_| Chain::Ecb)?;
            Ok((header, stream))
        }
    }
}

fn agile(
    header: Vec<u8>,
    a: &Agile,
    spun: &Secret,
    package: &[u8],
) -> Result<(Vec<u8>, Vec<u8>), Error> {
    let c = &a.content;
    let old = a.content_key(spun)?;
    // A certificate that opens the file too has the old key, and nobody here could give it a
    // new one.
    let key = match a.opens_otherwise {
        true => old,
        false => Secret::new(random(c.key_bytes)?),
    };
    let salt = random(c.salt.len())?;
    let segment = |n: u32| Chain::Cbc(c.hash.iv(&salt, &n.to_le_bytes()));
    let stream = encrypted(package, &key, segment)?;
    let hmac_key = Secret::new(random(c.hash.size())?);
    let hmac = c.hash.hmac(hmac_key.bytes(), &stream);
    let seal = |purpose: [u8; 8], bytes: &Secret| {
        Chain::Cbc(c.hash.iv(&salt, &purpose)).closed(&key, bytes.bytes())
    };
    let (sealed_key, sealed_hmac) = (
        seal(cipher::HMAC_KEY, &hmac_key)?,
        seal(cipher::HMAC_VALUE, &hmac)?,
    );
    let mut new = vec![
        ("keyData", "saltValue", salt.clone()),
        ("dataIntegrity", "encryptedHmacKey", sealed_key),
        ("dataIntegrity", "encryptedHmacValue", sealed_hmac),
    ];
    if !a.opens_otherwise {
        let p = &a.password;
        let with = p.hash.key(spun, &cipher::CONTENT_KEY, p.key_bytes);
        let sealed = Chain::Cbc(cipher::fit(&p.salt)).closed(&with, key.bytes())?;
        new.push(("encryptedKey", "encryptedKeyValue", sealed));
    }
    let header = header_with(&header, new)?;
    // The values went into text of the file. What is read there has to open what was written.
    let Info::Agile(saved) = parse(&header)? else {
        return Err(damaged("a header that does not read"));
    };
    if !cipher::ct_eq(saved.content_key(spun)?.bytes(), key.bytes()) {
        return Err(damaged("a header with two keys"));
    }
    saved.check_content(&key, &stream)?;
    Ok((header, stream))
}

/// The size of `package` and its bytes, in whole blocks, encrypted.
fn encrypted(package: &[u8], key: &Secret, chain: impl Fn(u32) -> Chain) -> Result<Vec<u8>, Error> {
    let len = 8 + package.len().next_multiple_of(BLOCK);
    let mut stream = Vec::with_capacity(len);
    stream.extend_from_slice(&(package.len() as u64).to_le_bytes());
    stream.extend_from_slice(package);
    stream.resize(len, 0);
    for (n, segment) in (0..).zip(stream[8..].chunks_mut(SEGMENT)) {
        chain(n).encrypt(key, segment)?;
    }
    Ok(stream)
}

/// The agile header with new values of the attributes `new` names (element, attribute). All
/// else in it stays as it is, the parts this module does not know too.
pub(super) fn header_with(
    header: &[u8],
    mut new: Vec<(&str, &str, Vec<u8>)>,
) -> Result<Vec<u8>, Error> {
    let unreadable = || damaged("a header that does not read");
    let (version, xml) = header.split_at(8);
    let xml = std::str::from_utf8(xml).map_err(|_| unreadable())?;
    // The reader leaves out a byte order mark and does not count it in its position.
    let (mark, xml) = xml.split_at(xml.len() - xml.trim_start_matches('\u{feff}').len());
    let mut reader = Reader::from_str(xml);
    let mut out = [version, mark.as_bytes()].concat();
    let mut from = 0;
    loop {
        let event = reader.read_event().map_err(|_| unreadable())?;
        let to = reader.buffer_position() as usize;
        // The text of this event.
        let mut text = xml.get(from..to).ok_or_else(unreadable)?.to_string();
        from = to;
        let name = match &event {
            Event::Start(e) | Event::Empty(e) => e.local_name().as_ref().to_string(),
            _ => String::new(),
        };
        // The key of a certificate has the name of that of the password, without rounds.
        if name != "encryptedKey" || text.contains("spinCount") {
            // The first element of each name is the one that was read.
            let (here, later) = new.into_iter().partition(|(element, ..)| *element == name);
            new = later;
            let here: Vec<_> = here;
            for (_, attribute, value) in here {
                let value = crate::preview::base64(&value);
                text = with_value(&text, attribute, &value).ok_or_else(unreadable)?;
            }
        }
        out.extend_from_slice(text.as_bytes());
        if matches!(event, Event::Eof) {
            break;
        }
    }
    if new.is_empty() {
        Ok(out)
    } else {
        Err(unreadable())
    }
}

/// The start tag `tag` with another value of its attribute `name`.
fn with_value(tag: &str, name: &str, value: &str) -> Option<String> {
    let is_it = |at: &usize| {
        let before = tag[..*at].chars().next_back();
        let after = tag[at + name.len()..].trim_start();
        before.is_some_and(char::is_whitespace) && after.starts_with('=')
    };
    let at = tag.match_indices(name).map(|(at, _)| at).find(is_it)?;
    let rest = &tag[at + name.len()..];
    let quote = rest.find(['"', '\''])?;
    let old = &rest[quote + 1..];
    let end = old.find(&rest[quote..=quote])?;
    Some([&tag[..at + name.len() + quote + 1], value, &old[end..]].concat())
}
