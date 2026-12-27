//! The plugin in an app without windows.

use std::collections::BTreeSet;

use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime};
use tauri::App;

use crate::edits_tests::book;
use crate::region::system_locale;
use crate::store_tests::Folder;
use crate::{open_path, Builder, Limits, Locale, OfficeExt};

/// An app on another runtime than the usual one. Its undo copies are in `dir`.
fn app(dir: &Folder, plugin: Builder) -> App<MockRuntime> {
    let plugin = plugin.revisions(dir.path().join("copies"), Limits::default());
    let app = mock_builder().plugin(plugin.build());
    app.build(mock_context(noop_assets())).unwrap()
}

#[test]
fn the_plugin_works_on_any_runtime() {
    let dir = Folder::new();
    let app = app(&dir, Builder::new());
    let (good, none) = (dir.path().join("a.xlsx"), dir.path().join("none.xlsx"));
    std::fs::write(&good, book(2, "x")).unwrap();
    let opened = app.office().open(&[good, none]);
    assert_eq!(opened.files[0].name, "a.xlsx");
    assert_eq!(opened.failed[0].error.code, "not_found");
    assert!(dir.path().join("copies").is_dir());
}

/// Of several calls each counts, whatever else the app says.
#[test]
fn the_page_opens_what_is_in_an_allowed_folder() {
    let dir = Folder::new();
    for (folder, file) in [("one", "a.xlsx"), ("two", "b.xlsx"), ("three", "c.xlsx")] {
        std::fs::create_dir(dir.path().join(folder)).unwrap();
        std::fs::write(dir.path().join(folder).join(file), book(2, "x")).unwrap();
    }
    let at = |path: &str| dir.path().join(path);
    let plugin = Builder::new()
        .allow_folder(at("one"))
        .allow(|path| path.ends_with("three/c.xlsx"))
        .allow_folder(at("two"));
    let office = app(&dir, plugin).office();
    for path in ["one/a.xlsx", "two/b.xlsx", "three/c.xlsx"] {
        open_path::open(&office, &at(path)).unwrap();
    }
    let e = open_path::open(&office, &at("three/a.xlsx")).unwrap_err();
    assert_eq!(e.code, "not_allowed");
}

/// The call's own locale, then the app's choice, then the computer's.
#[test]
fn a_call_without_a_locale_has_the_usual_one() {
    let dir = Folder::new();
    let chosen = app(&dir, Builder::new().locale(Locale::ViVn)).office();
    assert_eq!(chosen.locale(None), Locale::ViVn);
    assert_eq!(chosen.locale(Some(Locale::EnUs)), Locale::EnUs);
    let dir = Folder::new();
    let own = app(&dir, Builder::new()).office();
    assert_eq!(own.locale(None), system_locale());
}

/// A command without a permission is there and always refused.
#[test]
fn every_command_has_its_permission_in_the_default_set() {
    let names: BTreeSet<&str> = BTreeSet::from(include!("names.in"));
    let source = include_str!("lib.rs");
    let list = source.split("generate_handler![").nth(1).unwrap();
    let list = list.split(']').next().unwrap().split(',');
    let handled: BTreeSet<&str> = list
        .filter_map(|c| c.trim().rsplit("::").next()?.strip_suffix("_command"))
        .collect();
    assert_eq!(handled, names);
    let set = include_str!("../permissions/default.toml");
    let allowed: BTreeSet<String> = set
        .lines()
        .filter_map(|l| l.trim().strip_prefix("\"allow-")?.strip_suffix("\","))
        .map(|name| name.replace('-', "_"))
        .collect();
    assert_eq!(allowed, names.iter().map(|n| n.to_string()).collect());
}
