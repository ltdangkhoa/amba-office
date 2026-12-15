//! Bundled font faces.
//!
//! With the default feature `fallback-fonts` (crate `fonts/`, SIL OFL 1.1): Noto Sans and
//! Fira Mono.
//!
//! With the default feature `bundled-fonts` (crate `fonts/`, see its `README.md`): the
//! metric-compatible stand-ins for Office's common fonts, shipped unmodified —
//! Carlito for Calibri (SIL OFL 1.1, Reserved Font Name "Carlito"), Caladea for Cambria, and
//! Liberation Sans, Serif and Mono for Arial (and Helvetica), Times New Roman and Courier New
//! (SIL OFL 1.1, Reserved Font Names "Liberation", "Arimo", "Tinos" and "Cousine").
//! "Metric-compatible" means every character has the same advance width as in the Office
//! font, so text measured with them breaks into lines where Office breaks it.

/// Noto Sans (variable; Regular is its default instance): the face [`crate::layout`] measures
/// text with, and the one the app's PDF compiler embeds.
#[cfg(feature = "fallback-fonts")]
pub const NOTO_SANS_TTF: &[u8] = include_bytes!("../fonts/NotoSans-Regular.ttf");

/// Fira Mono Medium (static, Latin/Greek/Cyrillic): the monospaced face of the app's PDF
/// compiler and the second face of [`crate::text::FontLibrary::bundled`].
#[cfg(feature = "fallback-fonts")]
pub const FIRA_MONO_TTF: &[u8] = include_bytes!("../fonts/FiraMono-Medium.ttf");

/// Carlito Regular, metric-compatible with Calibri (SIL OFL 1.1).
#[cfg(feature = "bundled-fonts")]
pub const CARLITO_REGULAR_TTF: &[u8] = include_bytes!("../fonts/Carlito-Regular.ttf");
/// Carlito Bold, metric-compatible with Calibri Bold (SIL OFL 1.1).
#[cfg(feature = "bundled-fonts")]
pub const CARLITO_BOLD_TTF: &[u8] = include_bytes!("../fonts/Carlito-Bold.ttf");
/// Carlito Italic, metric-compatible with Calibri Italic (SIL OFL 1.1).
#[cfg(feature = "bundled-fonts")]
pub const CARLITO_ITALIC_TTF: &[u8] = include_bytes!("../fonts/Carlito-Italic.ttf");
/// Carlito Bold Italic, metric-compatible with Calibri Bold Italic (SIL OFL 1.1).
#[cfg(feature = "bundled-fonts")]
pub const CARLITO_BOLD_ITALIC_TTF: &[u8] = include_bytes!("../fonts/Carlito-BoldItalic.ttf");

/// Caladea Regular, metric-compatible with Cambria (see `fonts/README.md` for its licence).
#[cfg(feature = "bundled-fonts")]
pub const CALADEA_REGULAR_TTF: &[u8] = include_bytes!("../fonts/caladea-regular.ttf");
/// Caladea Bold, metric-compatible with Cambria Bold.
#[cfg(feature = "bundled-fonts")]
pub const CALADEA_BOLD_TTF: &[u8] = include_bytes!("../fonts/caladea-bold.ttf");
/// Caladea Italic, metric-compatible with Cambria Italic.
#[cfg(feature = "bundled-fonts")]
pub const CALADEA_ITALIC_TTF: &[u8] = include_bytes!("../fonts/caladea-italic.ttf");
/// Caladea Bold Italic, metric-compatible with Cambria Bold Italic.
#[cfg(feature = "bundled-fonts")]
pub const CALADEA_BOLD_ITALIC_TTF: &[u8] = include_bytes!("../fonts/caladea-bolditalic.ttf");

/// Liberation Sans Regular, metric-compatible with Arial (SIL OFL 1.1).
#[cfg(feature = "bundled-fonts")]
pub const LIBERATION_SANS_REGULAR_TTF: &[u8] =
    include_bytes!("../fonts/LiberationSans-Regular.ttf");
/// Liberation Sans Bold, metric-compatible with Arial Bold (SIL OFL 1.1).
#[cfg(feature = "bundled-fonts")]
pub const LIBERATION_SANS_BOLD_TTF: &[u8] = include_bytes!("../fonts/LiberationSans-Bold.ttf");
/// Liberation Sans Italic, metric-compatible with Arial Italic (SIL OFL 1.1).
#[cfg(feature = "bundled-fonts")]
pub const LIBERATION_SANS_ITALIC_TTF: &[u8] = include_bytes!("../fonts/LiberationSans-Italic.ttf");
/// Liberation Sans Bold Italic, metric-compatible with Arial Bold Italic (SIL OFL 1.1).
#[cfg(feature = "bundled-fonts")]
pub const LIBERATION_SANS_BOLD_ITALIC_TTF: &[u8] =
    include_bytes!("../fonts/LiberationSans-BoldItalic.ttf");

