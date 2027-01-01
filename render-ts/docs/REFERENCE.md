# amba-office-render reference

The full API of [amba-office-render](../README.md): every export, option, event and behaviour.
Start with the [README](../README.md) for the picture and a quick start.

**Contents:** [Overview](#overview) · [Diagrams](#diagrams) · [Install and vendoring](#install-and-vendoring) ·
[Use](#use) · [Spreadsheets as a grid](#spreadsheets-as-a-grid) · [Large sheets](#large-sheets) ·
[API](#api) · [Editing building blocks](#editing-building-blocks-headless) ·
[Host patterns](#host-patterns) · [Pairing and versions](#pairing-and-versions) · [Develop](#develop)

## Overview

Framework-free ES module that shows Office pages produced by the
[amba-office](https://crates.io/crates/amba-office) crate in a webview: WKWebView, WebView2 or
WebKitGTK (Tauri 2), or any modern browser. The crate lays a document out and encodes each
page as an `AMBD` display list; the host moves the bytes through its own IPC; this package
decodes, lays out and paints them on canvases. Workbooks can also be shown as a read-only
spreadsheet grid (`GridViewer`) from the crate's sheet layout and `AMBT` cell tiles.

No runtime dependencies. Works under a strict CSP: no `eval`, no `innerHTML`, no style tags,
no `data:` or `blob:` URLs.

## Diagrams

![amba-office-render layers](https://raw.githubusercontent.com/ltdangkhoa/amba-office/main/docs/img/render-layers.svg)

### Open a sheet and scroll

```mermaid
sequenceDiagram
    autonumber
    participant G as GridViewer
    participant H as Your host (IPC)
    participant C as amba-office (preview::Document)
    H->>C: Document::open(bytes) · sheet_names()
    H->>C: sheet_fonts(s) + font_data(font)
    H-->>G: registerFonts(faces)
    H->>C: sheet_layout_json(s)
    C-->>G: layout (complete: false on a large sheet)
    loop each 64 × 32 block in view (≤ 3 at once)
        G->>H: fetchTile(rows, cols, signal)
        H->>C: sheet_tile(s, rows, cols)
        C-->>G: AMBT bytes → decodeTile (worker) → paint
    end
    Note over G: scrolling away aborts the blocks that left the view
    H->>C: sheet_complete(s) after the first paint
    H-->>G: updateLayout(exact layout): scroll, zoom, selection stay
```

### One cell edit

```mermaid
sequenceDiagram
    autonumber
    participant E as createCellEditor
    participant Hi as createEditHistory
    participant T as Your EditTransport
    participant C as amba-office
    E->>Hi: write(sheet, cells)
    Hi->>T: writeCells(sheet, cells, baseVersion)
    T->>C: edit_xlsx_bytes → verify_xlsx_edit → save
    alt saved
        C-->>T: new bytes on disk
        T-->>Hi: { fileVersion, revisionId, cells }
        Hi->>Hi: record undo step · reload()
        Note over E,Hi: layout + tiles fetched again, overlay dropped
    else refused
        T-->>Hi: reject { kind: conflict | busy | invalid | failed }
        Hi-->>E: notice key; the preview is dropped
    end
```

### Filter and sort

```mermaid
sequenceDiagram
    autonumber
    participant U as AutoFilterLayer (vue)
    participant F as createAutoFilter
    participant S as createSortRange
    participant T as Your transport
    U->>F: openFor(button)
    F->>T: readFilterValues(sheet, col, locale)
    T-->>F: values + ticks → popover
    U->>F: apply(values, blank, all)
    F->>T: filter(sheet, action, baseVersion) (op set_auto_filter)
    T-->>F: SpreadsheetStructureResult · one undo step
    U->>F: sortBy(descending)
    F->>S: run(spec)
    S->>T: sort(sheet, range, keyCol, descending, header, baseVersion) (op sort_range)
    T-->>S: SpreadsheetStructureResult · one undo step
```

## Install and vendoring

```sh
npm install amba-office-render
```

Or vendor `src/**/*.ts` (minus the specs and `*.testkit.ts`) into your project: the sources import each other with
`.js` specifiers, which TypeScript (`moduleResolution: "bundler"`) and Vite resolve to the
`.ts` files.

## Use

```ts
import { invoke } from "@tauri-apps/api/core";
import { PageViewer, registerFonts } from "amba-office-render";

// 1. Fonts: one face per FontUse the crate reports for the document. `family` and `weight`
//    must equal the FontUse exactly; it is what the display list's font records ask for.
const faces = await invoke<{ family: string; weight: number; italic: boolean; index: number }[]>("office_fonts", { doc });
await registerFonts(
  await Promise.all(
    faces.map(async (f) => ({ ...f, data: await invoke<ArrayBuffer>("office_font_bytes", { doc, index: f.index }) })),
  ),
);

// 2. Pages: the command returns raw bytes (tauri::ipc::Response), which arrive as an ArrayBuffer.
const info = await invoke<{ pageCount: number | null; width: number; height: number }>("office_info", { doc });
const viewer = new PageViewer(document.getElementById("pages")!, {
  pageCount: info.pageCount,
  defaultSize: { width: info.width, height: info.height },
  zoom: "fit-width",
  fetchPage: async (index, signal) => {
    const bytes = await invoke<ArrayBuffer | null>("office_page", { doc, index });
    signal.throwIfAborted();
    return bytes && bytes.byteLength > 0 ? bytes : null; // empty response: no such page
  },
  label: (i) => `Page ${i + 1}`,
  onPageError: (i, e) => console.warn("page", i, e),
  // Optional: plain page text for find, cheaper than AMBD; without it find decodes pages.
  // fetchText: (index, signal) => invoke<string | null>("office_page_text", { doc, index }),
});
viewer.addEventListener("pagechange", (e) => console.log((e as CustomEvent).detail.index));
// With `pageCount: null` the count grows as pages arrive and a null page truncates it.
viewer.addEventListener("countchange", (e) => console.log((e as CustomEvent).detail)); // { count, exact }

// 3. Find: matches highlight as pages are searched; the first one scrolls into view.
const findStatus = document.getElementById("find-status")!;
viewer.addEventListener("findprogress", (e) => {
  const { searched, total, matches } = (e as CustomEvent).detail;
  findStatus.textContent = `${matches} matches (${searched}/${total} pages)`;
});
const { total, current } = await viewer.find("revenue", { caseSensitive: false, wholeWord: false });
findStatus.textContent = total > 0 ? `${current + 1} of ${total}` : "No matches";
viewer.findNext(); // or findPrev(); clearFind() when the find bar closes
// Selection: drag, double click (word), triple click (line), Cmd/Ctrl+A and Cmd/Ctrl+C work
// on the focused viewer; viewer.getSelectionText() returns the selected text.
```

The Rust side of `office_page`, as a sketch (the page call is the crate's display-list API for
your version; see its `docs/INTEGRATING.md`):

```rust
#[tauri::command(async)]
async fn office_page(state: tauri::State<'_, Docs>, doc: u32, index: usize) -> Result<tauri::ipc::Response, String> {
    let doc = state.get(doc)?;
    tauri::async_runtime::spawn_blocking(move || {
        // `None` past the last page: answer with an empty body.
        let bytes = doc.lock().page_display_list(index).map_err(|e| e.to_string())?.unwrap_or_default();
        Ok(tauri::ipc::Response::new(bytes))
    })
    .await
    .map_err(|e| e.to_string())?
}
```


### Spreadsheets as a grid

```ts
import { invoke } from "@tauri-apps/api/core";
import { GridViewer, registerFonts, SheetTabs, type SheetLayoutJson } from "amba-office-render";

// 1. Sheets: the workbook's visible sheets (`Document::sheet_names()`, cheap), in order.
const sheets = await invoke<{ name: string }[]>("office_sheets", { doc });

// 2. Fonts of a sheet's cell styles (`sheet_fonts` + `font_data`), as for pages.
async function fontsOf(sheet: number) {
  const faces = await invoke<{ family: string; weight: number; italic: boolean; index: number }[]>("office_sheet_fonts", { doc, sheet });
  await registerFonts(await Promise.all(faces.map(async (f) => ({ ...f, data: await invoke<ArrayBuffer>("office_font_bytes", { doc, index: f.index }) }))));
}
const layoutOf = (sheet: number) => invoke<string>("office_sheet_layout", { doc, sheet }).then((json) => JSON.parse(json) as SheetLayoutJson);

// 3. The grid: tiles are `sheet_tile(sheet, rows, cols)` with half-open ranges, as raw bytes.
let sheet = 0;
await fontsOf(sheet);
const first = await layoutOf(sheet);
const grid = new GridViewer(document.getElementById("grid")!, {
  layout: first,
  fetchTile: (rows, cols, signal) => {
    signal.throwIfAborted();
    return invoke<ArrayBuffer>("office_sheet_tile", { doc, sheet, rows, cols });
  },
  // Optional: whole-sheet find (`sheet_find`); without it find searches the loaded tiles only.
  findCells: (query, opts, signal) => invoke<[number, number][]>("office_sheet_find", { doc, sheet, query, ...opts }),
  label: sheets[0]?.name,
  // Optional: charts, pictures and shapes (`sheet_drawings_json`, AMBD in base64). Called once
  // per sheet when its layout is complete, with that layout's `sheetIndex`: fetch that sheet,
  // not the one shown now, so a fast tab switch cannot answer with another sheet's drawings.
  // Each entry of the answer's `fonts` is the crate's `FontUse` as JSON: send it back to a
  // command that deserialises it and answers `font_data`, then register as above.
  fetchDrawings: (signal, sheetIndex) => invoke<string>("office_sheet_drawings", { doc, sheet: sheetIndex }),
  // Optional: notices such as a layout from a crate older than the tile format check.
  onWarning: (message) => console.warn(message),
});
grid.addEventListener("selectionchange", (e) => console.log((e as CustomEvent).detail.range)); // "B2:D7"

// A large sheet's first layout may be partial (`complete: false`, `rowsRead`: rows read so
// far; `lastRow` is then a lower bound). After the first paint, read the whole sheet on the
// Rust side (`sheet_complete`, or `sheet_loader` off the document) and pass the exact layout:
// scroll, zoom, selection and find stay, and the tiles on screen are fetched again.
if (first.complete === false) {
  await invoke("office_sheet_complete", { doc, sheet });
  await fontsOf(sheet); // adds the bold and italic variants conditional formats may need
  grid.updateLayout(await layoutOf(sheet)); // complete: refetches every tile
}

// 4. Tabs (optional; any tab strip works): `reset` with the layout's `sheetIndex` keeps each
// sheet's tiles, scroll, zoom and selection, so switching back repaints at once without a
// fetch; a sheet not shown yet keeps the old frame up until its first tile arrives. On the
// Rust side, `prefetch_layouts` after the first paint makes every switch a cache hit.
new SheetTabs(document.getElementById("tabs")!, {
  names: sheets.map((s) => s.name),
  onChange: async (index) => {
    sheet = index;
    await fontsOf(index);
    grid.reset(await layoutOf(index));
  },
});
```

### Large sheets

- **Tile decoding off the main thread.** Where `Worker` exists, `GridViewer` decodes tiles in
  a module worker (`tileWorker.js` next to the package's `grid/tileDecodePool.js`) into
  struct-of-arrays tiles (`decodeTileSoA`) whose typed arrays are transferred back; the main
  thread only builds the cells it paints. Bundlers that understand
  `new Worker(new URL("./tileWorker.js", import.meta.url))` (Vite, webpack 5, Parcel) ship the
  worker as its own file. The worker needs `worker-src 'self'` (WebKit also checks the
  worker's own import against it); no eval, blob or data URLs. If it cannot be created,
  fails to load, errors or does not start within 2 s, the viewer decodes on the main thread
  (`grid.tileDecoding()` → `"worker" | "main"`).
  ```ts
  new GridViewer(el, { layout, fetchTile, tileWorker: false }); // always the main thread
  // A host that serves the worker itself (its own CSP, a bundler without the URL pattern):
  new GridViewer(el, { layout, fetchTile, tileWorker: () => new Worker("/assets/tile-worker.js", { type: "module" }) });
  ```
  The bytes `fetchTile` returns are copied before they are transferred, so a host may keep
  them. `TileDecodePool` and `runTileJob` (the worker's side) are exported for hosts with
  their own grid.
- **Scroll extent.** Browsers stop sizing an element at 17.9M–33.5M px; the spacer stops at
  `GRID_MAX_SCROLL_PX` (16M px) per axis and a scroll pixel then stands for several content
  pixels, so row 1,048,576 is reachable at 400 % with tall rows. Both ends are exact.

## API

| Export | What |
|---|---|
| `PageViewer` | `new PageViewer(container, options)`; methods `setZoom(z \| "fit-width")`, `scrollToPage(i)`, `currentPage()`, `reset({ pageCount, defaultSize, sizes })` (another sheet), `destroy()`, plus `zoom()`, `pageCount()`. Text: `getSelectionText()`, `selectAll()`, `clearSelection()`, `find(query, { caseSensitive?, wholeWord? })` → `Promise<{ total, current }>`, `findNext()`, `findPrev()` (→ `{ total, current }`), `clearFind()`. An `EventTarget` firing `pagechange` (`{ index }`), `countchange` (`{ count, exact }`, after the count grows, is truncated or becomes exact, and on `reset`; `pageCount()` already returns the new count), `zoomchange` (`{ zoom, mode }`), `error` (`{ index, error }`), `selectionchange` (`{ empty }`) and `findprogress` (`{ searched, total, matches }`). |
| `GridViewer` | `new GridViewer(container, { layout, fetchTile(rows, cols, signal), zoom?, headers?, label?, findCells?, palette? })`; methods `setZoom(z)` (1 = 100 %, 0.1–4), `zoom()`, `scrollToCell(row, col)`, `reset(layout)` (another sheet; with `layout.sheetIndex` the sheet left keeps its tiles, scroll, zoom and selection for a switch back, from an LRU of 96 tiles shared by all sheets), `updateLayout(layout, { refetch? })` (a grown or completed layout of the same sheet: keeps scroll, zoom, selection and find; refetches every tile by default when `layout.complete` is not false), `destroy()`, `refresh()` (re-measure after late fonts). Selection: `select(r0, c0, r1?, c1?)`, `selectAll()`, `clearSelection()`, `getSelection()` → `{ range: "A1:C5", bounds }`, `getSelectionText()` (TSV). Find: `find(query, { caseSensitive?, wholeCell?, lookIn? })` → `Promise<{ total, current, loadedOnly }>`, `findNext()`, `findPrev()`, `clearFind()`. Events: `selectionchange` (`{ range, bounds }`), `zoomchange` (`{ zoom }`), `tileerror` (`{ rows, cols, error }`), `drawingerror` (`{ error, drawing? }`), `drawinglink` (`{ link, drawing }`, `GridDrawingLinkDetail`: a click on a linked drawing; option `drawingLinks`, default true). Option `fetchDrawings(signal, sheetIndex)` → `Promise<SheetDrawingsJson \| string>` (`sheet_drawings_json` of `sheetIndex`, the layout's index when the viewer called; a one-argument host still works): charts, pictures and shapes over the cells. Option `onWarning(message)`: non-fatal notices (a layout without `formatVersion`), once each; default silent. Options `tileWorker` (`boolean` or a factory returning a `Worker`; default true where `Worker` exists) and `tileWorkers` (default 1), and `tileDecoding()` → `"worker" \| "main"`: see [Large sheets](#large-sheets). Throws `TileFormatError` (constructor, `reset`, `updateLayout`) for a layout of another tile format, see [Pairing and versions](#pairing-and-versions). |
| `SheetTabs` | `new SheetTabs(container, { names, index?, label?, onChange(index, name) })`: buttons in a `role="tablist"`, arrow keys, Home and End; `select(i)`, `setNames(names)`, `index()`, `destroy()`. |
| `splitFramedPage(buf)` | Reads a page framed as a little-endian `u32` length, that many bytes of JSON (the page's `FontUse` list) and the AMBD bytes, for one IPC round trip per page: `{ meta, ambd: ArrayBuffer }`; throws `FramedPageError` on a short frame or bad JSON. |
| `splitPageWithLines(buf)`, `decodeTextLines(buf)` | For an editor: the first splits an answer of the crate's `docx_layout::join_page` into `{ lines, page }` (`page` goes to `decodeDisplayList`), the second reads the lines (`AMBL`): `{ styles, pieces }`, per paragraph its box and its lines, each with top, bottom, baseline, ascent, descent, list label, style runs and every caret place (`offsets[i]`, `xs[i]`). Offsets count characters (code points) of the paragraph's composed (NFC) text. `clip` is the box a text box cuts its lines to, else null; `gaps` marks a line with right-to-left text, which has places only at both ends of such text, so a click inside it has no exact place. To copy text as shown (capitals, a field's number), take the characters from the page's glyph runs between the places of the selection's ends, and only tabs and line breaks from the paragraph's text at `offsets`: that text has the file's letters and field numbers. Both throw `TextLinesError` on cut or damaged bytes. |
| `SheetLayoutJson`, `decodeTile`, `SheetGeometry`, `paintFrame`, `tileCellSource`, `MeasureCache`, `LIGHT_PALETTE` | The grid's parts: the layout type, the `AMBT` v1 tile decoder, sheet geometry (axes, frozen panes, merges, hit testing), the frame painter and its cell source and text measurer, for hosts that drive a canvas themselves. |
| `FrameInput` | What `paintFrame(ctx, frame)` draws: `geo`, `view`, `dpr` (device pixels per CSS pixel, the zoom included), `source`, `measure`, `palette`, and, all optional: `selection` (highlighted headers), `marks` (the selection over the cells), `find`, `charts`, `drawing` (the selected drawing: outline and eight handles in `palette.headerActiveText`), `showFormulas` (formula view, default false) and `computedMarks` (a corner triangle on cells with `TileCell.amba`, blue when the crate computed the value, amber when it could not or when the value saved in the file may be out of date; default false). The mark has no text: a host that explains it reads `TileCell.amba` (`note`, `outdated`) and brings its own. |
| `autofitTextWidth(measure, font, text)`, `autofitRef(ref)`, `gridCellText(ref, showFormulas?)`, `paintSelectedDrawing(ctx, geo, regions, drawing, color)` | The painter's rules for hosts. A column AutoFit that measures `autofitRef(cell)`'s text with `autofitTextWidth` never gives a width that shows `####` (pass both to `autofitColPx`); `gridCellText` is the text a cell is painted with; `paintSelectedDrawing` is what `FrameInput.drawing` draws. |
| `DEFAULT_TILE_STYLE`, `BORDER_STYLES`, `H_ALIGN`, `V_ALIGN`, `UNDERLINES`, `PATTERNS`, `CELL_FORMULA`, `CELL_CF`, `CELL_COLOR`, `CELL_TRUE`, `CELL_NUMBER_TEXT`, `isNumberText(cell)`, `CELL_FILL`, `CELL_EDIT`, `COMPUTED_OUTDATED`, `TILE_FLAG_GRIDLINES`, `TILE_FLAG_FROZEN`, `TILE_FLAG_OTHER_VERSION` | The style of a cell without one, and the tile format's names (in code order) and flag bits, for hosts that read or write tiles in tests and mocks. Types: `Tile`, `TileCell`, `TileStyle`, `TileGraphic`, `TileMerge`, `TilePad`, `TilePattern`, `GridBox`, `GridRegion`, `GridContext` (the canvas calls the painter uses). |
| `decodeTileSoA`, `decodeTileSoAData`, `TileSoA`, `TileDecodePool`, `runTileJob`, `GRID_MAX_SCROLL_PX`, `ScrollScale` | Large sheets: the struct-of-arrays decoder (`TileSoA.cell(i)` builds `decodeTile`'s cell on first use; `tileSoATransfer(data)` lists the buffers to transfer), the worker pool and the worker's job function, and the virtual scroll scale; see [Large sheets](#large-sheets). |
| `buildPageText(list)`, `findInCells(cells, query, opts)` | The page text model behind selection and find: one cell per grapheme of the glyph runs (paint order) with its box in page points, plus added `" "` and `"\n"` separators; and the matcher (NFC, case folding, whole words). `caretAt`, `cellAt`, `wordRange`, `lineRange`, `cellText` work on it. |
| `registerFonts(faces, target = document.fonts)` | Adds a `FontFace` per `{ family, weight, italic, data: ArrayBuffer }`, loads it, skips faces already registered; resolves to `{ added, skipped, failed }`. A face flagged `synthetic_bold` / `synthetic_italic` (as in the crate's `FontUse`) is registered at weight 400 / upright, so the browser synthesises the style. |
| `decodeDisplayList(bytes)` | AMBD versions 1 to 3; throws `AmbdError` (`badMagic`, `unsupportedVersion`, `malformed`, `invalid`). A newer version says "AMBD version X is newer than this renderer (max Y); update amba-office-render". |
| `paintDisplayList(ctx, list, opts)`, `loadDisplayListImages`, `releaseDisplayListImages` | The canvas painter, for hosts that lay pages out themselves. |
| `hitTest(list, x, y)`, `cssFont(font, size)`, `releaseCanvas(canvas)` | Helpers. |
| `wholeCalls(calls)` | The same calls with half emoji (lone surrogates) left out of every text in their arguments; a host that parses JSON strictly refuses the whole call for one. `wholeText(text)` and `wholeValue(value)` do it for a text and for data, `cutText(text, max)` shortens a text without making a half. |

`PageViewer` options: `fetchPage(index, signal)` (resolve `null` for no such page),
`pageCount` (`null` = unknown, grows until `fetchPage` returns null), `defaultSize` and
`sizes` (points), `gap` (CSS px, default 16), `zoom` (CSS px per point or `"fit-width"`,
default), `overscan` (pages kept above and below, default 2), `decodeImage`, `onPageError`,
`label` (aria-label per page), `selectable` (mouse selection, copy and the text cursor,
default true), `fetchText(index, signal)` (a page's plain text for find; `null` falls back to
`fetchPage`).

Behaviour: one scroll element and a spacer; only visible pages plus `overscan` hold a canvas;
at most 3 fetches at once, nearest first, each aborted when its page leaves the window; an LRU
of 12 decoded lists; pages re-laid out without moving the page under the viewport when their
real size differs from the estimate; canvases scaled by `devicePixelRatio` (capped at 16.7 M
pixels) and repainted when it changes; PageUp, PageDown, Home and End on the focused container
(smooth unless `prefers-reduced-motion`); each page is `role="img"` with an aria-label; no
animation-frame loop, no polling.

Text: each decoded page gets a text model (an LRU of 200 pages). Pen positions are the
painter's (run origin, glyph `x`, letter spacing, transforms); a new baseline starts a line,
a gap on one line adds a space: over 0.1 em, or over 0.25 em between a letter and a letter or
digit (a word split by a font change stays whole). Selection runs in paint order across pages and
is painted on an overlay above the canvas (divs placed with style properties only; the page
canvas is never touched); copy uses `navigator.clipboard.writeText`, else the `copy` event.
Pages between the ends whose text is not loaded are left out of the copied text. Find folds
NFC and case, searches from the current page on with at most 2 page loads at once
(`fetchText`, else `fetchPage` decoded for its text only), reports each page
(`findprogress`), and aborts on a new query or `clearFind`; a replaced search resolves
`{ total: 0, current: -1 }`. The current match scrolls into view (instantly under
`prefers-reduced-motion`).

`GridViewer` drawings: with `fetchDrawings`, the charts, pictures and shapes the crate drew
(`sheet_drawings_json`) are painted above the cells and the find marks, below the selection,
with the package's AMBD painter; each is placed at its anchor cell plus offset, scrolls with
the cells, is clipped to the frozen pane it falls in (one crossing the freeze is painted in
both, each part clipped) and follows the zoom. They are fetched once per sheet, only with a
complete layout (anchors need the exact geometry), kept per `sheetIndex` so a switch back
paints them at once, and aborted when the sheet is switched away. Pictures decode off the UI
thread (`createImageBitmap`) and repaint when ready. A fetch that fails, or a drawing that does
not decode, fires `drawingerror`. Read-only: no drawing selection or move.

Drawing links: a drawing whose JSON carries `link` (the crate reads the object's
`a:hlinkClick`; `SheetDrawingLink`: `{ url }` for an external target, or `{ location, place?:
{ sheet, cell } }` for a place in the workbook, each with an optional `tooltip`) shows a
`pointer` cursor, and a click without Ctrl/⌘ fires `drawinglink` with `{ link, drawing }`
instead of selecting the cells under it, as Excel follows a shape used as a button. Ctrl/⌘ +
click selects cells as before. The topmost drawing under the pointer decides: a plain shape
above a linked one hides its link. The viewer follows nothing itself: the host goes to
`place` (its own rule for a hidden or missing sheet, or a `location` without `place` such as a
defined name) or opens `url` after its usual confirmation. Option `drawingLinks: false` turns
this off.

`GridViewer` behaviour: one scroll element with a spacer the size of the sheet (the used range
plus 30 rows and 8 columns, at least 100 × 26, capped at 1,048,576 × 16,384), times the zoom,
and one canvas sized to the viewport that sticks to it, scaled by `devicePixelRatio` and the
zoom; each frame paints only the visible cells, the frozen panes (a freeze wider or taller than
60 % of the view scrolls with the cells and keeps its line), row numbers and column letters
(`headers: false` hides them). Painting comes from a production spreadsheet editor: fills and patterns,
borders, number-format colours, alignment, indent, wrap, shrink, rotation, overflow into empty
neighbours, `####`, merges, gridlines, data bars and icons. Tiles come in blocks of 64 rows ×
32 columns (`fetchTile` gets half-open `[start, end)` ranges, clipped to the sheet), at most 3
at once in view order, aborted when they leave the view, decoded tiles in an LRU of 48 (more
when more are on screen); a block that fails fires `tileerror` and is not asked again until
`reset`. Click selects a cell (a merge selects its area), drag or shift-click a range, a header
the whole row or column, the corner the whole sheet, Cmd/Ctrl+A the current region around the
active cell and then the whole sheet (as in Excel; the active cell stays; in a table of
`layout.tables` its data, then the whole table, then the sheet); arrows (shift extends,
Cmd/Ctrl jumps to the edge of the used range), PageUp, PageDown, Home and End move the active
cell and scroll it into view. Cmd/Ctrl+C copies the shown text of the selection (within the
used range; cells whose tile is not loaded are empty) as TSV, quoted as Excel quotes it,
through `navigator.clipboard.writeText` or the `copy` event. Find matches the shown text (NFC,
case folding, or the whole cell); with `findCells` the host searches the whole sheet,
**without it only tiles already loaded are searched** and the result says `loadedOnly: true`.
The first match at or after the active cell is current; matches are marked yellow, the current
one stronger, and scroll into view (smoothly unless `prefers-reduced-motion`). Text is drawn
with the cell's font family, then its metric-compatible stand-in (Carlito for Calibri, Caladea
for Cambria, Liberation for Arial, Times New Roman and Courier New), then the system's Segoe UI,
Helvetica Neue, Arial: register the faces `sheet_fonts` lists with `registerFonts`; the grid
re-measures when the document's fonts finish loading. The canvas has `role="grid"`, the
`label` as aria-label and the used size as `aria-rowcount` / `aria-colcount`. No
animation-frame loop, no polling. Classes: `amba-grid-viewer`, `amba-grid-viewer-spacer`,
`amba-grid-viewer-canvas`, `amba-sheet-tabs`, `amba-sheet-tab`.

### Editing building blocks (headless)

Pure, DOM-free pieces for a host that builds its own cell editor on the grid. They draw
nothing and keep no state beyond measurement caches.

| Export | What |
|---|---|
| `caretAction(input)`, `CARET_KEYS`, `CaretInput`, `CaretAction` | Caret keys of a cell editor in edit mode: Left/Right/Up/Down, Home/End and PgUp/PgDn never leave the cell. Returns `{ kind: "native" }` (let the browser move the caret) or `{ kind: "handled", select? }` (cancel the key, set the selection when given). |
| `editorRect(input)`, `editorTextWidth(width)`, `EditorRectInput`, `EditorRect`, `EditorDom` | Where the editor sits while typing, as in Excel: over the cell (or merge), widening over the next columns up to the visible edge, then wrapping downward and scrolling inside. `EditorDom` lets the textarea measure itself; the `Measurer` is the fallback. |
| `fontFor`, `fontPx`, `wrapLines`, `expandFill`, `overflowSpan`, `hashes`, `MeasureCache`, `Measurer`, `CELL_PAD`, `INDENT_PX`, `LINE_HEIGHT`, `OVERFLOW_LIMIT` | The grid's text layout: CSS font of a style, word wrap, `*x` fills, Excel's overflow rule, `####` for numbers that do not fit, and a cached canvas measurer. |
| `fitCellWidth`, `neededWidth`, `innerWidth`, `textLeft`, `snap`, `snappedRuns`, `snappedWidth`, `clusters`, `MDW_PX` | Horizontal cell fit: padding, pixel-snapped glyph advances, the text's pen x and the width a text needs (column auto-fit). |
| `OfficeLocale`, `NumberLocale`, `NUMBERS_EN_US`, `NUMBERS_VI_VN`, `numbersOf(locale)`, `languageOf(locale)`, `sameNumbers` | How a person writes numbers and dates (`decimal`, `group`, `dateOrder`, `dateSep`), beside the language of the page. A `locale` is a tag, with the signs of Vietnamese (`vi`) or else of US English, or `{ language, numbers }`. |
| `readTyped(text, numbers)`, `plainNumberText`, `groupedNumberText`, `shortDateOf` | A typed number read as the engine reads it (`null`: none), and a number and the short date written with the signs. |
| `storedFormula(formula, numbers)` | A formula typed with `;` between its arguments in the form of the file (`=IF(A1;1,5;2)` with a decimal comma is `=IF(A1,1.5,2)`). Outside a call a decimal comma needs no `;` (`=A1*(1+0,5)`). A point is never converted: `=A1*1.000` is A1 times 1 for everybody. |
| `editedInput(value)` | Deprecated: gives `value` back. |
| `inputOf(ref)` | A cell's editor text: what typing reproduces it (`=formula`, a number's editor text such as a locale date, `TRUE`/`FALSE`, text). |
| `setFontRequester(fn \| null)` | Host hook for lazily loaded faces: `fn(cssFont)` is called once per new CSS font `fontFor` builds, so the host can load the stand-in faces it names and repaint when they arrive. Default: none (register faces up front with `registerFonts`). |

#### Clipboard

Clipboard and paste, for a host that writes pastes through its own command. Parsing and
placement are pure; the own-copy tracking listens to `copy`/`cut`/`blur` and wraps
`Clipboard.prototype.write`/`writeText` once, and the grid's last copy is module state (both
per JS realm).

| Export | What |
|---|---|
| `blockFromClipboard(html, text, locale, shown?)`, `blockFromHtml`, `blockFromTsv`, `PasteBlock`, `PasteBlockCell` | Clipboard contents as a rectangular block of cells. HTML from Excel or other spreadsheet apps (the first `<table>`: values, formats from classes and inline styles, number formats, borders, `colspan`/`rowspan` merges, column widths); else Excel-style TSV. Values are what typing reproduces them (`'` before text that reads as a formula). |
| `parseTsv`, `inputOfText`, `localeNumber`, `msoNumberFormat`, `cssColor` | The parser's pieces: TSV with quoted cells, typed input of a text, numbers with thousands separators, `mso-number-format` to a number format, CSS colours to `RRGGBB`. |
| `gridHtml(input)`, `GridHtmlInput` | The grid's copy as an HTML `<table>` (shown text, bold/italic/underline, colours, fill, alignment, column widths, merges) to put on the clipboard next to the TSV. |
| `markGridCopy()`, `gridWrite(fn)`, `gridCopyIsCurrent()`, `clipboardChanged()`, `clipboardGeneration()`, `clipboardLacksCopy(text?)`, `clipboardTookCopy()`, `clipboardTextWanted()` | Whether the system clipboard still holds the grid's own copy, known without reading it (`navigator.clipboard.read()` may need a native paste prompt). Any other copy, cut, clipboard write or window blur ends it. After a refused write, `clipboardLacksCopy` (with the text the clipboard still holds, when known) keeps the copy usable until something newer is there. State is per JS realm. |
| `planPaste(src, sel, valuesOnly)`, `sourceFromCopy`, `rememberCopy`, `rememberText(text, locale)`, `recallCopy(text, html?)`, `ownCopyFor(text, html?)`, `newCopyId`, `currentCopy`, `MAX_PASTE_CELLS`, `GridCopy`, `PasteSource`, `PastePlan` | Where a paste lands: at the selection's top-left, or tiled over a selection that is an exact multiple of the block (Excel); the grid's own copy recognised by its text and the name in its HTML (`GridCopy.id`), so formulas shift (`from`) and formats come from the source cells (`styleFrom`). |
| `PasteStyle`, `PasteBorderLine`, `SpreadsheetPasteCell`, `SpreadsheetArea` | The paste's wire format: cells, formats (the engine's snake_case `style` object) and merges a host sends to its paste command. |

#### Formula editing

Formula editing, for a host that shows hints and coloured references while a formula is typed.
All pure functions over the draft text and the caret.

| Export | What |
|---|---|
| `FUNCTION_CATALOG`, `findFunction(name)`, `describeFunction(f, locale)`, `parseArg(spec)`, `FnEntry`, `FnArg` | Every function the crate's evaluator computes, sorted, with its arguments (`[name]` optional, `name…` repeating) and a one-line description in `en` and `vi` (`describeFunction` returns `vi` for `"vi"`, else `en`). A spec reads the evaluator's sources and fails when the two differ. |
| `completionAt(draft, caret)`, `matchFunctions(prefix, catalog, limit?)`, `applyCompletion(draft, c, name)`, `Completion` | Autocomplete: the function name being typed and the span a choice replaces; names that start with the prefix, then those that contain it; the draft after choosing (with `(`) and its caret. Quiet inside strings, after a sheet name and on cell references. Tables: `HintTable`, `HintEntry` (`kind` `table` / `column`), `matchTables`, `matchNames` (functions and table names; tables keep their place), `columnCompletionAt(draft, caret)` / `ColumnCompletion` (the column typed inside `Name[` or `Name[@`), `matchTableColumns`, `applyTableCompletion` (`Name[`), `applyColumnCompletion` (`Col]`, escaped by `escapeColumn`). |
| `argContext(draft, caret)`, `currentArg(f, index)`, `signatureParts(f, index)`, `ArgContext`, `SigPart` | The argument hint: the innermost function the caret is in and the argument index (commas at its depth, strings, quoted sheet names and `{…}` arrays skipped), and its signature cut into parts with the current argument marked (repeating arguments cycle past the end). |
| `findRefs(draft)`, `rectOf(a1)`, `colorRuns(draft, refs?)`, `REF_COLORS`, `FormulaRef` | Every A1 reference in a draft (`B2`, `$A$1:C3`, `A:B`, `2:5`, `'Sheet name'!A1`) with its span, sheet, 0-based rectangle and colour (equal references share one, Excel's palette cycles); the draft as plain and coloured runs. |
| `canInsertRef(draft, caret)`, `refText(rect, sheet?)`, `sheetPrefix(name)`, `cycleAbsolute(draft, caret)`, `closeFormula(draft)` | Pointing: whether a clicked cell may be inserted at the caret, the reference text to insert (sheet quoted when needed), F4's `$` cycle on the reference at the caret, and the draft with the parentheses it left open closed on commit. |

Point mode and the hint list run over these, headless, for a host that renders the editors and
the popup. Each keeps plain state replaced on every change and announced through `onChange`;
the host tells it when the session opened or closed and the draft or caret changed, forwards
pointer events on the grid and keys of the editors, and supplies focus, caret placement,
scrolling and the sheet switch as callbacks. What is shown (coloured runs and boxes, the list,
the hint) comes from pure functions, so a host can keep them as its own derived values. A
`SheetGeometry` fits `PointGeometry`, a DOM `PointerEvent` fits `PointPointer`, a
`CellEditor` becomes a `FormulaSession` with `formulaSessionOf`.

| Export | What |
|---|---|
| `createFormulaPoint(options)`, `FormulaPoint`, `FormulaPointOptions`, `FormulaPointState`, `FormulaSession`, `formulaSessionOf`, `PointGeometry`, `PointAxis`, `PointPointer` | Excel's point mode: where a reference may go, a click inserts a cell (enter mode), a drag a range (past the edges the nearest cell), Shift+click extends; arrows in enter mode point from the edited cell (Shift extends), edit mode leaves them to the caret; typing ends the point; F4 cycles `$` at the caret; the add gesture (⌘+click on a Mac, Ctrl+click elsewhere, `mac` option) right after a reference adds one after a separator (`;` when the draft uses it); a plain click replaces only the last pointed one; a press inside `[data-edit-session]` is the editor's. `keepsEditing()` on a sheet switch: true while a reference may be pointed at (another sheet's reference is quoted), and a kept session ending on another sheet calls `returnTo` with the edited cell; a switch that did not keep it (a value edit) commits and stays on the clicked sheet, as in Excel. |
| `refBoxes(geo, view, refs, shown, home)`, `RefBox`, `isOffSheet(editing, editSheet, shown)`, `isFormulaDraft(editing, draft)`, `argSeparator(draft)` | The coloured boxes of the references on the shown sheet (a sheetless one is on `home`, names compared case-insensitively, clipped to the sheet); whether the editor is off its sheet (hide it); whether an open editor holds a formula; the separator the add gesture inserts. |
| `createFormulaHintList(options)`, `FormulaHintList`, `FormulaHintListOptions`, `FormulaHintState`, `HintAnchor` | The function list while a name is typed: ↑/↓ move (wrapping), Tab or Enter insert `NAME(` with the caret after `(` (not with ⇧, a modifier or while an IME composes), Esc closes it for this draft and keeps editing (a changed draft opens it again); `matchesChanged` highlights the first row, `setIndex` a hovered one, `accept(i)` picks one. The caret and the popup anchor come from the host's `measure`. Optional `tables` option: table names are offered with the functions (choosing one inserts `Name[`), and inside `Name[` its columns (choosing one inserts `Col]`). |
| `hintCompletion`, `hintMatches(completion, catalog?)`, `hintListOpen(matches, dismissed, draft)`, `hintItems(matches, locale)`, `argumentHint(formula, open, draft, caret, locale)`, `ArgumentHint` | The list's rows and whether it shows; the argument hint inside `NAME(` (signature parts with the current argument, and the description), quiet while the list is open. |

#### Selection

Selection, for a host that keeps the grid's selection in its own store (a Vue ref, a signal, a
plain variable). The state is plain data, every function returns a new state (unchanged fields
keep their identity), and side effects stay with the host: scrolling the active cell into view
and loading tiles. A `SheetGeometry` fits `SelectionGeometry`.

| Export | What |
|---|---|
| `SelectionState`, `GridCell`, `initialSelection()`, `selectionRange(geo, s)`, `selectionRanges(geo, s, range?)`, `selectionIsRange(geo, s, range?)` | The active cell, the anchor and the earlier ranges of a ⌘-click selection; the last range (grown over merges), all ranges, and whether more than one cell (or one merge) is selected. |
| `selectCell(geo, s, row, col, extend?)`, `selectRect(geo, s, rect, keep?)`, `addRect(geo, s, rect)`, `toggleCell(geo, s, row, col)`, `moveSelection(geo, s, dr, dc, extend?, n?)` | Click, ⇧-click, drag, ⌘-click on a header or a cell (a selected cell, or a whole merge, is taken out; never the only cell), arrow moves. A plain click or move drops the earlier ranges. |
| `clampCell`, `snapCell`, `stepFrom`, `withoutCell`, `withoutRect`, `rangesHave` | The rules underneath: clamp onto visible rows and columns, a merge's top-left, one step that skips hidden rows and columns and leaves a merge by its far edge, a rectangle without a cell or a merge. |
| `dataEdge(geo, s, dr, dc, hasValue)`, `EDGE_SCAN_LIMIT` | Excel's Ctrl+arrow: through a block of values to its last one, else to the next value, else to the sheet's end. `hasValue` reads a cell (async, so the host may load its tile); at most `EDGE_SCAN_LIMIT` cells are read. |
| `selectionKeyAction(e, geo, s, pageRows, tables?)`, `SelectionKey`, `SelectionKeyAction` | A navigation key as an action for the host to run: arrows, Ctrl/Cmd+arrows, Home/End (with Ctrl/Cmd), PgUp/PgDn, Tab, Enter, Ctrl/Cmd+A; ⇧ extends. With the layout's `tables`, Tab on a table's last data cell is `addTableRow` (Excel grows the table). Null for any other key. |
| `createTableEdit(options)`, `TableEdit`, `TableEditOptions`, `TableEditNoticeKey`, `EditTable`, `tableAt`, `tableLastDataRow`, `tableRowAtTab`, `tableExpandAt`, `tableColumnFillAt`, `tableMenuAt`, `TableMenu` | Excel tables that grow as the user types: `addRow(table, row, col)` writes through the optional `EditTransport.addTableRow` (op `add_table_row`), selects the new row's first cell, one undo step reverting the revision. `tableRowAtTab(tables, cell)`: the table and new first cell when `cell` is a table's bottom-right data cell. The cell editor's optional `tableRowAtTab` option runs it after a Tab commit there instead of the move; Enter never adds a row. `tableExpandAt(tables, row, col)`: the table a value typed in the row just below it (no totals row) or the column just right of it grows (Excel's auto-expansion); `expand(table, row, col)` writes it through the optional `EditTransport.expandTable` (op `expand_table`) as its own undo step; the cell editor's optional `tableExpandAt` option runs it after a non-empty write. `tableColumnFillAt(tables, row, col)`: the table whose column a formula typed in a data cell fills; `fillColumn(table, row, col)` writes it through the optional `EditTransport.fillTableColumn` (op `fill_table_column`, Excel's calculated column) as its own undo step, silently left alone when the column holds values; the cell editor's optional `tableColumnFillAt` option runs it after a formula commit. `tableMenuAt(tables, selection)`: Excel's table Insert / Delete menu for a selection inside one table; `insertRows`, `deleteRows`, `insertColumns`, `deleteColumns` write through the optional `EditTransport.insertTableRows` / `deleteTableRows` / `insertTableColumns` / `deleteTableColumns`, one undo step each. `setOptions(table, options)` changes Excel's Table Style Options (`TableStyleOptions`: totals row, banded rows / columns, first / last column) through the optional `EditTransport.setTableOptions` (op `set_table_options`), one undo step; the layout's `SheetTable.totalsRows` and `styleOptions` give their state; `headerRow` turns the header row on or off. `create(range, hasHeaders)` is Excel's Insert ▸ Table (Ctrl+T) through the optional `EditTransport.createTable` (op `create_table`), `convertToRange(table)` its Convert to Range (`convertTableToRange`, op `convert_table_to_range`) and `resize(table, range)` its Resize Table (`resizeTable`, op `resize_table`), one undo step each. |
| `selectAll(geo, s, filled, tables?)`, `selectAllRect`, `tableSelectAllRect(s, range, tables)`, `tableDataRect(table)`, `SelectAllTable`, `currentRegion(bounds, at, filled)`, `selectSheet(geo, s)`, `selectKeepingActive(geo, s, rect)`, `SHEET_RECT`, `isWholeSheet`, `clampToUsed(rect, used)`, `CellFilled` | Excel's select all, keeping the active cell: Ctrl/Cmd+A selects the current region around the active cell (filled neighbours, diagonals included; read within the used range, `filled` sync or async), a second press or an empty / isolated cell the whole sheet; with the active cell in one of `tables` (the layout's `tables`) Excel's table steps instead: in the data rows the data, then the whole table with header and totals, then the sheet; on the header or totals row the table, then the sheet. The corner selects the sheet. Whole rows, columns and the sheet are kept in `SelectionState.rect`; `clampToUsed` cuts their whole axes at the used range for copy, stats, clear and format. |
| `selectAxis(geo, s, axis, tables?)`, `selectAxisRect`, `tableAxisRect(s, range, axis, tables)`, `SelectAxis` | Excel's Ctrl+Space (`col`) and ⇧Space (`row`), keeping the active cell (`selectionKeyAction` returns `{ kind: "selectAxis", axis }`): the whole columns or rows of the selection; with the active cell and the selection in one of `tables`, Ctrl+Space selects the columns' data rows, then with header and totals, then the sheet columns, and ⇧Space the table row, then the sheet row. The standalone `GridViewer` does the same with its layout's tables. |
| `tileStats(geo, ranges, cell, locale, cap?)`, `statText(s, key, locale)`, `readShown(raw)`, `cellCount`, `plainNumber`, `STAT_KEYS`, `DEFAULT_STATS`, `TILE_STAT_CELLS`, `StatKey`, `StatsResult`, `SpreadsheetSelectionStats` | A stats bar: Sum, Average, Count, Numeric count, Min and Max of the loaded tiles (hidden rows and columns left out, capped, `≈` when a cell is missing), the bar's texts, and the owner's pick read from stored JSON. |
| `placeOf(sheet, ranges)`, `rangesA1`, `CellTarget`, `selectionTsv(geo, rect, cell)`, `selectionsTsv`, `rawValue`, `multiCopyBlock`, `rectHas`, `TEXT_MAX_CELLS`, `TEXT_MAX_BYTES` | The selection as a cell target (`{ kind: "cell", sheet?, range: "A1:B3,D5" }`) and as TSV of the shown values (loaded tiles only, capped at 10,000 cells / 256 KB), a cell's raw value, and Excel's rule for copying several ranges as one block. |

#### Edit transport and history

Edit transport and history, for a host that writes the owner's edits through its own commands.
`createEditHistory` keeps the file version a write is based on and the session's undo/redo
steps; the host implements `EditTransport` (closing over whatever names the file) and gets
notices as keys to translate. The state is plain data replaced on every change and announced
through `onChange`, so the host mirrors it into its own store.

| Export | What |
|---|---|
| `EditTransport`, `SpreadsheetCellInput`, `SpreadsheetCellEditResult`, `SpreadsheetRevertResult`, `SpreadsheetCellEditError`, `editErrorOf` | The host's write operations (write cells, revert an owner edit), each sent with the base version and resolving with the new `fileVersion`, or rejecting with `{ kind: "conflict" \| "busy" \| "invalid" \| "failed", message }`. |
| `createEditHistory(options)`, `EditHistory`, `EditHistoryOptions`, `EditHistoryState`, `CommitTurn` | `send`, `write`, `revert`: one write based on the version last read or our own last write's until the reload lands, then a reload; refusals handled (`conflict`: history cleared and reload, `busy`: read-only for `BUSY_MS`, a binary save's refusal code, `package_too_large`, else a failure notice). `fileVersionChanged`: a version that is not ours clears the history. `record`, `undo`, `redo`, `clearHistory`, `setSaving`, `readOnly`. `queueCommit(run)`: whole cell commits one after the other, each after any other write; undo and redo wait for them. After a conflict the queued ones never run and are given back once the file is reloaded (`stopped` until then; `conflicts` counts them). While `state().waiting` they wait and none runs: refuse edits that can move cells, as while `saving`. `layoutBehind`: our last write is not in the layout yet. `outsideChanges` counts another writer's versions; `closed` (option): no reload comes any more, so queued commits wait for none. |
| `EditStep`, `ResizeStep`, `EditPreview`, `PendingCell`, `EditNoticeKey`, `BUSY_MS`, `UNDO_LIMIT`, `IDLE_WAIT_MS` | A step writes its cells' inputs before or after again, or runs its own `replay` (a fill, a paste, a structure edit) or the host's `replayResize`; at most `UNDO_LIMIT` (100) steps; undo pressed during a save waits for it (up to `IDLE_WAIT_MS`), then selects the cells it wrote on the sheet shown. |
| `BINARY_SAVE_REFUSALS`, `BinarySaveRefusal`, `binarySaveRefusal(message)`, `isBinarySaveRefusal(message)` | The engine's refusal codes for an `.xls`/`.xlsb` edit the binary save cannot keep yet (`xls_edit_unsupported: …`); pass `isBinarySaveRefusal` as `isFormatRefusal`. |

#### Cell editor

Cell editor, for a host that renders the editor (an input over the cell, a formula bar) and
sends its keys here. `createCellEditor` runs the session over an `EditHistory`: open, draft,
Excel's enter and edit modes, the keys, and the commit with its undo step. The state is plain
data replaced on every change and announced through `onChange`; focus, the selection move,
validation and the preview are callbacks. A DOM `KeyboardEvent` fits `CellEditorKey`.

| Export | What |
|---|---|
| `createCellEditor(options)`, `CellEditor`, `CellEditorOptions`, `CellEditorState`, `CellEditorVerdict`, `EditingCell`, `EditMove`, `EditorMode`, `EditorOrigin`, `KeptText` | `open(initial?, from?)` (typing: enter mode with the key; F2, Enter, a double-click: edit mode on the cell's `inputOf`), `cancel`, `commit(move)` (no write when unchanged; open parentheses closed; a host `validate` refusal keeps the editor open, its `"cancel"` closes it unwritten, Delete clears without a check, a second commit during a pending check is dropped; the undo step reverts the write's revision through `history.revert`, else writes the previous input and number format back), `setDraft`, `typedOver` (deprecated, does nothing), `input` (what a commit writes), `writes(text)` (whether a commit would write what `text` says with today's signs), `setMode`, `setEditing`, `onEditorPointer`. No editor opens while not `editable` or read-only (a host block or `BUSY_MS` after `busy`). While a cell commit is written the next cell opens, and its commit runs after that one; during any other write, or an added table row, `notify` gets `canvas_edit_busy_notice`. After a conflict no queued text is written. A text the file did not take is in `kept`, each with an `id`: with `waits` once the user has gone on (Enter, Tab, an arrow, also at the sheet's edge, a press elsewhere), and then only `bringBack(text)`, F2 or Enter on its cell opens it; one entered without such a key goes back by itself while its cell is still selected (`EditingCell.kept`, `reopenKept`), and so does one an input rule refused (`byRule`). Only Enter writes such a text, once the host's `mayReplace` allows it; leaving the cell sets it aside (`setAside`). `discard(text)` gives one up, `dropKept(sheet)` those of a sheet that is gone. `sheetRead(old, next, version)`, called as each new version of the sheet is shown, keeps the texts on their cells: `theirs` is what another writer put there, `moved` that the cell lies elsewhere, `lost` that nobody knows where. Known is a cell between the two rows, or columns, it was between (they read as before, and nothing else reads like them), or one whose own row, without the cell, reads as before and like no other, while no row that can be told apart is elsewhere and one stands on each side. When it is `lost`, Enter does not write before the user has gone to a cell with it (`asked`). When the grid goes away, `leave(true)`, `commit`, `leaveCheck`, wait for `EditHistory.state().commits`, then read `owed()` (what the file does not have) and `forget()`. |
| `handleGridKey(e)`, `handleEditorKey(e)`, `onEditorBlur(e)`, `CellEditorKey`, `EditorTextField`, `EDIT_SESSION_ATTR` | Grid: printable keys, F2, Enter, Backspace, Delete (clears), ⌘Z / ⇧⌘Z / Ctrl+Y. Editor: enter mode arrows commit and move; edit mode caret keys (`caretAction`, `multiline`); F2 toggles; Enter/Tab (⇧ the other way) commit and move; Esc cancels; Alt+Enter and Ctrl+Enter (not ⌘) break the line at the caret; nothing while an IME composes; the host's `editorKey` (formula point mode) first. A blur commits unless focus went to an element inside `[data-edit-session]`. |
| `standbyKey(e)`, `standbyIgnores(inputType)` | For a host whose editor element is one text field that keeps the grid's focus while no cell is edited, so that an input method gets the first letter: whose a key is (`"text"`: leave it to the field and `open(field.value)` on its `input` event; `"composing"`: the input method's; `"key"`: the grid's), and the input such an empty field refuses (undo, deletions, line breaks, paste, drop). |

#### Editor view

The editor element's view, for a host that lays its own input over the cell being edited.
Pure: the host keeps the element, focus, its watchers and the DOM measurements, and passes the
grid geometry (its `SheetGeometry` fits `EditorViewGeometry`), the view and the cell's style in.

| Export | What |
|---|---|
| `editorCellOf(geo, view, at)`, `EditorCell`, `EditorViewGeometry`, `editorRectOf(cell, look, text, measure, dom?)` | The cell (or its merge) in view coordinates, unclipped, the pane it shows in (after the frozen part when it scrolls) and the visible area; `editorRect` over it. |
| `editorLookOf(style)`, `EditorLook`, `EditorCellStyle`, `editorLineHeight(px)` | The cell's CSS font, size, alignment (left, right or centre), wrap and colours; Calibri 11, black on white without a style. |
| `editorLayoutOf(cell, look, rect)`, `EditorLayout`, `EditorStyle` | The element's style as plain data (CSS property names and values). The editor sits on its cell and moves with it, clipped to its pane; scrolled out of it, it is clipped away (`hidden`, `inset(50%)`, no pointer events) but stays mounted, kept inside the view so the browser never scrolls to its caret. `clipped`: the cell is (partly) out of view. |
| `editorStandbyStyle(cell)`, `EditorStandbyStyle` | The unseen place of that field while no cell is edited: on the active cell, wholly inside its pane. |
| `editorDom(boxHeight, measure)`, `editorNaturalStyle(h)`, `editorWrappedStyle(w)`, `EditorMeasureStyle`, `EditorMeasureRead`, `editorMeasurer(ctx)`, `EditorTextMetrics`, `EDITOR_MEASURE_LIMIT` | The textarea measures itself: the host applies a measuring style for one forced layout and reads `scrollWidth` (one line) or `scrollHeight` (wrapped). The measurer (a cache over a canvas context or a hidden span; 7 px a character without one) is the width floor. |
| `revealsEditorBeforeKey(key, clipped)`, `holdsEditorScroll(e)`, `EditorViewKey`, `EDITOR_MODIFIER_KEYS`, `isSecondaryPress(e)` | A key typed into a clipped editor scrolls its cell back first (not a modifier or Escape); a caret key, or any key while an IME composes, must not scroll the grid; a right-click or Ctrl+click is a secondary press. |
| `createEditorScrollLock({ now? })`, `EditorScrollLock`, `EditorScrollHold`, `ScrollPosition`, `EDITOR_KEY_SCROLL_HOLD_MS`, `EDITOR_KEY_DOWN_HOLD_MS` | `keyDown(e, at)` holds the scroller's position for a caret or IME key, `keyHandled()` (1.5 s past the last keydown should its keyup be lost), `keyUp()` (300 ms), `moved(at)` after the cell was scrolled back, `release()` for the wheel and the scrollbars, `scrolled(editing)` the position to put back or null. |

#### Paste and fill

Paste and fill, for a host that wires the grid's paste key, its native `paste` event and the fill
handle. Both run over a transport that has the operations (`PasteTransport`: `paste` and
`revertOwnerEdit`; `FillTransport`: `fill`, `previewFill`, `putCells` and `revertOwnerEdit`, all
optional members of `EditTransport`) and an `EditWriter` (an `EditHistory` fits: `send` and
`record`). State is plain data announced through `onChange`; the clipboard read, notices, the
selection and the pointer listeners stay with the host.

| Export | What |
|---|---|
| `createPasteFlow(options)`, `PasteFlow`, `PasteFlowOptions`, `PasteFlowState`, `PasteKey`, `PasteEventLike`, `PASTE_EVENT_MS` | `handleKey(e)`: ⌘V / Ctrl+V (⇧: values only) waits `PASTE_EVENT_MS` for the native event, then pastes the grid's current own copy from memory or asks `readClipboard`; `onPaste(e)` (ignored inside `textarea, input, [contenteditable]`); `paste(valuesOnly, data?)` for a menu. Placed and tiled by `planPaste`, one write and one undo step (undo reverts its revision, redo pastes again); the area is selected while its sheet is shown. Read-only gets a notice, a paste while one runs or a write saves is dropped. Optional `tableExpandFor(area)`: a runner when the pasted block starts just below or right of an Excel table (`tableExpandForBlock`, `TableEdit.expandBlock` over the optional `EditTransport.expandTableRange`), run after the paste as its own undo step. |
| `beginCut(rect)`, `markCut(rect)`, `cancelCut()`, `CutMark`, `cutRefusalKey(message)` | Cut: `beginCut` ends the cut before it and answers a function that marks the cells once the grid's own copy of exactly them is made (`cutMark`); the next paste of that copy in the same file (`isSameFile`) moves it once to the selection's top-left (`cutFrom`); any other paste (values only too, as in Excel), another clipboard or file drops it; `cut refused [size \| table \| array \| sheet]` gets its notice. |
| `readClipboardApi(clipboard)`, `ClipboardApi`, `ClipboardData`, `PasteNoticeKey`, `EditWriter` | The async Clipboard API read (`read()` for HTML and text, else `readText()`, null when refused), for the host's `readClipboard`; the flow's notice keys. |
| `createFillHandle(options)`, `FillHandle`, `FillHandleOptions`, `FillHandleState`, `FillPointer`, `FillGeometry`, `FillAxis` | `pointerDown` on the handle (main button, while `canFill`), then the window's `pointerMove` (one direction, the larger one, clamped to the view), `key` and `blur` (Ctrl/⌥ toggles series and copy at once and re-previews), `pointerUp` (fills; the modifiers held now decide), `cancel`. `doubleClick` fills down beside the data of the left (else right) column. One undo step: undo reverts the fill's revision (or writes the old cells back), redo writes the filled cells. |
| `fillTarget(src, row, col)`, `fillHandleBox(geo, view, sel, canFill)`, `fillPreviewBoxes(geo, view, target)`, `fillTipAt(boxes, tip, modeLabel)`, `FillTip`, `FILL_HANDLE_PX`, `fillDownEnd(src, colCount, lastRow, has)` | The drag's range, the handle's box at the selection's corner (null out of view), the outline, the tooltip past it with the mode's label where toggling changes the result, and the double-click's last row (Excel's rule: left neighbour column, else right, down its contiguous run, bounded by the used range). `fillTableBound(tables, src, bound)` and the optional `tables` option: inside an Excel table the double-click fills no further than the table's last data row. |
| `autoScrollStep(x, y, edges)`, `autoScrollSpeed(distance)`, `scrollEdges(geo, view)`, `clampScroll(step, view, maxLeft, maxTop)`, `ScrollEdges`, `AUTOSCROLL_TICK_MS`, `AUTOSCROLL_MIN_PX`, `AUTOSCROLL_MAX_PX` | Autoscroll while a fill or selection drag is past the grid's edge, as math (the host keeps the timer and the DOM): every tick the host scrolls by the step (clamped to the content) and replays the last pointer move. The speed grows faster than the distance past the edge, up to a cap; the edges sit below the headers and the frozen panes. |
| `createCellOverlay()`, `CellOverlay`, `optimisticCell(base, row, col, input)` | Values being written shown over a `CellSource` until the reload that holds them (`add` returns the history's `EditPreview`; `shown(seq, version)` after each load, `wrap(source)`, `clear`): numbers right, TRUE/FALSE centred, text left, a line break wraps, a formula keeps the tile's value. |

The paste wire types are `SpreadsheetPasteResult` and `SpreadsheetCutSource`; the fill's are
`SheetRange`, `RawCell`, `SpreadsheetFillResult`, `SpreadsheetFillPreview` and
`SpreadsheetPutResult`.

#### Resize and structure

Resize and structure, for a host that wires the header boundaries and the row/column insert and
delete. The resize flow takes a `ResizeTransport` (`resize` and `revertOwnerEdit`) and the
structure edits a `StructureTransport` (`changeStructure` and `revertOwnerEdit`), both optional
members of `EditTransport`, plus an `EditWriter`. The geometry is structural
(`ResizeGeometry`: a `SheetGeometry` fits). State is plain data announced through `onChange`;
the pointer listeners, the cursor, labels and the dialog stay with the host.

| Export | What |
|---|---|
| `createResizeFlow(options)`, `ResizeFlow`, `ResizeFlowOptions`, `ResizeFlowState`, `ResizeDrag`, `ResizeGrid`, `ResizePointer`, `RESIZE_DRAG_SLOP_PX`, `AUTOFIT_ROW_LIMIT`, `IDLE_POLL_MS` | `hover`/`leave` set the cursor through `setCursor`; `pointerDown` on a boundary (main button, while `canResize`) consumes the press, then the window's `pointerMove` (past a 2 px slop) and `pointerUp` (writes the size); `doubleClick` fits (column: widest shown text over the first `AUTOFIT_ROW_LIMIT` rows, tiles loaded on the way; row: automatic height; a column without text, hidden or widened: the default width, as Excel). Whole selected columns (rows) are sized together; 0 hides. With the whole sheet selected and the optional `transport.resizeDefault` (op `set_default_size`), a drag sets the sheet's default row height or column width instead, as Excel does (painted through the optional `grid.previewDefault`; one undo step reverting its revision). New sizes are painted at once (`grid.previewSizes`); a resize during another write joins the next one (one undo step per write). Undo reverts the write's revision, or writes the old sizes when a later write of ours changed the file; redo writes them again. `replay` is the history's `replayResize`; `disable` and `cancel` end a drag. |
| `resizeGuide(drag, mdw, label)`, `ResizeGuide` | The guide line and its tooltip (width in characters or height in points, two decimals, and pixels) worded by the host. |
| `boundaryAt(geo, view, x, y)`, `Boundary`, `ResizeAxis`, `ResizeGeometry`, `ResizeAxisLike`, `GRIP_PX`, `HIDDEN_GRIP_PX` | The header boundary under a view point: a column's right or a row's bottom edge within 3 px; the hidden one after a double divider (and hidden column A / row 1 at the header edge, unscrolled); nothing under a frozen pane. |
| `dragSize`, `colChars`, `storedColWidth`, `rowPoints`, `MAX_COL_PX`, `MAX_ROW_PX` | Excel's units: 64 px is 8.43 characters stored as 9.140625; 20 px is 15 pt; both paint back as the same pixels through `colWidthPx`/`rowHeightPx`. |
| `resizeTargets(axis, index, sel, geo)`, `MAX_RESIZE` | Every selected whole column (row) when the dragged one is among them (hidden rows/columns at either end still count as whole), else the one dragged. |
| `autofitColPx(o)`, `shownText(ref, showFormulas)` | Excel's AutoFit width of a column: the widest line of shown text (formula view: the formula), glyphs snapped, plus padding, gridline and indent; merged and rotated cells left out; null without text. |
| `overlayRuns(runs, sizes)`, `withSizes(layout, cols, rows)` | A layout with new sizes laid over its runs, for painting before the reload. |
| `createStructureEdit(options)`, `StructureEdit`, `StructureEditOptions`, `StructureEditState`, `StructureDialog`, `StructureNoticeKey` | `menu()` entries for the selection; `run(change)` (one write, a notice with the change, one undo step reverting the revision, redo runs it again); `handleKey(e)`: ⌘⇧= / Ctrl++ insert, ⌘- delete, at once on whole rows or columns, else Excel's Insert / Delete dialog (`openDialog(action)` from a menu, `dialogOptions()`, `setDialogChoice`, `confirm(choice?)`, `cancel`): shift cells right/down (insert) or left/up (delete) through `shiftCells(range, shift)` when the transport has `shiftCells`, or entire rows / columns; read-only gets `canvas_edit_busy_notice`. A refused shift gets its notice (`shiftRefusalKey`). |
| `structureDialogOptions(action, shift?)`, `defaultStructureChoice(action, rect, shift?)`, `choiceShift(choice)`, `shiftRefusalKey(message)`, `StructureChoice`, `StructureChoiceKey`, `StructureDialogOption`, `CellShiftChange`, `ShiftRefusalKey`, `CellShift` | The dialog's options in Excel's order (labels as keys), the one it starts on (a selection taller than wide shifts sideways, any other vertically), a choice's shift, and the notice of the engine's refusal (a table the band only partly holds, pivot table, array or spill, merge, a rule range the band cuts, data pushed off the sheet, a picture, shape or chart the band would cut). |
| `wholeOf(rect, geo?)`, `SHEET_ROWS`, `SHEET_COLS`, `changeFor(rect, axis, action, after?)`, `structureMenu(rect, geo?)`, `structureKeyAction(e)`, `structureWhatKey(axis, n)`, `StructureChange`, `StructureMenuEntry`, `StructureMenuKey`, `StructureWhatKey`, `StructureKey` | The pure rules: whole rows/columns of a selection, as Excel reads it: whole columns only when it spans every row of the sheet (1..1048576, a column header), whole rows only when it spans every column (A..XFD, a row header); a range that merely reaches the last used row or column is cells (the shift dialog). Hosts select from headers to `SHEET_ROWS - 1` / `SHEET_COLS - 1`; the change for it, the entries (row headers: rows'; column headers: columns'; cells: all six, labels as keys), the key mapping. |

The wire types are `SpreadsheetColSize`, `SpreadsheetRowSize`, `SpreadsheetResizeResult`,
`StructureAxis`, `StructureAction` and `SpreadsheetStructureResult`.

#### Cell actions

Cell actions, for a host that wires the cell menu's Clear contents, Comment and Link. They take a
`CellActionsTransport` (`readNotes`, `editNote`, `clearContents` and `revertOwnerEdit`, optional
members of `EditTransport`) plus an `EditWriter`. The notes, the open box and the hovered cell
are plain state announced through `onChange`; labels and notices are keys; the host calls
`refresh()` when the file, its version or the sheet changes, and opens web addresses itself.

| Export | What |
|---|---|
| `createCellActions(options)`, `CellActions`, `CellActionsOptions`, `CellActionsState`, `CellNoteDialog`, `CellNoteTyped`, `CellWaiting`, `CellActionNoticeKey`, `CellActionTarget` | `clearContents()` empties every selected range (values and formulas; formats, notes, links and validation stay); `openComment`/`saveComment` (empty text deletes)/`deleteComment`/`sendReply`/`setResolved(done)` for the note on the active cell; `openLinkBox`/`saveLink` (an address that is neither a web address nor a place keeps the box open)/`removeLink`. `typing(fields)` after every input keeps what is typed for one cell while the box shows another, and leaves the box open when a write covers only one of its fields; `close` drops the box's text, `forget` that of every cell. `waiting()` and `onWaiting(fn)` give a host the text of all cells to keep, `restore(list)` puts it back. An entry says what it was typed for (`sheet`, `row`, `col`, the file's `version` by `fileVersion`, and `was`, what stood there): it is in its box again only when all of it fits. After another writer's change, or when this session moved the cells, a note that stands in the sheet exactly once is followed to its cell; every other text goes to `onLost(fn)`, for the host to offer it to be copied. Call `check()` when cells were moved, a sheet renamed or a version came. Notes that cannot be read are never saved over (`canvas_notes_unread`). One write and one undo step each: undo reverts the write's revision, redo writes again. Read-only gets `canvas_edit_busy_notice`; `refusal` (e.g. `binaryEditOff`) refuses a note or link before the box opens. `click(e, cell)` follows a link on ⌘/Ctrl-click (`openUrl` or `jump`); `setHover`; `action(id, comment)` calls the host's `onAction` (asking about a note, its history). |
| `menu()`, `CellActionMenuEntry`, `CellActionMenuKey`, `handleKey(e)`, `cellActionKey(e, sel)`, `CellActionKey`, `CellActionClick` | The entries (labels follow the active cell's note and link; a binary refusal greys one out with `off` as its hint); ⌘K opens the link box, Delete clears a multi-cell selection: every selected range, as one undo step (`cellActionKey` takes one range or all of them). |
| `noteCorners(geo, view, notes)`, `notePopover(geo, view, state, editing, active)`, `NoteGeometry`, `NoteCorner`, `NotePopover` | The red corners on screen (`agent` when an agent wrote the note or a reply, `done` muted when resolved) and the popover's note: under the pointer, else on the active cell, over its merge; none while a box or an editor is open. |
| `commentAt`, `linkAt`, `linkTarget`, `LinkTarget`, `threadText` | The note on a cell, the link whose range holds it, where a link goes (a web address or a place), a thread as quoted lines. |
| `linkFromInput(text, sheet)`, `inputFromLink`, `parseLocation`, `lettersToCol`, `LinkInput` | What the Link box holds read as a link: a web or mail address, a bare host with `https://`, `Sheet2!A1` or a bare `B7` on the current sheet; a stored place read back as a sheet and 0-based cell. |
| `binaryEditOff(fileName, edit)`, `BinaryEdit`, `BinaryEditOffKey` | Edits a binary workbook refuses before writing (`.xls`: hide, tab colour, note, link; `.xlsb`: hide, tab colour), with the reason's key and `{ ext }`. |

The wire types are `SpreadsheetNoteEdit`, `SpreadsheetCellComment`, `SpreadsheetNoteReply`,
`SpreadsheetCellLink` and `SpreadsheetSheetNotes`; writes answer a `SpreadsheetStructureResult`.

#### Sort and filter

Sort and filter, for a host that wires the grid's sort (A→Z, Z→A, "Sort…") and AutoFilter. The
sort takes a `SortTransport` (`planSort`, `sort` and `revertOwnerEdit`; `sortLevels` for several columns) and the AutoFilter an
`AutoFilterTransport` (`readFilters`, `readFilterValues`, `filter` and `revertOwnerEdit`), optional
members of `EditTransport`, plus an `EditWriter`. The dialog, the filters and the open popover
are plain state announced through `onChange`; labels and notices are keys; the host calls the
filter's `refresh()` when the file, its version, the sheet or editability changes; the popover's
DOM, the format bar controls and translations stay with the host.

| Export | What |
|---|---|
| `createSortRange(options)`, `SortRange`, `SortRangeOptions`, `SortRangeState`, `SortSpec`, `SortKey`, `SortChoice`, `MAX_SORT_KEYS`, `SortDialog`, `SortNoticeKey`, `SortMenuEntry`, `SortMenuKey` | `plan()` asks the host for the block (the selection, or the active cell's current region, and whether its first row looks like headers; `canvas_sort_nothing` when there is none); `quick(descending)` sorts it by the active cell's column, with the grid marked as saving (`setSaving`, e.g. `EditHistory.setSaving`) while it plans so nothing interleaves; `custom()` opens the "Sort…" dialog, `confirm(choice)` sorts with its column, order and header choice, `cancel()`; `run(spec)` writes one sort and records one undo step (undo reverts the revision, redo sorts again), or none when the host answers the version it was sent: the rows were in order and nothing was written (`canvas_sort_in_order`); `refused(message)` is the writer's refusal hook; `menu()` gives the three entries. Read-only gets `canvas_edit_busy_notice`. |
| `sortFilterRefusalKey(message)`, `SortFilterRefusalKey`, `sortKeyCol(range, col)`, `sortedRows(spec)` | The key of a host refusal (`sort refused [merged]`, `[table]`, `[array]`, `[empty]`; `filter refused [table]`, `[empty]`), the key column kept inside the block, the rows a sort moves. |
| `createAutoFilter(options)`, `AutoFilter`, `AutoFilterOptions`, `AutoFilterModelState`, `FilterPopoverState`, `AutoFilterNoticeKey`, `AutoFilterMenuEntry`, `AutoFilterMenuKey` | `refresh()` reads the sheet's filters (a late answer is dropped; the popover of a column that is gone closes); `toggle()` turns the active cell's Excel table filter, else the sheet's, on or off (the notice follows the state the file has after the write); `openFor(button)` opens a column's popover and loads its values and ticks (again: closes); `apply(values, blank, all)` (all ticked clears a filtered column), `applyRule(rule)`, `clear()`, `sortBy(descending)` (through the sort's `run`, header kept), `close()`; `handleKey(e)` for Ctrl+Shift+L / ⌘⇧L; `menu()`; `dispose()`. One write and one undo step per change. With the optional `tables` option (the layout's tables), an editable file shows the buttons of tables with `autoFilter` before the read lands; their popover reads the filters first. |
| `activeFilters`, `filterTarget`, `filterCount`, `filterButtons(geo, view, filters)`, `filterChecks(values, column)`, `filterKey`, `isFilterToggleKey`, `layoutTableFilters(tables)`, `LayoutFilterTable`, `ActiveFilter`, `FilterTarget`, `FilterButton`, `FilterGeometry`, `AutoFilterKey` | The pure rules: the filters that are on, the toggle's target, the ▾ buttons on screen (one per header cell wider than 4 px, a funnel on filtered columns), what the popover ticks, the key. |
| `filterRuleDraft(kind, column)`, `filterRuleOf(kind, draft)`, `dateToSerial`, `serialToDate`, `FILTER_NUMBER_OPS`, `FILTER_DATE_OPS`, `FILTER_NUMBER_MODES`, `FILTER_DATE_MODES`, `FilterRuleKind`, `FilterRuleDraft`, `FilterCondDraft`, `FilterModeOption`, `FilterRuleLabelKey` | The number and date rule form as pure state: a draft from the column's rule, and the rule it writes (one or two conditions, top 10, an average or a date bucket); dates typed `yyyy-mm-dd`, written as 1900-system serials. |

The wire types are `SortPlan`, `SheetFiltersState`, `SheetTableState`, `AutoFilterState`,
`FilterColumn`, `FilterRule`, `CustomFilters`, `CustomCond`, `CustomOp`, `Top10`,
`DynamicFilter`, `FilterValues`, `FilterColumnKind` and `FilterAction`; writes answer a
`SpreadsheetStructureResult`.

#### Edit ops and validation

Edit ops and validation, for a host that wires the grid's paste, row/column structure and format
bar keys and menu, and list data validation. `createEditOps` routes a key to the piece that owns
it (the host's paste flow, structure edits and format bar, each with its own `handleKey`) and
builds the right-click entries; `createListValidation` takes a `ListValidationTransport`
(`readValidationList`, an optional member of `EditTransport`, and optionally `listAccepts`, the
whole-source check of a value typed into a cell whose list is `truncated`) and keeps the active cell's rule,
the open list and its highlighted item as plain state announced through `onChange`. The host
calls `refresh()` when the active cell, the sheet, the file version or editability changes,
and draws the ▾ button and the list while `hasList()`. A rule that hides the in-cell arrow
(`arrowHidden`, Excel's `showDropDown="1"`) offers no button or list, but `allows` checks
typed values against it as Excel does.

| Export | What |
|---|---|
| `createEditOps(options)`, `EditOps`, `EditOpsOptions`, `EditOpsMenuEntry`, `EditOpsMenuKey`, `EditOpsFormatAction`, `EditOpsNumberPreset`, `EDIT_OPS_CURRENCY_CODES` | `handleKey(e)`: Esc drops the cut mark (and the format painter) and goes on; ⌘V / ⌘⇧V go to the paste flow with the default left for the `paste` event; ⌘⇧= / ⌘+ / ⌘- go to the structure edits (default prevented when handled); ⌘B / ⌘I / ⌘U and ⌘⇧! # $ % go to the format bar. `menu(structure)`: paste, paste values, the host's structure entries, then `formatMenu(disabled)` (number formats, two currency codes, bold, italic and underline ticked from the active cell, merge, unmerge, clear formats); none when the file is not editable, disabled while read-only. |
| `editOpsKeyAction(e)`, `EditOpsKeyAction`, `EditOpsKey`, `formatKeyAction(e)`, `EditOpsNumberKey`, `editOpsShortcut(action, mac)`, `canCut(state)` | The pure rules: which operation a key is (Ctrl and ⌘ alike), the format bar's key (shifted digits by `key` or `code`), a shortcut's label (`⌘⇧V` or `Ctrl+Shift+V`), and whether a cut may be marked (editable, writable, no editor open). |
| `createListValidation(options)`, `ListValidation`, `ListValidationOptions`, `ListValidationState`, `ListValidationKey`, `ListPickMove`, `ListConfirm`, `ListConfirmAnswer`, `VALIDATION_CACHE_LIMIT` | `refresh()` reads the active cell's rule (the list closes and the previous rule is dropped first; a late answer is dropped); `hasList()`; `show()` opens on the cell's value, `toggle()`, `close()`, `setIndex(i)`, `move(delta)`, `pick(i, move?)` writes the item's underlying value (a date as its number) and moves; `handleKey(e)`: Alt+↓ opens, then ↑ ↓ Home End PageUp PageDown, Enter picks, Esc closes, Tab picks and moves right (Shift+Tab left), typing closes; `allows(sheet, row, col, value)` is the cell editor's `validate`: a value outside the list, or an empty one when `allowBlank` is false, is refused by `stop` with the rule's message or `defaultMessage()`; with a host `confirm` every style asks Excel's dialog (stop Retry / Cancel, warning Yes / No / Cancel, information OK / Cancel; `"cancel"` closes the editor unwritten), without it `warning` / `information` write with a note; no `showErrorMessage` accepts anything. Rules are cached per file version (at most 400 cells); a failed read is no rule. |
| `listVerdict(rule, value)`, `ListVerdict`, `listIndexOf(rule, text)`, `editorPickWrite(editor, busy)`, `ListPickNoticeKey` | The verdict on a typed value (empty, formulas, any-case matches, underlying values and truncated lists pass), the item a list opens on, and a `write` that types the pick through the cell editor (`canvas_edit_busy_notice` when it cannot open). |
| `settleTruncated(rule, value, accepts)` | A `truncated` rule settled for a typed value missing from its offered items: `accepts` (the host's `listAccepts`, a whole-source check) says it is in the source (null: nothing to check) or not (the rule without the mark, so `listVerdict` judges it outside); without `accepts`, or when it fails, the rule as it is. |

The wire type is `SpreadsheetValidationList`.

#### Cell format

Cell format, for a host that draws a spreadsheet format bar. The rules are data and pure
functions: the presets a bar offers with label keys and icons, which number entry a cell's
format is, the `FormatAction` a picked control asks for and the readout patched at once for
it. `createCellFormat` takes a `CellFormatTransport` (`readCellFormat`, `format`,
`previewNumberFormat`, all optional members of `EditTransport`, plus `revertOwnerEdit`) and the
host's writer, and keeps the active cell's format, the armed format painter and the custom
code dialog as plain state announced through `onChange`. The host calls `schedule()` when the
active cell, the sheet or the file version changes, builds its own controls from the rules
and the state, and gives `onPointerUp` for the painter.

| Export | What |
|---|---|
| `createCellFormat(options)`, `CellFormat`, `CellFormatOptions`, `CellFormatState`, `CellFormatNoticeKey`, `CELL_FORMAT_READ_DELAY_MS` | `schedule()` reads the active cell's format after a short delay (restarted by each call; a late answer is dropped, a failed read keeps the last readout), `refresh()` reads now; `apply(action)` patches the readout at once and writes every selected area as one owner edit with one undo step (revert the revision; redo writes again), the readout goes back when the write is refused; `run(id, value)`: `painter` arms or lets go (`value` `"lock"`, a double-click: it stays on across pastes until Esc or another click; a release on the painter's own button pastes nothing), `number`/`date` with `custom` opens the code dialog, any other id is `cellFormatAction`; `handleKey(e)`: ⌘B / ⌘I / ⌘U, ⌘⇧! # $ % (`formatKeyAction`; while read-only taken and refused with the busy notice, nothing written), Esc lets the painter go and is not handled; `openCustom(seed)`, `closeCustom()`, `previewCode(code)`, `applyCustom(code)`; `visible()`, `disabled()`, `canEdit()`, `disarm()`, `dispose()`. |
| `cellFormatAction(id, value, format)`, `patchedCellFormat(format, action)` | The action of a control (`font`, `size`, `bold` `italic` `underline` `strike` `wrap`, `fontColor`, `fill`, `align`, `valign`, `merge`, `borders`, `number`/`date`, `thousands`, `decimalsUp`/`decimalsDown`, `cellStyle`, `clear`) against the readout, and the readout after an action. |
| `NUMBER_PRESETS`, `NUMBER_CODES`, `NUMBER_CODE_PREFIX`, `DATE_CODES`, `DATE_SEED`, `shortDateCode(locale)`, `CUSTOM_NUMBER`, `numberEntry(format)`, `numberKindOf(preset)`, `sameNumberCode(a, b)`, `numberCodeProblem(code)` | Number formats: the presets, the code entries (`code:#,##0`), the date and time codes with English and Vietnamese samples, the date dialog's starting code on a non-date cell (the `dateSeed` option, else the locale's short date: `m/d/yyyy` for `en`, `dd/mm/yyyy` for `vi`), which entry a cell's format is (codes first, accounting by decimals, null for a custom code), and why a typed code would be refused (`empty`, an open `quote`). |
| `BORDER_PRESETS`, `H_ALIGNS`, `V_ALIGNS`, `hAlignIcon(h)`, `vAlignIcon(v)`, `cellStyleLabelKey(style)`, `CELL_FORMAT_DEFAULTS`, `CellFormatLabelKey` | Borders and alignments with icons and label keys, the built-in cell styles' label keys, and Excel's defaults before the first readout. |

The wire types are `FormatAction`, `FormatStyle`, `BorderPreset`, `NumberPreset`,
`NumberKind`, `SpreadsheetCellFormat`, `CellStyleChoice`, `SpreadsheetFormatResult` and
`SpreadsheetNumberPreview`.

#### Find and replace

Find and replace, for a host that draws a find box and a replace row over a grid that never
filters rows. `createCellFind` keeps the query, the matches (row-major, from the host's
search: one search in flight, typing meanwhile searches only the latest query) and the current
match; `next()`/`prev()` wait for the answer and jump from the active cell, wrapping.
`findSearch` makes that search over a `FindTransport` (`find`, an optional member of
`EditTransport`). `createCellReplace` takes a `ReplaceTransport` (`replaceFind`, `replace`,
`revertOwnerEdit`), the host's writer and find: while its row is open find's search goes
through `replaceFind` with the options, and each replace is one owner edit with one undo step.
The host keeps the focus and its DOM, and paints `marks()` with the grid painter's find
highlights.

| Export | What |
|---|---|
| `createCellFind(options)`, `CellFind`, `CellFindOptions`, `CellFindState`, `FindAnswer`, `FindPageAnswer`, `FindKey`, `FindBoxKey`, `FindMarks` | `setQuery(q)` (no current match, a search), `rescope()` when the sheet, the file version or the options change, `refresh()`, `next()`/`prev()`, `setIndex(i)`, `open(text)` (shows the bar; a menu's text replaces the query; the host focuses its box), `close()` (clears, `onClose`, `focusGrid`), `handleKey(e)`: Enter / Shift+Enter jump, Escape closes, the replace key calls `onReplace`, ⌘F / Ctrl+F calls `selectInput`; `marks()` and `total()` ("N+" when capped, or while pages are left). The host searches with `search(q)` (all at once) or `searchPage(q, from, signal)` (the crate's `sheet_find_page`: `from` null for the first page, else the last page's `next`): the first page shows at once, `next()`/`prev()` past the hits loaded fetch the next pages (`prev()` from the first hit loads them all to wrap), `more()` fetches one, and a new query, scope or `close()` aborts the page in flight. |
| `findSearch(transport, options)`, `findAnswerOf(result)`, `cellsOfFlat(flat)`, `findJumpIndex(list, active, current, dir)`, `findTotalText(n, truncated)`, `isReplaceKey(e)` | The host search (nothing without a file; no sheet name searches the first sheet), the flat `[row, col, …]` as cells, the jump rule, the count text, and the replace key (Ctrl+H, or ⇧⌘H on macOS where ⌘H hides the app). |
| `createCellReplace(options)`, `CellReplace`, `CellReplaceOptions`, `CellReplaceState`, `ReplaceFindPort`, `ReplaceStatus`, `ReplaceStatusKey` | `show()`/`close()`, `setReplacement(text)`, `setOptions(patch)`, `key()` (find's part of the scope), `search(q)` (find's search while open; keeps the scope's `total`), `replaceOne()` (the active cell when it is a match, then the next match), `replaceAll()` (every match, one revision), `handleKey(e, focusGrid)` (Enter / Shift+Enter, Escape closes the bar), `canEdit()`; the status is a key with params. |
| `REPLACE_CAP`, `REPLACE_DEFAULT_OPTIONS`, `replaceStatusOf(result, cap)`, `replaceOptionsKey(options)`, `replaceScopeKey(state)` | The default cap of cells one replace-all writes (10,000, the host's limit on one owner write; a host with another limit passes the `cap` option), the opening options (formulas, the sheet), the status of a write, and the option keys. |

The wire types are `SpreadsheetFindResult`, `SpreadsheetFindOptions` (the crate's
`FindOptions` JSON: `caseSensitive`, `wholeCell`, `threads`, `lookIn`, `forReplace`),
`FindLookIn` (`"values"`, `"formulas"`, or `"both"`: the shown text or the formula in one
search, each cell once; not with `forReplace`),
`SpreadsheetFindPage`, `SpreadsheetWorkbookFindPage`, `ReplaceOptions`, `ReplaceLookIn`,
`ReplaceWithin`, `ReplaceMatches` and `ReplaceResult`.

#### Freeze panes and drawings

Freeze panes and drawings, for a host that offers freeze entries in its cell menu and lets the
owner select, move, resize and delete the pictures, shapes and charts over its grid.
`createFreezePanes` takes a `FreezeTransport` (`freeze`, an optional member of
`EditTransport`, plus `revertOwnerEdit`) and the host's writer: each freeze is one owner edit
with one undo step, and a file it cannot write gets the freeze in the view only
(`createFrozenView`, which the host's grid reads over the file's freeze). `createDrawingEdit`
takes a `DrawingTransport` (`moveDrawing`, `deleteDrawing`, `revertOwnerEdit`): the host
forwards presses, pointer moves (view px) and keys, and paints `selected` and `ghost` (the
object at the box a drag or nudge gives). The geometry is pure and structural: any sheet
geometry with the two axes, header sizes and paint regions fits (`DrawingGeometry`), and any
drawing with an anchor index, a corner and a size (`DrawingObject`).

| Export | What |
|---|---|
| `createFreezePanes(options)`, `FreezePanes`, `FreezePanesOptions`, `FreezeNoticeKey`, `FrozenViewPort` | `menu()` (the entries for the active cell), `run(action)`, `apply(rows, cols)` (`0, 0` unfreezes): written as one owner edit (undo reverts the revision, redo writes again; the sheet's view-only choice is dropped), or, when the file is not editable, read-only or just refused as busy, kept in the view with `canvas_freeze_view_only`; `freezeAtActive()`, `freezeFirstRow()`, `freezeFirstCol()`, `unfreeze()`, `current()` (the view-only choice over the file's). Nothing happens with no sheet, an editor open or a write in flight. |
| `createNumberText(options)`, `NumberTextEdit`, `NumberTextOptions`, `NumberTextTransport`, `NumberTextAction`, `holdsNumberText(ranges, cellAt)` | Numbers stored as text: `menu()` (for a selection that holds one among its first 2,000 cells: convert to numbers, and ignore unless `canIgnore` says no), `run(action, ranges?, at?)`. One owner edit and one undo step each. |
| `createHideLines(options)`, `HideLines`, `HideLinesOptions`, `HideLinesTransport`, `hideLinesMenu(r, geo)`, `hideLinesKey(e)`, `showChange(r, axis, geo)`, `isFilteredRowsRefusal(message)`, `LinesChange` | Hide and show rows and columns: `menu()` (on whole rows or columns: hide, and unhide when hidden ones are among them; the first ones of a sheet from the first visible one), `run(change, at?)`, `handleKey(e)` (Ctrl+9 rows, Ctrl+0 columns, with Shift to show). One owner edit and one undo step each. The whole sheet is never hidden. |
| `createFrozenView(sheetName)`, `FrozenView`, `FrozenViewState`, `FrozenSplit` | The view-only choices per sheet as plain state with `onChange`: `frozenView()` (`undefined`: the file's freeze applies, `null`: unfrozen), `set`, `drop`, `forget`. |
| `freezeMenu(active, current)`, `FreezeMenuEntry`, `FreezeMenuKey`, `FreezeAction`, `freezeSplitOf(action, active)`, `viewOnlyFreeze(state, sheet)`, `shownFreeze(view, file)` | The rules: freeze at the active cell (off on A1), the top row, the first column, and unfreeze while a freeze is shown, with label keys and icons; the split of each; the freeze shown. |
| `createDrawingEdit(options)`, `DrawingEdit`, `DrawingEditOptions`, `DrawingEditState`, `DrawingNoticeKey`, `DRAWING_DRAG_PX`, `DRAWING_NUDGE_MS` | `press(x, y)` (a handle of the selected object resizes, an object is selected and may be dragged), `pick(x, y)` (selects only), `move(at, { shift, alt })`, `up()` (a drag of 3 px or more writes the new place), `nudgeBy(dx, dy)` (one write per burst within 500 ms), `remove()` (`canvas_deleted` with `{ what }`), `handleKey(e)`: Delete / Backspace, the arrows (10 px with ⇧), Escape; `place(c, box)`, `clear()`, `dragging()`, `canEdit()`, `dispose()`. Each write is one owner edit with one undo step; an object with a negative anchor is selected but not edited. |
| `paintDrawingSelection(ctx, geo, view, selected, ghost?, style?)`, `handleRects`, `DRAWING_HANDLES`, `DRAWING_HANDLE_PX`, `DEFAULT_DRAWING_SELECTION_STYLE`, `DrawingSelectionStyle` | Paints the selected object's outline and eight handles in every pane it crosses (frozen panes too), and during a drag or nudge the dashed box it gives (`ghost`), so the host paints nothing itself. |
| `createDrawingPointer({ edit, rect, zoom?, repaint?, onLink?, followLinks? })`, `DrawingPointer`, `DrawingPointerEvent`, `DrawingLinkDetail`, `drawingCursor(geo, view, charts, selected, x, y, { links? })`, `handleCursor(h)`, `viewPointOf(clientX, clientY, rect, zoom)` | Forwards pointer and key events to a `DrawingEdit`: client points become view points at the grid zoom, `down` selects (primary button), `move` drags or answers the cursor (a resize arrow over a handle, `pointer` over a linked object, `move` over an object), `up` writes the gesture, `key` nudges, deletes or lets go. With `onLink`, a press without Ctrl/⌘ on a linked object other than the selected one calls `onLink({ link, drawing })` instead of selecting it; Ctrl/⌘ + press selects it (then it moves like any object); `followLinks()` false turns this off for the moment. `DrawingEdit.linkAt(x, y)` answers which link a press would follow. |
| `createChartEdit({ transport, writer, sheetName, canEdit })`, `ChartEdit`, `CHART_TYPE_NAMES`, `chartEditOp(sheet, anchor, edit)`, `ChartEditRequest`, `ChartEditTransport`, `ChartTypeName`, `ChartLegendPosition` | Edits of a chart on the sheet (`GridChart.anchor`): `setTitle`, `setType`, `setSeriesRange`, `setLegend`, `setAxisTitle`, each one owner edit with one undo step through the optional `EditTransport.editChart`; the host runs `chartEditOp(...)`, the crate op (`set_chart_title`, `set_chart_type`, `set_chart_series_range`, `set_chart_legend`, `set_axis_title`). |
| `drawingAt(geo, view, charts, x, y)`, `drawingLinkAt(geo, view, charts, x, y)` (the topmost drawing's `{ drawing, link }`, null when it has none), `handleAt(geo, view, c, x, y)`, `drawingOrigin(geo, reg, c)`, `sheetBox(geo, c)`, `dragBox(geo, start, handle, dx, dy, keys)`, `placementOf(geo, box)`, `placedAt(geo, c, box)`, `cellPointAt(geo, x, y)`, `snapToCellEdge(axis, px)`, `drawingKeyAction(e)`, `isDrawingDrag(dx, dy)`, `drawingLabel(c)` | The geometry and rules: the topmost object under a point (frozen regions first), the handle under it (within 5 px), a drag's box (⇧ keeps the aspect ratio on a corner, ⌥ snaps to cell edges, at least 8 px, never left of A or above row 1), the anchor corners of a box, the keys. Types `DrawingGeometry`, `DrawingAxis`, `DrawingRegion`, `DrawingBox`, `DrawingObject`, `SheetBox`, `Handle`, `DragKeys`, `DrawingKey`, `DrawingKeyAction`. |

The wire types are `DrawingPlacement` (with `SheetCellPoint`); writes answer a
`SpreadsheetStructureResult`.

#### Pivot tables

Pivot tables, for a host whose engine lists, refreshes, creates and edits pivots of an
`.xlsx`/`.xlsm` file. Each core takes its narrow transport and the host's writer, keeps plain
state announced through `onChange`, and gives menu entries with label keys and icons; a write
is one owner edit with one undo step (undo reverts the revision, redo writes again). A refused
write shows the host's own reason (`canvas_pivot_refused` with `{ reason }`), read from its
`pivot_<write>_refused[code]: reason` message.

| Export | What |
|---|---|
| `createPivotRefresh(options)`, `PivotRefresh`, `PivotRefreshOptions`, `PivotRefreshState`, `PivotRefreshEntry`, `PivotFileAction`, `PivotRefreshNoticeKey` | Takes a `PivotTransport` (`listPivots`, `refreshPivot`, `revertOwnerEdit`). `load()` reads the list (only the newest answer counts; none for other formats), `atActive()`, `refresh(name \| null)` (one pivot or every pivot of the sheet), `menu()` ("refresh pivot" inside a pivot, off with the host's `reason` when it cannot be refreshed), `fileAction()` ("refresh all" for the sheet, or null without pivots). |
| `createPivotCreate(options)`, `PivotCreate`, `PivotCreateOptions`, `PivotCreateState`, `PivotCreateDialog`, `PivotChoice`, `PivotAgg`, `PivotDateGroup`, `PivotCreateEntry`, `PivotCreateNoticeKey` | Takes a `PivotCreateTransport` (`planSort`, `createPivot`, `revertOwnerEdit`). `open()` plans the block around the selection and opens the dialog (its header names trimmed; a block without data rows says `canvas_pivot_create_nothing`), `confirm(choice)` creates the pivot, shows its sheet and may open the field panel (undo shows the source sheet again), `cancel()`, `menu()`. |
| `createPivotFields(options)`, `PivotFields`, `PivotFieldsOptions`, `PivotFieldsState`, `PivotFieldsEntry`, `PivotFieldsNoticeKey`, `PIVOT_FIELDS_DEBOUNCE_MS` | Takes a `PivotFieldsTransport` (`pivotPanel`, `editPivot`, `revertOwnerEdit`). `open(sheet, name)`, `close()`, `change(fn)` (written 300 ms after the last change; changes during a write are written after it), `apply()`, `setDeferred(on)` (hold changes until `apply`), `menu()`. A refusal puts the panel back on the saved pivot. Timers are injectable. |
| `pivotFieldModel` (`stateOf`, `toggleField`, `addTo`, `moveChip`, `nudge`, `removeAt`, `setAgg`, `setFormat`, `setGroup`, `toEditInput`, `sameState`, `chipField`, `isUsed`, `zoneLength`, `ZONES`, `AGGS`), `PivotFieldState`, `PivotZone`, `PivotChipAt`, `PivotFieldKind` | The panel's moves on plain data: four zones (filters, columns, rows, values), a field on one axis zone at most, a value field repeatable with another aggregate; `toEditInput` names a group `Field:unit` and asks to remove a saved group with `{ field, group: null }`. |
| `pivotAt(pivots, sheet, cell)`, `pivotFormat(fileName)`, `pivotMenuLabel(text, reason)`, `pivotInput(dialog, choice)`, `sheetRef(sheet)`, `pivotRangeA1(rect)`, `pivotRefusal`, `pivotCreateRefusal`, `pivotEditRefusal`, `pivotRefusalOf(write, message)` | The rules: the pivot holding a cell, the formats with pivots, a label with the host's reason, the create input (date group on the first row field, a cell of this sheet or a new sheet), a quoted sheet prefix, and the refusal readers. |

The wire types are `PivotInfo`, `PivotList`, `PivotCreateInput`, `PivotCreateResult`,
`PivotPanel`, `PivotPanelResult`, `PivotEditInput`, `PivotAxis`, `PivotValue`, `PivotAggName`
and `SheetRect`; refresh and edit answer a `SpreadsheetStructureResult`.

#### Spill, number check and tidy

Spill, number check and tidy, for a host whose engine reads dynamic-array spills, checks stored
formula values against a recalculation and tidies bloated workbooks (`.xlsx`/`.xlsm`). Each
core takes its narrow transport, keeps plain state announced through `onChange` and leaves
labels and notices as keys; the writes are one owner edit with one undo step.

| Export | What |
|---|---|
| `createSpillGuard(options)`, `SpillGuard`, `SpillGuardOptions`, `SpillGuardState`, `SpillKey`, `SpillRect` | Takes a `SpillTransport` (`readSpills`). `load(keep)` reads the shown sheet's spills (call it per file version; `keep` for a new version of the same sheet keeps the old ranges until the answer, so a Delete meanwhile still sees them; only the newest answer counts), `at(cell)`, `handleKey(e)` (Delete on spilled cells without their anchor is refused through `clear.refuse`, as Excel refuses changing part of an array). |
| `spillAt(ranges, row, col)`, `isSpillAnchor`, `partOfSpill(ranges, selection)`, `spillBoxes(geo, view, range)`, `spilledFormulaAt(range, cell)`, `SpillGeometry` | The rules: the spill covering a cell, its anchor, a selection inside a spill without its anchor, the outline, and the anchor's formula (with `=`) for a spilled cell. |
| `createNumberCheck(options)`, `NumberCheck`, `NumberCheckOptions`, `NumberCheckState`, `NumberCheckCell`, `NumberCheckNoticeKey`, `NumberCheckTipKey` | Takes a `NumberCheckTransport` (`numberCheck`, `acceptRecalculated`, `revertOwnerEdit`). `run()` opens the bar (a failure stays closed with `canvas_numcheck_failed`), `versionChanged(v, was)` checks again while open, `close()`, `cells()`, `count()`, `unchecked()`, `marks(geo, view, tip)` (the shown sheet's, while open), `position()`, `next()`/`prev()` (across sheets through `showSheet`), `accept("current" \| "all")`, `disabled()`. |
| `sheetCellRef(cell)`, `sortSheetCells(cells, sheetNames)`, `cellMarkBoxes(geo, view, cells, tip)`, `numberCheckCells`, `numberCheckCellOf`, `numberCheckPosition`, `numberCheckTipParams`, `numberCheckFormat`, `CellMarkBox`, `SheetCellAt` | The rules: `Sheet!A1`, sheet-then-row-then-column order, corner marks of cells on screen, the selected difference, and the tip's `{ stored, fresh }` (`∅` when empty). |
| `createWorkbookTidy(options)`, `WorkbookTidy`, `WorkbookTidyOptions`, `WorkbookTidyState`, `TidyCounts`, `TidyClock`, `TidyNoticeKey` | Takes a `TidyTransport` (`tidyInfo`, `tidy`, `revertOwnerEdit`). `refresh()`, `offered()` (bloated and editable), `counts()`, `ask()` (own-format cells ticked by default from `OWN_FORMAT_DEFAULT_ON`), `setIncludeOwn(on)`, `confirm()`, `cancel()`, `progress(phase)` (the host's progress events, shown only while running), `dispose()`. |
| `TIDY_PHASES`, `TidyPhase`, `TidyProgress`, `tidyBytes(n)`, `tidyFormat(fileName)` | The host's phases in order, its progress event's shape, and the done notice's byte sizes. |

The wire types are `SpreadsheetSpillRange`, `NumberDiff`, `NumberCheckResult`,
`SpreadsheetTidyInfo` and `SpreadsheetTidyResult`; accepting answers a
`SpreadsheetStructureResult`.

#### Sheet tabs

Sheet tabs, for a host whose engine lists and changes the sheets of a workbook. The core keeps
the tab list (the file's, or the host's parsed sheets until it has loaded), checks Excel's
sheet-name rules and runs each sheet change as one owner edit with one undo step; the host's
active sheet index indexes `names()`, hidden sheets included, and a hidden sheet is never left
active.

| Export | What |
|---|---|
| `createSheetTabs(options)`, `SheetTabModel`, `SheetTabModelOptions`, `SheetTabModelState`, `SheetTabsNoticeKey`, `ParsedSheet` | Takes a `SheetTabsTransport` (`sheetTabs`, `changeSheets`, `previewSheetDelete`, `revertOwnerEdit`). `load()` (per file version; only the newest answer counts, a failure falls back to the parsed sheets), `tabs()`, `names()`, `visible()`, `hidden()` (hidden sheets only, never "very hidden"), `listed()` (visible and hidden, for a sheet list), `usesVeryHidden()`, `activeName()`, `canEdit()`, `select(name)`, `run(ops, done?, params?)`, `add()` (after the active sheet, Excel's "+"), `insertBefore(sheet?)` (before the active sheet, Excel's Shift+F11; `handleKey(e)` maps that key), `rename(sheet, to)`, `remove`, `duplicate`, `move(sheet, to)`, `hide`, `unhide` (a hidden sheet only), `setColor(sheet, color)`, `refErrorsIfDeleted(name)` (the `#REF!` a delete leaves, or the refusal), `off("hide" \| "color")` (greyed out on `.xls`/`.xlsb`). Undo reverts the revision and reads the list again; redo runs the change again. |
| `sheetNameProblem(name, others)`, `SheetNameProblem`, `SHEET_NAME_MAX`, `SHEET_NAME_FORBIDDEN` | Excel's rules: not blank, at most 31 characters (code points, as the xlsx engine counts; Excel counts UTF-16 units, so emoji differ), none of `: \ / ? * [ ]`, no apostrophe at either end, not "History", unique ignoring case. |
| `parsedSheetTabs(sheets)`, `sheetNeighbourPosition(tabs, name, dir)`, `newSheetName(names)`, `sheetTabsKeyAction(e)`, `SheetTabsKey` | The stand-in tabs of parsed sheets, the visible neighbour for "move left/right", Excel's `SheetN` name for a new sheet, and the sheet keys (Shift+F11). |

The wire types are `SheetTab`, `SheetTabState`, `SheetTabList`, `SheetOp`,
`SpreadsheetSheetsResult` and `SheetDeletePreview`. Hide never writes "very hidden"; such a
sheet is never listed or unhidden, as in Excel's Unhide dialog.

#### Partial layouts

`SheetLayoutJson` of a large sheet may be partial: `complete: false` and `rowsRead` (rows read
so far) mean `lastRow` is a lower bound and merges written after the cells are missing; tiles
of such a read lack merges, conditional formats and hyperlinks. Give the grid the next layout
with `updateLayout`: a partial one that grew keeps the tiles it has (only those the old
extent cut short are fetched again), the complete one refetches every tile while the old
ones stay painted. Absent `complete` means complete.

### Host patterns

- One IPC round trip per page: frame the page's fonts and AMBD as above and split them with
  `splitFramedPage`; keep an index → `FontUse` table on the Rust side for the font command.
- On macOS a webview's ⌘C may go to the native Edit menu: wire Edit > Copy to the focused
  viewer's `getSelectionText()` (text for `PageViewer`, TSV for `GridViewer`).
- One crate `Document` per open file behind a `Mutex`, with a `Cancel` fired on close.

See the crate's `docs/INTEGRATING.md`, "Host patterns".

Elements carry class names for styling: `amba-page-viewer` (scroll element),
`amba-page-viewer-spacer`, `amba-page` (with `data-page`), `amba-page-error`,
`amba-page-overlay`, and the highlights `amba-selection`, `amba-find-match` and
`amba-find-current`.

## Pairing and versions

This package and the `amba-office` crate ship together: the crate writes AMBT tiles and the
sheet layout JSON, this package reads them. Their wire format has its own version,
`TILE_FORMAT_VERSION` here and `amba_office::xlsx::tile_codec::TILE_FORMAT_VERSION` in the
crate (re-exported as `amba_office::preview::TILE_FORMAT_VERSION`); the crate bumps it with
every change a renderer must know about (a new tile section, a flag it may not ignore, a new layout field), and
the layout JSON carries it as `formatVersion` (crate 0.9.0 on). Hosts fetch a sheet's layout
before its tiles, so `GridViewer` checks it there:

- **Another version**: the constructor, `reset` or `updateLayout` throws `TileFormatError`
  (`expected`, `got`) before anything changes, with the message
  `amba-office-render <version> expects tile format N, got M: upgrade crate and render together`.
  Upgrade both to releases of the same tile format.
- **No `formatVersion`** (a crate before 0.9.0, or a host's own layout): accepted as this
  renderer's format, and `onWarning` is called once per viewer; without `onWarning` nothing is
  logged.

`checkTileFormat(layout, warn?)` runs the same check for a host that decodes tiles without
`GridViewer`. The AMBT header's own `version` stays 1 so older decoders keep reading the
sections they know. `RENDER_VERSION` is this package's version.

## Develop

Run these from the `render-ts` directory (the specs read the crate's `tests/fixtures`, one
level up):

```sh
npm ci            # install the dev dependencies
npx tsc --noEmit  # typecheck (or `npm run typecheck`)
npx vitest run    # specs under Vitest with jsdom, `vitest.config.ts` (or `npm test`)
npm run build     # write `dist/`
```
