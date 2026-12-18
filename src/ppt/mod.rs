//! PowerPoint 97–2003 presentations (`.ppt`, [MS-PPT]) converted to an in-memory pptx
//! package, so the slide viewer, the agent's readers and the pptx tools open them unchanged
//! (BIN6, phase B3 of the binary track). Edits made on that package are written back into
//! the `.ppt` by [`save`] and checked by [`verify_save`] (BIN7, phase B4).
//!
//! # How a file is read
//!
//! 1. The compound file ([`crate::cfb`]) gives the `Current User`, `PowerPoint Document` and
//!    `Pictures` streams.
//! 2. `Current User` points at the newest `UserEditAtom`; the chain of edits
//!    (`offsetLastEdit`) is walked newest first and each edit's persist directory is merged,
//!    so files saved incrementally ("fast save") read as PowerPoint shows them. A newer edit
//!    wins for the same persist id.
//! 3. The `DocumentContainer` gives the slide size, the fonts (`FontCollection`), hyperlinks
//!    (`ExObjList`), the BLIP store of the drawing group, and the lists of masters, slides
//!    and notes (`SlideListWithText`) with the outline text of their placeholders.
//! 4. Each main master becomes a slide master (its text styles from `TxMasterStyleAtom`, its
//!    colour scheme as the theme, its background and decorations); a title master becomes a
//!    second layout of its main master. Slides and notes keep their shapes ([`crate::odraw`]):
//!    geometry, fill, line, shadow, rotation, flips, groups, text with paragraph and
//!    character runs (`StyleTextPropAtom`), bullets and levels, placeholders (mapped to the
//!    pptx placeholder types), pictures, tables (groups flagged as a table, written as
//!    `a:tbl` when their cells form a clean grid, else kept as a group) and hyperlinks.
//!    Charts and OLE objects are drawn through their preview picture.
//!
//! Text runs carry their fully resolved formatting (master style for the text type, then the
//! run's own), so the slides look the same whatever the pptx inheritance would add.
//!
//! # Not kept (yet)
//!
//! A PICT picture, or an EMF/WMF that [`crate::metafile`] cannot draw, is a labelled
//! placeholder that says why (Decision D7); animations,
//! transitions, sounds, comments and custom (freeform) geometry are not converted (freeforms
//! are drawn as rectangles). [`Report`] counts what was simplified.
//!
//! # Limits
//!
//! The compound file limits of [`crate::cfb::Limits`], record nesting and counts of
//! [`crate::odraw::Limits`], persist ids below 2^20, at most 4,096 user edits (the chain is
//! visited-set guarded), at most 10,000 slides. Errors are [`PptError`] values; nothing
//! panics on malformed input.
//!
//! ```no_run
//! let bytes = std::fs::read("deck.ppt").unwrap();
//! let converted = amba_office::ppt::convert(&bytes).unwrap();
//! let deck = amba_office::pptx::Deck::open(converted.pptx).unwrap();
//! ```

mod convert;
mod encode;
mod exc;
mod gate;
mod persist;
mod save;
mod shapes;
mod text;
mod twin;

pub use gate::verify_save;
pub use save::{save, save_with_base, SaveError, SaveReport, Saved};

/// Synthetic `.ppt` files for tests (the app's tests use it through `test-support`) and for the
/// debug app's QA fixtures. Release builds do not contain it.
#[cfg(any(test, feature = "test-support", debug_assertions))]
#[doc(hidden)]
#[allow(missing_docs)]
pub mod test_writer;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_notes;
#[cfg(test)]
mod tests_repair;
#[cfg(test)]
mod tests_save;
#[cfg(test)]
mod tests_truth;

/// Why a file cannot be converted. [`PptError::code`] is a stable key for localized messages.
#[derive(Debug, Clone, PartialEq)]
pub enum PptError {
    /// Not a compound file, or one without a `PowerPoint Document` stream.
    NotPpt,
    /// A PowerPoint 95 or older presentation (a `PP40` stream, or the PowerPoint 95
    /// `Current User` layout): its format is not read.
    Old,
    /// The presentation is password-protected.
    Encrypted,
    /// The record structure is damaged.
    Corrupt(String),
    /// Over a documented limit.
    Limit(String),
}

impl PptError {
    /// Stable key for a localized message (`ppt_encrypted`, `ppt_corrupt`, ...).
    pub fn code(&self) -> &'static str {
        match self {
            PptError::NotPpt => "ppt_not_ppt97",
            PptError::Old => "ppt_pp95",
            PptError::Encrypted => "ppt_encrypted",
            PptError::Corrupt(_) => "ppt_corrupt",
            PptError::Limit(_) => "ppt_limit",
        }
    }
}

impl std::fmt::Display for PptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PptError::NotPpt => f.write_str("not a PowerPoint 97-2003 presentation"),
            PptError::Old => f.write_str("a PowerPoint 95 or older presentation; open it in PowerPoint and save it as .pptx or .ppt (97-2003) to view it here"),
            PptError::Encrypted => f.write_str("the presentation is password-protected; open it in PowerPoint, remove the password and save it again"),
            PptError::Corrupt(why) => write!(f, "the presentation is damaged: {why}"),
            PptError::Limit(why) => write!(f, "the presentation is over a limit: {why}"),
        }
    }
}

impl std::error::Error for PptError {}

impl From<crate::odraw::OdrawError> for PptError {
    fn from(e: crate::odraw::OdrawError) -> Self {
        match e {
            crate::odraw::OdrawError::Corrupt(m) => PptError::Corrupt(m),
            crate::odraw::OdrawError::Limit(m) => PptError::Limit(m),
        }
    }
}

