# amba-office-vue

**Ready Vue 3 parts for an Office editor:** format bar, formula bar, sheet tabs, find and replace,
AutoFilter and sort, pivot views, notes, for a grid built on
[amba-office-render](https://www.npmjs.com/package/amba-office-render) and the
[amba-office](https://crates.io/crates/amba-office) crate. Built on [Reka UI](https://reka-ui.com). The whole sheet, Word and slide editors are in it too;
in a Tauri app they need [a file path and a plugin](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/TAURI.md).

![amba-office-vue component map around a host grid](https://raw.githubusercontent.com/ltdangkhoa/amba-office/main/docs/img/vue-parts.svg)

<!-- shot: autofilter -->
![AutoFilter popover over a grid](https://raw.githubusercontent.com/ltdangkhoa/amba-office/main/docs/img/autofilter.png)
<!-- shot: find -->
![Find and replace bar over a grid](https://raw.githubusercontent.com/ltdangkhoa/amba-office/main/docs/img/find.png)

## Install

```sh
npm install amba-office-vue amba-office-render vue reka-ui
```

Ships `.vue` sources: a bundler with the Vue plugin (Vite + `@vitejs/plugin-vue`) compiles them.
One CSS file, `ao:`-prefixed: no reset, and your app does not need Tailwind.

## Quick start

```ts
import { createApp } from "vue";
import "amba-office-vue/dist/amba-office-vue.css";
import { provideOfficeI18n } from "amba-office-vue";
import App from "./App.vue";

const app = createApp(App);
provideOfficeI18n("en", {}, app); // en and vi ship with the package
app.mount("#app");
```

```vue
<script setup lang="ts">
import { FormulaBar, HelpTip } from "amba-office-vue";
</script>
<template>
  <FormulaBar coordinate="B2" value="=SUM(B3:B9)" />
  <HelpTip text="Read-only until you pass editable." />
</template>
```

Every part draws a small **port** (refs + calls); amba-office-render's headless cores
(`createCellFind`, `createAutoFilter`, `createSheetTabs`, …) fit them.

## What's inside

| | Component | One line | Docs |
|---|---|---|---|
| 🎨 | `OfficeFormatBar` | Font, bold, fill, borders, number format: controls in, `run(id, value)` out | [format bar](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/COMPONENTS.md#format-bar) |
| 🗂️ | `OfficeToolTabs` | A toolbar with tabs over the format bar; a host hides, moves and adds commands by id | [toolbar with tabs](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/COMPONENTS.md#toolbar-with-tabs) |
| ƒ | `FormulaBar`, `FormulaHintPopup` | Name box, fx, formula box; coloured references; function list | [formula bar](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/COMPONENTS.md#formula-bar) |
| 🗂️ | `SheetTabBar` | Tabs: add, rename, drag, delete with `#REF!` count, hide, colour | [sheet tabs](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/COMPONENTS.md#sheet-tabs) |
| 🔍 | `CellFindBar`, `CellReplaceBar` | Floating find box with count, ↑ ↓, replace row | [find and replace](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/COMPONENTS.md#find-and-replace) |
| 🔽 | `AutoFilterLayer`, `SortDialog` | ▾ buttons, value list and rule form, "Sort…" dialog | [sort and filter](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/COMPONENTS.md#sort-and-filter) |
| 🧰 | Grid controls | Validation list, number format dialog, stats bar, insert / delete dialog, zoom, resize guide | [grid controls](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/COMPONENTS.md#grid-controls) |
| 📊 | `PivotFieldPanel`, `PivotCreateDialog` | Drag fields between Filters, Columns, Rows, Values | [pivot tables](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/COMPONENTS.md#pivot-tables) |
| 💬 | `NoteLayer`, `NoteDialog`, `PlaceHistory` | Note corners and threads, links, who changed a cell | [notes and history](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/COMPONENTS.md#notes-and-history) |
| ❔ | `Icon`, `HelpTip`, `Tooltip`, `Switch` | Offline icons, [?] tips, tooltips, a switch | [use](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/COMPONENTS.md#use) |
| 📗 | `SheetEditor`, `useSheetShell` (`amba-office-vue/sheet`) | The whole spreadsheet editor over one host port, with slots for your own tools | [sheet editor](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/COMPONENTS.md#sheet-editor) |
| 📘 | `WordEditor` (`amba-office-vue/word`) | The whole Word editor over one host port | [Word editor](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/WORD.md) |
| 📙 | `SlideEditor` (`amba-office-vue/slides`) | The whole slide editor over one host port; a host with `firstSlides` shows a long deck before all of it is read | [slide editor](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/SLIDES.md) |
| 🖥️ | `OfficeEditor`, `mountOffice` (`amba-office-vue/tauri`) | In a Tauri app: a file path in, an editor out, with Vue or without | [Tauri app](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/TAURI.md) |
| 👁️ | `viewer` and `view` | Any of the editors without its bars, and a handle for zoom, pages and find | [viewer](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/COMPONENTS.md#viewer) |
| 🧮 | `useSheetGrid` (`amba-office-vue/sheet`) | The canvas grid's controller: layout, tiles, scroll, zoom, paint loop, behind a host port | [grid controller](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/COMPONENTS.md#grid-controller) |
| 🌗 | Theme | Every colour and size is a `--ao-*` variable, light and dark | [theme](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/COMPONENTS.md#theme) |

## More

- 📘 [All components](https://github.com/ltdangkhoa/amba-office/blob/main/vue/docs/COMPONENTS.md): props, events, ports and stable class hooks
- 🧪 [Examples](https://github.com/ltdangkhoa/amba-office/blob/main/docs/EXAMPLES.md)
- 🌐 [Web demo](https://github.com/ltdangkhoa/amba-office/tree/main/examples/web-demo)
- 🖥️ [Tauri sample](https://github.com/ltdangkhoa/amba-office/tree/main/examples/tauri-editor): the smallest app with an editor

## Compatibility

Vue 3.5+, Reka UI 2.10+. amba-office-render is a peer dependency; only the
entries `/sheet`, `/word`, `/slides` and `/tauri` import it. `@tauri-apps/api` is needed for `/tauri` alone.
Use it with amba-office-render 0.6 and the amba-office crate 0.12; `/tauri` needs the crate
[tauri-plugin-amba-office](https://crates.io/crates/tauri-plugin-amba-office) 0.1.

## License

MIT OR Apache-2.0. The built-in icons are from Material Design Icons (Pictogrammers,
Apache-2.0).
