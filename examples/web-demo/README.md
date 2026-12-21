# amba-office web demo

A synthetic workbook in the browser: `GridViewer` from
[`amba-office-render`](../../render-ts) paints the cells, number formats, merges, the Excel
table and the chart; [`amba-office-vue`](../../vue) adds the sheet tabs, the find bar and the
AutoFilter buttons. Read-only: no Tauri, no server. The crate's answers (sheet layouts, AMBT
tiles, drawings, fonts) are written ahead of time to `public/data/` and served from memory
(`src/data.ts`), where a real app would call the crate over its own IPC.

![The demo](../../docs/img/grid.png)

```sh
cargo run -p amba-office --example web_demo_data   # 1. write public/data/ (already committed)
npm install                                        # 2. in this directory
npm run dev                                        # 3. open the URL Vite prints
```

`npm install` copies `../../render-ts` and `../../vue` into `node_modules` (`.npmrc`:
`install-links=true`); run it again after changing those packages. The demo imports
`amba-office-render` from its TypeScript sources, so neither package needs a build. The
`font*.ttf` files in `public/data/` are Caladea faces copied from [`../../fonts`](../../fonts),
under the licences there.

| Where to look | What it shows |
|---|---|
| [`src/data.ts`](src/data.ts) | the transport: `fetchTile`, `fetchDrawings`, `findCells`, font registration |
| [`src/App.vue`](src/App.vue) | the grid, a read-only `SheetTabsPort`, a `CellFindPort` over `grid.find`, an `AutoFilterPort` from `filterButtons` |
| [`../web_demo_data.rs`](../web_demo_data.rs) | the workbook and the crate calls: `sheet_layout_json`, `sheet_tile`, `sheet_drawings_json`, `sheet_fonts`, `font_data` |

URL parameters open a state without a click: `?find=Desk` (find bar with that query),
`?open=filter&col=1` (filter popover of column B), `?sheet=1` (the second sheet). Ctrl+F (⌘F)
opens the find bar.
