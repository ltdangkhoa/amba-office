//! Webview screenshots for the QA harness, macOS: `-[WKWebView
//! takeSnapshotWithConfiguration:completionHandler:]` renders the page itself, canvases
//! included, so it needs no screen-recording permission and works while the window is behind
//! other windows (window occlusion detection is turned off for the QA window).

use std::sync::{Arc, Mutex};

use block2::RcBlock;
use objc2::rc::autoreleasepool;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send, sel};
use tokio::sync::oneshot;

/// `NSBitmapImageFileTypePNG`.
const PNG_FILE_TYPE: usize = 4;

type Reply = Arc<Mutex<Option<oneshot::Sender<Result<Vec<u8>, String>>>>>;

/// Keeps WebKit painting while the QA window is covered by other windows: an occluded
/// WKWebView stops rendering and its snapshots go stale.
pub fn keep_rendering(window: &tauri::WebviewWindow) {
    let _ = window.with_webview(|pv| {
        let wk = pv.inner() as *mut AnyObject;
        if wk.is_null() {
            return;
        }
        // SAFETY: `wk` is the live WKWebView of this window, on the main thread. The setter is
        // WebKit's own (private) occlusion switch, called only when this WebKit has it.
        unsafe {
            let has: Bool = msg_send![wk, respondsToSelector: sel!(_setWindowOcclusionDetectionEnabled:)];
            if has.as_bool() {
                let _: () = msg_send![wk, _setWindowOcclusionDetectionEnabled: Bool::NO];
            } else {
                tracing::warn!(target: "amba::qa", "WebKit has no occlusion switch; a covered window may stop painting");
            }
        }
    });
}

/// PNG of the main webview's visible area.
pub async fn png(window: &tauri::WebviewWindow) -> Result<Vec<u8>, String> {
    let (tx, rx) = oneshot::channel();
    let reply: Reply = Arc::new(Mutex::new(Some(tx)));
    let send = reply.clone();
    window
        .with_webview(move |pv| {
            let wk = pv.inner() as *mut AnyObject;
            let done = send.clone();
            let block = RcBlock::new(move |image: *mut AnyObject, _error: *mut AnyObject| {
                let result = if image.is_null() { Err("qa: WebKit returned no snapshot".to_string()) } else { encode_png(image) };
                if let Some(tx) = done.lock().ok().and_then(|mut g| g.take()) {
                    let _ = tx.send(result);
                }
            });
            // SAFETY: `wk` is the window's WKWebView, called on the main thread; a nil
            // configuration snapshots the visible bounds. The block is copied by WebKit.
            unsafe {
                let _: () = msg_send![wk, takeSnapshotWithConfiguration: std::ptr::null_mut::<AnyObject>(), completionHandler: &*block];
            }
        })
        .map_err(|e| e.to_string())?;
    match tokio::time::timeout(std::time::Duration::from_secs(15), rx).await {
        Ok(Ok(r)) => r,
        Ok(Err(_)) => Err("qa: snapshot dropped".into()),
        Err(_) => Err("qa: snapshot timed out".into()),
    }
}

/// `NSImage` → PNG bytes.
fn encode_png(image: *mut AnyObject) -> Result<Vec<u8>, String> {
    autoreleasepool(|_| {
        // SAFETY: `image` is the NSImage WebKit passed to the completion handler (main thread);
        // every returned object is autoreleased into this pool and copied out before it drains.
        unsafe {
            let tiff: *mut AnyObject = msg_send![image, TIFFRepresentation];
            if tiff.is_null() {
                return Err("qa: snapshot has no bitmap".to_string());
            }
            let rep: *mut AnyObject = msg_send![class!(NSBitmapImageRep), imageRepWithData: tiff];
            if rep.is_null() {
                return Err("qa: snapshot bitmap unreadable".to_string());
            }
            let props: *mut AnyObject = msg_send![class!(NSDictionary), dictionary];
            let png: *mut AnyObject = msg_send![rep, representationUsingType: PNG_FILE_TYPE, properties: props];
            if png.is_null() {
                return Err("qa: PNG encoding failed".to_string());
            }
            let len: usize = msg_send![png, length];
            let bytes: *const u8 = msg_send![png, bytes];
            if bytes.is_null() || len == 0 {
                return Err("qa: empty PNG".to_string());
            }
            Ok(std::slice::from_raw_parts(bytes, len).to_vec())
        }
    })
}
