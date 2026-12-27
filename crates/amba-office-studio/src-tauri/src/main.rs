// No console window beside the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    amba_office_tauri::lean_memory();
    amba_office_studio::run();
}
