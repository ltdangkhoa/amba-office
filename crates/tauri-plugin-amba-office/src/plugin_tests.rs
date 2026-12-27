//! The plugin in an app without windows.

use std::collections::BTreeSet;

use tauri::test::{mock_builder, mock_context, noop_assets, MockRuntime};
use tauri::App;

use crate::edits_tests::book;
use crate::region::system_locale;
use crate::store_tests::Folder;
use crate::{Builder, Limits, Locale, OfficeExt};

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
