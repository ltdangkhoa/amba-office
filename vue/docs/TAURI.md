# Editors in a Tauri app

`OfficeEditor` of `amba-office-vue/tauri` takes a file and shows its editor: a spreadsheet, a Word document or a slide
deck. Every change is saved into the file. A page without Vue calls [`mountOffice`](#without-vue). The Rust side is the plugin
[`amba-office-tauri`](../../crates/amba-office-tauri/README.md). Take both from the same release: plugin 0.1
goes with `amba-office-vue` 0.5.

```sh
npm install amba-office-vue amba-office-render vue reka-ui @tauri-apps/api
cargo add amba-office-tauri --manifest-path src-tauri/Cargo.toml
```

```vue
<script setup lang="ts">
import "amba-office-vue/dist/amba-office-vue.css";
import "amba-office-vue/dist/word.css";
import "amba-office-vue/dist/slides.css";
import "amba-office-vue/dist/tauri.css";
import { guardWindow, OfficeEditor } from "amba-office-vue/tauri";
import { ref, useTemplateRef } from "vue";

const path = ref("/home/kim/Documents/Budget.xlsx");
const state = ref("");
const editor = useTemplateRef("editor");
guardWindow(); // The window stays open while something is not saved.

async function show(next: string) {
  if (await editor.value?.canClose()) path.value = next;
}
</script>

<template>
  <button @click="show('/home/kim/Documents/Letter.docx')">Letter</button>
  <button @click="editor?.saveCopy()">Save a copy</button> {{ state }}
  <OfficeEditor ref="editor" :path="path" author="Kim" language="vi" style="height: 90vh" @state="(_, now) => (state = now.text)" />
</template>
```

A whole app to copy, with this and with `mountOffice`, is
[`examples/tauri-editor`](../../examples/tauri-editor/README.md). An app with its Vue page is 168 lines to write, one with its
page without Vue 155, blank lines not counted. Most are the usual settings of npm, TypeScript, Vite, Cargo and Tauri; the
part about the editor is 19 lines of `App.vue` or 10 of `plain.ts`, and the 17 of `main.rs`.

Besides, the app needs:

- **The plugin**, with the folders whose files the page may open. Without one no path opens:
  ```rust
  let office = amba_office_tauri::Builder::new().allow_folder("/home/kim/Documents");
  tauri::Builder::default().plugin(office.build())
  ```
- **`amba_office_tauri::lean_memory();`** as the first line of `main`: without it macOS keeps the memory of closed
  files ([why](../../crates/amba-office-tauri/README.md#memory-on-a-mac)).
- **Permissions** for the window: `core:default`, `amba-office-tauri:default`, and for `guardWindow` also
  `core:window:allow-destroy`.
- **A height** for the editor; it fills the element it is in. The colours are the `--ao-*` variables, dark below
  `data-theme="dark"` or `.dark`. Menus take the font of the page.
- **Less, if you like.** A plugin without its features `pdf`, `legacy` or `encryption` makes a smaller app. The editor then
  has no PDF export, or says that this app does not open such a file.
- **Vite** with `@vitejs/plugin-vue`, also for a page without Vue. For its dev server add
  `optimizeDeps: { exclude: ["amba-office-vue", "amba-office-render"] }`, and for packages that are linked and not installed
  `resolve: { dedupe: ["vue", "reka-ui"] }`.
- **A content security policy**, if you set one, as in the
  [`tauri.conf.json`](../../examples/tauri-editor/src-tauri/tauri.conf.json) of the sample: the editors set styles in the page and
  show pictures from `blob:` and `data:`.

## Without Vue

`mountOffice` shows the same editor in an element, which it fills. Install the same packages and import the same four stylesheets;
nobody has to write Vue.

```ts
import { guardWindow, mountOffice } from "amba-office-vue/tauri";

const by = (id: string) => document.getElementById(id)!;

const office = mountOffice(by("editor"), {
  path: "/home/kim/Documents/Budget.xlsx",
  author: "Kim",
  onState: (_, now) => (by("state").textContent = now.text),
});
void guardWindow();

by("letter").onclick = async () => {
  if (await office.canClose()) office.update({ path: "/home/kim/Documents/Letter.docx" });
};
```

It takes the [props](#props) in camelCase (`readOnly`, `startAt`) and the [events](#events-and-members) as `onState`, `onError`,
`onAttention` and `onView`. It returns:

| Member | Does |
|---|---|
| `update(changes)` | changes the props and listeners that are named, and keeps the others. `undefined` takes one back. A `path` takes the place of a `file` |
| `canClose()`, `saveCopy()`, `focus()` | as [below](#events-and-members) |
| `unmount()` | takes the editor away and frees the file. Ask `canClose()` first |

## Props

| Prop | Is |
|---|---|
| `path` | the absolute path of the file |
| `file` | in place of `path`: a file that is open already, from `openFiles()` or from Rust (`app.office().open(…)`). It belongs to the editor from then on, which closes it |
| `start-at` | the cell a workbook is first shown at: `{ sheet, row, col }`, from 0 |
| `author` | the name on new notes and comments; without it they are signed "User" |
| `language` | of the texts: `en`, `vi`, `ja` or `ko`; without it that of the browser |
| `locale` | how numbers and dates are written: a tag, or `{ language, numbers }`; without it as the plugin says |
| `read-only` | the file is only shown; the View tab stays. What is typed is saved first |
| `viewer` | the file is only shown, without any bar of ours, for an app that has its own; `{ navigator: true }` keeps the sheet tabs, the slide strip or the side panel. It may change: what is typed is saved first |
| `shown` | `false` for a tab that is not in front: the editor keeps its place, zoom and undo steps beside the page. Its parent needs `position: relative; overflow: clip`, and the editor `position: absolute; inset: 0` |
| `text` | words in place of ours: `{ editor, sheet, word, slides, parts }`, each with the keys to replace |
| `toolbar` | what the app hides, moves and adds in the toolbars, [below](#the-toolbar) |
| `app` | what the app does itself, [below](#in-the-apps-own-way) |
| `settings` | what the names of the choices kept in `localStorage` start with, such as the zoom; `amba_office` |

## Events and members

- `state(state, details)`, at once and at every change. `state` is `opening`, `saved`, `saving`, `not-saved`,
  `read-only`, `gone` (moved or deleted) or `unread` (it waits for its password, or cannot be read). `details` has the
  words for it (`text`, `tip`, `warn`), the `file`, whether it has a `password`, and whether nothing of it is shown
  (`unread`).
- `error({ message, code })`: it could not be opened, read or copied. `message` is in the language of the editor.
- `attention()`: the editor could not close or make a copy, and says why. Bring its tab to the front.
- `canClose()` saves what is typed; `false` when something would be lost. Ask it before you take the editor away or give
  it another file. With another `path` or `file`, with `read-only` and with a change of `viewer` it asks itself: on `false` all
  stays as it is until the text is saved or given up, and then the editor does what the props say by that time.
- `saveCopy()` asks for a place and gives the name of the copy, or `null`. `focus()` puts the keys into the file.
- `view`, a member and an event: the [handle](COMPONENTS.md#viewer) for zoom, pages (sheets, slides) and find, or `null` while
  no file is shown. The event comes with it and after each change, `@view="(v) => (percent = v?.zoom.percent)"`.

## Several editors, and the window

Editors share nothing. Two with the same file read each other's changes, which ends the undo steps of the one that did
not write. The file closes with the last of them.

`guardWindow()` asks every editor of the page before the window closes, and gives back what ends that. An app that closes
its window in its own way asks `canCloseAll()`.

## CSV and TSV files

They open in the sheet editor with what such a file can hold: values, rows and columns, find and replace, undo. The other
tools are not there. At the right end of the footer a button says how the file is read, such as `CSV · ; · UTF-8`. Its menu
reads the file with another delimiter or in another encoding, which changes nothing in the file; saves it in another
encoding, one step to undo; and saves a copy as `.xlsx` or `.ods`. In a [viewer](#props) the button is there too, without
the saving. The app chooses the encoding of old files with `Builder::legacy_text`.

## The toolbar

`toolbar` has a `ToolbarSetup` ([how](COMPONENTS.md#toolbar-with-tabs)) for each kind of file: `sheet`, `word` and `slides`. It may change
while a file is open. The ids of the commands are in the guides: [sheets](COMPONENTS.md#the-toolbar),
[Word](WORD.md#toolbar), [slides](SLIDES.md#toolbar).

```ts
const toolbar: OfficeToolbar = {
  sheet: { hide: ["pivot"] },
  word: { add: [{ tab: "end", control: { kind: "button", id: "send", icon: "my:send", label: "Send" }, run: () => send() }] },
};
```

An icon of your own needs `registerIconCollections` of `amba-office-vue` once; nothing is fetched.

## In the app's own way

`app` takes any of these; the editor does the rest itself:

| Member | In place of |
|---|---|
| `notice({ text, warn, tip })` | the line above the editor, for "changed by another program" and the like |
| `questions` | the dialogs that ask for yes or no, or for cells: `SheetQuestions` of `amba-office-vue/sheet` |
| `openLink(address)` | the system's browser and mail app |
| `openCopy(file, at)` | nothing: a copy is saved and not shown. The app shows it with another editor, or it stays open |

`openFiles()` shows the system's dialog and gives `{ files, failed }`; `officeErrorText(error, language)` words a failure.
`fontLicences()` gives the licences of the fonts in the plugin, which an app has to show somewhere.
[Office Studio](../../crates/amba-office-studio/README.md) is a whole app on this entry, with file tabs.

## What a page loads

| | Minified | gzip |
|---|---|---|
| At first, with Vue itself and the four stylesheets | 298 kB | 101 kB |
| With the first spreadsheet | + 656 kB | + 204 kB |
| With the first Word document | + 538 kB | + 184 kB |
| With the first slide deck | + 273 kB | + 93 kB |
| Texts in Vietnamese, Japanese or Korean | + 68 to 90 kB | + 18 to 23 kB |

The editors share code, so the second kind of file adds less than its line says; everything together is 1.8 MB, 576 kB with
gzip. Some dialogs and tips come when they are first needed and are only in that sum. Measured with a build of the sample
(Vite 8.4, its default minifier): the JavaScript and CSS files that a page loads, each packed alone with gzip level 9,
1 kB = 1000 bytes. Both pages of the sample load the same. A Tauri app has these files inside and loads them without a
network. The fonts are in the plugin and not counted.
