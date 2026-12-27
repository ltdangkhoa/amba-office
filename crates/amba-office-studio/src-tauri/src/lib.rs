//! Office Studio: opens, edits and saves spreadsheets, Word documents and slide decks with
//! `tauri-plugin-amba-office`, without an account and without a network.
//!
//! The plugin has the files and every command that reads or writes them. Here are the window, how it
//! closes, the menu of the Mac, and what the page asks at its start: the files of the command line and
//! the person's language and signs.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{
    AppHandle, Context, Emitter, Manager, RunEvent, Runtime, State, WebviewWindow, WindowEvent,
};
use tauri_plugin_amba_office::{
    Builder, Close, Limits, Locale, NumberLocale, OfficeExt, OpenedFiles,
};

mod language;
// The tests in the running app: debug builds only, and idle outside a QA run.
#[cfg(all(debug_assertions, feature = "qa"))]
pub mod qa;

/// The window on its way out.
#[derive(Default)]
struct Closing {
    /// When the page was asked, until it is decided.
    asked: Option<Instant>,
    answer: Option<bool>,
}

#[derive(Default)]
struct Door(Mutex<Closing>);

impl Door {
    fn closing(&self) -> MutexGuard<'_, Closing> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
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

#[tauri::command(async)]
fn studio_startup(window: WebviewWindow) -> Startup {
    let named = std::env::args_os().skip(1).map(PathBuf::from);
    let named: Vec<_> = named.filter(|p| !p.as_os_str().is_empty()).collect();
    Startup {
        opened: window.office().open_for(window.as_ref(), &named),
        language: language::system_language(),
        numbers: tauri_plugin_amba_office::system_numbers(),
    }
}

/// The page's answer to `studio-closing`: the open cell is saved and the window may close, or
/// it could not be saved and the window stays.
#[tauri::command(async)]
fn studio_close_ready(door: State<'_, Arc<Door>>, ready: bool) {
    door.closing().answer = Some(ready);
}

/// Asks the page to finish its open cell, then closes the window. Asking again while the page
/// is at it changes nothing.
fn ask_to_close(window: &WebviewWindow, door: &Arc<Door>) {
    let asked = Instant::now();
    {
        let mut closing = door.closing();
        if closing.asked.is_some() {
            return;
        }
        *closing = Closing {
            asked: Some(asked),
            answer: None,
        };
    }
    if let Err(e) = window.app_handle().emit("studio-closing", ()) {
        tracing::warn!("cannot tell the page studio-closing: {e}");
    }
    let (window, door, office) = (window.clone(), Arc::clone(door), window.office());
    let wait = move || loop {
        let answer = door.closing().answer;
        match office.may_close(answer, asked, Instant::now()) {
            Close::Stay => {
                *door.closing() = Closing::default();
                return;
            }
            Close::Now => {
                // Unlike `close`, this does not ask again.
                if let Err(e) = window.destroy() {
                    tracing::error!("cannot close the window: {e}");
                    *door.closing() = Closing::default();
                }
                return;
            }
            _ => std::thread::sleep(Duration::from_millis(50)),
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
    #[cfg(all(debug_assertions, feature = "qa"))]
    qa::hook();
    // Where the studio has always kept them.
    let revisions = app.path().app_data_dir()?.join("revisions");
    // The page says the person's signs with every call, so this is for a call that forgot them.
    let office = Builder::new()
        .revisions(revisions, Limits::default())
        .locale(Locale::EnUs);
    app.plugin(office.build())?;
    let door = Arc::new(Door::default());
    app.manage(Arc::clone(&door));
    #[cfg(target_os = "macos")]
    app.set_menu(mac_menu(app)?)?;
    let window = open_window(app)?;
    let w = window.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            ask_to_close(&w, &door);
        }
    });
    Ok(())
}

/// What `tauri.conf.json` and the capabilities say. The macro may stand in the crate only once.
fn context<R: Runtime>() -> Context<R> {
    tauri::generate_context!()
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
    let context = context();
    #[cfg(all(debug_assertions, feature = "qa"))]
    let context = qa::own_page_server(context);
    let app = tauri::Builder::default()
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
    app.run(|_, event| {
        // The plugin has waited for a write in progress.
        if let RunEvent::Exit = event {
            #[cfg(all(debug_assertions, feature = "qa"))]
            qa::closed();
        }
    });
}

#[cfg(test)]
mod tests {
    use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponseBody};
    use tauri::test::{get_ipc_response, mock_builder, MockRuntime, INVOKE_KEY};
    use tauri::webview::InvokeRequest;

    use super::*;

    fn call(page: &WebviewWindow<MockRuntime>, cmd: &str) -> Result<InvokeResponseBody, String> {
        let url = match cfg!(windows) {
            true => "http://tauri.localhost",
            false => "tauri://localhost",
        };
        let request = InvokeRequest {
            cmd: cmd.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: url.parse().unwrap(),
            body: InvokeBody::default(),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.into(),
        };
        get_ipc_response(page, request).map_err(|e| e.to_string())
    }

    /// By the studio's own capability, and nothing of the dialogs that the plugin shows.
    #[test]
    fn the_page_may_call_the_plugin_and_no_dialog() {
        let dir = std::env::temp_dir().join(format!("studio-calls-{}", std::process::id()));
        let plugin = Builder::new().revisions(&dir, Limits::default());
        let app = mock_builder().plugin(plugin.build());
        let app = app.build(context()).unwrap();
        let page = tauri::WebviewWindowBuilder::new(&app, "main", Default::default());
        let page = page.build().unwrap();
        let licences = call(&page, "plugin:amba-office|licences").unwrap();
        let licences: Vec<serde_json::Value> = licences.deserialize().unwrap();
        assert!(!licences.is_empty());
        let e = call(&page, "plugin:amba-office|none").err().unwrap();
        assert!(e.contains("not allowed") || e.contains("not found"), "{e}");
        let e = call(&page, "plugin:dialog|open").err().unwrap();
        assert!(e.contains("not allowed") || e.contains("not found"), "{e}");
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_window_shows_only_its_own_page() {
        let own = |u: &str| own_page(&u.parse().unwrap());
        assert!(own("http://localhost:1450/") && own("tauri://localhost/"));
        assert!(!own("https://example.org/") && !own("file:///etc/hosts"));
    }

    #[test]
    fn the_first_language_of_the_list_is_the_persons() {
        let list = "(\n    \"vi-VN\",\n    en\n)\n";
        assert_eq!(language::first_language(list).as_deref(), Some("vi-VN"));
        assert_eq!(language::first_language("(\n)\n"), None);
    }
}