/// What the conversion simplified.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Report {
    /// Slides converted.
    pub slides: usize,
    /// PICT pictures, and EMF/WMF ones that cannot be drawn, shown as a labelled placeholder.
    pub metafile_placeholders: usize,
    /// Tables whose cells do not form a clean grid, kept as grouped shapes.
    pub tables_as_groups: usize,
    /// Pictures whose data could not be found or read.
    pub missing_pictures: usize,
    /// Slides, masters or notes whose records could not be read, skipped (`slide 3`, ...).
    pub skipped: Vec<String>,
    /// Damage the lenient reader worked around ([`repairs`]); a save writes a clean file.
    pub repairs: Vec<&'static str>,
}

/// Where the converted parts came from in the `.ppt`, so a save can find the records behind
/// each pptx slide, notes page and shape.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Index {
    /// One entry per converted slide, in pptx order (`slide1.xml` first).
    pub slides: Vec<SlideIndex>,
    /// A slide could not be read and was skipped, so pptx and `.ppt` slides do not line up.
    pub incomplete: bool,
}

/// One converted slide: its persist id and slide id, its shapes and its notes page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SlideIndex {
    /// Persist id of the `SlideContainer`.
    pub persist: u32,
    /// `SlidePersistAtom.slideId`.
    pub slide_id: u32,
    /// The slide's shapes.
    pub slide: PartIndex,
    /// The notes page, when the slide has one.
    pub notes: Option<PartIndex>,
}

/// The shapes of one converted part.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PartIndex {
    /// Persist id of the part's container (for a slide, the same as [`SlideIndex::persist`]).
    pub persist: u32,
    /// `cNvPr` id of each written shape with the stream offset of its OfficeArt container.
    pub shapes: Vec<(u32, usize)>,
}

/// The converted package and what was simplified.
pub struct Converted {
    /// The pptx package bytes.
    pub pptx: Vec<u8>,
    /// Where each slide and shape came from.
    pub index: Index,
    /// What the conversion simplified.
    pub report: Report,
}

/// Converts `.ppt` bytes to a pptx package.
pub fn to_pptx(bytes: &[u8]) -> Result<Vec<u8>, PptError> {
    convert(bytes).map(|c| c.pptx)
}

/// Converts `.ppt` bytes to a pptx package plus a report of what was simplified.
pub fn convert(bytes: &[u8]) -> Result<Converted, PptError> {
    let file =
        crate::cfb::Compound::open(bytes, &crate::cfb::Limits::default()).map_err(|e| match e {
            crate::cfb::CfbError::Limit(m) => PptError::Limit(m),
            // A compound file that does not open is damaged, not some other format.
            _ if bytes.starts_with(&CFB_SIGNATURE) => PptError::Corrupt(e.to_string()),
            _ => PptError::NotPpt,
        })?;
    let streams = Streams::read(&file)?;
    let (doc, repairs) = persist::repair(&streams.document, &streams.user)?;
    let mut converted = convert::convert(&doc, &streams.user, streams.pictures.as_deref())?;
    converted.report.repairs = repairs;
    Ok(converted)
}

/// What the lenient reader had to repair to read `bytes` (empty for a sound file, and for
/// one that does not open at all): damaged records and a broken edit chain. A save writes a
/// clean file.
pub fn repairs(bytes: &[u8]) -> Vec<&'static str> {
    let Ok(file) = crate::cfb::Compound::open(bytes, &crate::cfb::Limits::default()) else {
        return Vec::new();
    };
    Streams::read(&file)
        .and_then(|s| persist::repair(&s.document, &s.user).map(|(_, r)| r))
        .unwrap_or_default()
}

/// The streams a presentation is read from.
struct Streams {
    document: Vec<u8>,
    user: Vec<u8>,
    pictures: Option<Vec<u8>>,
}

impl Streams {
    /// A PowerPoint 95 file that carries the presentation in the PowerPoint 97 format too
    /// (the `PP97_DUALSTORAGE` storage) is read from that copy.
    fn read(file: &crate::cfb::Compound<'_>) -> Result<Streams, PptError> {
        let dual = file.contains(&format!("{DUAL}/PowerPoint Document"));
        let at = |name: &str| match dual {
            true => format!("{DUAL}/{name}"),
            false => name.to_string(),
        };
        let user = file.stream(&at("Current User")).unwrap_or_default();
        if !dual && (file.stream("PP40").is_ok() || is_pp95_current_user(&user)) {
            return Err(PptError::Old);
        }
        let document = file
            .stream(&at("PowerPoint Document"))
            .map_err(|e| match e {
                // A password-protected pptx (or docx, xlsx) is a compound file too.
                crate::cfb::CfbError::NotFound(_) if file.contains("EncryptedPackage") => {
                    PptError::Encrypted
                }
                crate::cfb::CfbError::NotFound(_) => PptError::NotPpt,
                e => PptError::Corrupt(e.to_string()),
            })?;
        Ok(Streams {
            document,
            user,
            pictures: file.stream(&at("Pictures")).ok(),
        })
    }
}

const DUAL: &str = "PP97_DUALSTORAGE";

const CFB_SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// PowerPoint 95 writes a `Current User` stream shorter than the 97 `CurrentUserAtom`
/// (28 bytes or more): a 4-byte size followed by that many bytes (as Apache POI checks).
fn is_pp95_current_user(user: &[u8]) -> bool {
    user.len() >= 4 && user.len() < 28 && crate::odraw::u32_at(user, 0) as usize + 4 == user.len()
}
