fn main() {
    // A page that was built again goes into the app.
    println!("cargo:rerun-if-changed=../dist");
    tauri_build::build()
}
