const COMMANDS: &[&str] = &include!("src/names.in");

fn main() {
    println!("cargo:rerun-if-changed=src/names.in");
    let target = |what: &str| std::env::var(format!("CARGO_CFG_TARGET_{what}")).unwrap_or_default();
    if target("OS") == "windows" && target("ENV") == "msvc" {
        // The program of this crate's own tests has dialogs in it, which Windows loads only for a program
        // that asks for the newer common controls. An app gets that from `tauri-build`; nothing of this
        // goes into it.
        let folder = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
        println!("cargo:rerun-if-changed=windows-tests.manifest");
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{folder}/windows-tests.manifest");
    }
    tauri_plugin::Builder::new(COMMANDS).build();
}
