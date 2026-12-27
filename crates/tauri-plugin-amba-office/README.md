# tauri-plugin-amba-office

Spreadsheets, Word documents and slide decks in a [Tauri 2](https://tauri.app) app. This plugin is the Rust side of
the editors of [`amba-office-vue`](../../vue/README.md): it opens the files, reads them for the page, writes every edit
into the file and keeps a copy to undo it with. The page draws and never touches the disk.

It is not on crates.io yet. The page's side is `OfficeEditor` of `amba-office-vue/tauri`: a file path in, an editor out
([guide](../../vue/docs/TAURI.md)). The smallest app with both is
[`examples/tauri-editor`](../../examples/tauri-editor/README.md); [`amba-office-studio`](../amba-office-studio/README.md) is a bigger one
with file tabs.

## Add it

```rust,no_run
use tauri_plugin_amba_office::Builder;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mine = std::fs::canonicalize("/home/kim/Documents")?;
    let office = Builder::new().allow(move |path| path.starts_with(&mine));
    let app = tauri::Builder::default().plugin(office.build());
    // … .run(tauri::generate_context!())
    # let _ = app;
    Ok(())
}
```

The capability of the window lets the page call it:

```json
{ "identifier": "main", "windows": ["main"], "permissions": ["core:default", "amba-office:default"] }
```

The page calls a command as `invoke("plugin:amba-office|tabs", { id })`. The commands belong to the page's side of the same
version and may change with it. What stays stable is the `Builder` and what it takes.

## Which files open

- **By the system's dialogs.** The plugin shows them; the page gets an id and a name, never a path. The app needs no
  dialog plugin of its own for this.
- **By the app.** `app.office().open(&paths)`, with the trait `OfficeExt`, for the files of a command line for example.
- **By a path from the page.** Only where `allow` says yes; without `allow` no path opens. It is asked about the place a
  path leads to, without links and `..`, as `std::fs::canonicalize` answers it, so compare it with a folder that went
  through that function too. A refused path is refused in the same words whether a file is there or not.

## What it does by itself

- **Undo copies.** Before a change is written, a full copy of the file goes to `amba-office/revisions` in the app's data
  folder: at most 200 copies and 500 MB for a file, 2 GB in all. `revisions(folder, limits)` chooses another folder,
  which must hold nothing else, or other limits. If the copy cannot be kept, nothing is written.
- **Whole files.** A file is replaced in one step. One that another program changed meanwhile is not written over.
- **News.** The page hears `amba-office://file-changed` and `amba-office://file-gone` when another program changes or
  removes an open file.
- **Quitting.** An app that is made to quit waits up to 30 seconds for a running write. Before a *window* closes, ask the
  page to finish what is typed, then ask `office.may_close(…)`; `ask_to_close` of the studio shows how.
- **Numbers and dates.** A call says how its person writes them. For those that do not, `locale(…)` is the app's choice;
  without it the region of the computer counts, and US English when the computer does not say one. `TODAY()` and `NOW()`
  take the computer's clock and time zone.

## Features

| Feature | Default | Holds |
|---|---|---|
| `bundled-fonts` | on | twins of Calibri, Cambria, Arial, Times New Roman and Courier New, about 7 MB |
| `fallback-fonts` | on | Noto Sans and Fira Mono, about 2.2 MB |
| `qa` | off | hooks for tests in a running app; nothing of it exists without debug assertions |

PDF output, the older formats and files with a password are always part of it.

Licensed under either of Apache License 2.0 or MIT, at your option.
