//! Two windows of one app over the same files, as their pages call the plugin.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tauri::ipc::{CallbackFn, InvokeBody};
use tauri::test::{
    get_ipc_response, mock_builder, mock_context, noop_assets, MockRuntime, INVOKE_KEY,
};
use tauri::utils::acl::resolved::{Resolved, ResolvedCommand};
use tauri::utils::acl::ExecutionContext;
use tauri::webview::InvokeRequest;
use tauri::{App, Listener, WebviewWindow, WebviewWindowBuilder};

use crate::edits_tests::book;
use crate::store_tests::Folder;
use crate::{Builder, Limits, Office, OfficeExt};

struct Windows {
    dir: Folder,
    app: App<MockRuntime>,
    one: WebviewWindow<MockRuntime>,
    two: WebviewWindow<MockRuntime>,
}

/// Every window may call every command.
fn allowed() -> Resolved {
    let all = || vec!["*".parse().unwrap()];
    let one = |name: &&str| {
        let allowed = ResolvedCommand {
            context: ExecutionContext::Local,
            #[cfg(debug_assertions)]
            referenced_by: Default::default(),
            windows: all(),
            webviews: all(),
            scope_id: None,
        };
        (format!("plugin:amba-office-tauri|{name}"), vec![allowed])
    };
    Resolved {
        allowed_commands: include!("names.in").iter().map(one).collect(),
        ..Resolved::default()
    }
}

impl Windows {
    fn new() -> Windows {
        let dir = Folder::new();
        std::fs::create_dir(dir.path().join("files")).unwrap();
        let plugin = Builder::new()
            .revisions(dir.path().join("copies"), Limits::default())
            .allow_folder(dir.path().join("files"));
        let mut context = mock_context(noop_assets());
        *context.runtime_authority_mut() = tauri::runtime_authority!(BTreeMap::new(), allowed());
        let app = mock_builder().plugin(plugin.build());
        let app = app.build(context).unwrap();
        let window = |label: &str| {
            let window = WebviewWindowBuilder::new(&app, label, Default::default());
            window.build().unwrap()
        };
        let (one, two) = (window("one"), window("two"));
        Windows { dir, app, one, two }
    }

    fn put(&self, name: &str) -> PathBuf {
        let path = self.dir.path().join("files").join(name);
        std::fs::write(&path, book(5, "x")).unwrap();
        path
    }

    fn office(&self) -> Arc<Office> {
        self.app.office()
    }

    fn open(&self) -> usize {
        self.office().files.paths().len()
    }
}

/// What the page of `window` gets for a call: the answer, or the code of the refusal.
fn call(window: &WebviewWindow<MockRuntime>, cmd: &str, args: Value) -> Result<Value, String> {
    let url = match cfg!(windows) {
        true => "http://tauri.localhost",
        false => "tauri://localhost",
    };
    let request = InvokeRequest {
        cmd: format!("plugin:amba-office-tauri|{cmd}"),
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: url.parse().unwrap(),
        body: InvokeBody::Json(args),
        headers: Default::default(),
        invoke_key: INVOKE_KEY.into(),
    };
    let answer = get_ipc_response(window, request);
    let answer = answer.map(|body| body.deserialize().unwrap());
    answer.map_err(|e| e["code"].as_str().unwrap_or(&e.to_string()).to_string())
}

fn open_path(window: &WebviewWindow<MockRuntime>, path: &Path) -> String {
    let file = call(window, "open_path", json!({ "path": path })).unwrap();
    file["id"].as_str().unwrap().into()
}

fn reads(window: &WebviewWindow<MockRuntime>, id: &str) -> Result<(), String> {
    call(window, "tabs", json!({ "id": id })).map(drop)
}

fn close(window: &WebviewWindow<MockRuntime>, id: &str) {
    call(window, "close", json!({ "id": id })).unwrap();
}

