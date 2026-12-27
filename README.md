# amba-office

[![crates.io](https://img.shields.io/crates/v/amba-office.svg)](https://crates.io/crates/amba-office)
[![docs.rs](https://img.shields.io/docsrs/amba-office)](https://docs.rs/amba-office)
[![CI](https://github.com/ltdangkhoa/amba-office/actions/workflows/ci.yml/badge.svg)](https://github.com/ltdangkhoa/amba-office/actions/workflows/ci.yml)
![license](https://img.shields.io/crates/l/amba-office.svg)

**Edit Office files someone else made, and prove nothing else changed.** A Rust core for xlsx,
docx and pptx (plus xls, doc, ppt, xlsb, ods, csv): gated in-place edits, Excel-accurate
viewing, rendering to canvas tiles, PNG and PDF.

![Six layers, from the bottom: your files; the engine that reads, calculates, changes and checks; the caretaker that opens, saves and undoes; the painter that draws; buttons and menus; your app on top](https://raw.githubusercontent.com/ltdangkhoa/amba-office/main/docs/img/stack.svg)

<!-- shot: grid -->
![A workbook in the grid viewer](https://raw.githubusercontent.com/ltdangkhoa/amba-office/main/docs/img/grid.png)

## In numbers

![27 ms to the first cells of a 100 MB workbook; 2 ms for each new screen of cells; 3 MB of memory for 160,000 cells; 33 ms for the preview of a 300-page document; more than 7,200 automatic tests; 3.5 million broken inputs in one test run without a crash](https://raw.githubusercontent.com/ltdangkhoa/amba-office/main/docs/img/numbers.svg)

Measured on GitHub's own machines with made-up files, for release 0.11.0; each time is the middle one of eight runs. [How, and the slower ones too](https://github.com/ltdangkhoa/amba-office/blob/main/BENCH.md).

## In a Tauri app

One component shows a file and saves every change into it; a plugin has the files ([guide](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/TAURI.md),
[sample app](https://github.com/ltdangkhoa/amba-office/tree/main/examples/tauri-editor)):

```sh
npm install amba-office-vue amba-office-render vue reka-ui @tauri-apps/api
cargo add tauri-plugin-amba-office --manifest-path src-tauri/Cargo.toml
```

```rust,ignore
let office = tauri_plugin_amba_office::Builder::new().allow_folder("/home/kim/Documents");
tauri::Builder::default().plugin(office.build()) // … .run(…)
```

```vue
<OfficeEditor path="/home/kim/Documents/Budget.xlsx" style="height: 90vh" />
```

The window needs the permission `amba-office:default`, and the page the four stylesheets that the guide names. A page
without Vue calls `mountOffice`.

## Install

The engine alone, for a program of any kind:

```toml
[dependencies]
amba-office = "0.12"   # features: bundled-fonts, fallback-fonts, pdf, legacy, encryption (all default)
serde_json = "1"      # op batches are JSON values
```

## Quick start

Set two cells, check the result with the gate, and write only if it passes:

```rust,no_run
use amba_office::{edit::edit_xlsx_bytes, gate::verify_xlsx_edit, xlsx::ops::parse_ops};
use serde_json::json;

fn main() -> Result<(), String> {
    let input = std::fs::read("book.xlsx").map_err(|e| e.to_string())?;
    let ops = parse_ops(&json!([{ "op": "set_cells", "sheet": "Data", "cells": [
        { "ref": "B2", "value": 12 }, { "ref": "D10", "formula": "=SUM(D2:D5)" } ] }]))?;
    let edited = edit_xlsx_bytes(&input, &ops)?; // only the touched parts are parsed
    let report = verify_xlsx_edit(&input, &edited.bytes, &edited.scope);
    if !report.ok {
        return Err(report.problems.join("\n")); // nothing written
    }
    std::fs::write("book.xlsx", &edited.bytes).map_err(|e| e.to_string())
}
```

![One cell edit: UI → EditTransport → host command → crate edit → gate → save → refreshed tiles](https://raw.githubusercontent.com/ltdangkhoa/amba-office/main/docs/img/edit-flow.svg)

## What's inside

![amba-office architecture: Office file → crate in your host app (read, edit → gate → save, render) → amba-office-render and amba-office-vue in a webview](https://raw.githubusercontent.com/ltdangkhoa/amba-office/main/docs/img/architecture.svg)

| | Part | One line | Docs |
|---|---|---|---|
| 🛡️ | Edit → gate → save | JSON op batches for xlsx, docx, pptx; untouched parts stay byte-identical | [the model](https://github.com/ltdangkhoa/amba-office/blob/main/docs/INTEGRATING.md#the-model-edit-gate-save) |
| ✍️ | Tracked changes | docx edits as revisions under your author name | [the model](https://github.com/ltdangkhoa/amba-office/blob/main/docs/INTEGRATING.md#the-model-edit-gate-save) |
| 🗃️ | Formats | xlsx · docx · pptx stable; xls · doc · csv preview; ppt · xlsb · ods experimental | [formats](https://github.com/ltdangkhoa/amba-office/blob/main/docs/FEATURES.md#formats) |
| 🔢 | Number formats | Excel's text for a value and a format code, per locale | [recipe](https://github.com/ltdangkhoa/amba-office/blob/main/docs/INTEGRATING.md#format-a-number-the-way-excel-shows-it) |
| 🧮 | Grid viewer | Sheet layout and AMBT cell tiles for [amba-office-render](https://www.npmjs.com/package/amba-office-render) | [workbook grid](https://github.com/ltdangkhoa/amba-office/blob/main/docs/INTEGRATING.md#viewer-a-workbook-grid) |
| 📄 | Page viewer | docx pages, pptx slides, printed sheets as AMBD display lists | [pages](https://github.com/ltdangkhoa/amba-office/blob/main/docs/INTEGRATING.md#viewer-drawing-pages-yourself) |
| 🖼️ | Preview | Thumbnail, page count, PDF with real text; bytes in, pixels out | [preview](https://github.com/ltdangkhoa/amba-office/blob/main/docs/INTEGRATING.md#preview-in-a-file-browser) |
| 🕰️ | Legacy binaries | xls, doc, ppt edited through an OOXML twin, saved in their own format | [the model](https://github.com/ltdangkhoa/amba-office/blob/main/docs/INTEGRATING.md#the-model-edit-gate-save) |
| 🧯 | Limits | Hostile files are errors, not crashes: size limits on every package | [limits](https://github.com/ltdangkhoa/amba-office/blob/main/docs/INTEGRATING.md#limits) |
| 🗂️ | Crates beside it | [amba-office-session](https://crates.io/crates/amba-office-session) (open files, locks, safe writes, undo), [amba-office-view](https://crates.io/crates/amba-office-view) (the caret in a page of text), [tauri-plugin-amba-office](https://crates.io/crates/tauri-plugin-amba-office) (the files of a Tauri app) | [session](https://github.com/ltdangkhoa/amba-office/blob/main/crates/amba-office-session/README.md) · [view](https://github.com/ltdangkhoa/amba-office/blob/main/crates/amba-office-view/README.md) · [plugin](https://github.com/ltdangkhoa/amba-office/blob/main/crates/tauri-plugin-amba-office/README.md) |
| 🧩 | UI packages | [amba-office-render](https://www.npmjs.com/package/amba-office-render) (canvas, headless editing), [amba-office-vue](https://www.npmjs.com/package/amba-office-vue) (Vue parts and whole editors) | [render](https://github.com/ltdangkhoa/amba-office/blob/main/render-ts/README.md) · [vue](https://github.com/ltdangkhoa/amba-office/blob/main/vue/README.md) |

## More

- 📘 [Integrating guide](https://github.com/ltdangkhoa/amba-office/blob/main/docs/INTEGRATING.md): the model, recipes, viewers, errors, limits, fonts, features, with sequence diagrams
- ✅ [Feature matrix](https://github.com/ltdangkhoa/amba-office/blob/main/docs/FEATURES.md): every feature with its module and tests, where it fits
- 🗺️ [Roadmap](https://github.com/ltdangkhoa/amba-office/blob/main/ROADMAP.md): what comes next, release by release
- 🧪 [Examples](https://github.com/ltdangkhoa/amba-office/blob/main/docs/EXAMPLES.md) · runnable: `cargo run --example edit_xlsx` ([list](https://github.com/ltdangkhoa/amba-office/blob/main/docs/INTEGRATING.md#runnable-examples))
- 🌐 [Web demo](https://github.com/ltdangkhoa/amba-office/tree/main/examples/web-demo)
- 🏗️ [Architecture](https://github.com/ltdangkhoa/amba-office/blob/main/ARCHITECTURE.md) · 📝 [Changelog](https://github.com/ltdangkhoa/amba-office/blob/main/CHANGELOG.md)

## Compatibility

- **0.x, API not yet stable:** a minor release may break the API before 1.0
  ([policy](https://github.com/ltdangkhoa/amba-office/blob/main/docs/POLICY.md)).
- **MSRV:** Rust 1.89. Pure Rust in every feature combination, no C library.
- **Pairs with** amba-office-render 0.6 and amba-office-vue 0.5 (same tile format), amba-office-session 0.3 and
  tauri-plugin-amba-office 0.1.

## Contributing

Bug reports with a **small, synthetic** file help most; never attach real documents from
customers or employers. See [CONTRIBUTING.md](https://github.com/ltdangkhoa/amba-office/blob/main/CONTRIBUTING.md) (DCO sign-off), the
[Code of Conduct](https://github.com/ltdangkhoa/amba-office/blob/main/CODE_OF_CONDUCT.md), and [SECURITY.md](https://github.com/ltdangkhoa/amba-office/blob/main/SECURITY.md) for private reports.

## License

MIT or Apache-2.0, at your option ([LICENSE-MIT](https://github.com/ltdangkhoa/amba-office/blob/main/LICENSE-MIT), [LICENSE-APACHE](https://github.com/ltdangkhoa/amba-office/blob/main/LICENSE-APACHE)).
Bundled fonts keep their SIL OFL 1.1 licence: Noto Sans and Fira Mono, and with the default
`bundled-fonts` feature Carlito, Caladea and Liberation (see [fonts/README.md](https://github.com/ltdangkhoa/amba-office/blob/main/fonts/README.md)
for the Reserved Font Names and the Caladea notice). `default-features = false` leaves them out
(the `fallback-fonts` feature brings Noto Sans and Fira Mono back). The column widths of a sheet stay
the same without them, and so do its row heights with rare exceptions
([Features](https://github.com/ltdangkhoa/amba-office/blob/main/docs/INTEGRATING.md#features)).

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion
in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above,
without any additional terms or conditions.
