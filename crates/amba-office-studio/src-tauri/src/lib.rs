//! Office Studio: opens, edits and saves spreadsheets with `amba-office`, without an account
//! and without a network.
//!
//! The page draws; this side owns the files. The page names a file by an id (`files`), reads
//! it through `views` and writes it through `edits`. For a text document these are `word` and
//! `word_edits`, for a deck `slides` and `slide_edits`; the page does not call them yet. Every
//! edit is a finished save. The bytes from before each one go to the `store` first, and `watch`
//! tells the page when another program changed a file.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use amba_office::numfmt::{Locale, NumberLocale};
use amba_office::xlsx::view::{SpillRange, ValidationList};
use amba_office_session::{
    FindMatches, Limits, Session, SessionEvent, SheetCharts, SheetInfo, Target,
};
use serde::Serialize;
use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WebviewWindow, WindowEvent};

mod changes;
mod cleaning;
mod dialogs;
mod edits;
mod error;
mod files;
mod fonts;
mod language;
mod links;
mod looks;
mod newer_copy;
mod notes;
mod numbers;
mod objects;
mod pivots;
mod ports;
mod printing;
mod region;
// The tests in the running app: debug builds only, and idle outside a QA run.
#[cfg(all(debug_assertions, feature = "qa"))]
pub mod qa;
mod replace;
mod slide_edits;
mod slides;
mod sort_filter;
mod store;
mod tables;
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
mod notes_tests;
#[cfg(test)]
mod numbers_tests;
#[cfg(test)]
mod objects_tests;
#[cfg(test)]
mod pivots_tests;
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
#[cfg(all(test, debug_assertions, feature = "qa"))]
mod locked_tests;
#[cfg(all(test, debug_assertions, feature = "qa"))]
mod slide_tests;
#[cfg(all(test, debug_assertions, feature = "qa"))]
mod word_tests;
#[cfg(test)]
mod xlsx_copy_tests;

use edits::{CellInput, Close, Edited, Undone, Writes};
use error::StudioError;
use files::{FileInfo, Files};
use fonts::{Face, Licence};
use store::Store;
use views::{Area, Cell, FindPage, SheetTabs};
use watch::{Report, Watch};

type Result<T> = std::result::Result<T, StudioError>;

/// How long the app waits for a running write when it is made to quit.
const QUIT_WAIT: Duration = Duration::from_secs(30);

/// The app without its window.
struct Studio {
    files: Arc<Files>,
    session: Session,
    store: Arc<Store>,
    watch: Arc<Watch>,
    writes: Writes,
    /// Of the files opened with a password.
    keys: unlock::Keys,
    /// Passwords that are being tried.
    tries: unlock::Tries,
    /// Wakes the watcher.
    wake: Sender<()>,
    closing: Mutex<Closing>,
}

/// The window on its way out.
#[derive(Default)]
struct Closing {
    /// When the page was asked, until it is decided.
    asked: Option<Instant>,
    answer: Option<bool>,
}

/// What the threads of the app listen to.
struct Signals {
    wake: Receiver<()>,
    events: Receiver<SessionEvent>,
}

impl Studio {
    /// A studio that keeps its undo copies in `revisions`.
    fn new(revisions: PathBuf, keep: store::Limits) -> (Studio, Signals) {
        let (files, watch) = (Arc::new(Files::default()), Arc::new(Watch::default()));
        let (wake, on_wake) = channel();
        let (to_page, events) = channel();
        let open = Arc::clone(&files);
        let store = Arc::new(Store::new(revisions, keep, move |key| open.has_key(key)));
        let sink = ports::Sink {
            watch: Arc::clone(&watch),
            to_page,
        };
        let limits = Limits::default().with_edit_cells(edits::MAX_CELLS);
        let studio = Studio {
            session: Session::new(ports::ports(store.clone(), sink), limits),
            store,
            files,
            watch,
            writes: Writes::default(),
            keys: unlock::Keys::default(),
            tries: unlock::Tries::default(),
            wake,
            closing: Mutex::default(),
        };
        let signals = Signals {
            wake: on_wake,
            events,
        };
        (studio, signals)
    }

