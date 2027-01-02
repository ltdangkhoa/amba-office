//! Office core for **xlsx, docx and pptx**: format-preserving, in-place edits of existing files
//! behind a verification gate, a streaming xlsx reader for viewers, binary tiles for canvas
//! grids, and Excel styles and number formats (including vi-VN).
//!
//! **Status: 0.1, API not yet stable.** Before 1.0 a minor release may change module paths
//! and signatures (see `docs/POLICY.md`).
//!
//! # Editing existing files
//!
//! An edit opens the package through the OPC part store ([`opc`]), parses only the parts an
//! operation must change, and copies every other zip entry raw, so content the crate does not
//! understand survives byte for byte. Each format has an engine ([`xlsx`], [`docx`], [`pptx`])
//! that applies a JSON op batch in memory ([`edit`], [`edit_docx`], [`edit_pptx`]) and records
//! what the batch declared it would change. A verification gate ([`gate`], [`gate_docx`],
//! [`gate_pptx`]) then compares the output with the original plus those declarations and
//! rejects any change outside them. Writing the file (atomically, with revisions or locks) is
//! the caller's job, and should happen only when the gate reports `ok`.
//!
//! # Viewing spreadsheets
//!
//! - [`xlsx::view`]: a streaming, read-only reader with lazily parsed sheets, cached formula
//!   results, expanded shared formulas, merges, sizes, hidden rows and columns and frozen panes.
//! - [`xlsx::style_table`], [`numfmt`], [`color`] and [`xlsx::cond_format`]: resolved cell
//!   styles, Excel number formats in `en-US` and `vi-VN`, and conditional formats.
//! - [`xlsx::paint`]: the text and style a viewer paints for one cell.
//! - [`xlsx::tile_codec`]: a versioned binary tile of a sheet window for canvas viewers; the
//!   format is specified in the module docs.
//!
//! # Pointing at places
//!
//! - [`location`]: [`location::Location`], a place in a document that does not depend on
//!   pixels (sheet + A1 range, page, paragraph span, slide + shape).
//! - [`xlsx::view::SheetGrid`]: hit testing a canvas grid point to a cell or header, with the
//!   same geometry a canvas grid draws ([`xlsx::view::SheetLayout::cell_at`]).
//! - Display list hit regions ([`display::DisplayList::hit`]) for page and slide viewers.
//!
//! # Following an agent's edits
//!
//! - [`activity`]: where an op batch will land (intent) and where it did land (applied), as
//!   sheet ranges, block spans or slides with a stable summary key, for a viewer that
//!   follows an agent while it edits a file.
//!
//! # Laying out text
//!
//! - [`text`]: the shared text layout engine (fonts with Office aliases and fallback, shaping,
//!   Unicode line breaking, tabs, justification, hit testing) that Word pages, slide text and
//!   wrapped cells are laid out with.
//!
//! # Drawing pages
//!
//! - [`display`]: display lists (rectangles, paths, glyph runs, images, clips, transforms and
//!   opacity groups) built from layout output, rendered to PNG with `tiny-skia`, or encoded as
//!   the versioned binary format `AMBD` for a canvas painter; the format is specified in
//!   [`display::codec`].
//!
//! # Previews for file browsers
//!
//! - [`preview`]: a thumbnail (embedded or drawn) and a PDF of an Office file from its bytes,
//!   with typed errors, size caps and a deadline, and no panics.
//!
//! # Example
//!
//! ```
//! use amba_office::numfmt::{format, FormatOptions, Locale, Value};
//!
//! let vi = FormatOptions { locale: Locale::ViVn, ..Default::default() };
//! let shown = format(Value::Number(-1234.5), "#,##0.00;[Red](#,##0.00)", &vi);
//! assert_eq!(shown.text, "(1.234,50)");
//! assert!(shown.color.is_some()); // red, from the `[Red]` section
//! ```
//!
//! # More
//!
//! The README has a quick start; `docs/INTEGRATING.md` has the recipes and `docs/FEATURES.md`
//! the feature matrix per format; `ARCHITECTURE.md`
//! explains the design and its invariants for contributors; `docs/POLICY.md` covers
//! versioning and the supported Rust version. All three ship in the crate's directory and its
//! repository, <https://github.com/ltdangkhoa/amba-office>.
//!
//! The crate has no dependency on any UI framework or application.
//!
//! Licensed under either of Apache License 2.0 or MIT, at your option.
// The README's and the integration guide's examples are compiled (and the runnable ones run)
// as doc tests.
#![deny(missing_docs)]
#![forbid(unsafe_code)]
#![cfg_attr(doctest, doc = include_str!("../README.md"))]
#![cfg_attr(doctest, doc = include_str!("../docs/INTEGRATING.md"))]

// Test files kept outside the crate; defines `host_corpus!`, so it comes first.
#[cfg(any(test, feature = "test-support"))]
#[allow(dead_code, unused_macros)]
#[macro_use]
mod host_corpus;
pub mod a1;
pub mod activity;
pub mod cfb;
pub mod chart;
pub mod clock;
pub mod color;
mod compose;
pub mod core_props;
pub mod delimited;
pub mod display;
mod dml_color;
#[cfg(feature = "legacy")]
pub mod doc;
// TODO: document `docx` once the page layout work lands.
#[allow(missing_docs)]
pub mod docx;
// Word page layout: `.docx` pages as display lists (documented in the module itself).
pub mod docx_layout;
pub mod edit;
pub mod edit_docx;
pub mod edit_pptx;
#[cfg(feature = "encryption")]
pub mod encrypted;
pub mod evaluator;
pub mod fonts;
mod formula_tokens;
pub mod gate;
#[cfg(feature = "legacy")]
pub mod gate_bin;
#[cfg(feature = "legacy")]
mod gate_bin_drawing;
#[cfg(feature = "legacy")]
mod gate_bin_pivots;
#[cfg(feature = "legacy")]
mod gate_bin_refs;
pub mod gate_cells;
pub mod gate_docx;
pub mod gate_filter;
mod gate_held;
pub mod gate_pptx;
pub mod gate_sizes;
pub mod gate_styles;
pub mod gauge;
pub mod hot_parts;
pub mod ident;
// TODO: document `layout` once the page layout work lands.
#[allow(missing_docs)]
pub mod layout;
mod let_vars;
pub mod location;
pub mod markdown;
pub mod metafile;
pub mod new_file;
pub mod numfmt;
#[cfg(feature = "legacy")]
pub mod odraw;
pub mod ods;
#[cfg(feature = "legacy")]
pub mod offcrypto;
pub mod op_spec;
pub mod opc;
#[cfg(feature = "legacy")]
pub mod ppt;
pub mod pptx;
pub mod pptx_layout;
pub mod preview;
pub mod stop;
pub mod text;
mod text_changes;
// The OOXML verifier the gates use (part diff, effective-style models, package checks). Its
// item docs are not complete yet.
#[allow(missing_docs)]
pub mod verifier;
#[cfg(feature = "legacy")]
pub mod xls;
#[cfg(feature = "legacy")]
pub mod xlsb;
pub mod xlsx;
mod xlsx_pack;
mod xml_chars;
mod xml_ref;
pub mod zip_limits;
mod zip_write;

#[cfg(all(test, feature = "legacy"))]
mod tests_bin_truth;
