# amba-office-tauri

Spreadsheets, Word documents and slide decks in a [Tauri 2](https://tauri.app) app. This plugin is the Rust side of
the editors of [`amba-office-vue`](https://www.npmjs.com/package/amba-office-vue): it opens the files, reads them for the page, writes every edit
into the file and keeps a copy to undo it with. The page draws and never touches the disk.

The page's side is `OfficeEditor` of `amba-office-vue/tauri`: a file path in, an editor out
([guide](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/TAURI.md)). The smallest app with both is
[`examples/tauri-editor`](https://github.com/ltdangkhoa/amba-office/blob/main/examples/tauri-editor/README.md);
[`amba-office-studio`](https://github.com/ltdangkhoa/amba-office/blob/main/crates/amba-office-studio/README.md) is a bigger one with file tabs.

## Add it

In `src-tauri`; version 0.1 goes with `amba-office-vue` 0.5:

```sh
cargo add amba-office-tauri
```

```rust,no_run
use amba_office_tauri::Builder;

fn main() {
    amba_office_tauri::lean_memory();
    let office = Builder::new().allow_folder("/home/kim/Documents");
    let app = tauri::Builder::default().plugin(office.build());
    // … .run(tauri::generate_context!())
    # let _ = app;
}
```

The capability of the window lets the page call it:

```json
{ "identifier": "main", "windows": ["main"], "permissions": ["core:default", "amba-office-tauri:default"] }
```

The page calls a command as `invoke("plugin:amba-office-tauri|tabs", { id })`. The commands belong to the page's side of the same
release and may change with it. What stays stable is the `Builder` and what it takes.

## Which files open

- **By the system's dialogs.** The plugin shows them; the page gets an id and a name, never a path. The app needs no
  dialog plugin of its own for this.
- **By the app.** `app.office().open(&paths)`, with the trait `OfficeExt`, for the files of a command line for example.
  They are for every page that is told the ids. In an app with several windows, `open_for(window.as_ref(), &paths)` in a
  command that the page calls when it starts opens them for that window alone.
- **By a path from the page.** Only in the folders of `allow_folder`, which may be called several times, and below them;
  without it no path opens. Neither `..` nor a link leads out of such a folder, and `Documents2` is not in `Documents`.
  The folder is looked up each time, so it may be made later. A refused path is refused in the same words whether a file
  is there or not. On Windows a path to another computer (`\\server\share\…`, `//server/share`, `\\?\UNC\…`) or to a device
  is refused by its text, before anything is asked of that computer: Windows would sign the person in there. It opens
  when an allowed folder is on the same share, given in that form too. A drive letter that stands for a share is a drive.
- **By a rule of the app's own**, `allow(|path| …)`, beside the folders or in place of them. It is asked about the place a
  path leads to, without links and `..`, as `std::fs::canonicalize` answers it (on Windows with `\\?\` in front), so
  compare it only with a path that went through that function too. On Windows it is not asked about another computer or
  a device; `allow_folder` with a folder of the share opens the way.

## Several windows

A file has one id in the whole app. It stays open until the last window that has it closes it, and a window that is
closed or loaded again gives back what it had. A page can read, change and close only the files that it opened itself or
that the app opened with `open`; for any other id the answer is `closed`. A webview inside a window counts by itself,
but when it is taken away alone its files stay open until its window closes.

## Memory on a Mac

macOS keeps the memory of files that were closed, for later. `lean_memory()` as the first line of `main` makes it give that
memory back: twenty workbooks opened one after another left an app at 1,440 MB without it and at 100 MB with it, and opened as
fast. The setting counts only from the start of a program, so the app is started once more in the same process. Elsewhere
the call does nothing.

It also does nothing in an app with the App Sandbox, which the system may end when it starts itself again. Such an app
sets the variable in its `Info.plist`; this counts when it is started from the Finder or the Dock:

```xml
<key>LSEnvironment</key>
<dict><key>MallocSpaceEfficient</key><string>1</string></dict>
```

## What it does by itself

- **Undo copies.** Before a change is written, a full copy of the file goes to `amba-office/revisions` in the app's data
  folder: at most 200 copies and 500 MB for a file, 2 GB in all. `revisions(folder, limits)` chooses another folder,
  which must hold nothing else, or other limits (`Limits::default().with_copies(20)`). If the copy cannot be kept, nothing is written.
- **Whole files.** A file is replaced in one step. One that another program changed meanwhile is not written over.
- **News.** The page hears `amba-office://file-changed` and `amba-office://file-gone` when another program changes or
  removes an open file. Only the windows that have the file are told; a page of your own that listens names itself,
  `listen(event, heard, { target: getCurrentWebview().label })`, as a plain `listen` hears what is said to any window.
- **Quitting.** An app that is made to quit waits up to 30 seconds for a running write. Before a *window* closes, ask the
  page to finish what is typed, then ask `office.may_close(…)`; `ask_to_close` of the studio shows how.
- **Numbers and dates.** A call says how its person writes them. For those that do not, `locale(…)` is the app's choice;
  without it the region of the computer counts, and US English when the computer does not say one. `TODAY()` and `NOW()`
  take the computer's clock and time zone.
- **CSV and TSV.** The delimiter is looked for, and so is the encoding: a byte order mark, else UTF-8 when the whole file is
  that, else the encoding Windows has for the language of the page; `legacy_text(…)` names another. A button in the
  editor shows both and lets the person choose. A change writes its own fields and leaves every other byte. Formats,
  formulas and more sheets need a copy as `.xlsx`, which the same button makes.

## Huge files

For an app that only shows files, or runs where memory is short. Nothing is limited unless the app says so, beyond 200 MB
for a sheet and 300 MB for a document or a deck.

```rust,no_run
# use std::time::Duration;
let office = amba_office_tauri::Builder::new()
    .max_file_bytes(100 * 1024 * 1024)
    .max_document_xml_bytes(16 * 1024 * 1024)
    .max_pages(2_000)
    .max_slides(1_000)
    .read_time(Duration::from_secs(20));
```

| Over it | Code | When it is known |
|---|---|---|
| `max_file_bytes` | `too_large` | before the file is read |
| `max_document_xml_bytes` | `document_too_large` | before the text of a Word file is unpacked as a whole; showing it takes 35 to 75 times that memory |
| `max_pages` | `document_too_long` | once so many pages are laid out; the first ones may be on screen until then |
| `max_slides` | `deck_too_long` | before a slide is read |
| `read_time` | `read_timeout` | then; nothing of the file is kept |

The error carries the limit as `params.max` and, where it is known, what the file has as `params.found`. The editors say it
in the person's language. A long document or deck shows its first pages or slides while the rest is read.

Closing a file in its last window ends its reads, as `read_time` does: pages, slides, cells, charts, find, the lists of
cells, filters and the format bar, the print preview, and the look for what a cleaning would remove. Not ended are changes
with all they read, copies and PDF files, which are finished, and the reads of notes, of pivot tables,
and the check of the numbers.

## Features

| Feature | Default | Holds |
|---|---|---|
| `bundled-fonts` | on | twins of Calibri, Cambria, Arial, Times New Roman and Courier New, about 7 MB |
| `fallback-fonts` | on | Noto Sans and Fira Mono, about 2.2 MB |
| `pdf` | on | PDF output |
| `legacy` | on | `.xls` and `.xlsb` files, also with a password |
| `encryption` | on | `.xlsx`, `.docx`, `.pptx` and `.xlsb` files with a password |
| `qa` | off | hooks for tests in a running app; nothing of it exists without debug assertions |

```toml
amba-office-tauri = { version = "0.2", default-features = false, features = ["bundled-fonts", "fallback-fonts"] }
```

An app without one of `pdf`, `legacy` and `encryption` is written as before. The page hides the PDF export, and says of a
file it cannot open that this app does not open it; the codes are `pdf_not_in_build`, `legacy_not_in_build` and
`encryption_not_in_build`. A file with a password is still recognised, so none is saved without it. Another crate in the
app that asks `amba-office` for one of them brings its size back, not what it does here.

The smallest app with the plugin, one window-less `main.rs` and an empty page, as a program:

| Features | `cargo build --release` | after `strip` |
|---|---|---|
| all of the default ones | 62.0 MB | 50.5 MB |
| none, so without fonts too | 39.7 MB | 29.2 MB |

Measured on macOS 27 (arm64) with Rust 1.100 and the usual release profile, one build each; Tauri itself is in both.

Licensed under either of Apache License 2.0 or MIT, at your option.
