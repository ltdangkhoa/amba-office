//! Which page has which file. A page is what a webview shows: once it loads another, or its window is
//! gone, nobody closes the files of the old one, so they are given back here.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::Value;
use tauri::ipc::{CommandArg, CommandItem, Invoke, InvokeBody, InvokeError};
use tauri::{Runtime, Webview};

use crate::files::closed;
use crate::OfficeExt;

/// The page that made a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// The label of its webview.
    pub label: String,
    /// Another one for each page the webview shows.
    turn: u64,
}

impl<'de, R: Runtime> CommandArg<'de, R> for Page {
    fn from_command(command: CommandItem<'de, R>) -> Result<Page, InvokeError> {
        let webview = command.message.webview_ref();
        Ok(webview.office().pages.of(webview))
    }
}

struct Shown {
    window: String,
    turn: u64,
    /// The page has begun to load. Before that a file may have been opened for it already.
    loaded: bool,
}

#[derive(Default)]
struct Webviews {
    by_label: HashMap<String, Shown>,
    last_turn: u64,
}

impl Webviews {
    fn at(&mut self, label: &str, window: &str) -> &mut Shown {
        let last = &mut self.last_turn;
        self.by_label.entry(label.into()).or_insert_with(|| {
            *last += 1;
            Shown {
                window: window.into(),
                turn: *last,
                loaded: false,
            }
        })
    }
}

/// The pages there are now.
#[derive(Default)]
pub struct Pages(Mutex<Webviews>);

impl Pages {
    fn lock(&self) -> MutexGuard<'_, Webviews> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The page `webview` shows.
    pub fn of<R: Runtime>(&self, webview: &Webview<R>) -> Page {
        self.at(webview.label(), webview.window().label())
    }

    pub fn at(&self, label: &str, window: &str) -> Page {
        let turn = self.lock().at(label, window).turn;
        Page {
            label: label.into(),
            turn,
        }
    }

    /// Calls `hold` unless `page` is gone. Whoever gives back the files of a page does it after its
    /// [`loads`](Pages::loads) or [`gone_with`](Pages::gone_with), so it finds what `hold` held.
    pub fn while_there(&self, page: &Page, hold: impl FnOnce() -> bool) -> bool {
        let webviews = self.lock();
        let now = webviews.by_label.get(&page.label);
        now.is_some_and(|now| now.turn == page.turn) && hold()
    }

    /// The webview begins to show a page. True when there was one before.
    pub fn loads(&self, label: &str, window: &str) -> bool {
        let mut webviews = self.lock();
        let next = webviews.last_turn + 1;
        let shown = webviews.at(label, window);
        if !std::mem::replace(&mut shown.loaded, true) {
            return false;
        }
        shown.turn = next;
        webviews.last_turn = next;
        true
    }

    /// The webviews that are gone with their `window`.
    pub fn gone_with(&self, window: &str) -> Vec<String> {
        let mut gone = Vec::new();
        self.lock().by_label.retain(|label, shown| {
            let stays = shown.window != window;
            if !stays {
                gone.push(label.clone());
            }
            stays
        });
        gone
    }
}

/// `run` for the calls whose file their page has open. The others are answered as if no such file were
/// open: a file belongs to the pages that opened it, and an id that another window has is worth nothing.
pub(crate) fn own_files<R: Runtime>(
    run: impl Fn(Invoke<R>) -> bool + Send + Sync + 'static,
) -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    move |invoke| {
        let call = &invoke.message;
        let id = match call.payload() {
            InvokeBody::Json(args) => args.get("id").and_then(Value::as_str),
            InvokeBody::Raw(_) => None,
        };
        // These end what the page itself has, and say nothing of a file that is closed already.
        let ends = matches!(call.command(), "close" | "unlock_cancel");
        let page = call.webview_ref();
        if !ends && id.is_some_and(|id| !page.office().files.may_use(id, page.label())) {
            invoke.resolver.reject(closed());
            return true;
        }
        run(invoke)
    }
}
