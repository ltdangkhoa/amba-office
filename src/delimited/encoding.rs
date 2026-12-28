//! The encodings of delimited files: which one a file is in, its text, and text back to bytes.

use std::collections::HashMap;
use std::sync::OnceLock;

use encoding_rs::Encoding;
use unicode_normalization::{char::canonical_combining_class, UnicodeNormalization};

/// The text encoding a delimited file was read in (and is written back in).
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextEncoding {
    /// UTF-8 (with or without a BOM).
    Utf8,
    /// UTF-16 little-endian. Found by its BOM only.
    Utf16Le,
    /// UTF-16 big-endian. Found by its BOM only.
    Utf16Be,
    /// Vietnamese Windows-1258: the reading of a file that is not valid UTF-8, unless
    /// [`ViewOptions::legacy_encoding`](super::ViewOptions::legacy_encoding) names another.
    Windows1258,
    /// Western European Windows-1252.
    Windows1252,
    /// Japanese Shift_JIS as Windows has it (code page 932).
    ShiftJis,
    /// Korean EUC-KR as Windows has it (code page 949).
    EucKr,
    /// Chinese GB18030, which reads GBK (code page 936) too.
    Gb18030,
}

impl TextEncoding {
    /// Every encoding, in the order of a list to choose from.
    pub const ALL: [TextEncoding; 8] = [
        TextEncoding::Utf8,
        TextEncoding::Utf16Le,
        TextEncoding::Utf16Be,
        TextEncoding::Windows1252,
        TextEncoding::Windows1258,
        TextEncoding::ShiftJis,
        TextEncoding::EucKr,
        TextEncoding::Gb18030,
    ];

    /// Its usual name, such as `utf-8`, `windows-1258` or `shift_jis`.
    pub fn name(self) -> &'static str {
        match self {
            TextEncoding::Utf8 => "utf-8",
            TextEncoding::Utf16Le => "utf-16le",
            TextEncoding::Utf16Be => "utf-16be",
            TextEncoding::Windows1258 => "windows-1258",
            TextEncoding::Windows1252 => "windows-1252",
            TextEncoding::ShiftJis => "shift_jis",
            TextEncoding::EucKr => "euc-kr",
            TextEncoding::Gb18030 => "gb18030",
        }
    }

    /// The encoding [`name`](TextEncoding::name)d `name`, in any case.
    pub fn from_name(name: &str) -> Option<TextEncoding> {
        TextEncoding::ALL
            .into_iter()
            .find(|e| e.name().eq_ignore_ascii_case(name))
    }

    fn codec(self) -> &'static Encoding {
        match self {
            TextEncoding::Utf8 => encoding_rs::UTF_8,
            TextEncoding::Utf16Le => encoding_rs::UTF_16LE,
            TextEncoding::Utf16Be => encoding_rs::UTF_16BE,
            TextEncoding::Windows1258 => encoding_rs::WINDOWS_1258,
            TextEncoding::Windows1252 => encoding_rs::WINDOWS_1252,
            TextEncoding::ShiftJis => encoding_rs::SHIFT_JIS,
            TextEncoding::EucKr => encoding_rs::EUC_KR,
            TextEncoding::Gb18030 => encoding_rs::GB18030,
        }
    }

    pub(crate) fn is_utf16(self) -> bool {
        matches!(self, TextEncoding::Utf16Le | TextEncoding::Utf16Be)
    }

    /// Tells whether two bytes are read as one character. After a first byte that has no such second
    /// one, a decoder reads an ASCII byte again, as what it is: a delimiter there is a delimiter.
    pub(crate) fn pair(self) -> fn(u8, u8) -> bool {
        fn known(codec: &'static Encoding, a: u8, b: u8) -> bool {
            // In GB18030 a digit is the second of four bytes, which the rest finds as two and two.
            b >= 0x80
                || b >= 0x40
                    && codec
                        .decode_without_bom_handling_and_without_replacement(&[a, b])
                        .is_some()
        }
        match self {
            TextEncoding::ShiftJis => {
                |a, b| matches!(a, 0x81..=0x9F | 0xE0..=0xFC) && known(encoding_rs::SHIFT_JIS, a, b)
            }
            TextEncoding::EucKr => {
                |a, b| matches!(a, 0x81..=0xFE) && known(encoding_rs::EUC_KR, a, b)
            }
            TextEncoding::Gb18030 => {
                |a, b| matches!(a, 0x81..=0xFE) && known(encoding_rs::GB18030, a, b)
            }
            _ => |_, _| false,
        }
    }

    /// Some of its characters have a second byte that looks like an ASCII one.
    fn has_pairs(self) -> bool {
        matches!(
            self,
            TextEncoding::ShiftJis | TextEncoding::EucKr | TextEncoding::Gb18030
        )
    }

    /// `bytes` for looking at their ASCII characters: as they are where those are never part of another one.
    pub(crate) fn ascii_view(self, bytes: &[u8]) -> std::borrow::Cow<'_, [u8]> {
        if self.has_pairs() {
            self.decode(bytes).0.into_bytes().into()
        } else {
            bytes.into()
        }
    }

    /// `bytes` (without a BOM) as text, and whether some of them had to be replaced.
    pub(crate) fn decode(self, bytes: &[u8]) -> (String, bool) {
        // Half a character at the end reads as it does before a line end, so that a field alone has
        // the text it has in the file.
        if self.has_pairs()
            && bytes[bytes.len().saturating_sub(3)..]
                .iter()
                .any(|b| *b >= 0x80)
        {
            let with_end = [bytes, b"\n"].concat();
            let (text, lossy) = self.codec().decode_without_bom_handling(&with_end);
            return (text[..text.len() - 1].to_string(), lossy);
        }
        let (text, lossy) = self.codec().decode_without_bom_handling(bytes);
        if self == TextEncoding::Windows1258 {
            // Its tone marks are characters of their own; composed they read like typed text.
            return (text.nfc().collect(), lossy);
        }
        (text.into_owned(), lossy)
    }

    /// Appends `text` in this encoding, or tells the first character it cannot write.
    pub(crate) fn encode_into(self, text: &str, out: &mut Vec<u8>) -> Result<(), char> {
        match self {
            TextEncoding::Utf8 => out.extend_from_slice(text.as_bytes()),
            TextEncoding::Utf16Le => out.extend(text.encode_utf16().flat_map(u16::to_le_bytes)),
            TextEncoding::Utf16Be => out.extend(text.encode_utf16().flat_map(u16::to_be_bytes)),
            TextEncoding::Windows1258 => encode_1258_into(text, out)?,
            _ => {
                // An encoder may write a character as one that only looks like it (a yen sign as a
                // backslash): what does not read back is not written.
                let back = |t: &str| {
                    let (bytes, _, bad) = self.codec().encode(t);
                    (!bad && self.decode(&bytes).0 == t).then(|| bytes.into_owned())
                };
                match back(text) {
                    Some(bytes) => out.extend(bytes),
                    None => {
                        let mut one = [0; 4];
                        let bad = |c: &char| back(c.encode_utf8(&mut one)).is_none();
                        return Err(text
                            .chars()
                            .find(bad)
                            .unwrap_or(char::REPLACEMENT_CHARACTER));
                    }
                }
            }
        }
        Ok(())
    }
}

