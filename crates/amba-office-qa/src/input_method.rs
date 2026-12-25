#![cfg(debug_assertions)]
//! What an input method does to the web view, done to this window's web view alone: macOS asks a
//! view for its `inputContext`, and an input method then calls `NSTextInputClient` on it. No key
//! is sent, no keyboard layout is touched, and no other window or app takes part. macOS only.

use tauri::{AppHandle, Manager};

use crate::{config, refuse};

/// `context`: nothing more; `mark`: shows `text` as the text being composed, over the one before
/// it; `insert`: ends the composition with `text`. Answers whether the web view had an input
/// context, without which macOS gives an input method no key.
#[tauri::command]
pub async fn qa_input_method(app: AppHandle, what: String, text: String) -> Result<bool, String> {
    config()?;
    if !matches!(what.as_str(), "context" | "mark" | "insert") || text.contains('\0') {
        return refuse("what the input method does");
    }
    let window = app.get_webview_window("main").ok_or("qa: no main window")?;
    #[cfg(target_os = "macos")]
    return mac::act(&window, what, text).await;
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        refuse("the input method check is macOS-only")
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::CString;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use objc2::encode::{Encode, Encoding};
    use objc2::rc::autoreleasepool;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use tokio::sync::oneshot;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Range {
        location: usize,
        length: usize,
    }
    // SAFETY: two usize fields, the layout of NSRange.
    unsafe impl Encode for Range {
        const ENCODING: Encoding =
            Encoding::Struct("_NSRange", &[usize::ENCODING, usize::ENCODING]);
    }

    /// `NSNotFound`: the marked text, or the caret.
    const HERE: Range = Range {
        location: isize::MAX as usize,
        length: 0,
    };

    pub async fn act(
        window: &tauri::WebviewWindow,
        what: String,
        text: String,
    ) -> Result<bool, String> {
        let caret = Range {
            location: text.encode_utf16().count(),
            length: 0,
        };
        let text = CString::new(text).map_err(|e| e.to_string())?;
        let (tx, rx) = oneshot::channel();
        let reply = Arc::new(Mutex::new(Some(tx)));
        window
            .with_webview(move |view| {
                let view = view.inner() as *mut AnyObject;
                // SAFETY: `view` is the live WKWebView of this window, on the main thread; it is an
                // NSView that implements NSTextInputClient. `text` is UTF-8 and ends with a nul.
                let had = autoreleasepool(|_| unsafe {
                    let context: *mut AnyObject = msg_send![view, inputContext];
                    let string: *mut AnyObject =
                        msg_send![class!(NSString), stringWithUTF8String: text.as_ptr()];
                    if what == "mark" {
                        let _: () = msg_send![view, setMarkedText: string, selectedRange: caret, replacementRange: HERE];
                    } else if what == "insert" {
                        let _: () = msg_send![view, insertText: string, replacementRange: HERE];
                    }
                    !context.is_null()
                });
                if let Some(tx) = reply.lock().ok().and_then(|mut r| r.take()) {
                    let _ = tx.send(had);
                }
            })
            .map_err(|e| e.to_string())?;
        tokio::time::timeout(Duration::from_secs(10), rx)
            .await
            .map_err(|_| "qa: the web view did not answer")?
            .map_err(|e| e.to_string())
    }
}