    /// Looks for changes of other programs now.
    fn look_now(&self) {
        // No watcher: the app is closing.
        let _ = self.wake.send(());
    }

    /// Drops what is kept in memory of a file nobody shows any more.
    fn forget(&self, t: &Target) {
        self.watch.stop(&t.path);
        self.session.close(t);
    }

    fn close(&self, id: &str) {
        if let Some(t) = self.files.remove(id) {
            self.tries.close(id);
            self.forget(&t);
            self.keys.keep_for(|| self.files.paths());
        }
    }

    fn closing(&self) -> MutexGuard<'_, Closing> {
        self.closing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn open(&self, paths: &[PathBuf]) -> OpenedFiles {
        let mut out = OpenedFiles::default();
        for path in paths {
            match self.files.add(path) {
                Ok(info) => out.files.push(info),
                Err(error) => out.failed.push(FailedFile {
                    name: files::name_of(Some(path)),
                    error,
                }),
            }
        }
        out
    }
}

/// The files that were chosen: those that open, and those that do not.
#[derive(Debug, Default, Serialize)]
struct OpenedFiles {
    files: Vec<FileInfo>,
    failed: Vec<FailedFile>,
}

#[derive(Debug, Serialize)]
struct FailedFile {
    name: String,
    error: StudioError,
}

#[derive(Debug, Serialize)]
struct Startup {
    /// The files named on the command line.
    opened: OpenedFiles,
    /// The person's language, such as `vi-VN`, when the system says it.
    language: Option<String>,
    /// The signs of the system's region, when it says them.
    numbers: Option<NumberLocale>,
}

type App<'a> = State<'a, Arc<Studio>>;

/// Runs `f` on a thread that may block.
async fn blocking<T: Send + 'static>(
    app: App<'_>,
    f: impl FnOnce(&Studio) -> Result<T> + Send + 'static,
) -> Result<T> {
    let studio = Arc::clone(&app);
    let done = tauri::async_runtime::spawn_blocking(move || f(&studio)).await;
    done.unwrap_or_else(|e| Err(StudioError::failed("internal", e.to_string())))
}

#[tauri::command(async)]
async fn studio_startup(app: App<'_>) -> Result<Startup> {
    blocking(app, |s| {
        let named = std::env::args_os().skip(1).map(PathBuf::from);
        let named: Vec<_> = named.filter(|p| !p.as_os_str().is_empty()).collect();
        Ok(Startup {
            opened: s.open(&named),
            language: language::system_language(),
            numbers: region::system_numbers(),
        })
    })
    .await
}

#[tauri::command(async)]
async fn studio_open_dialog(app: App<'_>, window: WebviewWindow) -> Result<OpenedFiles> {
    blocking(app, move |s| Ok(s.open(&dialogs::open(&window)?))).await
}

/// `None` when the person cancelled.
#[tauri::command(async)]
async fn studio_save_copy(
    app: App<'_>,
    window: WebviewWindow,
    id: String,
) -> Result<Option<FileInfo>> {
    blocking(app, move |s| {
        let source = s.files.target(&id)?;
        let to = dialogs::save_copy(&window, &source.path)?;
        to.map(|to| edits::save_copy(s, &id, &to)).transpose()
    })
    .await
}

#[tauri::command(async)]
async fn studio_close(app: App<'_>, id: String) -> Result<()> {
    blocking(app, move |s| {
        s.close(&id);
        Ok(())
    })
    .await
}

#[tauri::command(async)]
async fn studio_tabs(app: App<'_>, id: String) -> Result<SheetTabs> {
    blocking(app, move |s| views::tabs(s, &id)).await
}

