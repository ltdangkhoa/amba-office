// No console window beside the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

use tauri_plugin_amba_office::{lean_memory, Builder};

/// The one folder the page may open files from. The page asks for it.
#[tauri::command]
fn folder() -> PathBuf {
    [env!("CARGO_MANIFEST_DIR"), "..", "files"].iter().collect()
}

fn main() {
    lean_memory();
    tauri::Builder::default()
        .plugin(Builder::new().allow_folder(folder()).build())
        .invoke_handler(tauri::generate_handler![folder])
        .run(tauri::generate_context!())
        .expect("the app starts");
}
