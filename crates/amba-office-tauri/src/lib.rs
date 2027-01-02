//! Spreadsheets, Word documents and slide decks in a Tauri app: this plugin opens them, reads them for
//! the editors of `amba-office-vue`, writes every edit into the file and keeps a copy to undo it with.
//!
//! ```no_run
//! tauri::Builder::default().plugin(amba_office_tauri::Builder::new().build());
//! ```
//!
//! The capability of the window needs `"amba-office-tauri:default"`. The [`Builder`] and what it takes are the
//! interface of this crate; the commands belong to the page's side of the same version and may change
//! with it.
//!
//! The page draws; this side owns the files. The page names a file by an id (`files`), reads it through
//! `views`, `word` and `slides` and writes it through `edits`, `word_edits` and `slide_edits`. Every edit
//! is a finished save. The bytes from before each one go to the `store` first, and `watch` tells the page
//! when another program changed a file.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use amba_office::delimited::TextEncoding;
use tauri::plugin::{Plugin, TauriPlugin};
use tauri::webview::PageLoadEvent;
use tauri::{Manager, RunEvent, Runtime, WindowEvent};
use tauri_plugin_dialog::Dialog;

mod changes;
mod cleaning;
mod commands;
mod dialogs;
mod edits;
mod error;
mod files;
mod fonts;
mod lean_memory;
mod links;
mod looks;
mod network_path;
mod new_file;
mod newer_copy;
mod notes;
mod numbers;
mod objects;
mod office;
mod open_path;
mod pages;
mod pictures;
mod pivots;
mod ports;
mod printing;
// For the tests in a running app: debug builds only.
#[cfg(all(debug_assertions, feature = "qa"))]
pub mod qa;
mod region;
mod replace;
mod slide_edits;
mod slides;
mod sort_filter;
mod store;
mod tables;
mod text;
mod unlock;
mod views;
mod watch;
mod word;
mod word_ask;
mod word_edits;
mod xlsx_copy;

#[cfg(test)]
mod changes_tests;
#[cfg(test)]
mod cleaning_tests;
#[cfg(test)]
mod edits_tests;
#[cfg(test)]
mod limits_tests;
#[cfg(test)]
mod notes_tests;
#[cfg(test)]
mod numbers_tests;
#[cfg(test)]
mod objects_tests;
#[cfg(test)]
mod open_path_tests;
#[cfg(test)]
mod pages_tests;
#[cfg(test)]
mod pivots_tests;
#[cfg(test)]
mod plugin_tests;
#[cfg(test)]
mod printing_tests;
#[cfg(test)]
mod replace_tests;
#[cfg(test)]
mod sort_filter_tests;
#[cfg(test)]
mod store_tests;
#[cfg(test)]
mod tables_tests;
#[cfg(test)]
mod unlock_tests;
#[cfg(test)]
mod watch_tests;
// The documents of the tests exist in debug builds only.
#[cfg(all(test, debug_assertions))]
mod locked_tests;
#[cfg(all(test, debug_assertions))]
mod slide_tests;
#[cfg(all(test, debug_assertions))]
mod word_tests;
#[cfg(test)]
mod xlsx_copy_tests;

pub use amba_office::numfmt::{Locale, NumberLocale};
pub use edits::Close;
pub use error::{Kind, OfficeError, Refusal};
pub use files::{FileInfo, ReadOnly};
pub use lean_memory::lean_memory;
pub use office::{FailedFile, Office, OfficeExt, OpenedFiles};
pub use region::system_numbers;
pub use store::Limits;

#[cfg(test)]
use office::Signals;
use office::{blocking, tell, App, Result};

/// How long the app waits for a running write when it is made to quit.
const QUIT_WAIT: Duration = Duration::from_secs(30);

/// The plugin with what the app chooses.
#[derive(Default)]
pub struct Builder {
    allow: Option<open_path::Allow>,
    folders: Vec<PathBuf>,
    locale: Option<Locale>,
    legacy_text: Option<TextEncoding>,
    revisions: Option<(PathBuf, Limits)>,
    shown: amba_office_session::Limits,
}

impl Builder {
    pub fn new() -> Builder {
        Builder::default()
    }

    /// Lets the page open the files in `folder` and in the folders below it by their path. For several
    /// folders call it several times. Without this and [`allow`](Builder::allow) it can open none: files then
    /// come from the system's dialogs and from [`Office::open`].
    ///
    /// ```no_run
    /// let office = amba_office_tauri::Builder::new().allow_folder("/home/kim/Documents");
    /// ```
    ///
    /// `folder` is absolute; a relative one opens nothing. It may be a link, and it may be made later: each
    /// time a path is asked for, both are resolved and compared name by name. So neither `..` nor a link
    /// leads out of it, and `Documents2` is not in `Documents`.
    ///
    /// On Windows a path to another computer, such as `\\server\share\a.xlsx`, is refused before anything is
    /// asked of that computer, as Windows would sign the person in there. It opens when a `folder` is on the
    /// same share, given in that form too and not by a drive letter.
    pub fn allow_folder(mut self, folder: impl Into<PathBuf>) -> Builder {
        self.folders.push(folder.into());
        self
    }