#[tauri::command(async)]
async fn studio_layout(app: App<'_>, id: String, sheet: Option<String>) -> Result<SheetInfo> {
    blocking(app, move |s| views::layout(s, &id, sheet.as_deref())).await
}

/// The cells as bytes, not JSON.
#[tauri::command(async)]
async fn studio_tile(
    app: App<'_>,
    id: String,
    sheet: Option<String>,
    area: Area,
    locale: Locale,
    version: Option<String>,
) -> Result<Response> {
    let version = version.map(amba_office_session::Version::from);
    let bytes = blocking(app, move |s| {
        views::tile(s, &id, sheet.as_deref(), area, locale, version.as_ref())
    });
    bytes.await.map(Response::new)
}

#[tauri::command(async)]
async fn studio_charts(
    app: App<'_>,
    id: String,
    sheet: Option<String>,
    locale: Locale,
) -> Result<Arc<SheetCharts>> {
    blocking(app, move |s| {
        views::charts(s, &id, sheet.as_deref(), locale)
    })
    .await
}

#[tauri::command(async)]
async fn studio_find(
    app: App<'_>,
    id: String,
    sheet: Option<String>,
    query: String,
    locale: Locale,
    page: FindPage,
) -> Result<FindMatches> {
    blocking(app, move |s| {
        views::find(s, &id, sheet.as_deref(), &query, locale, &page)
    })
    .await
}

#[tauri::command(async)]
async fn studio_find_cancel(app: App<'_>, search_id: String, release: bool) -> Result<()> {
    blocking(app, move |s| {
        s.session.cancel_find(&search_id, release);
        Ok(())
    })
    .await
}

#[tauri::command(async)]
async fn studio_validation_list(
    app: App<'_>,
    id: String,
    sheet: String,
    at: Cell,
    locale: Locale,
) -> Result<Option<ValidationList>> {
    blocking(app, move |s| {
        views::validation_list(s, &id, &sheet, at, locale)
    })
    .await
}

#[tauri::command(async)]
async fn studio_validation_list_accepts(
    app: App<'_>,
    id: String,
    sheet: String,
    at: Cell,
    value: String,
    locale: Locale,
) -> Result<Option<bool>> {
    blocking(app, move |s| {
        views::validation_accepts(s, &id, &sheet, at, &value, locale)
    })
    .await
}

#[tauri::command(async)]
async fn studio_spills(app: App<'_>, id: String, sheet: String) -> Result<Vec<SpillRange>> {
    blocking(app, move |s| views::spills(s, &id, &sheet)).await
}

#[tauri::command(async)]
async fn studio_edit_cells(
    app: App<'_>,
    id: String,
    sheet: String,
    cells: Vec<CellInput>,
    base: String,
    locale: Locale,
) -> Result<Edited> {
    blocking(app, move |s| {
        edits::edit_cells(s, &id, &sheet, cells, &base, locale)
    })
    .await
}

#[tauri::command(async)]
async fn studio_undo(app: App<'_>, id: String, revision: String, base: String) -> Result<Undone> {
    blocking(app, move |s| edits::undo(s, &id, &revision, &base)).await
}

#[tauri::command(async)]
fn studio_font_faces() -> Vec<Face> {
    fonts::faces()
}

#[tauri::command(async)]
fn studio_font(face: usize) -> Result<Response> {
    fonts::bytes(face).map(|b| Response::new(b.to_vec()))
}

#[tauri::command(async)]
fn studio_licences() -> Vec<Licence> {
    fonts::licences()
}

