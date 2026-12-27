# Editors in a Tauri app

`OfficeEditor` of `amba-office-vue/tauri` takes a file and shows its editor: a spreadsheet, a Word document or a slide
deck. Every change is saved into the file. The Rust side is the plugin
[`tauri-plugin-amba-office`](../../crates/tauri-plugin-amba-office/README.md); both must be of the same version of this
repository.

```sh
npm install amba-office-vue amba-office-render vue reka-ui @tauri-apps/api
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

Besides, the app needs:

- **The plugin**, with an `allow` that says which paths the page may open. Without it no path opens.
- **Permissions** for the window: `core:default`, `amba-office:default`, and for `guardWindow` also
  `core:window:allow-destroy`.
- **A height** for the editor; it fills the element it is in. The colours are the `--ao-*` variables, dark below
  `data-theme="dark"` or `.dark`. Menus take the font of the page.
- **Vite** with `@vitejs/plugin-vue`, `optimizeDeps: { exclude: ["amba-office-vue", "amba-office-render"] }` and
  `resolve: { dedupe: ["vue", "reka-ui"] }`. An editor is loaded when a file first needs it.

## Props

| Prop | Is |
|---|---|
| `path` | the absolute path of the file |
| `file` | in place of `path`: a file that is open already, from `openFiles()` or from Rust (`app.office().open(…)`). It belongs to the editor from then on, which closes it |
| `start-at` | the cell a workbook is first shown at: `{ sheet, row, col }`, from 0 |
| `author` | the name on new notes and comments; without it they are signed "User" |
| `language` | of the texts: `en`, `vi`, `ja` or `ko`; without it that of the browser |
| `locale` | how numbers and dates are written: a tag, or `{ language, numbers }`; without it as the plugin says |
| `read-only` | the file is only shown; the View tab stays |
| `viewer` | the file is only shown, without any bar of ours, for an app that has its own; `{ navigator: true }` keeps the sheet tabs, the slide strip or the side panel. It may change: what is typed is saved first |
| `shown` | `false` for a tab that is not in front: the editor keeps its place, zoom and undo steps beside the page. Its parent needs `position: relative; overflow: clip`, and the editor `position: absolute; inset: 0` |
| `text` | words in place of ours: `{ editor, sheet, word, slides, parts }`, each with the keys to replace |
| `app` | what the app does itself, below |
| `settings` | what the names of the choices kept in `localStorage` start with, such as the zoom; `amba_office` |

## Events and members

- `state(state, details)`, at once and at every change. `state` is `opening`, `saved`, `saving`, `not-saved`,
  `read-only`, `gone` (moved or deleted) or `unread` (it waits for its password, or cannot be read). `details` has the
  words for it (`text`, `tip`, `warn`), the `file`, whether it has a `password`, and whether nothing of it is shown
  (`unread`).
- `error({ message, code })`: it could not be opened, read or copied. `message` is in the language of the editor.
- `attention()`: the editor could not close or make a copy, and says why. Bring its tab to the front.
- `canClose()` saves what is typed; `false` when something would be lost. Ask it before you take the editor away or give
  it another file. With another `path` or `file` it asks itself, and stays with the old one on `false`.
- `saveCopy()` asks for a place and gives the name of the copy, or `null`. `focus()` puts the keys into the file.
- `view`, a member and an event: the [handle](COMPONENTS.md#viewer) for zoom, pages (sheets, slides) and find, or `null` while
  no file is shown. The event comes with it and after each change, `@view="(v) => (percent = v?.zoom.percent)"`.

## Several editors, and the window

Editors share nothing. Two with the same file read each other's changes, which ends the undo steps of the one that did
not write. The file closes with the last of them.

`guardWindow()` asks every editor of the page before the window closes, and gives back what ends that. An app that closes
its window in its own way asks `canCloseAll()`.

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