/// The encoding of `bytes` without decoding them, and the length of its BOM: the one `asked`
/// for, else that of a BOM, else UTF-8 when all of them are, else `legacy`.
pub(crate) fn sniff(
    bytes: &[u8],
    asked: Option<TextEncoding>,
    legacy: Option<TextEncoding>,
) -> (TextEncoding, usize) {
    let marked = Encoding::for_bom(bytes).and_then(|(enc, len)| {
        let of_bom = [
            TextEncoding::Utf8,
            TextEncoding::Utf16Le,
            TextEncoding::Utf16Be,
        ];
        let e = of_bom.into_iter().find(|e| e.codec() == enc)?;
        Some((e, len))
    });
    match (asked, marked) {
        (Some(e), Some((m, len))) if e == m => (e, len),
        (Some(e), _) => (e, 0),
        (None, Some(found)) => found,
        (None, None) if std::str::from_utf8(bytes).is_ok() => (TextEncoding::Utf8, 0),
        (None, None) => (legacy.unwrap_or(TextEncoding::Windows1258), 0),
    }
}

/// Windows-1258's byte for each character it writes as one byte (0x80..=0xFF).
fn table_1258() -> &'static HashMap<char, u8> {
    static TABLE: OnceLock<HashMap<char, u8>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut map = HashMap::new();
        for b in 0x80u8..=0xFF {
            let one = [b];
            let (s, had_errors) = encoding_rs::WINDOWS_1258.decode_without_bom_handling(&one);
            if had_errors {
                continue;
            }
            if let Some(c) = s.chars().next() {
                map.entry(c).or_insert(b);
            }
        }
        map
    })
}

/// `text` as Windows-1258: a character it has as is, else its canonical decomposition as
/// the longest base it has plus the tone marks it has (how Windows-1258 writes Vietnamese).
fn encode_1258_into(text: &str, out: &mut Vec<u8>) -> Result<(), char> {
    let table = table_1258();
    let one = |c: char| -> Option<u8> {
        if c.is_ascii() {
            Some(c as u8)
        } else {
            table.get(&c).copied()
        }
    };
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        // A letter goes with its marks: "ụ" and two dots are "ü" and a dot below here.
        let mut letter = vec![c];
        while let Some(mark) = chars.next_if(|&c| canonical_combining_class(c) != 0) {
            letter.push(mark);
        }
        if let Some(bytes) = letter.iter().map(|&c| one(c)).collect::<Option<Vec<u8>>>() {
            out.extend(bytes);
            continue;
        }
        let parts: Vec<char> = letter.iter().copied().nfd().collect();
        let (base, marks) = parts.split_first().map_or((c, &[][..]), |(b, m)| (*b, m));
        let mut done = false;
        if marks.len() <= 4 {
            // The base with as many of the marks as Windows-1258 has precomposed, the other
            // marks after it.
            let mut subsets: Vec<u32> = (0..1u32 << marks.len()).collect();
            subsets.sort_by_key(|m| std::cmp::Reverse(m.count_ones()));
            for set in subsets {
                let mut composed = String::new();
                composed.push(base);
                let mut rest = Vec::new();
                for (i, &m) in marks.iter().enumerate() {
                    if set >> i & 1 == 1 {
                        composed.push(m);
                    } else {
                        rest.push(m);
                    }
                }
                let composed: String = composed.nfc().collect();
                let mut whole = composed.chars();
                let (Some(b0), None) = (whole.next(), whole.next()) else {
                    continue;
                };
                let Some(b) = one(b0) else { continue };
                let tail: Option<Vec<u8>> = rest.iter().map(|&m| one(m)).collect();
                if let Some(tail) = tail {
                    out.push(b);
                    out.extend(tail);
                    done = true;
                    break;
                }
            }
        }
        if !done {
            let bad = |&&c: &&char| {
                one(c).is_none()
                    && encode_1258_into(c.encode_utf8(&mut [0; 4]), &mut Vec::new()).is_err()
            };
            return Err(letter
                .iter()
                .find(|c| letter.len() > 1 && bad(c))
                .copied()
                .unwrap_or(c));
        }
    }
    Ok(())
}
