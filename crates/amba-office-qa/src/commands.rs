//! The commands every app registers under these names. All of them refuse outside a QA run.

use std::path::Path;

use serde_json::Value;
use tauri::{AppHandle, Manager};

use crate::{allow_relaunch, config, inside, refuse, shot_name, QaConfig};

#[tauri::command]
pub fn qa_config() -> Result<QaConfig, String> {
    config()
}

/// Screenshot of the main webview as `<out>/<name>.png`; the PNG's file name.
#[tauri::command]
pub async fn qa_snapshot(app: AppHandle, name: String) -> Result<String, String> {
    let cfg = config()?;
    let file = format!("{}.png", shot_name(&name)?);
    let webview = app.get_webview_window("main").ok_or("qa: no main window")?;
    let png = picture(&webview).await?;
    std::fs::create_dir_all(&cfg.out_dir).map_err(|e| e.to_string())?;
    std::fs::write(Path::new(&cfg.out_dir).join(&file), png).map_err(|e| e.to_string())?;
    Ok(file)
}

#[cfg(target_os = "macos")]
async fn picture(webview: &tauri::WebviewWindow) -> Result<Vec<u8>, String> {
    crate::snapshot::png(webview).await
}

#[cfg(not(target_os = "macos"))]
async fn picture(_webview: &tauri::WebviewWindow) -> Result<Vec<u8>, String> {
    refuse("screenshots are macOS-only for now")
}

/// Copies a file of the work folder into the report folder (the round-tripped document).
#[tauri::command]
pub fn qa_keep_file(path: String, name: String) -> Result<String, String> {
    let cfg = config()?;
    let from = inside(&cfg.work_dir, &path)?;
    let plain = |c: &char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    let file: String = name.chars().filter(plain).collect();
    if file.is_empty() || file.starts_with('.') {
        return refuse("bad file name");
    }
    std::fs::create_dir_all(&cfg.out_dir).map_err(|e| e.to_string())?;
    let to = Path::new(&cfg.out_dir).join(&file);
    std::fs::copy(&from, &to).map_err(|e| e.to_string())?;
    Ok(file)
}

/// The bytes of a file of the work folder (a written PDF, or a document to compare before and
/// after), or of the report folder (a screenshot to measure in).
#[tauri::command(async)]
pub fn qa_file_bytes(path: String) -> Result<tauri::ipc::Response, String> {
    let cfg = config()?;
    let file =
        inside(&cfg.work_dir, &path).or_else(|e| inside(&cfg.out_dir, &path).map_err(|_| e))?;
    std::fs::read(&file)
        .map(tauri::ipc::Response::new)
        .map_err(|e| format!("qa: cannot read {}: {e}", file.display()))
}

/// What a file of the work folder is to somebody with `password`, and the text of `part` in it. It is
/// decrypted in memory only.
#[tauri::command(async)]
pub fn qa_open_locked(
    path: String,
    password: String,
    part: String,
) -> Result<crate::fixtures::locked::Opened, String> {
    let path = inside(&config()?.work_dir, &path)?;
    crate::fixtures::locked::open(&path, &password, &part)
}

/// The invisibility guard's view of the app and its window (activation policy, active, key,
/// alpha, frame); the watchdog quits the app on any breach before this could report one.
#[tauri::command]
pub fn qa_guard(app: AppHandle) -> Result<Value, String> {
    config()?;
    let window = app.get_webview_window("main").ok_or("qa: no main window")?;
    #[cfg(target_os = "macos")]
    return crate::window::guard_state(&window)
        .map(|s| serde_json::to_value(s).unwrap_or_default())
        .ok_or_else(|| "qa: guard state unavailable".into());
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        refuse("guard is macOS-only")
    }
}

/// A line of the runner's progress into the app log (`app.log` of the run).
#[tauri::command]
pub fn qa_log(level: String, line: String) -> Result<(), String> {
    config()?;
    let line: String = line.chars().take(4000).collect();
    match level.as_str() {
        "error" => tracing::error!(target: "amba::qa", "{line}"),
        "warn" => tracing::warn!(target: "amba::qa", "{line}"),
        _ => tracing::info!(target: "amba::qa", "{line}"),
    }
    Ok(())
}

/// For a scenario that ends the app on purpose: keeps the steps so far as `report-1.json`. If the
/// app then exits with [`crate::RELAUNCH_EXIT`], the runner starts it once more, in phase 2.
#[tauri::command(async)]
pub fn qa_relaunch(report: Value) -> Result<(), String> {
    allow_relaunch(&config()?, &report)
}
