// No console window beside the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

use tauri_plugin_amba_office::Builder;

/// The one folder the page may open files from. The page asks for it.
#[tauri::command]
fn folder() -> PathBuf {
    [env!("CARGO_MANIFEST_DIR"), "..", "files"].iter().collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mine = folder().canonicalize()?;
    let office = Builder::new().allow(move |path| path.starts_with(&mine));
    tauri::Builder::default()
        .plugin(office.build())
        .invoke_handler(tauri::generate_handler![folder])
        .run(tauri::generate_context!())?;
    Ok(())
}