    /// Lets the page open a file by its path where `allow` says yes, for a rule that
    /// [`allow_folder`](Builder::allow_folder) does not cover. With both, a path is open where either says yes.
    ///
    /// `allow` gets the place a path leads to, without links and `..`, as [`std::fs::canonicalize`]
    /// answers it. So compare it with a folder that went through that function too. On Windows it is not asked
    /// about a path to another computer or to a device: that is refused, unless a folder of
    /// [`allow_folder`](Builder::allow_folder) is on the same share.
    ///
    /// ```no_run
    /// # fn main() -> std::io::Result<()> {
    /// let mine = std::fs::canonicalize("/home/kim/Documents")?;
    /// let office = amba_office_tauri::Builder::new()
    ///     .allow(move |path| path.starts_with(&mine));
    /// # Ok(()) }
    /// ```
    pub fn allow(mut self, allow: impl Fn(&Path) -> bool + Send + Sync + 'static) -> Builder {
        self.allow = Some(Box::new(allow));
        self
    }

    /// The language and the signs of numbers and dates for the calls of the page that do not say them.
    /// Without this they have the signs of this computer's region, and those of US English when the
    /// computer does not say any.
    pub fn locale(mut self, locale: Locale) -> Builder {
        self.locale = Some(locale);
        self
    }

    /// The encoding of `.csv` and `.tsv` files that are not UTF-8 and have no byte order mark. Without this
    /// it is the one Windows has for the language the page shows. A person can choose another for a file.
    pub fn legacy_text(mut self, encoding: TextEncoding) -> Builder {
        self.legacy_text = Some(encoding);
        self
    }

    /// Keeps the undo copies in `folder`, at most as many as `limits` says. The folder must hold nothing
    /// else: old copies in it are removed. Without this it is `amba-office/revisions` in the app's data
    /// folder.
    pub fn revisions(mut self, folder: impl Into<PathBuf>, limits: Limits) -> Builder {
        self.revisions = Some((folder.into(), limits));
        self
    }

    /// Refuses files larger than this, with the code `too_large`. It can only lower the limits there are
    /// (200 MB for a sheet, 300 MB for a document or a deck).
    pub fn max_file_bytes(mut self, bytes: u64) -> Builder {
        let l = &mut self.shown;
        for most in [
            &mut l.workbook_bytes,
            &mut l.csv_bytes,
            &mut l.document_bytes,
            &mut l.deck_bytes,
        ] {
            *most = bytes.min(*most);
        }
        self
    }

    /// Refuses a Word document whose `document.xml` is larger than this once unpacked, with the code
    /// `document_too_large`. This is what the memory depends on: showing it takes many times its size.
    pub fn max_document_xml_bytes(mut self, bytes: u64) -> Builder {
        self.shown.document_xml_bytes = Some(bytes);
        self
    }

    /// Refuses a Word document with more pages than this, with the code `document_too_long`. That is
    /// known once so many are laid out; the first ones may be on screen until then.
    pub fn max_pages(mut self, pages: u32) -> Builder {
        self.shown.document_pages = Some(pages);
        self
    }

    /// Refuses a deck with more slides than this, with the code `deck_too_long`.
    pub fn max_slides(mut self, slides: u32) -> Builder {
        self.shown.deck_slides = Some(slides);
        self
    }

    /// Ends a read that takes longer than this, with the code `read_timeout`. Without it a read ends
    /// when it is done or when its file is closed.
    pub fn read_time(mut self, time: Duration) -> Builder {
        self.shown.read_time = Some(time);
        self
    }

