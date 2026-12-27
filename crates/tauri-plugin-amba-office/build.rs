const COMMANDS: &[&str] = &include!("src/names.in");

fn main() {
    println!("cargo:rerun-if-changed=src/names.in");
    tauri_plugin::Builder::new(COMMANDS).build();
}
