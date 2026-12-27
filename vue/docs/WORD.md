# Word editor

`WordEditor` of [amba-office-vue](../README.md) shows a `.docx`, `.docm` or `.doc` file as pages and
edits it in place: typing, formatting, lists, tables, pictures, headers and footers, notes, comments
and tracked changes. It has an entry of its own, `amba-office-vue/word`; the main entry does not load it.

**Contents:** [Overview](#overview) · [Smallest example](#smallest-example) · [Props, events and members](#props-events-and-members) ·
[The port](#the-port) · [Toolbar](#toolbar) · [Reads and writes](#reads-and-writes) · [Closing](#closing) · [Texts](#texts) ·
[Fonts](#fonts) · [Marks and menu](#marks-and-menu) · [Theme](#theme) · [What it does not do](#what-it-does-not-do)

## Overview

The editor lays out nothing and writes nothing itself. The host's engine lays the file out and changes
it; the editor draws the pages, keeps the caret and the selection, and asks for each change.

```mermaid
flowchart LR
    E[WordEditor] -- "layout · page" --> H[WordHost<br/>your engine]
    E -- "edit, based on a version" --> H
    H -- "new version, or a refusal" --> E
    P[WordPort<br/>texts · dialogs · settings] --> E
```

What the host gives is one object, `WordPort`, made in the setup of the component around the editor.
Its method `host()` returns the `WordHost`: the reads and writes of the file shown.

## Smallest example

```sh
npm install amba-office-vue amba-office-render vue reka-ui
```

Load both style sheets, the main one first:

```ts
// main.ts
import "amba-office-vue/dist/amba-office-vue.css";
import "amba-office-vue/dist/word.css";
```

```vue
<!-- WordFileView.vue -->
<script setup lang="ts">
import { h, ref, type FunctionalComponent } from "vue";
import { DialogContent, DialogDescription, DialogOverlay, DialogPortal, DialogRoot, DialogTitle } from "reka-ui";
import { provideWordPort, WordEditor, wordText, type WordClosing, type WordHost, type WordTextKey } from "amba-office-vue/word";

const props = defineProps<{
  /** With its extension. */
  name: string;
  /** Another value lays the file out again. */
  version: string;
  host: WordHost;
  /** Takes text the file did not get. A function, not an event: a closed component emits nothing. */
  keepText: (text: string) => void;
}>();
const emit = defineEmits<{ (e: "failed", message: string): void }>();

type Typing = Parameters<WordClosing["typedBy"]>[0];
let typing: Typing | null = null;

const Content: FunctionalComponent = (_, { attrs, slots }) =>
  h(DialogPortal, () => [h(DialogOverlay, { class: "word-dialog-back" }), h(DialogContent, { ...attrs, class: ["word-dialog", attrs.class] }, slots)]);
Content.inheritAttrs = false;

const ZoomCluster: FunctionalComponent<{ prefix: string; percent: number; fit: boolean; fitLabel: string }, { step: (dir: 1 | -1) => void; fit: () => void }> = (p, { emit, slots }) => [
  slots.default?.(),
  h("button", { type: "button", onClick: () => emit("step", -1) }, "−"),
  h("span", `${p.percent}%`),
  h("button", { type: "button", onClick: () => emit("step", 1) }, "+"),
  h("button", { type: "button", "aria-pressed": p.fit, onClick: () => emit("fit") }, p.fitLabel),
];
ZoomCluster.props = ["prefix", "percent", "fit", "fitLabel"];
ZoomCluster.emits = ["step", "fit"];

provideWordPort<WordTextKey>({
  file: { key: () => props.name, has: () => true, name: () => props.name, version: () => props.version },
  host: () => props.host,
  errorText: (e) => (e as { message?: string } | null)?.message ?? String(e),
  isStale: (e) => (e as { kind?: string } | null)?.kind === "conflict",
  t: (key, params) => wordText(key, params),
  useBusy: () => ({ busy: ref(false) }),
  closing: {
    held: () => null,
    async lastWrites(job) {
      await job.run().catch(() => {});
      const owed = job.owed();
      if (owed) props.keepText(owed.text);
    },
    onWindowClose: () => {},
    typedBy: (t) => void (typing = t),
    leaving: () => typing?.leaving() ?? null,
    isOther: () => false,
    offerKept: () => {},
  },
  setting: { load: () => null, save: () => {} },
  groupMenu: (items) => items,
  useHighlightDismiss: () => {},
  dialog: { Dialog: DialogRoot, DialogContent: Content, DialogTitle, DialogDescription },
  PicturePicker: null,
  ZoomCluster,
  barEnd: null,
  extras: () => ({ marksFor: () => [], menuItems: () => [], history: { view: ref(null), close: () => {}, undo: () => {} } }),
});
</script>

<template>
  <WordEditor @fallback="emit('failed', $event)" />
</template>

<style>
.word-dialog-back {
  position: fixed;
  inset: 0;
  background: rgb(0 0 0 / 0.4);
}
.word-dialog {
  position: fixed;
  top: 50%;
  left: 50%;
  display: grid;
  transform: translate(-50%, -50%);
}
</style>
```

Give the view a height, and a `:key` per file. A new key closes the old view, which still writes what
was typed last:

```vue
<script setup lang="ts">
import { ref } from "vue";
import type { WordHost } from "amba-office-vue/word";
import WordFileView from "./WordFileView.vue";

defineProps<{ file: { name: string; version: string; host: WordHost } }>();
const lost = ref("");
</script>

<template>
  <p v-if="lost">Not written: {{ lost }}</p>
  <div style="height: 80vh">
    <WordFileView :key="file.name" :name="file.name" :version="file.version" :host="file.host" :keep-text="(text) => (lost = text)" />
  </div>
</template>
```

## Props, events and members

| Prop | What it is |
|---|---|
| `legacy` | The file is a Word 97–2003 `.doc`: shows a banner that says what can be saved into it |
| `saveCopy` | Your host answers `upgradeLegacy`: the button for a `.docx` copy shows. Off by default |
| `target`, `targetKey` | A place to go to (`WordTarget`): page, quoted text, heading, paragraph, comment. Another `targetKey` goes to the same place again |
| `initialScrollTop` | Where the pages start, from an earlier `scroll` event |
| `readOnly` | No edits: text can be selected, copied and searched |

| Event | When |
|---|---|
| `targetResult` | `"found"`, `"not_found"`, or `"unsupported"` for a place of another format |
| `placeSelected` | The user chose another place, or none (`null`) |
| `requestContextMenu` | A right-click: position, place, selected text and `items`. The host draws the menu |
| `fallback` | The file could not be laid out; the message says why. Show something else |
| `scroll` | The scroll position, to give back as `initialScrollTop` |
| `upgradeLegacy` | The user asks for a `.docx` copy of a `.doc` that cannot hold an edit |

Members of the component, through a template ref: `currentPage` (from 0), `goPage(page)`,
`zoomPercent`, `setZoom("fit" | percent)`, `zoomStep(1 | -1)`, `openFind()`, `applyTarget()` and
`clearTarget()`, and `view`, the [handle](COMPONENTS.md#viewer) for an app with bars of its own. The other members are the editor's inner parts, for tests; they change without notice.

## The port

Every method is asked when it is needed, so it may read refs. `useBusy`, `useHighlightDismiss` and
`extras` are called once, in the editor's setup.

| Member | What the host gives |
|---|---|
| `file` | `key()`: the same while the same file is shown. `has()`: there is a file. `name()`: with its extension, which decides whether it can be edited. `version()`: another value lays the file out again |
| `host()` | The reads and writes of the file shown now, or `null`. Asked anew for each one |
| `errorText(e)`, `isStale(e)` | A refused read as text; whether it was refused because the file has changed |
| `t(key, params)` | A text, see [Texts](#texts) |
| `useBusy()` | `busy`: another writer holds the file; no edits until it is false |
| `closing` | The end of the view, see [Closing](#closing) |
| `unsent()` | Optional: keeps what is typed in a comment box and not sent, per file (`WordUnsent`). Asked when needed, for the file shown now; what it returns stays with that file. Without it that text lives as long as the window |
| `setting` | `load` and `save` of what is remembered for every file: the choices `"markup"` and `"comments"`, and `"copiedList"`, a mark of the list copied last, without its text |
| `groupMenu(items)` | The entries of the right-click menu, in groups if you like |
| `useHighlightDismiss(active, clear)` | Calls `clear` on Escape or a press elsewhere, while `active` |
| `dialog` | `Dialog` (`open`, `update:open`), `DialogContent`, `DialogTitle`, `DialogDescription`. The content is placed by the host and passes on attributes and classes |
| `PicturePicker` | Prop `title`; emits `pick` with a path the host can read, and `close`. `null`: "Insert picture" is not offered; pictures can still be pasted |
| `ZoomCluster` | Props `prefix`, `percent`, `fit`, `fitLabel`; emits `step` and `fit`; its slot holds the page number |
| `barEnd` | An element outside the view for page number and zoom, or `null` for the editor's own bar |
| `toolbar` | Optional: commands to hide, move and add, see [Toolbar](#toolbar). An object, a ref or a getter |
| `viewer` | Optional: the file is only shown, without any bar; see [viewer](COMPONENTS.md#viewer). `{ navigator: true }` keeps the side panel |
| `extras(view)` | Marks, menu entries and history of your own, see [Marks and menu](#marks-and-menu) |
| `placeClass` | Optional classes on the place of `target`: `mark` on a quote, `page` on a whole page |
| `saveIdleMs` | Optional: the pause after a key before typed text is written |
| `live`, `debug` | Optional, for tests: the layouts and pages held, and the mounted view |

## Toolbar

The commands are in tabs. Edit state, page number, notices and Find are shown with every tab; a file that cannot be
edited has only View. A host changes this with `toolbar` of the port, by the ids below:

| Tab | Commands |
|---|---|
| `home` | `undo` `redo`, `font` `size`, `bold` `italic` `underline` `strike` `fontColor` `fill`, `align` `bullets` `numbering` `numberKind` `indentLess` `indentMore` `spacing`, `style` |
| `insert` | `insertTable` `insertImage`, `pageBreak` `insertToc` or `updateToc`, `footnote` `endnote`, `comment` |
| `page` | `pageSetup` `headerFooter`; in a header or footer also `titlePage` `pageNumber` |
| `view` | `pages`, `markup` `changes` (with tracked changes), `comments` (when there are some), `zoom` |
| `table` | Only in a table: `tableRowAbove` `tableRowBelow` `tableColLeft` `tableColRight`, `tableRowDelete` `tableColDelete`, `tableMerge` `tableSplit`, `tableShade` `table` |
| `end` | `find` |

```ts
import type { ToolbarSetup } from "amba-office-vue";

const toolbar: ToolbarSetup = {
  hide: ["endnote"],
  move: { comment: { tab: "home", before: "style" } },
  add: [{ tab: "end", control: { kind: "button", id: "share", icon: "mdi:share-variant", label: "Share" }, run: () => share() }],
};
```

Page number and zoom go to a header of your own with `barEnd`.

## Reads and writes

`WordHost` is `WordReads` and `WordWrites`. Pages and paragraphs are counted from 0, sizes are points
and offsets are code points, unless a type says otherwise.

**Versions.** Each layout has a `fileVersion`, any string that changes with the file. Each write gets
the version it is based on, `base`. When the file has another one by then, reject with
`{ kind: "conflict" }`; otherwise write and answer with the new `fileVersion`. That is what keeps two
writers from overwriting each other.

**Text lines.** The editor asks with `lines` set. Then the layout also has `generation` and `seen`, a
name for exactly this layout. Later reads get that name as `version`, `baseVersion` or `seen`, and
writes may get it as `base`: accept it wherever a version is asked for, and answer with `fileVersion`. A page
comes as its links, its text lines and its display list, in this order; without `lines` it is the
display list alone. `amba-office` writes the lines and the display list, `amba-office-view` the links.
A page whose lines cannot be had is still shown, but cannot be edited.

| Read | Answer |
|---|---|
| `layout`, `firstPages` | The whole layout; the first pages of a file not laid out yet, with `partial: { estimate }` set, the number of pages the whole file is likely to have |
| `layoutUpdate` | What changed since a layout the editor holds, or a whole one (`kind: "full"`). Where it rejects, `layout` is asked, unless the error says that the file is too large, took too long, was cancelled or cannot be read |
| `page` | The bytes of one page |
| `hit`, `step` | Optional: the place under a point, and where a key leads, when the lines of the loaded pages do not tell |
| `typedLines` | Optional: the lines of typed text before the file has it. Rejects where there are none; typed text then stands in the lines of the page until it is written |
| `runFormat`, `pageSetup` | The format at the caret; the page size and margins of a section |
| `checkParagraph`, `checkRange` | Whether a paragraph or a selection may be edited; rejects as the edit would |

| Writes | Methods |
|---|---|
| Text | `editParagraph`, `splitParagraph`, `mergeParagraphs`, `pasteParagraphs`, `deleteRange`, `deleteBreak`, `replaceText` |
| Undo | `revert`, `restoreParagraphs`: both name the write by its `revisionId` |
| Format | `format`, `list`, `setPageSetup`, `insertPageBreak` |
| Tables | `insertTable`, `editTable`, `pasteCells` |
| Pictures | `insertImage`, `resizeImage`, `removeImage` |
| Headers, footers, notes, contents | `createHeaderFooter`, `setTitlePage`, `insertPageField`, `insertNote`, `deleteNoteRefs`, `insertToc`, `updateToc` |
| Review | `reviewChanges`, `addComment`, `replyComment`, `resolveComment`, `deleteComment` |

**Refusals.** Reject a write with a `DocxParagraphEditError`; the editor shows a notice for it:

| `kind` | Meaning | The editor |
|---|---|---|
| `conflict` | The file has another version | lays it out again and drops its undo steps |
| `busy` | Another writer holds the file | takes no edits for a few seconds |
| `refused` | This place cannot be edited; `reason` says why | says so; typed text is kept and can be copied |
| `invalid`, `failed` | Anything else, with a `message` | shows the message |

```ts
import type { DocxParagraphEditError } from "amba-office-vue/word";

export function conflict(currentVersion: string): DocxParagraphEditError {
  return { kind: "conflict", message: "The file has changed.", currentVersion };
}
```

## Closing

Typed text is written after a short pause, so a view that closes may still owe some. `closing` lets
the host finish that:

| Member | What it does |
|---|---|
| `lastWrites(job, window)` | Runs `job.run()`, then keeps `job.owed()`, the text the file did not take. Must not reject. The component is often gone by then, so its events reach nobody. `window`: the window closes too |
| `onWindowClose(flush)` | Calls `flush` before the window closes and waits for its promise |
| `typedBy(typing)`, `leaving()` | The host keeps `typing`; `leaving()` returns `typing.leaving()` |
| `held()` | The last writes of this file from a view closed before, or `null`. A file opened again waits for them |
| `isOther()` | Another file is asked for in the same view while this one is still written. Always false with a `:key` per file |
| `offerKept(ready, lines)` | Once `ready()`, offers text kept earlier, unless `lines()`, the file's paragraphs, have it |

The example hands on text that was not written but does not wait for a closing window. A host that
closes its own windows should fill in `onWindowClose`.

## Texts

The package has English texts, `wordMessages`. `wordText(key, params, messages)` takes yours first and
falls back to them:

```ts
import { wordText, type WordMessages, type WordPort, type WordTextKey } from "amba-office-vue/word";

const german: Partial<WordMessages> = { wtoc_update: "Inhaltsverzeichnis aktualisieren" };

export const t: WordPort<WordTextKey>["t"] = (key, params) => wordText(key, params, german);
```

`Record<WordTextKey, string>` in place of `Partial<WordMessages>` makes a missing text a type error.
The format bar and the tips take their texts from `provideOfficeI18n` of the main entry.
Write keys with the Mac's signs (`⌘Z`): people on other systems are shown `Ctrl+Z`, also in your own texts.

## Fonts

Pages are drawn with the browser's fonts. To bring your own, give their loader once for the whole page:

```ts
import { installWordFonts } from "amba-office-vue/word";

const loaded = new Set<() => void>();

installWordFonts({
  request(font) {
    void document.fonts.load(font).then((faces) => faces.length && loaded.forEach((cb) => cb()));
  },
  onLoaded(cb) {
    loaded.add(cb);
    return () => void loaded.delete(cb);
  },
});
```

Use the fonts the engine lays out with; with others, letters do not stand where the caret does.

## Marks and menu

`extras` gets a view of the editor: `layout`, `root()`, `reveal(page, yPt)`, `userBusy()`, `locked()`
and `notice(key)`. It returns `marksFor(page)`, `menuItems(paragraph)` and `history`. `fragmentsOnPage`
gives the boxes of a page's paragraphs:

```ts
import { ref } from "vue";
import { fragmentsOnPage, type WordExtras, type WordExtrasView } from "amba-office-vue/word";

export function changedParagraphs(view: WordExtrasView, changed: () => Set<number>): WordExtras {
  return {
    marksFor(page) {
      const layout = view.layout.value;
      if (!layout) return [];
      return fragmentsOnPage(layout, page)
        .filter((f) => changed().has(f.paragraph))
        .map((f) => ({ rect: f.rect, kind: "changed" }));
    },
    menuItems: () => [],
    history: { view: ref(null), close: () => {}, undo: () => {} },
  };
}
```

A mark has the class `word-page-mark--` and its `kind`; its look is yours:

```css
.word-pages-viewer .word-page-mark.word-page-mark--changed {
  background: rgb(250 204 21 / 0.3);
}
```

`menuItems` gets the clicked paragraph counted from 1, or `null` beside the text.

## Theme

Colours come from the `--ao-*` variables of the main sheet, light and dark, see
[Theme](COMPONENTS.md#theme). `dist/word.css` holds only the utilities the editor adds and sets no
variable. The pages stay white in the dark theme. `word-pages-viewer`, `word-page-mark` and the
`data-testid`s are stable hooks.

## What it does not do

- It does not read or write files, and it brings no engine: `WordHost` is yours to fill.
- It draws no right-click menu and no window around itself.
- It does not merge edits of several people. A second writer is noticed by the version, not combined.
- Undo ends with the view, and when another writer changes the file.
- It does not make new files, print, or export.
- Fields, content controls and tables inside tables are shown but not edited; the engine refuses, and
  the editor says why.
- A `.doc` takes fewer edits than a `.docx`; the editor offers a copy instead.
- Server-side rendering is not supported: pages are drawn on canvases.