    pub fn build<R: Runtime>(self) -> TauriPlugin<R> {
        tauri::plugin::Builder::new("amba-office-tauri")
            .invoke_handler(pages::own_files(tauri::generate_handler![
                commands::open_dialog_command,
                open_path::open_path_command,
                commands::save_copy_command,
                commands::locale_command,
                commands::close_command,
                commands::tabs_command,
                commands::layout_command,
                commands::tile_command,
                commands::charts_command,
                commands::find_command,
                commands::find_cancel_command,
                commands::cell_rule_command,
                commands::cell_allows_command,
                commands::validation_list_command,
                commands::validation_list_accepts_command,
                commands::spills_command,
                commands::edit_cells_command,
                commands::undo_command,
                changes::fill_command,
                changes::fill_preview_command,
                changes::put_cells_command,
                changes::paste_command,
                changes::change_lines_command,
                changes::shift_cells_command,
                changes::clear_command,
                changes::change_sheets_command,
                changes::sheet_delete_preview_command,
                looks::format_command,
                looks::cell_format_command,
                looks::number_preview_command,
                looks::resize_command,
                looks::default_size_command,
                looks::hide_lines_command,
                looks::number_text_command,
                looks::cond_formats_command,
                looks::edit_cond_formats_command,
                looks::set_validation_command,
                looks::names_command,
                looks::edit_name_command,
                looks::calculate_command,
                looks::freeze_command,
                sort_filter::sort_plan_command,
                sort_filter::sort_colors_command,
                sort_filter::sort_command,
                sort_filter::filters_command,
                sort_filter::filter_values_command,
                sort_filter::filter_command,
                replace::replace_find_command,
                replace::replace_command,
                tables::change_table_command,
                objects::change_object_command,
                objects::edit_chart_command,
                objects::add_chart_command,
                links::open_link_command,
                notes::notes_command,
                notes::edit_note_command,
                pivots::pivots_command,
                pivots::pivot_fields_command,
                pivots::create_pivot_command,
                pivots::edit_pivot_command,
                pivots::refresh_pivot_command,
                numbers::check_numbers_command,
                numbers::accept_numbers_command,
                printing::print_layout_command,
                printing::print_page_command,
                printing::export_pdf_command,
                printing::page_setup_command,
                cleaning::tidy_info_command,
                cleaning::tidy_command,
                unlock::unlock_command,
                unlock::unlock_cancel_command,
                unlock::has_password_command,
                xlsx_copy::copy_as_ods_command,
                xlsx_copy::copy_as_xlsx_command,
                text::text_format_command,
                text::read_text_as_command,
                text::convert_text_command,
                xlsx_copy::repaired_command,
                new_file::new_file_command,
                newer_copy::copy_as_newer_command,
                pictures::pick_picture_command,
                word::word_export_pdf_command,
                word::word_layout_command,
                word::word_layout_update_command,
                word::word_page_command,
                word::word_format_command,
                word::word_page_setup_command,
                word::word_check_paragraph_command,
                word::word_check_range_command,
                word_ask::word_hit_command,
                word_ask::word_step_command,
                word_ask::word_typed_lines_command,
                word_edits::word_edit_command,
                word_edits::word_insert_picture_command,
                slides::deck_layout_command,
                slides::deck_slide_command,
                slides::deck_layouts_command,
                slides::deck_chart_command,
                slides::deck_table_command,
                slides::deck_format_command,
                slides::deck_export_pdf_command,
                slides::new_deck_command,
                slide_edits::deck_edit_command,
                slide_edits::deck_insert_picture_command,
                views::region_command,
                views::stats_command,
                commands::font_faces_command,
                commands::font_command,
                commands::licences_command,
            ]))
            .on_page_load(|webview, load| {
                // Before a script of the new page runs.
                if load.event() == PageLoadEvent::Started {
                    let office = webview.office();
                    office.page_loads(webview.label(), webview.window().label());
                }
            })
            .setup(move |app, _| {
                if app.try_state::<Dialog<R>>().is_none() {
                    // For this side only. The page gets no command of it.
                    tauri_plugin_dialog::init::<R>().initialize(app, serde_json::Value::Null)?;
                }
                let (folder, limits) = match self.revisions {
                    Some(chosen) => chosen,
                    None => {
                        let data = app.path().app_data_dir()?;
                        (data.join("amba-office/revisions"), Limits::default())
                    }
                };
                let (mut office, signals) = Office::limited(folder, limits, self.shown);
                office.shares = network_path::shares(self.folders.iter().map(PathBuf::as_path));
                office.allow = open_path::either(self.folders, self.allow);
                office.usual = self.locale.map(OnceLock::from).unwrap_or_default();
                office.legacy_text = self.legacy_text.is_some();
                if self.legacy_text.is_some() {
                    office.session.set_legacy_text_encoding(self.legacy_text);
                }
                let office = Arc::new(office);
                app.manage(Arc::clone(&office));
                office::listen(app, &office, signals)?;
                Ok(())
            })
            .on_event(|app, event| match event {
                RunEvent::WindowEvent {
                    event: WindowEvent::Focused(true),
                    ..
                } => app.office().look_now(),
                RunEvent::WindowEvent {
                    label,
                    event: WindowEvent::Destroyed,
                    ..
                } => app.office().window_gone(label),
                // Made to quit, by the Dock or a logout: a write in progress still lands.
                RunEvent::Exit => app.office().writes.wait(QUIT_WAIT),
                _ => {}
            })
            .build()
    }
}

/// The example of the README compiles.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
