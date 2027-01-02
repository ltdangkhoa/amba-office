//! Views of and safe writes to Office files, for apps built on [`amba_office`].
//!
//! `amba_office` edits a document in memory: bytes in, checked bytes out. An app that edits
//! files on disk also has to answer who else is writing the file, whether it changed since it
//! was read, and how to get the old version back. This crate is the home of those answers.
//!
//! What is here today:
//!
//! - **Views.** A [`Session`] opens spreadsheets for a viewer: geometry, tiles of cells, charts
//!   and find. It keeps a few files in memory and reads a changed file again. Text documents
//!   are laid out as pages ([`page_layout`]) and decks drawn as slides ([`deck_view`]). For an
//!   editor, [`Session::document_page_with_links`] says where each line stands and where the
//!   arrow keys go from it.
//! - **Editing.** The same [`Session`] writes: cells typed into a grid, operations, whole
//!   files, copies, and undo. Every write goes the same way, whoever makes it: it waits for the
//!   file, checks that the file is the expected one, records the old bytes, and only then
//!   replaces the file.
//! - **Text documents.** [`Session::edit_document`] writes an edit of a `.docx` or `.doc` the
//!   same way, and keeps the writes of one burst of typing as one step to undo
//!   ([`typing_burst`]). The edits of a page view are here too: text ([`document_text`]), its
//!   format, the page and the table of contents ([`document_format`]), pictures, tables and notes
//!   ([`document_objects`]), comments, tracked changes and find and replace
//!   ([`document_review`]).
//! - **Slides.** [`Session::edit_deck`] does the same for an edit of a `.pptx` or `.ppt`. The
//!   edits of a slide editor are here too: slides ([`deck_slides`]), the text on them
//!   ([`deck_text`]), and pictures, tables, charts and shapes ([`deck_objects`]).
//! - **Planning.** What a person does to a sheet as operations for
//!   [`Session::apply_ops`]: a paste or a cut and paste ([`plan_paste`]), the
//!   fill handle ([`plan_fill`]), cells that are emptied ([`plan_clear`]),
//!   numbers stored as text ([`plan_number_text`]), conditional formats ([`plan_cond_formats`]),
//!   data validation ([`plan_validation`]), defined names ([`plan_names`]), new charts ([`plan_charts`]), rows, columns and cells
//!   that come and go ([`plan_structure`]), changes of the sheet tabs ([`plan_sheets`]), sorting
//!   ([`plan_sort`]), filters ([`plan_filter`]), tables ([`plan_tables`]), pivot tables
//!   ([`plan_pivots`]), charts, pictures and shapes ([`plan_objects`]), and notes and links
//!   ([`plan_notes`]). [`Session::plan_and_apply`] plans and writes in one go.
//! - **Printing.** A PDF of the chosen sheets, the pages of a print preview, and the choices of a
//!   print dialog saved as the file's page setup ([`mod@print`]).
//! - **Locking.** One lock per file for the whole process ([`lock`]).
//! - **Writing.** [`atomic_write`] replaces a file in one step.
//! - **Find and replace.** The matches and the operations that change them ([`plan_replace`]).
//! - **Checking numbers.** Saved values against a recalculation ([`Session::check_numbers`]).
//! - **Very large sheets.** A filter written without parsing the sheet
//!   ([`Session::filter_large_sheet`]).
//! - **Cleaning.** Empty formatted cells and unused styles removed ([`Session::tidy`]).
//! - **Ports.** The traits an app implements: [`RevisionStore`] keeps old versions,
//!   [`BusyGuard`] says that someone else is working on a file, and [`EventSink`] hears what
//!   happened.
//! - **Their types.** Which file ([`Target`]), who writes it ([`Actor`], [`WriteMeta`]), which
//!   state of it ([`Version`], [`struct@Hash`]), and what went wrong ([`SessionError`]).
//! - **Opening files.** Older spreadsheet formats ([`legacy_sheet`], and
//!   [`Session::copy_as_xlsx`] for a copy to keep; [`Session::copy_as_docx`] and
//!   [`Session::copy_as_pptx`] for older documents and decks), delimited files
//!   ([`csv_view`]), password-protected files
//!   ([`unlock`]) and saves that repaired a damaged file ([`repaired`]).
//!
//! Everything is synchronous and may block on the disk or on another writer, so call it from a
//! thread that may block. The crate does not depend on a UI framework or an async runtime.
//!
//! The lock covers one process. Another program that writes the same file is noticed through
//! the file's version, not kept out.
//!
//! Licensed under either of Apache License 2.0 or MIT, at your option.
#![deny(missing_docs)]
#![forbid(unsafe_code)]

/// Compiles the example of the README with the documentation tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;

