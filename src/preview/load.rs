//! Opening a file: sniffing, the package check and (feature `legacy`) converting a binary
//! file to its OOXML twin.

use std::sync::Arc;

use super::sniff::{self, Found};
use super::{Error, Format, Limit, Limits};

/// Format, OOXML package, whether it was converted, and whether the conversion left
/// something out.
pub(super) type Loaded = (Format, Arc<[u8]>, bool, bool);

/// Sniffs, checks and (for binary files) converts.
pub(super) fn load(
    bytes: &[u8],
    hint: Format,
    password: Option<&str>,
    limits: &Limits,
) -> Result<Loaded, Error> {
    let Some(password) = password else {
        return load_plain(bytes, hint, limits);
    };
    match sniff::look(bytes) {
        Found::EncryptedPackage => load_plain(&package(bytes, password, limits)?, hint, limits),
        #[cfg(feature = "legacy")]
        Found::Cfb(Format::Doc | Format::Ppt | Format::Xls)
            if crate::offcrypto::lock_of(bytes).is_some() =>
        {
            use crate::offcrypto::CryptoError;
            let open = crate::offcrypto::unlock(bytes, password).map_err(|e| match e {
                CryptoError::WrongPassword => Error::WrongPassword,
                CryptoError::Unsupported(m) => Error::UnsupportedEncryption(m),
                CryptoError::Limit(_) => Error::TooLarge(Limit::InputBytes),
                e => Error::Corrupt(e.to_string()),
            })?;
            load_plain(&open.plain, hint, limits)
        }
        _ => load_plain(bytes, hint, limits),
    }
}

/// The package that `password` opens.
#[cfg(feature = "encryption")]
fn package(bytes: &[u8], password: &str, limits: &Limits) -> Result<Vec<u8>, Error> {
    use crate::encrypted::{self, Error as Locked};
    let limits = encrypted::Limits::default()
        .with_max_input_bytes(limits.max_input_bytes)
        .with_max_spin_count(limits.max_spin_count);
    match encrypted::unlock(bytes, password, &limits) {
        Ok(open) => Ok(open.package),
        Err(Locked::WrongPassword) => Err(Error::WrongPassword),
        Err(Locked::Unsupported(m)) => Err(Error::UnsupportedEncryption(m)),
        Err(Locked::Limit(_)) => Err(Error::TooLarge(Limit::Encryption)),
        // The guard of the call knows whether it was the token or the deadline.
        Err(Locked::Cancelled) => Err(Error::Cancelled),
        Err(e) => Err(Error::Corrupt(e.to_string())),
    }
}

#[cfg(not(feature = "encryption"))]
fn package(_: &[u8], _: &str, _: &Limits) -> Result<Vec<u8>, Error> {
    let why = "this build is without the feature `encryption`";
    Err(Error::UnsupportedEncryption(why.into()))
}

fn load_plain(bytes: &[u8], hint: Format, limits: &Limits) -> Result<Loaded, Error> {
    if matches!(hint, Format::Csv | Format::Tsv) {
        if let Found::Other = sniff::look(bytes) {
            return delimited(hint, bytes);
        }
    }
    match sniff::look(bytes) {
        Found::EncryptedPackage => Err(Error::Encrypted),
        Found::BrokenZip => Err(Error::Corrupt("the zip package does not read".into())),
        Found::Zip(Format::Unknown) => Err(Error::Unsupported(hint)),
        Found::Zip(Format::Xlsb) => convert(Format::Xlsb, bytes),
        Found::Zip(format) => {
            let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
                .map_err(|e| Error::Corrupt(e.to_string()))?;
            crate::zip_limits::check_archive(&mut zip, &limits.zip).map_err(|e| match e {
                crate::zip_limits::LimitError::TooLarge(_) => Error::TooLarge(Limit::Package),
                e => Error::Corrupt(e.to_string()),
            })?;
            Ok((format, Arc::from(bytes), false, false))
        }
        Found::Cfb(Format::Unknown) => match hint {
            Format::Doc | Format::Ppt | Format::Xls => {
                Err(Error::Corrupt("not a readable compound file".into()))
            }
            _ => Err(Error::Unsupported(hint)),
        },
        Found::Cfb(format) => convert(format, bytes),
        Found::Other if hint == Format::Unknown => Err(Error::Unsupported(Format::Unknown)),
        Found::Other => Err(Error::Corrupt(format!("not a {hint:?} file"))),
    }
}

/// A delimited text file as a one-sheet workbook (every field text, as a grid shows it).
fn delimited(format: Format, bytes: &[u8]) -> Result<Loaded, Error> {
    let name = if format == Format::Tsv { "tsv" } else { "csv" };
    let opts = crate::delimited::ViewOptions::named(name);
    let view = crate::delimited::DelimitedView::open(bytes.to_vec(), &opts);
    if super::guard::expired() {
        return Err(Error::Timeout);
    }
    let xlsx = crate::delimited::to_xlsx(&view).map_err(|e| {
        if super::guard::expired() {
            Error::Timeout
        } else {
            Error::Corrupt(e)
        }
    })?;
    Ok((format, Arc::from(xlsx), true, false))
}

/// A binary file as its OOXML twin (feature `legacy`).
#[cfg(feature = "legacy")]
fn convert(format: Format, bytes: &[u8]) -> Result<Loaded, Error> {
    fn limit_or_corrupt(m: String) -> Error {
        if m.contains("limit") || m.contains("too large") {
            Error::TooLarge(Limit::InputBytes)
        } else {
            Error::Corrupt(m)
        }
    }
    let (out, left, twin) = match format {
        Format::Doc => {
            use crate::doc::DocError;
            let c = crate::doc::convert(bytes).map_err(|e| match e {
                DocError::Encrypted => Error::Encrypted,
                DocError::Limit(m) => limit_or_corrupt(m),
                e => Error::Corrupt(e.to_string()),
            })?;
            let left = !c.report.left.is_empty() || c.report.metafile_placeholders > 0;
            (Format::Doc, left, c.docx)
        }
        Format::Ppt => {
            use crate::ppt::PptError;
            let c = crate::ppt::convert(bytes).map_err(|e| match e {
                PptError::Encrypted => Error::Encrypted,
                PptError::Limit(m) => limit_or_corrupt(m),
                e => Error::Corrupt(e.to_string()),
            })?;
            let r = &c.report;
            let left =
                !r.skipped.is_empty() || r.metafile_placeholders > 0 || r.missing_pictures > 0;
            (Format::Ppt, left, c.pptx)
        }
        Format::Xls => {
            use crate::xls::XlsError;
            let c = crate::xls::convert(bytes).map_err(|e| match e {
                XlsError::Encrypted => Error::Encrypted,
                e => Error::Corrupt(e.to_string()),
            })?;
            (Format::Xls, !c.report.unsupported.is_empty(), c.xlsx)
        }
        Format::Xlsb => {
            use crate::xlsb::XlsbError;
            let c = crate::xlsb::convert(bytes).map_err(|e| match e {
                XlsbError::Encrypted => Error::Encrypted,
                e => Error::Corrupt(e.to_string()),
            })?;
            (Format::Xlsb, !c.report.unsupported.is_empty(), c.xlsx)
        }
        other => return Err(Error::Unsupported(other)),
    };
    if super::guard::expired() {
        return Err(Error::Timeout);
    }
    Ok((out, Arc::from(twin), true, left))
}

/// Without the `legacy` feature binary files are not previewed.
#[cfg(not(feature = "legacy"))]
fn convert(format: Format, _bytes: &[u8]) -> Result<Loaded, Error> {
    Err(Error::Unsupported(format))
}
