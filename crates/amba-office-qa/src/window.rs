//! The QA app never shows itself (debug builds only, inert unless [`super::enabled`]).
//!
//! - Before the event loop starts, the activation policy is `Prohibited`: no Dock icon, no menu
//!   bar, and macOS refuses to activate the app, so the launch-time activation of the windowing
//!   layer is a no-op and the user's frontmost app keeps the keyboard.
//! - The app must have no tray icon and bring no window to the front.
//! - The window is built hidden and unfocused, then made transparent (alpha 0) and click-through,
//!   ordered in *behind* every other window (`orderBack:`, never key, never front) and moved far
//!   off every screen. Being ordered in keeps WebKit painting (a hidden WKWebView stops drawing,
//!   so the canvas grid and the snapshots would be blank); WebKit's occlusion throttling is off.
//! - A watchdog checks every 200 ms that the app is not active, the window not key and its alpha
//!   still 0; on any breach it logs `QA GUARD TRIPPED`, writes `guard.json` and quits at once.

use super::enabled;

#[cfg(target_os = "macos")]
pub use mac::{guard_state, GuardState};

/// Before `App::run`: the policy must be set before launch, when the windowing layer activates.
pub fn before_run<R: tauri::Runtime>(app: &mut tauri::App<R>) {
    if !enabled() {
        return;
    }
    #[cfg(target_os = "macos")]
    app.set_activation_policy(tauri::ActivationPolicy::Prohibited);
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

/// The main window's builder in QA mode: hidden, unfocused, not on top, not in the task bar.
pub fn builder<'a, R: tauri::Runtime, M: tauri::Manager<R>>(_app: &M, b: tauri::WebviewWindowBuilder<'a, R, M>) -> tauri::WebviewWindowBuilder<'a, R, M> {
    if !enabled() {
        return b;
    }
    b.visible(false).focused(false).always_on_top(false).skip_taskbar(true)
}

/// After the main window exists: invisible, click-through, behind everything, off screen; then
/// the watchdog starts.
pub fn after_build(window: &tauri::WebviewWindow) {
    if !enabled() {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        // A failure here must never leave a half-concealed window behind: quit instead.
        let concealed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| mac::conceal(window)));
        if let Err(e) = concealed {
            let why = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            tracing::error!(target: "amba::qa", %why, "QA window could not be concealed; quitting");
            eprintln!("QA window could not be concealed: {why}");
            std::process::exit(4);
        }
        mac::spawn_watchdog(window.clone());
    }
    #[cfg(not(target_os = "macos"))]
    let _ = window;
}

#[cfg(target_os = "macos")]
mod mac {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use objc2::encode::{Encode, Encoding};
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{class, msg_send};
    use serde::Serialize;

