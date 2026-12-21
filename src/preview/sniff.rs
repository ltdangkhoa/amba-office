//! Which format a file is, from its bytes first and its name second.

use std::io::Cursor;

use super::Format;

/// What the first look at the bytes found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Found {
    /// A zip package of this format (`Unknown`: a zip that is none of them).
    Zip(Format),
    /// A compound file of this binary format (`Unknown`: none of them).
    Cfb(Format),
    /// An OOXML package encrypted with a password (a compound file holding
    /// `EncryptionInfo` and `EncryptedPackage`).
    EncryptedPackage,
    /// Starts like a zip but its central directory does not read.
    BrokenZip,
    /// Neither a zip nor a compound file.
    Other,
}

const ZIP_MAGIC: &[u8] = b"PK\x03\x04";
const ZIP_EMPTY: &[u8] = b"PK\x05\x06";
const CFB_MAGIC: &[u8] = &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// The format of `bytes`, read from their content (zip entry names, compound file stream
/// names); `name_hint` (a file name or extension) decides only when the content cannot, as
/// for an encrypted OOXML package. Cheap: reads the zip central directory or the compound
/// file directory, never a whole part. `None` for anything else.
///
/// ```
/// use amba_office::preview::{sniff, Format};
///
/// let docx = amba_office::docx::neutral::template_bytes().unwrap();
/// // The content wins over a wrong name.
/// assert_eq!(sniff(&docx, Some("report.xlsx")), Some(Format::Docx));
/// assert_eq!(sniff(b"plain text", Some("notes.docx")), None);
/// ```
pub fn sniff(bytes: &[u8], name_hint: Option<&str>) -> Option<Format> {
    match look(bytes) {
        Found::Zip(Format::Unknown)
        | Found::Cfb(Format::Unknown)
        | Found::BrokenZip
        | Found::Other => None,
        Found::Zip(f) | Found::Cfb(f) => Some(f),
        Found::EncryptedPackage => match name_hint.map(from_name) {
            Some(f @ (Format::Docx | Format::Pptx | Format::Xlsx | Format::Xlsb)) => Some(f),
            _ => None,
        },
    }
}

/// The format a file name's extension suggests (`Unknown` when none).
pub(super) fn from_name(name: &str) -> Format {
    let ext = name
        .rsplit(['.', '/', '\\'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "docx" | "docm" | "dotx" | "dotm" => Format::Docx,
        "pptx" | "pptm" | "potx" | "potm" | "ppsx" | "ppsm" => Format::Pptx,
        "xlsx" | "xlsm" | "xltx" | "xltm" => Format::Xlsx,
        "xlsb" => Format::Xlsb,
        "doc" | "dot" => Format::Doc,
        "ppt" | "pot" | "pps" => Format::Ppt,
        "xls" | "xlt" => Format::Xls,
        "csv" => Format::Csv,
        "tsv" | "tab" => Format::Tsv,
        _ => Format::Unknown,
    }
}

/// The first look at `bytes`.
pub(super) fn look(bytes: &[u8]) -> Found {
    if bytes.starts_with(ZIP_MAGIC) || bytes.starts_with(ZIP_EMPTY) {
        return zip_format(bytes).map_or(Found::BrokenZip, Found::Zip);
    }
    if bytes.starts_with(CFB_MAGIC) {
        return cfb_format(bytes);
    }
    Found::Other
}

/// The format of a zip package by its main part's name; `None` when the zip does not read.
fn zip_format(bytes: &[u8]) -> Option<Format> {
    let zip = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let has = |name: &str| zip.index_for_name(name).is_some();
    Some(if has("word/document.xml") {
        Format::Docx
    } else if has("ppt/presentation.xml") {
        Format::Pptx
    } else if has("xl/workbook.xml") {
        Format::Xlsx
    } else if has("xl/workbook.bin") {
        Format::Xlsb
    } else {
        Format::Unknown
    })
}

/// The format of a compound file by its stream names.
fn cfb_format(bytes: &[u8]) -> Found {
    let limits = crate::cfb::Limits::default();
    let Ok(file) = crate::cfb::Compound::open(bytes, &limits) else {
        return Found::Cfb(Format::Unknown);
    };
    if file.contains("EncryptionInfo") && file.contains("EncryptedPackage") {
        return Found::EncryptedPackage;
    }
    let format = if file.contains("WordDocument") {
        Format::Doc
    } else if file.contains("PowerPoint Document") {
        Format::Ppt
    } else if file.contains("Workbook") || file.contains("Book") {
        Format::Xls
    } else {
        Format::Unknown
    };
    Found::Cfb(format)
}