mod atomic;
mod cell_area;
mod cell_input;
mod cells;
mod charts;
pub mod csv_view;
mod deck;
mod deck_lines;
// The drawn decks themselves, for app code that does not go through a session yet.
#[doc(hidden)]
pub mod deck_cache;
pub mod deck_objects;
pub mod deck_slides;
pub mod deck_text;
pub mod deck_view;
mod document;
// The laid-out documents themselves, for app code that does not go through a session yet.
#[doc(hidden)]
pub mod document_cache;
mod document_edit;
pub mod document_format;
mod document_links;
pub mod document_objects;
pub mod document_review;
pub mod document_text;
mod document_typed;
mod document_view;
mod edit;
// Encrypted packages, or a stand-in that opens none.
#[cfg_attr(not(feature = "encryption"), path = "encrypted_left_out.rs")]
mod encrypted;
mod error;
mod event;
mod find;
pub mod formula_format;
mod held;
mod kept_lines;
mod left_out;
pub mod legacy_sheet;
mod limits;
// For app writers that do not go through a session yet. Not a second way to write files:
// hidden, and private once every writer has moved.
#[doc(hidden)]
pub mod lock;
// The older binary formats, or a stand-in that refuses them.
#[cfg_attr(not(feature = "legacy"), path = "older_left_out.rs")]
mod older;
pub mod page_layout;
mod page_update;
// PDF output, or a stand-in that refuses.
#[cfg_attr(not(feature = "pdf"), path = "pdf_left_out.rs")]
pub mod pdf;
pub mod plan_clear;
pub mod plan_cond_formats;
pub mod plan_fill;
pub mod plan_paste;
pub mod plan_sheets;
pub mod plan_structure;
mod ports;
pub mod repaired;
mod same_content;
mod seen;
mod session;
mod sheet;
mod target;
mod text_edit;
mod text_page;
pub mod typing_burst;
pub mod unlock;
#[cfg(test)]
mod unlock_tests;
mod version;
// The open files themselves, for app writers that do not go through a session yet.
#[doc(hidden)]
pub mod view_cache;
mod write;

// Formats, sizes, and the figures of a selection.
pub mod plan_format;
pub mod plan_sizes;
mod resize;
pub mod stats;
pub use cell_area::{MAX_COLS, MAX_ROWS};
pub use resize::ResizeOutcome;

// What works on a whole sheet or file: the filter of a very large sheet, the number check,
// find and replace, and a file cleaned of what makes it heavy.
mod filter_fast;
pub use filter_fast::FilterOutcome;
pub mod number_check;
pub mod plan_replace;
pub mod tidy;

// Sorting, filters and tables.
pub mod plan_charts;
pub mod plan_filter;
pub mod plan_names;
pub mod plan_sort;
pub mod plan_tables;
pub mod plan_validation;

// Objects over the cells, pivot tables, notes and links.
pub mod plan_notes;
pub mod plan_number_text;
pub mod plan_objects;
pub mod plan_pivots;

// Printing, and copies of older files in the newer types.
mod newer_copy;
pub mod print;
mod reads;
mod xlsx_copy;
pub use xlsx_copy::{CopyOptions, XlsxCopy};

pub use amba_office_view::{Area, Dir, Side};
pub use atomic::{atomic_write, sync_folder};
pub use cell_area::CellArea;
#[doc(hidden)]
pub use cell_input::{cell_spec, clears_part_of_spill};
pub use cell_input::{CellEdit, EditedCell};
pub use cells::{CellBatch, CellEditOutcome};
pub use charts::{SheetChart, SheetCharts};
pub use deck::{check_deck_edit, DeckOptions, DeckOutcome, DeckReport, EditedDeck};
pub use deck_cache::{DeckLocale, DrawnDeck};
pub use document::{
    check_document_edit, DocumentOptions, DocumentOutcome, DocumentReport, DOCUMENT_EXTENSIONS,
};
pub use document_cache::LaidDocument;
pub use document_edit::{DocumentEdit, DocumentEditError};
pub use document_links::{DocumentPlace, DocumentPlaces, DocumentStep, StepBy, StepFrom};
pub use document_typed::TypedAnswer;
pub use document_view::{DocumentPage, LayoutAsk, ShownLayout};
#[doc(hidden)]
pub use edit::EditStep;
pub use edit::OpsOptions;
pub use error::{OpenError, OverLimit, SessionError, Stage, StoreError};
pub use event::{EventSink, SessionEvent};
pub use find::{FindAsk, FindMatches};
pub use left_out::left_out;
pub use limits::Limits;
pub use page_update::PageUpdate;
pub use ports::{
    Amendment, BusyGuard, BusyPhase, Clock, DocKind, FontSource, Holder, NewRevision, NoRevisions,
    Ports, RevisionId, RevisionInfo, RevisionStore,
};
#[doc(hidden)]
pub use same_content::same_content;
pub use session::{Opened, Session};
#[doc(hidden)]
pub use sheet::PendingSheet;
pub use sheet::{SheetInfo, SheetRef, TileArea};
pub use target::{Actor, Target, WriteMeta};
pub use text_edit::{ReadTextAs, TextEdit, TextEditOutcome, TextFormat};
pub use version::{Hash, ParseHashError, Version};
pub use write::{EditReport, Precondition, Recorded, WriteOutcome};

#[cfg(test)]
mod atomic_tests;
#[cfg(test)]
mod deck_tests;
#[cfg(test)]
mod document_tests;
#[cfg(test)]
mod plan_and_apply_tests;
#[cfg(test)]
mod race_tests;
#[cfg(test)]
mod test_dir;
#[cfg(test)]
mod test_store;
#[cfg(test)]
mod time_tests;
#[cfg(all(test, windows))]
mod windows_tests;
#[cfg(test)]
mod write_tests;