fn wait(what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

const CLOSED: Result<(), &str> = Err("closed");

fn is_closed(r: Result<(), String>) {
    assert_eq!(r.as_ref().map(drop).map_err(|e| e.as_str()), CLOSED);
}

#[test]
fn a_file_stays_open_until_the_last_window_closed_it() {
    let w = Windows::new();
    let path = w.put("a.xlsx");
    let id = open_path(&w.one, &path);
    assert_eq!(open_path(&w.two, &path), id);
    // A page closes once, however often it opened the file.
    assert_eq!(open_path(&w.one, &path), id);
    let layout = json!({ "id": id, "sheet": null });
    call(&w.two, "layout", layout).unwrap();
    close(&w.one, &id);
    reads(&w.two, &id).unwrap();
    assert_eq!(w.office().watch.turns().len(), 1);
    is_closed(reads(&w.one, &id));
    close(&w.one, &id);
    reads(&w.two, &id).unwrap();
    close(&w.two, &id);
    assert_eq!(w.open(), 0);
    assert!(w.office().watch.turns().is_empty());
}

#[test]
fn a_window_reads_and_closes_nothing_that_another_one_opened() {
    let w = Windows::new();
    let id = open_path(&w.one, &w.put("a.xlsx"));
    is_closed(reads(&w.two, &id));
    // As for an id that never was.
    is_closed(reads(&w.two, "none"));
    close(&w.two, &id);
    let cancel = json!({ "id": id, "attempt": 1 });
    call(&w.two, "unlock_cancel", cancel).unwrap();
    reads(&w.one, &id).unwrap();
    // What does not name a file is for every page.
    call(&w.two, "locale", json!({})).unwrap();
}

#[test]
fn only_the_windows_that_have_a_file_hear_of_it() {
    let w = Windows::new();
    let path = w.put("a.xlsx");
    let id = open_path(&w.one, &path);
    call(&w.one, "layout", json!({ "id": id })).unwrap();
    let heard = Arc::new(Mutex::new(Vec::new()));
    for (window, name) in [(&w.one, "one"), (&w.two, "two")] {
        let heard = Arc::clone(&heard);
        window.listen("amba-office://file-changed", move |_| {
            heard.lock().unwrap().push(name);
        });
    }
    std::fs::write(&path, book(9, "of another program")).unwrap();
    wait("the change is told", || !heard.lock().unwrap().is_empty());
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(*heard.lock().unwrap(), ["one"]);
}

// ─── Pages that go without closing ───

#[test]
fn a_page_that_is_gone_gives_back_its_files() {
    let w = Windows::new();
    let office = w.office();
    for label in ["one", "two"] {
        office.page_loads(label, label);
    }
    let (a, b) = (w.put("a.xlsx"), w.put("b.xlsx"));
    let shared = open_path(&w.one, &a);
    open_path(&w.two, &a);
    let own = open_path(&w.one, &b);
    // Loaded again: the new page has none of them.
    office.page_loads("one", "one");
    is_closed(reads(&w.one, &shared));
    is_closed(reads(&w.one, &own));
    wait("its own file is closed", || w.open() == 1);
    reads(&w.two, &shared).unwrap();
    let again = open_path(&w.one, &b);
    assert_ne!(again, own);
    office.window_gone("one");
    wait("the window's file is closed", || w.open() == 1);
    office.window_gone("two");
    wait("all are closed", || w.open() == 0);
}

#[test]
fn a_file_that_opens_too_late_for_its_page_is_closed() {
    let w = Windows::new();
    let office = w.office();
    office.page_loads("one", "one");
    let page = office.pages.at("one", "one");
    let info = office.files.add(&w.put("a.xlsx")).unwrap();
    office.page_loads("one", "one");
    assert_eq!(office.hold(&page, info).unwrap_err().code, "closed");
    assert_eq!(w.open(), 0);
    // One that is being opened survives the close of the file.
    let page = office.pages.at("one", "one");
    let id = open_path(&w.one, &w.put("a.xlsx"));
    let info = office.files.add(&w.put("a.xlsx")).unwrap();
    close(&w.one, &id);
    assert_eq!(office.hold(&page, info).unwrap().id, id);
    reads(&w.one, &id).unwrap();
}

#[test]
fn what_the_app_opens_is_for_the_pages_that_are_told() {
    let w = Windows::new();
    let office = w.office();
    office.page_loads("one", "one");
    let paths = [w.put("a.xlsx")];
    let id = office.open(&paths).files[0].id.clone();
    // Nobody used it yet: it waits.
    office.page_loads("two", "two");
    office.window_gone("two");
    std::thread::sleep(Duration::from_millis(50));
    reads(&w.one, &id).unwrap();
    // A page that is loaded again may have the id in its address.
    office.page_loads("one", "one");
    reads(&w.one, &id).unwrap();
    reads(&w.two, &id).unwrap();
    close(&w.one, &id);
    // A late call of the page that closed it does not open it again.
    is_closed(reads(&w.one, &id));
    reads(&w.two, &id).unwrap();
    close(&w.two, &id);
    assert_eq!(w.open(), 0);

    // One that no page ever showed is closed by its id as well.
    let id = office.open(&paths).files[0].id.clone();
    close(&w.one, &id);
    assert_eq!(w.open(), 0);

    // Opened for one page, it is that page's.
    let id = office.open_for(w.one.as_ref(), &paths).files[0].id.clone();
    is_closed(reads(&w.two, &id));
    reads(&w.one, &id).unwrap();
    office.page_loads("one", "one");
    wait("it goes with its page", || w.open() == 0);
}

#[test]
fn a_late_read_of_a_closed_file_takes_nothing_from_one_opened_again() {
    let w = Windows::new();
    let office = w.office();
    let path = w.put("a.xlsx");
    let old = open_path(&w.one, &path);
    let t = office.files.target(&old).unwrap();
    close(&w.one, &old);
    let new = open_path(&w.two, &path);
    let layout = call(&w.two, "layout", json!({ "id": new })).unwrap();
    let version = layout["fileVersion"].as_str().unwrap();
    crate::views::shown(&office, &old, &t, version);
    assert_eq!(office.watch.turns().len(), 1);
    close(&w.two, &new);
    crate::views::shown(&office, &old, &t, version);
    assert!(office.watch.turns().is_empty());
}
