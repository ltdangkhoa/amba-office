# amba-office-render

Framework-free ES module that shows Office pages produced by the
[amba-office](https://crates.io/crates/amba-office) crate in a webview: WKWebView, WebView2 or
WebKitGTK (Tauri 2), or any modern browser. The crate lays a document out and encodes each
page as an `AMBD` display list; the host moves the bytes through its own IPC; this package
decodes, lays out and paints them on canvases. Workbooks can also be shown as a read-only
spreadsheet grid (`GridViewer`) from the crate's sheet layout and `AMBT` cell tiles.

No runtime dependencies. Works under a strict CSP: no `eval`, no `innerHTML`, no style tags,
no `data:` or `blob:` URLs.

## Install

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
  // per sheet when its layout is complete; register the answer's fonts (`font_data`) as above.
  fetchDrawings: (signal) => invoke<string>("office_sheet_drawings", { doc, sheet }),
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

## API

| Export | What |
|---|---|
| `PageViewer` | `new PageViewer(container, options)`; methods `setZoom(z \| "fit-width")`, `scrollToPage(i)`, `currentPage()`, `reset({ pageCount, defaultSize, sizes })` (another sheet), `destroy()`, plus `zoom()`, `pageCount()`. Text: `getSelectionText()`, `selectAll()`, `clearSelection()`, `find(query, { caseSensitive?, wholeWord? })` → `Promise<{ total, current }>`, `findNext()`, `findPrev()` (→ `{ total, current }`), `clearFind()`. An `EventTarget` firing `pagechange` (`{ index }`), `countchange` (`{ count, exact }`, after the count grows, is truncated or becomes exact, and on `reset`; `pageCount()` already returns the new count), `zoomchange` (`{ zoom, mode }`), `error` (`{ index, error }`), `selectionchange` (`{ empty }`) and `findprogress` (`{ searched, total, matches }`). |
| `GridViewer` | `new GridViewer(container, { layout, fetchTile(rows, cols, signal), zoom?, headers?, label?, findCells?, palette? })`; methods `setZoom(z)` (1 = 100 %, 0.1–4), `zoom()`, `scrollToCell(row, col)`, `reset(layout)` (another sheet; with `layout.sheetIndex` the sheet left keeps its tiles, scroll, zoom and selection for a switch back, from an LRU of 96 tiles shared by all sheets), `updateLayout(layout, { refetch? })` (a grown or completed layout of the same sheet: keeps scroll, zoom, selection and find; refetches every tile by default when `layout.complete` is not false), `destroy()`, `refresh()` (re-measure after late fonts). Selection: `select(r0, c0, r1?, c1?)`, `selectAll()`, `clearSelection()`, `getSelection()` → `{ range: "A1:C5", bounds }`, `getSelectionText()` (TSV). Find: `find(query, { caseSensitive?, wholeCell? })` → `Promise<{ total, current, loadedOnly }>`, `findNext()`, `findPrev()`, `clearFind()`. Events: `selectionchange` (`{ range, bounds }`), `zoomchange` (`{ zoom }`), `tileerror` (`{ rows, cols, error }`), `drawingerror` (`{ error, drawing? }`). Option `fetchDrawings(signal)` → `Promise<SheetDrawingsJson \| string>` (`sheet_drawings_json`): charts, pictures and shapes over the cells. |
| `SheetTabs` | `new SheetTabs(container, { names, index?, label?, onChange(index, name) })`: buttons in a `role="tablist"`, arrow keys, Home and End; `select(i)`, `setNames(names)`, `index()`, `destroy()`. |
| `splitFramedPage(buf)` | Reads a page framed as a little-endian `u32` length, that many bytes of JSON (the page's `FontUse` list) and the AMBD bytes, for one IPC round trip per page: `{ meta, ambd: ArrayBuffer }`; throws `FramedPageError` on a short frame or bad JSON. |
| `SheetLayoutJson`, `decodeTile`, `SheetGeometry`, `paintFrame`, `tileCellSource`, `MeasureCache`, `LIGHT_PALETTE` | The grid's parts: the layout type, the `AMBT` v1 tile decoder, sheet geometry (axes, frozen panes, merges, hit testing), the frame painter and its cell source and text measurer, for hosts that drive a canvas themselves. |
| `buildPageText(list)`, `findInCells(cells, query, opts)` | The page text model behind selection and find: one cell per grapheme of the glyph runs (paint order) with its box in page points, plus added `" "` and `"\n"` separators; and the matcher (NFC, case folding, whole words). `caretAt`, `cellAt`, `wordRange`, `lineRange`, `cellText` work on it. |
| `registerFonts(faces, target = document.fonts)` | Adds a `FontFace` per `{ family, weight, italic, data: ArrayBuffer }`, loads it, skips faces already registered; resolves to `{ added, skipped, failed }`. A face flagged `synthetic_bold` / `synthetic_italic` (as in the crate's `FontUse`) is registered at weight 400 / upright, so the browser synthesises the style. |
| `decodeDisplayList(bytes)` | AMBD versions 1 to 3; throws `AmbdError` (`badMagic`, `unsupportedVersion`, `malformed`, `invalid`). A newer version says "AMBD version X is newer than this renderer (max Y); update amba-office-render". |
| `paintDisplayList(ctx, list, opts)`, `loadDisplayListImages`, `releaseDisplayListImages` | The canvas painter, for hosts that lay pages out themselves. |
| `hitTest(list, x, y)`, `cssFont(font, size)`, `releaseCanvas(canvas)` | Helpers. |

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

`GridViewer` behaviour: one scroll element with a spacer the size of the sheet (the used range
plus 30 rows and 8 columns, at least 100 × 26, capped at 1,048,576 × 16,384), times the zoom,
and one canvas sized to the viewport that sticks to it, scaled by `devicePixelRatio` and the
zoom; each frame paints only the visible cells, the frozen panes (a freeze wider or taller than
60 % of the view scrolls with the cells and keeps its line), row numbers and column letters
(`headers: false` hides them). Painting is the AMBA app's grid painter: fills and patterns,
borders, number-format colours, alignment, indent, wrap, shrink, rotation, overflow into empty
neighbours, `####`, merges, gridlines, data bars and icons. Tiles come in blocks of 64 rows ×
32 columns (`fetchTile` gets half-open `[start, end)` ranges, clipped to the sheet), at most 3
at once in view order, aborted when they leave the view, decoded tiles in an LRU of 48 (more
when more are on screen); a block that fails fires `tileerror` and is not asked again until
`reset`. Click selects a cell (a merge selects its area), drag or shift-click a range, a header
the row or column, the corner or Cmd/Ctrl+A the used range; arrows (shift extends,
Cmd/Ctrl jumps to the edge of the used range), PageUp, PageDown, Home and End move the active
cell and scroll it into view. Cmd/Ctrl+C copies the shown text of the selection (within the
used range; cells whose tile is not loaded are empty) as TSV, quoted as Excel quotes it,
through `navigator.clipboard.writeText` or the `copy` event. Find matches the shown text (NFC,
case folding, or the whole cell); with `findCells` the host searches the whole sheet,
**without it only tiles already loaded are searched** and the result says `loadedOnly: true`.
The first match at or after the active cell is current; matches are marked yellow, the current
one stronger, and scroll into view (smoothly unless `prefers-reduced-motion`). Text is drawn
with the cell's font family, then its metric-compatible stand-in (Carlito for Calibri, Caladea
for Cambria, Liberation for Arial, Times New Roman and Courier New), then Noto Sans, Segoe UI,
Helvetica Neue, Arial: register the faces `sheet_fonts` lists with `registerFonts`; the grid
re-measures when the document's fonts finish loading. The canvas has `role="grid"`, the
`label` as aria-label and the used size as `aria-rowcount` / `aria-colcount`. No
animation-frame loop, no polling. Classes: `amba-grid-viewer`, `amba-grid-viewer-spacer`,
`amba-grid-viewer-canvas`, `amba-sheet-tabs`, `amba-sheet-tab`.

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

## Develop

The specs run under Vitest with jsdom and read the crate's `tests/fixtures`: in this
directory `npm install && npm test` (`vitest.config.ts`), or from the AMBA repository root
`npx vitest run src-tauri/crates/amba-office/render-ts`. `npx tsc --noEmit` typechecks;
`npm run build` writes `dist/`.

## License

MIT OR Apache-2.0, as the crate.
