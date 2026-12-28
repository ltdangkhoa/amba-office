//! The fonts that stand in for Office's, for the page and for charts, with their licences.

use std::sync::OnceLock;

use amba_office::fonts::{LICENCES, METRIC_COMPATIBLE_TTFS};
use amba_office::text::FontLibrary;
use amba_office_session::FontSource;
use serde::Serialize;

use crate::error::OfficeError;

/// The families of [`METRIC_COMPATIBLE_TTFS`], four faces each, in its order.
const FAMILIES: [&str; 5] = [
    "Carlito",
    "Caladea",
    "Liberation Sans",
    "Liberation Serif",
    "Liberation Mono",
];

/// One font file: `font` gives its bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Face {
    pub face: usize,
    pub family: &'static str,
    pub weight: u16,
    pub italic: bool,
}

pub fn faces() -> Vec<Face> {
    (0..METRIC_COMPATIBLE_TTFS.len())
        .filter_map(|face| {
            Some(Face {
                face,
                family: FAMILIES.get(face / 4)?,
                // Regular, bold, italic, bold italic.
                weight: if face % 2 == 1 { 700 } else { 400 },
                italic: face % 4 >= 2,
            })
        })
        .collect()
}

pub fn bytes(face: usize) -> Result<&'static [u8], OfficeError> {
    let found = METRIC_COMPATIBLE_TTFS.get(face).copied();
    found.ok_or_else(|| OfficeError::invalid("no_font", "no such font"))
}

/// A licence text to show.
#[derive(Debug, Clone, Serialize)]
pub struct Licence {
    /// The fonts it is for.
    pub name: &'static str,
    pub text: &'static str,
}

pub fn licences() -> Vec<Licence> {
    let all = LICENCES.iter();
    all.map(|l| Licence {
        name: l.name,
        text: l.text,
    })
    .collect()
}

/// The fonts of pages, slides, charts and PDFs, loaded when the first one is laid out: those in the
/// plugin, then the machine's own, for Japanese, Chinese, Korean and Thai and for the families only
/// the machine has. A font file of the machine is read when a text needs it.
#[derive(Default)]
pub struct ChartFonts(OnceLock<FontLibrary>);

impl FontSource for ChartFonts {
    fn fonts(&self) -> &FontLibrary {
        self.0.get_or_init(|| {
            let mut fonts = FontLibrary::bundled();
            fonts.load_system_fonts();
            fonts
        })
    }
}