    /// `CGPoint` / `CGSize` (64-bit).
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Pair {
        a: f64,
        b: f64,
    }
    // SAFETY: two f64 fields, the layout of CGPoint and CGSize on 64-bit macOS.
    unsafe impl Encode for Pair {
        const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect {
        origin: Pair,
        size: Pair,
    }
    // SAFETY: the layout of CGRect (origin, size) on 64-bit macOS.
    unsafe impl Encode for Rect {
        const ENCODING: Encoding = Encoding::Struct("CGRect", &[Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]), Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING])]);
    }

    /// Far outside any display arrangement.
    const OFFSCREEN: Pair = Pair { a: -32000.0, b: -32000.0 };

    static TRIPPED: AtomicBool = AtomicBool::new(false);
    static EVER_ACTIVE: AtomicBool = AtomicBool::new(false);

    #[derive(Debug, Clone, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct GuardState {
        /// `NSApplicationActivationPolicy`: 0 regular, 1 accessory, 2 prohibited.
        pub activation_policy: isize,
        pub app_active: bool,
        /// The app was active at any check so far.
        pub ever_active: bool,
        pub window_visible: bool,
        pub window_key: bool,
        pub alpha: f64,
        pub ignores_mouse: bool,
        /// `[x, y, width, height]` in screen points.
        pub frame: [f64; 4],
        pub tripped: bool,
    }

    impl GuardState {
        pub fn breach(&self) -> Option<String> {
            let mut why = vec![];
            if self.app_active {
                why.push("the app is active (frontmost)".to_string());
            }
            if self.window_key {
                why.push("the window is key".to_string());
            }
            if self.alpha > 0.0 {
                why.push(format!("window alpha {}", self.alpha));
            }
            if !self.ignores_mouse {
                why.push("the window takes mouse events".to_string());
            }
            if self.activation_policy == 0 {
                why.push("regular activation policy".to_string());
            }
            (!why.is_empty()).then(|| why.join(", "))
        }
    }

    fn ns_window(w: &tauri::WebviewWindow) -> Option<*mut AnyObject> {
        w.ns_window().ok().map(|p| p as *mut AnyObject).filter(|p| !p.is_null())
    }

    /// Main thread only.
    fn read(ns: *mut AnyObject) -> GuardState {
        // SAFETY: called on the main thread with this window's live NSWindow.
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let activation_policy: isize = msg_send![app, activationPolicy];
            let app_active: Bool = msg_send![app, isActive];
            let window_visible: Bool = msg_send![ns, isVisible];
            let window_key: Bool = msg_send![ns, isKeyWindow];
            let alpha: f64 = msg_send![ns, alphaValue];
            let ignores_mouse: Bool = msg_send![ns, ignoresMouseEvents];
            let frame: Rect = msg_send![ns, frame];
            if app_active.as_bool() {
                EVER_ACTIVE.store(true, Ordering::SeqCst);
            }
            GuardState {
                activation_policy,
                app_active: app_active.as_bool(),
                ever_active: EVER_ACTIVE.load(Ordering::SeqCst),
                window_visible: window_visible.as_bool(),
                window_key: window_key.as_bool(),
                alpha,
                ignores_mouse: ignores_mouse.as_bool(),
                frame: [frame.origin.a, frame.origin.b, frame.size.a, frame.size.b],
                tripped: TRIPPED.load(Ordering::SeqCst),
            }
        }
    }

    pub fn conceal(w: &tauri::WebviewWindow) {
        let Some(ns) = ns_window(w) else { return };
        // SAFETY: this window's NSWindow, on the main thread (setup); ordered behind all
        // windows only after it is transparent and click-through, never made key or front.
        unsafe {
            let _: () = msg_send![ns, setAlphaValue: 0.0f64];
            let _: () = msg_send![ns, setIgnoresMouseEvents: Bool::YES];
            let _: () = msg_send![ns, setHasShadow: Bool::NO];
            let _: () = msg_send![ns, orderBack: std::ptr::null_mut::<AnyObject>()];
            let _: () = msg_send![ns, setFrameOrigin: OFFSCREEN];
        }
        tracing::info!(target: "amba::qa", "QA window ordered behind, transparent, off screen");
        super::super::snapshot::keep_rendering(w);
        tracing::info!(target: "amba::qa", state = ?read(ns), "QA window concealed");
    }

    /// The guard state now (from any thread; read on the main thread).
    pub fn guard_state(w: &tauri::WebviewWindow) -> Option<GuardState> {
        let (tx, rx) = std::sync::mpsc::channel();
        let win = w.clone();
        w.run_on_main_thread(move || {
            let _ = tx.send(ns_window(&win).map(read));
        })
        .ok()?;
        rx.recv_timeout(Duration::from_secs(5)).ok().flatten()
    }

    pub fn spawn_watchdog(w: tauri::WebviewWindow) {
        let _ = std::thread::Builder::new().name("amba-qa-guard".into()).spawn(move || loop {
            std::thread::sleep(Duration::from_millis(200));
            let Some(state) = guard_state(&w) else { continue };
            if let Some(why) = state.breach() {
                TRIPPED.store(true, Ordering::SeqCst);
                tracing::error!(target: "amba::qa", %why, ?state, "QA GUARD TRIPPED");
                if let Ok(cfg) = super::super::config() {
                    let report = serde_json::json!({ "tripped": true, "why": why, "state": state });
                    let _ = std::fs::write(std::path::Path::new(&cfg.out_dir).join("guard.json"), report.to_string());
                }
                // Out at once: no cleanup that could touch the window again.
                std::process::exit(3);
            }
        });
    }
}