/// The page's answer to `studio-closing`: the open cell is saved and the window may close, or
/// it could not be saved and the window stays.
#[tauri::command(async)]
fn studio_close_ready(app: App<'_>, ready: bool) {
    app.closing().answer = Some(ready);
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SheetComplete {
    id: String,
    sheet_index: u32,
    file_version: String,
    layout: Option<Box<SheetInfo>>,
    error: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FileEvent {
    id: String,
    /// Left out when the file is gone.
    #[serde(skip_serializing_if = "Option::is_none")]
    file_version: Option<String>,
}

fn tell<T: Serialize + Clone>(app: &AppHandle, event: &str, payload: T) {
    if let Err(e) = app.emit(event, payload) {
        tracing::warn!("cannot tell the page {event}: {e}");
    }
}

/// Hands what the session and the watcher say to the page.
fn listen(app: &AppHandle, studio: &Arc<Studio>, signals: Signals) -> std::io::Result<()> {
    let Signals { wake, events } = signals;
    let (page, s) = (app.clone(), Arc::clone(studio));
    let sheets = move || {
        for event in events {
            let SessionEvent::SheetReady {
                path,
                version,
                sheet,
                layout,
                ..
            } = event
            else {
                continue;
            };
            let Some(id) = s.files.id_of(&path) else {
                continue;
            };
            let (layout, error) = match layout {
                Ok(layout) => (Some(layout), None),
                Err(e) => (None, Some(e.to_string())),
            };
            let done = SheetComplete {
                id,
                sheet_index: sheet,
                file_version: version.to_string(),
                layout,
                error,
            };
            tell(&page, "studio-sheet-complete", done);
        }
    };
    let (page, s) = (app.clone(), Arc::clone(studio));
    let report = move |path: &Path, report: Report| {
        let Some(id) = s.files.id_of(path) else {
            return;
        };
        let (event, version) = match report {
            Report::Changed(v) => ("studio-file-changed", Some(v.to_string())),
            Report::Gone => ("studio-file-gone", None),
        };
        let file_version = version;
        tell(&page, event, FileEvent { id, file_version });
    };
    let watch = Arc::clone(&studio.watch);
    let thread = |name: &str| std::thread::Builder::new().name(name.into());
    thread("sheets").spawn(sheets)?;
    thread("watch").spawn(move || watch.run(&wake, report))?;
    Ok(())
}

/// Asks the page to finish its open cell, then closes the window. Asking again while the page
/// is at it changes nothing.
fn ask_to_close(window: &WebviewWindow, studio: &Arc<Studio>) {
    let asked = Instant::now();
    {
        let mut closing = studio.closing();
        if closing.asked.is_some() {
            return;
        }
        *closing = Closing {
            asked: Some(asked),
            answer: None,
        };
    }
    tell(window.app_handle(), "studio-closing", ());
    let (window, studio) = (window.clone(), Arc::clone(studio));
    let wait = move || loop {
        let answer = studio.closing().answer;
        match studio.writes.may_close(answer, asked, Instant::now()) {
            Close::Wait => std::thread::sleep(Duration::from_millis(50)),
            Close::Stay => {
                *studio.closing() = Closing::default();
                return;
            }
            Close::Now => {
                // Unlike `close`, this does not ask again.
                if let Err(e) = window.destroy() {
                    tracing::error!("cannot close the window: {e}");
                    *studio.closing() = Closing::default();
                }
                return;
            }
        }
    };
    if std::thread::Builder::new()
        .name("closing".into())
        .spawn(wait.clone())
        .is_err()
    {
        wait();
    }
}

/// The page shows itself and nothing else.
fn own_page(url: &tauri::Url) -> bool {
    #[cfg(all(debug_assertions, feature = "qa"))]
    if qa::own_page(url) {
        return true;
    }
    match url.scheme() {
        "tauri" | "about" => true,
        "http" | "https" => matches!(url.host_str(), Some("localhost" | "tauri.localhost")),
        _ => false,
    }
}

/// The window takes the title of the page: the name of the shown file.
fn open_window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let config = app.config().app.windows.first().cloned();
    let window = tauri::WebviewWindowBuilder::from_config(app, &config.unwrap_or_default())?
        .on_navigation(own_page)
        .on_document_title_changed(|window, title| {
            let _ = window.set_title(&title);
        });
    #[cfg(all(debug_assertions, feature = "qa"))]
    let window = qa::hidden(app, window);
    let window = window.build()?;
    #[cfg(all(debug_assertions, feature = "qa"))]
    amba_office_qa::window::after_build(&window);
    Ok(window)
}

/// The system's own "Quit" ends the app at once. This one closes the window, so a cell that is
/// still open is saved first.
#[cfg(target_os = "macos")]
fn mac_menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem as Item, Submenu};
    let name = app.package_info().name.clone();
    let quit = MenuItem::with_id(app, "quit", format!("Quit {name}"), true, Some("Cmd+Q"))?;
    let own = Submenu::with_items(
        app,
        name,
        true,
        &[
            &Item::hide(app, None)?,
            &Item::hide_others(app, None)?,
            &Item::separator(app)?,
            &quit,
        ],
    )?;
    let edit = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &Item::undo(app, None)?,
            &Item::redo(app, None)?,
            &Item::separator(app)?,
            &Item::cut(app, None)?,
            &Item::copy(app, None)?,
            &Item::paste(app, None)?,
            &Item::select_all(app, None)?,
        ],
    )?;
    let window = Submenu::with_items(
        app,
        "Window",
        true,
        &[
            &Item::minimize(app, None)?,
            &Item::fullscreen(app, None)?,
            &Item::separator(app)?,
            &Item::close_window(app, None)?,
        ],
    )?;
    Menu::with_items(app, &[&own, &edit, &window])
}