/// Liberation Serif Regular, metric-compatible with Times New Roman (SIL OFL 1.1).
#[cfg(feature = "bundled-fonts")]
pub const LIBERATION_SERIF_REGULAR_TTF: &[u8] =
    include_bytes!("../fonts/LiberationSerif-Regular.ttf");
/// Liberation Serif Bold, metric-compatible with Times New Roman Bold (SIL OFL 1.1).
#[cfg(feature = "bundled-fonts")]
pub const LIBERATION_SERIF_BOLD_TTF: &[u8] = include_bytes!("../fonts/LiberationSerif-Bold.ttf");
/// Liberation Serif Italic, metric-compatible with Times New Roman Italic (SIL OFL 1.1).
#[cfg(feature = "bundled-fonts")]
pub const LIBERATION_SERIF_ITALIC_TTF: &[u8] =
    include_bytes!("../fonts/LiberationSerif-Italic.ttf");
/// Liberation Serif Bold Italic, metric-compatible with Times New Roman Bold Italic (SIL OFL 1.1).
#[cfg(feature = "bundled-fonts")]
pub const LIBERATION_SERIF_BOLD_ITALIC_TTF: &[u8] =
    include_bytes!("../fonts/LiberationSerif-BoldItalic.ttf");

/// Liberation Mono Regular, metric-compatible with Courier New (SIL OFL 1.1).
#[cfg(feature = "bundled-fonts")]
pub const LIBERATION_MONO_REGULAR_TTF: &[u8] =
    include_bytes!("../fonts/LiberationMono-Regular.ttf");
/// Liberation Mono Bold, metric-compatible with Courier New Bold (SIL OFL 1.1).
#[cfg(feature = "bundled-fonts")]
pub const LIBERATION_MONO_BOLD_TTF: &[u8] = include_bytes!("../fonts/LiberationMono-Bold.ttf");
/// Liberation Mono Italic, metric-compatible with Courier New Italic (SIL OFL 1.1).
#[cfg(feature = "bundled-fonts")]
pub const LIBERATION_MONO_ITALIC_TTF: &[u8] = include_bytes!("../fonts/LiberationMono-Italic.ttf");
/// Liberation Mono Bold Italic, metric-compatible with Courier New Bold Italic (SIL OFL 1.1).
#[cfg(feature = "bundled-fonts")]
pub const LIBERATION_MONO_BOLD_ITALIC_TTF: &[u8] =
    include_bytes!("../fonts/LiberationMono-BoldItalic.ttf");

/// The metric-compatible faces in the order [`crate::text::FontLibrary::bundled`] loads them
/// (after Noto Sans and Fira Mono): Carlito Regular, Bold, Italic, Bold Italic, then Caladea,
/// Liberation Sans, Liberation Serif and Liberation Mono, each in the same order. New faces
/// are only ever appended, so existing face ids stay stable. Empty without the
/// `bundled-fonts` feature.
#[cfg(feature = "bundled-fonts")]
pub const METRIC_COMPATIBLE_TTFS: &[&[u8]] = &[
    CARLITO_REGULAR_TTF,
    CARLITO_BOLD_TTF,
    CARLITO_ITALIC_TTF,
    CARLITO_BOLD_ITALIC_TTF,
    CALADEA_REGULAR_TTF,
    CALADEA_BOLD_TTF,
    CALADEA_ITALIC_TTF,
    CALADEA_BOLD_ITALIC_TTF,
    LIBERATION_SANS_REGULAR_TTF,
    LIBERATION_SANS_BOLD_TTF,
    LIBERATION_SANS_ITALIC_TTF,
    LIBERATION_SANS_BOLD_ITALIC_TTF,
    LIBERATION_SERIF_REGULAR_TTF,
    LIBERATION_SERIF_BOLD_TTF,
    LIBERATION_SERIF_ITALIC_TTF,
    LIBERATION_SERIF_BOLD_ITALIC_TTF,
    LIBERATION_MONO_REGULAR_TTF,
    LIBERATION_MONO_BOLD_TTF,
    LIBERATION_MONO_ITALIC_TTF,
    LIBERATION_MONO_BOLD_ITALIC_TTF,
];

/// The metric-compatible faces in the order [`crate::text::FontLibrary::bundled`] loads them.
/// Empty: the crate was built without the `bundled-fonts` feature.
#[cfg(not(feature = "bundled-fonts"))]
pub const METRIC_COMPATIBLE_TTFS: &[&[u8]] = &[];
