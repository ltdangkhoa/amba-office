//! The bundled neutral Word template (`templates/neutral-doc/`, TASK-461): the default
//! template of `docx_write` and of new documents when a project names no company Word
//! template. Its XML parts are embedded at build time and zipped once per process.

use std::io::Write;
use std::sync::OnceLock;

use zip::write::FileOptions;
use zip::ZipWriter;

use crate::opc::EResult;

/// Pseudo file name the file flow uses for the bundled template (never read from disk).
pub const FILE_NAME: &str = "amba-neutral-doc.dotx";

macro_rules! parts {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_str!(concat!("../../templates/neutral-doc/", $name)))),*]
    };
}

const PARTS: &[(&str, &str)] = parts![
    "[Content_Types].xml",
    "_rels/.rels",
    "docProps/app.xml",
    "docProps/core.xml",
    "word/document.xml",
    "word/_rels/document.xml.rels",
    "word/styles.xml",
    "word/numbering.xml",
    "word/settings.xml",
    "word/fontTable.xml",
    "word/footer1.xml",
    "word/theme/theme1.xml",
];

fn build() -> EResult<Vec<u8>> {
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = FileOptions::<()>::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, xml) in PARTS {
        zip.start_file(*name, opts)
            .map_err(|e| format!("neutral template: {e}"))?;
        zip.write_all(xml.as_bytes())
            .map_err(|e| format!("neutral template: {e}"))?;
    }
    Ok(zip
        .finish()
        .map_err(|e| format!("neutral template: {e}"))?
        .into_inner())
}

/// The template as a `.dotx` package.
pub fn template_bytes() -> EResult<Vec<u8>> {
    static BYTES: OnceLock<Result<Vec<u8>, String>> = OnceLock::new();
    BYTES.get_or_init(build).clone()
}
