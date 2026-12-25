# amba-office-render

**Canvas viewers for Office files in any webview:** a spreadsheet grid and a page viewer for the
[amba-office](https://crates.io/crates/amba-office) crate, plus headless building blocks for an editor.
Framework-free TypeScript, no runtime dependencies, strict-CSP safe.

![amba-office-render layers: tile bytes → decodeTile → GridViewer canvas → edit building blocks](https://raw.githubusercontent.com/ltdangkhoa/amba-office/main/docs/img/render-layers.svg)

<!-- shot: grid -->
![A workbook in GridViewer](https://raw.githubusercontent.com/ltdangkhoa/amba-office/main/docs/img/grid.png)

## Install

```sh
npm install amba-office-render
```

## Quick start

A workbook as a scrolling grid. Your host (Tauri here) answers three commands from the crate's
`preview::Document` (`sheet_fonts` + `font_data`, `sheet_layout_json`, `sheet_tile`):

```ts
import { invoke } from "@tauri-apps/api/core";
import { GridViewer, registerFonts, type SheetLayoutJson } from "amba-office-render";

const doc = 1, sheet = 0; // your host's handle of the open file, and a sheet index
type Face = { family: string; weight: number; italic: boolean; index: number };
const faces = await invoke<Face[]>("office_sheet_fonts", { doc, sheet });
await registerFonts(await Promise.all(faces.map(async (f) => ({ ...f, data: await invoke<ArrayBuffer>("office_font_bytes", { doc, index: f.index }) }))));
const layout = JSON.parse(await invoke<string>("office_sheet_layout", { doc, sheet })) as SheetLayoutJson;

const grid = new GridViewer(document.getElementById("grid")!, {
  layout,
  fetchTile: (rows, cols) => invoke<ArrayBuffer>("office_sheet_tile", { doc, sheet, rows, cols }),
});
grid.addEventListener("selectionchange", (e) => console.log((e as CustomEvent).detail.range)); // "B2:D7"
```

The Rust side of those commands, pages, find and sheet tabs:
[reference › Use](https://github.com/ltdangkhoa/amba-office/blob/main/render-ts/docs/REFERENCE.md#use) and the crate's
[INTEGRATING guide](https://github.com/ltdangkhoa/amba-office/blob/main/docs/INTEGRATING.md#viewer-a-workbook-grid).

## What's inside

| | Part | One line | Docs |
|---|---|---|---|
| 🧮 | `GridViewer` | Read-only sheet grid: frozen panes, merges, find, selection, copy as TSV, charts and pictures | [grid](https://github.com/ltdangkhoa/amba-office/blob/main/render-ts/docs/REFERENCE.md#spreadsheets-as-a-grid) |
| 📄 | `PageViewer` | docx / pptx / printed sheet pages from AMBD display lists, with find and text selection | [use](https://github.com/ltdangkhoa/amba-office/blob/main/render-ts/docs/REFERENCE.md#use) |
| ⚡ | Large sheets | Tile decoding in a worker, 1,048,576 rows reachable | [large sheets](https://github.com/ltdangkhoa/amba-office/blob/main/render-ts/docs/REFERENCE.md#large-sheets) |
| ✏️ | Cell editor + history | Excel's enter/edit modes, undo/redo, one owner write per edit | [editor](https://github.com/ltdangkhoa/amba-office/blob/main/render-ts/docs/REFERENCE.md#cell-editor) · [history](https://github.com/ltdangkhoa/amba-office/blob/main/render-ts/docs/REFERENCE.md#edit-transport-and-history) |
| 📋 | Paste and fill | Clipboard from other spreadsheet apps, fill handle, cut | [paste and fill](https://github.com/ltdangkhoa/amba-office/blob/main/render-ts/docs/REFERENCE.md#paste-and-fill) |
| ƒ | Formula editing | Function hints, coloured references, point mode | [formulas](https://github.com/ltdangkhoa/amba-office/blob/main/render-ts/docs/REFERENCE.md#formula-editing) |
| 🔽 | Sort and filter | AutoFilter popover, rule form, "Sort…" | [sort and filter](https://github.com/ltdangkhoa/amba-office/blob/main/render-ts/docs/REFERENCE.md#sort-and-filter) |
| 🔍 | Find and replace | Paged whole-sheet find, replace one or all | [find](https://github.com/ltdangkhoa/amba-office/blob/main/render-ts/docs/REFERENCE.md#find-and-replace) |
| 🎨 | Cell format | Format bar rules, number formats, format painter | [format](https://github.com/ltdangkhoa/amba-office/blob/main/render-ts/docs/REFERENCE.md#cell-format) |
| ↔️ | Structure | Resize, insert / delete rows, columns and cells, freeze panes | [resize and structure](https://github.com/ltdangkhoa/amba-office/blob/main/render-ts/docs/REFERENCE.md#resize-and-structure) |
| 📊 | Pivots, tables, drawings | Pivot create / fields, growing tables, move and resize charts | [pivots](https://github.com/ltdangkhoa/amba-office/blob/main/render-ts/docs/REFERENCE.md#pivot-tables) · [drawings](https://github.com/ltdangkhoa/amba-office/blob/main/render-ts/docs/REFERENCE.md#freeze-panes-and-drawings) |
| 🗂️ | Sheet tabs | Add, rename, move, hide, colour, with Excel's name rules | [sheet tabs](https://github.com/ltdangkhoa/amba-office/blob/main/render-ts/docs/REFERENCE.md#sheet-tabs) |

The editing blocks draw nothing: you render the UI, or take ready Vue parts from
[amba-office-vue](https://www.npmjs.com/package/amba-office-vue). One edit, end to end:

![One cell edit: UI → EditTransport → host command → crate edit → gate → save → refreshed tiles](https://raw.githubusercontent.com/ltdangkhoa/amba-office/main/docs/img/edit-flow.svg)

## More

- 📘 [Full reference](https://github.com/ltdangkhoa/amba-office/blob/main/render-ts/docs/REFERENCE.md): every export, option and event, with sequence diagrams
- 🧪 [Examples](https://github.com/ltdangkhoa/amba-office/blob/main/docs/EXAMPLES.md)
- 🌐 [Web demo](https://github.com/ltdangkhoa/amba-office/tree/main/examples/web-demo)

## Compatibility

- Pairs with the crate by **tile format**, not by version number: render 0.4 reads crate 0.10.
  A mismatch throws `TileFormatError` with a clear message
  ([pairing and versions](https://github.com/ltdangkhoa/amba-office/blob/main/render-ts/docs/REFERENCE.md#pairing-and-versions)).
- WKWebView, WebView2, WebKitGTK (Tauri 2) or any modern browser. No `eval`, `innerHTML`,
  style tags, `data:` or `blob:` URLs.

## License

MIT OR Apache-2.0, as the crate.
