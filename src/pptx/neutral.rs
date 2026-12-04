//! The bundled neutral deck template (`templates/neutral-deck/`, TASK-461): the default
//! template of `pptx_write` and of new decks when a project names no company template. Its
//! XML parts are embedded at build time and zipped once per process.

use std::io::Write;
use std::sync::OnceLock;

use zip::write::FileOptions;
use zip::ZipWriter;

use super::EResult;

/// Pseudo file name the file flow uses for the bundled template (never read from disk).
pub const FILE_NAME: &str = "amba-neutral-deck.potx";

macro_rules! parts {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_str!(concat!("../../templates/neutral-deck/", $name)))),*]
    };
}

const PARTS: &[(&str, &str)] = parts![
    "[Content_Types].xml",
    "_rels/.rels",
    "docProps/app.xml",
    "docProps/core.xml",
    "ppt/presentation.xml",
    "ppt/_rels/presentation.xml.rels",
    "ppt/presProps.xml",
    "ppt/viewProps.xml",
    "ppt/tableStyles.xml",
    "ppt/theme/theme1.xml",
    "ppt/theme/theme2.xml",
    "ppt/slideMasters/slideMaster1.xml",
    "ppt/slideMasters/_rels/slideMaster1.xml.rels",
    "ppt/slideLayouts/slideLayout1.xml",
    "ppt/slideLayouts/slideLayout2.xml",
    "ppt/slideLayouts/slideLayout3.xml",
    "ppt/slideLayouts/slideLayout4.xml",
    "ppt/slideLayouts/slideLayout5.xml",
    "ppt/slideLayouts/slideLayout6.xml",
    "ppt/slideLayouts/slideLayout7.xml",
    "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
    "ppt/slideLayouts/_rels/slideLayout2.xml.rels",
    "ppt/slideLayouts/_rels/slideLayout3.xml.rels",
    "ppt/slideLayouts/_rels/slideLayout4.xml.rels",
    "ppt/slideLayouts/_rels/slideLayout5.xml.rels",
    "ppt/slideLayouts/_rels/slideLayout6.xml.rels",
    "ppt/slideLayouts/_rels/slideLayout7.xml.rels",
    "ppt/notesMasters/notesMaster1.xml",
    "ppt/notesMasters/_rels/notesMaster1.xml.rels",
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

/// The template as a `.potx` package.
pub fn template_bytes() -> EResult<Vec<u8>> {
    static BYTES: OnceLock<Result<Vec<u8>, String>> = OnceLock::new();
    BYTES.get_or_init(build).clone()
}
