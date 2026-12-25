//! Host-side timings and memory of the perf scenarios. Outside QA mode [`record_tile`] and
//! [`record_span`] return at once (one cached flag) and nothing is kept. [`qa_tile_timings`] and
//! [`qa_spans`] hand the samples to the runner and clear them. An app's own `qa_memory` answers a
//! [`MemReport`].

use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde::Serialize;

/// Samples kept between two reads (a scroll scenario asks for a few hundred tiles).
const MAX_SAMPLES: usize = 4096;

fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(crate::enabled)
}

fn samples() -> &'static Mutex<Vec<TileTiming>> {
    static S: OnceLock<Mutex<Vec<TileTiming>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Vec::new()))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TileTiming {
    pub row: u32,
    pub col: u32,
    /// Time spent producing the tile bytes (workbook cache, encode), in microseconds.
    pub us: u64,
    pub bytes: usize,
}

/// Records one `spreadsheet_tile` answer (QA mode only).
pub fn record_tile(row: u32, col: u32, took: Duration, bytes: usize) {
    if !on() {
        return;
    }
    if let Ok(mut s) = samples().lock() {
        if s.len() < MAX_SAMPLES {
            s.push(TileTiming {
                row,
                col,
                us: took.as_micros() as u64,
                bytes,
            });
        }
    }
}

/// The tile timings since the last call, oldest first; clears them.
#[tauri::command]
pub fn qa_tile_timings() -> Result<Vec<TileTiming>, String> {
    crate::config()?;
    Ok(samples()
        .lock()
        .map(|mut s| std::mem::take(&mut *s))
        .unwrap_or_default())
}

/// One timed host span of the Office perf scenarios (`word-perf`, `slides-perf`): a docx/pptx
/// layout, a page or slide encode, an edit command.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpanTiming {
    pub name: &'static str,
    pub us: u64,
    /// Bytes produced (an encoded page, a layout's JSON), 0 when not measured.
    pub bytes: usize,
}

fn spans() -> &'static Mutex<Vec<SpanTiming>> {
    static S: OnceLock<Mutex<Vec<SpanTiming>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Vec::new()))
}

/// True in QA mode: callers measure extra things (a layout's JSON size) only then.
pub fn spans_on() -> bool {
    on()
}

/// Records one host span (QA mode only).
pub fn record_span(name: &'static str, took: Duration, bytes: usize) {
    if !on() {
        return;
    }
    if let Ok(mut s) = spans().lock() {
        if s.len() < MAX_SAMPLES {
            s.push(SpanTiming {
                name,
                us: took.as_micros() as u64,
                bytes,
            });
        }
    }
}

/// The host spans since the last call, oldest first; clears them.
#[tauri::command]
pub fn qa_spans() -> Result<Vec<SpanTiming>, String> {
    crate::config()?;
    Ok(spans()
        .lock()
        .map(|mut s| std::mem::take(&mut *s))
        .unwrap_or_default())
}

/// The app's memory for the perf scenarios: RSS and phys_footprint of the Rust core and of
/// its WebKit helpers (macOS), the Rust view cache sizes, the window count and the webview's cache
/// counters. Bytes; `None` is "not known". On Windows the same keys carry the working set
/// (`rss*`) and private bytes (`footprint*`, close to but not the same as phys_footprint) of the
/// core and of its WebView2 processes; on Linux the process fields are `None`.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemReport {
    pub rss_core: Option<u64>,
    pub footprint_core: Option<u64>,
    pub rss_web: Option<u64>,
    pub footprint_web: Option<u64>,
    pub web_procs: Option<usize>,
    pub view_cache: Option<usize>,
    pub docx: Option<usize>,
    pub pptx: Option<usize>,
    pub windows: Option<usize>,
    pub preview_entries: Option<u64>,
    pub preview_bytes: Option<u64>,
    pub tiles_bytes: Option<u64>,
    pub slides_bitmaps: Option<u64>,
}

/// The RSS and phys_footprint of this process (macOS; nothing elsewhere). The app adds the rest.
pub fn core_memory() -> MemReport {
    #[cfg(target_os = "macos")]
    return MemReport {
        rss_core: mac::rss(),
        footprint_core: mac::footprint(),
        ..MemReport::default()
    };
    #[cfg(not(target_os = "macos"))]
    MemReport::default()
}

#[cfg(target_os = "macos")]
mod mac {
    use libc::{c_int, c_void};

    pub fn rss() -> Option<u64> {
        let size = std::mem::size_of::<libc::proc_taskinfo>() as c_int;
        // SAFETY: a plain C struct of integers, for which all zeroes is a value.
        let mut info: libc::proc_taskinfo = unsafe { std::mem::zeroed() };
        let to = &mut info as *mut _ as *mut c_void;
        let pid = std::process::id() as c_int;
        // SAFETY: `to` points at `size` writable bytes that live past the call.
        let got = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTASKINFO, 0, to, size) };
        (got == size).then_some(info.pti_resident_size)
    }

    pub fn footprint() -> Option<u64> {
        // SAFETY: a plain C struct of integers, for which all zeroes is a value.
        let mut info: libc::rusage_info_v2 = unsafe { std::mem::zeroed() };
        let to = &mut info as *mut _ as *mut libc::rusage_info_t;
        let pid = std::process::id() as c_int;
        // SAFETY: `to` points at the struct that flavour `RUSAGE_INFO_V2` fills.
        let got = unsafe { libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, to) };
        (got == 0).then_some(info.ri_phys_footprint)
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    #[test]
    fn the_core_knows_its_own_memory() {
        let m = super::core_memory();
        assert!(m.rss_core.is_some_and(|b| b > 0) && m.footprint_core.is_some_and(|b| b > 0));
        assert!(m.rss_web.is_none());
    }
}