fn set_up(app: &AppHandle) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let revisions = app.path().app_data_dir()?.join("revisions");
    let (studio, signals) = Studio::new(revisions, store::Limits::default());
    let studio = Arc::new(studio);
    app.manage(Arc::clone(&studio));
    listen(app, &studio, signals)?;
    #[cfg(target_os = "macos")]
    app.set_menu(mac_menu(app)?)?;
    let window = open_window(app)?;
    let w = window.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            ask_to_close(&w, &studio);
        }
        WindowEvent::Focused(true) => studio.look_now(),
        _ => {}
    });
    Ok(())
}

/// Runs the app until its window is closed.
pub fn run() {
    let level = tracing::Level::WARN;
    #[cfg(all(debug_assertions, feature = "qa"))]
    let level = qa::log_level(level);
    tracing_subscriber::fmt()
        .with_max_level(level)
        .with_writer(std::io::stderr)
        .init();
    let context = tauri::generate_context!();
    #[cfg(all(debug_assertions, feature = "qa"))]
    let context = qa::own_page_server(context);
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .enable_macos_default_menu(false)
        .on_menu_event(|app, event| {
            if event.id() == "quit" {
                for window in app.webview_windows().values() {
                    let _ = window.close();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            studio_startup,
            studio_open_dialog,
            studio_save_copy,
            studio_close,
            studio_tabs,
            studio_layout,
            studio_tile,
            studio_charts,
            studio_find,
            studio_find_cancel,
            studio_validation_list,
            studio_validation_list_accepts,
            studio_spills,
            studio_edit_cells,
            studio_undo,
            changes::studio_fill,
            changes::studio_fill_preview,
            changes::studio_put_cells,
            changes::studio_paste,
            changes::studio_change_lines,
            changes::studio_shift_cells,
            changes::studio_clear,
            changes::studio_change_sheets,
            changes::studio_sheet_delete_preview,
            looks::studio_format,
            looks::studio_cell_format,
            looks::studio_number_preview,
            looks::studio_resize,
            looks::studio_default_size,
            looks::studio_freeze,
            sort_filter::studio_sort_plan,
            sort_filter::studio_sort,
            sort_filter::studio_filters,
            sort_filter::studio_filter_values,
            sort_filter::studio_filter,
            replace::studio_replace_find,
            replace::studio_replace,
            tables::studio_change_table,
            objects::studio_change_object,
            objects::studio_edit_chart,
            links::studio_open_link,
            notes::studio_notes,
            notes::studio_edit_note,
            pivots::studio_pivots,
            pivots::studio_pivot_fields,
            pivots::studio_create_pivot,
            pivots::studio_edit_pivot,
            pivots::studio_refresh_pivot,
            numbers::studio_check_numbers,
            numbers::studio_accept_numbers,
            printing::studio_print_layout,
            printing::studio_print_page,
            printing::studio_export_pdf,
            printing::studio_page_setup,
            cleaning::studio_tidy_info,
            cleaning::studio_tidy,
            unlock::studio_unlock,
            unlock::studio_unlock_cancel,
            unlock::studio_has_password,
            xlsx_copy::studio_copy_as_xlsx,
            xlsx_copy::studio_repaired,
            newer_copy::studio_copy_as_newer,
            word::studio_word_layout,
            word::studio_word_layout_update,
            word::studio_word_page,
            word::studio_word_format,
            word::studio_word_page_setup,
            word::studio_word_check_paragraph,
            word::studio_word_check_range,
            word_ask::studio_word_hit,
            word_ask::studio_word_step,
            word_ask::studio_word_typed_lines,
            word_edits::studio_word_edit,
            word_edits::studio_word_insert_picture,
            slides::studio_deck_layout,
            slides::studio_deck_slide,
            slides::studio_deck_layouts,
            slides::studio_deck_chart,
            slides::studio_deck_table,
            slides::studio_deck_format,
            slides::studio_deck_export_pdf,
            slides::studio_new_deck,
            slide_edits::studio_deck_edit,
            slide_edits::studio_deck_insert_picture,
            views::studio_region,
            views::studio_stats,
            studio_font_faces,
            studio_font,
            studio_licences,
            studio_close_ready,
            #[cfg(all(debug_assertions, feature = "qa"))]
            amba_office_qa::input_method::qa_input_method,
            #[cfg(all(debug_assertions, feature = "qa"))]
            amba_office_qa::commands::qa_config,
            #[cfg(all(debug_assertions, feature = "qa"))]
            amba_office_qa::commands::qa_snapshot,
            #[cfg(all(debug_assertions, feature = "qa"))]
            amba_office_qa::commands::qa_keep_file,
            #[cfg(all(debug_assertions, feature = "qa"))]
            amba_office_qa::commands::qa_file_bytes,
            #[cfg(all(debug_assertions, feature = "qa"))]
            amba_office_qa::commands::qa_open_locked,
            #[cfg(all(debug_assertions, feature = "qa"))]
            amba_office_qa::commands::qa_guard,
            #[cfg(all(debug_assertions, feature = "qa"))]
            amba_office_qa::commands::qa_log,
            #[cfg(all(debug_assertions, feature = "qa"))]
            amba_office_qa::commands::qa_relaunch,
            #[cfg(all(debug_assertions, feature = "qa"))]
            amba_office_qa::perf::qa_tile_timings,
            #[cfg(all(debug_assertions, feature = "qa"))]
            amba_office_qa::perf::qa_spans,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_fixture,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_finish,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_memory,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_pdf_bytes,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_dialog_answer,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_opened_links,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_target,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_outside,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_word_ops,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_lock_folder,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_list,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_revisions,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_hold,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_lock_file,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_file_locked,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_crash_next_write,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_close_window,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_office_check,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_zip_part,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_cell_format,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_has_converter,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_xlsb_readers,
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::qa_xlsx_readers,
        ])
        .setup(|app| set_up(app.handle()))
        .build(context);
    let app = match app {
        Ok(app) => app,
        Err(e) => {
            tracing::error!("Office Studio cannot start: {e}");
            std::process::exit(1);
        }
    };
    #[cfg(all(debug_assertions, feature = "qa"))]
    let app = qa::before_run(app);
    app.run(|app, event| {
        if let RunEvent::Exit = event {
            // Made to quit, by the Dock or a logout: a write in progress still lands.
            app.state::<Arc<Studio>>().writes.wait(QUIT_WAIT);
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::closed();
        }
    });
}
