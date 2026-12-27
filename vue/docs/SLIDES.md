# Slide editor

`SlideEditor` of [amba-office-vue](../README.md) shows a `.pptx`, `.pptm` or `.ppt` file and edits it in
place: text and its format, shapes, tables, charts, pictures, speaker notes and the slides themselves.
It has an entry of its own, `amba-office-vue/slides`; the main entry does not load it.

**Contents:** [Overview](#overview) · [Smallest example](#smallest-example) · [Props, events and members](#props-events-and-members) ·
[The port](#the-port) · [Toolbar](#toolbar) · [Reads and writes](#reads-and-writes) · [Closing](#closing) · [Texts](#texts) ·
[Fonts](#fonts) · [Marks and menu](#marks-and-menu) · [Theme](#theme) · [What it does not do](#what-it-does-not-do)

## Overview

The editor lays out nothing and writes nothing itself. The host's engine draws the slides and changes
the file; the editor paints them, keeps the caret and the selection, and asks for each change.

```mermaid
flowchart LR
    E[SlideEditor] -- "layout · slide" --> H[SlideHost<br/>your engine]
    E -- "edit, based on a version" --> H
    H -- "new version, or a refusal" --> E
    P[SlidePort<br/>texts · dialogs · settings] --> E
```

What the host gives is one object, `SlidePort`, made in the setup of the component around the editor.
Its method `host()` returns the `SlideHost`: the reads and writes of the file shown.

## Smallest example

```sh
npm install amba-office-vue amba-office-render vue reka-ui
```

Load both style sheets, the main one first:

```ts
// main.ts
import "amba-office-vue/dist/amba-office-vue.css";
import "amba-office-vue/dist/slides.css";
```

```vue
<!-- SlideFileView.vue -->
<script setup lang="ts">
import { h, ref, type FunctionalComponent } from "vue";
import { DialogContent, DialogDescription, DialogOverlay, DialogPortal, DialogRoot, DialogTitle } from "reka-ui";
import { provideSlidePort, SlideEditor, slideText, type DocumentClosing, type SlideHost, type SlideTextKey } from "amba-office-vue/slides";

const props = defineProps<{
  /** With its extension. */
  name: string;
  /** Another value draws the deck again. */
  version: string;
  host: SlideHost;
  /** Takes text the file did not get. A function, not an event: a closed component emits nothing. */
  keepText: (text: string) => void;
}>();
const emit = defineEmits<{ (e: "failed", message: string): void }>();

type Typing = Parameters<DocumentClosing["typedBy"]>[0];
let typing: Typing | null = null;

const Content: FunctionalComponent = (_, { attrs, slots }) =>
  h(DialogPortal, () => [h(DialogOverlay, { class: "slide-dialog-back" }), h(DialogContent, { ...attrs, class: ["slide-dialog", attrs.class] }, slots)]);
Content.inheritAttrs = false;

const ZoomCluster: FunctionalComponent<{ prefix: string; percent: number; fit: boolean; fitLabel: string }, { step: (dir: 1 | -1) => void; fit: () => void }> = (p, { emit }) => [
  h("button", { type: "button", onClick: () => emit("step", -1) }, "−"),
  h("span", `${p.percent}%`),
  h("button", { type: "button", onClick: () => emit("step", 1) }, "+"),
  h("button", { type: "button", "aria-pressed": p.fit, onClick: () => emit("fit") }, p.fitLabel),
];
ZoomCluster.props = ["prefix", "percent", "fit", "fitLabel"];
ZoomCluster.emits = ["step", "fit"];

provideSlidePort<SlideTextKey>({
  file: { key: () => props.name, has: () => true, name: () => props.name, version: () => props.version },
  host: () => props.host,
  errorText: (e) => (e as { message?: string } | null)?.message ?? String(e),
  isStale: (e) => (e as { kind?: string } | null)?.kind === "conflict",
  refusalText: () => null,
  t: (key, params) => slideText(key, params),
  locale: () => "en",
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
  useHighlightDismiss: () => {},
  dialog: { Dialog: DialogRoot, DialogContent: Content, DialogTitle, DialogDescription },
  PicturePicker: null,
  ZoomCluster,
  barEnd: null,
  drop: null,
  extras: () => ({ marks: ref([]), flashedSlides: ref([]), menuItems: () => [], history: { view: ref(null), close: () => {}, undo: () => {} } }),
});
</script>

<template>
  <SlideEditor @fallback="emit('failed', $event)" />
</template>

<style>
.slide-dialog-back {
  position: fixed;
  inset: 0;
  background: rgb(0 0 0 / 0.4);
}
.slide-dialog {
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
import type { SlideHost } from "amba-office-vue/slides";
import SlideFileView from "./SlideFileView.vue";

defineProps<{ file: { name: string; version: string; host: SlideHost } }>();
const lost = ref("");
</script>

<template>
  <p v-if="lost">Not written: {{ lost }}</p>
  <div style="height: 80vh">
    <SlideFileView :key="file.name" :name="file.name" :version="file.version" :host="file.host" :keep-text="(text) => (lost = text)" />
  </div>
</template>
```

## Props, events and members

| Prop | What it is |
|---|---|
| `initialSlideIndex` | The slide shown first, from 0 |
| `target`, `targetKey` | A place to go to (`DocumentTarget`): a slide, a text or a shape on it, a quoted text. Another `targetKey` goes to the same place again |
| `readOnly` | No edits: text can be selected, copied and searched |
| `pdfExport` | Your host answers `exportPdf`: the PDF button and its menu entry show. Off by default |
| `exportingPdf` | The PDF is being written: the button waits |
| `saveCopy` | Your host answers `upgradeLegacy`: the buttons for a `.pptx` copy of a `.ppt` show. Off by default |

| Event | When |
|---|---|
| `targetResult` | `"found"`, `"not_found"`, or `"unsupported"` for a place of another format |
| `placeSelected` | The user chose another place, or none (`null`) |
| `requestContextMenu` | A right-click or the menu key: position, place, selected text and `items`. The host draws the menu |
| `update:slideIndex` | Another slide is shown, from 0 |
| `fallback` | The deck could not be drawn; the message says why. Show something else |
| `exportPdf` | The user asks for a PDF; `notes`: with the speaker notes |
| `upgradeLegacy` | The user asks for a `.pptx` copy of a `.ppt` |

Members of the component, through a template ref: `current` (from 0), `go(slide)`, `zoomPercent`,
`setZoom("fit" | percent)`, `zoomStep(1 | -1)`, `openFind()` and `view`, the [handle](COMPONENTS.md#viewer) for an app with bars of its own. The other members are the editor's
inner parts, for tests; they change without notice.

## The port

Every method is asked when it is needed, so it may read refs. `useBusy`, `useHighlightDismiss`,
`drop.pictures`, `drop.useTarget` and `extras` are called once, in the editor's setup.

| Member | What the host gives |
|---|---|
| `file` | `key()`: the same while the same file is shown. `has()`: there is a file. `name()`: with its extension, which decides whether it can be edited and whether it is a `.ppt`. `version()`: another value draws the deck again |
| `host()` | The reads and writes of the file shown now, or `null`. Asked anew for each one |
| `errorText(e)`, `isStale(e)` | A refused read as text; whether it was refused because the file has changed |
| `refusalText(message)` | Your own phrase for an edit a `.ppt` cannot hold, see [Refusals](#reads-and-writes); `null` for the editor's |
| `t(key, params)`, `locale()` | A text, see [Texts](#texts); its language. Another language draws the deck again |
| `useBusy()` | `busy`: another writer holds the file; no edits until it is false |
| `closing` | The end of the view, see [Closing](#closing) |
| `setting` | `load` and `save` of two choices that are remembered, `"notesOpen"` and `"pdfNotes"` |
| `useHighlightDismiss(active, clear)` | Calls `clear` on Escape or a press elsewhere, while `active` |
| `dialog` | `Dialog` (`open`, `update:open`), `DialogContent`, `DialogTitle`, `DialogDescription`. The content is placed by the host and passes on attributes and classes |
| `PicturePicker` | Prop `title`; emits `pick` with a path the host can read, and `close`. `null`: pictures are neither inserted nor replaced from the menus |
| `ZoomCluster` | Props `prefix`, `percent`, `fit`, `fitLabel`; emits `step` and `fit` |
| `barEnd` | An element outside the view for the zoom, or `null` for the editor's own bar. With an element, the host also shows that a file is locked |
| `toolbar` | Optional: commands to hide, move and add, see [Toolbar](#toolbar). An object, a ref or a getter |
| `viewer` | Optional: the file is only shown, without any bar; see [viewer](COMPONENTS.md#viewer). `{ navigator: true }` keeps the strip of slides |
| `drop` | Pictures dropped on the view, or `null`. `pictures(o)` makes what `useTarget(el, target)` then listens for: `accepts(payload)` and `drop(payload)`, which calls `o.insert(path)` for each |
| `extras(view)` | Marks, menu entries and history of your own, see [Marks and menu](#marks-and-menu) |
| `placeClass` | Optional classes on the place of `target`: `mark` on a quote or a shape, `page` on a whole slide |
| `live`, `onMemoryReport`, `debug` | Optional, for tests: the layouts and slides held, their pictures, and the mounted view |

## Toolbar

The commands are in tabs, as in the Word editor. Notices, the slide's number and Find are shown with every tab; a deck
that cannot be edited has only View. The text format commands in Home are always there, and grey while no text is being
typed. A press on the toolbar leaves the caret in the text. A host changes the toolbar with `toolbar` of the port, by the
ids below ([how](COMPONENTS.md#toolbar-with-tabs)):

| Tab | Commands |
|---|---|
| `home` | `undo` `redo`, `font` `sizeDown` `size` `sizeUp`, `bold` `italic` `underline` `strike` `fontColor`, `align:left` `align:center` `align:right` `align:justify` `bullets` `indentLess` `indentMore` |
| `insert` | `picture` (with a `PicturePicker`) `insertTable` `insertChart`, `textBox` |
| `slide` | `slideAdd` `slideDuplicate` `slideDelete`, `slideUp` `slideDown`, `slideLayout` |
| `view` | `thumbs` `notes`, `zoom`, `copyText`, `pdf` (with `pdfExport`) |
| `shape` | Only with a shape selected: `arrange:front` `arrange:forward` `arrange:backward` `arrange:back`, `shapeDuplicate` `shapeDelete`, `replacePicture` or `chartData` |
| `table` | Only with a cell of a table pressed or typed in: `table:row_above` `table:row_below` `table:col_left` `table:col_right`, `table:delete_row` `table:delete_col` |
| `end` | `prev` `position` `next` `find` |

The zoom goes to a header of your own with `barEnd`.

## Reads and writes

`SlideHost` is `SlideReads` and `SlideWrites`. **Slides are counted from 1**, except in the layout and
in `slide`, the read of a drawn slide: there they are counted from 0. Paragraphs are counted from 0 in
their shape and offsets are code points. The boxes in a layout are points; the frame a write gets is in
EMU (12 700 to a point) and its `rot` in 60 000ths of a degree. A `shapeId` is the shape's id in the file.

**Versions.** Each layout has a `fileVersion`, any string that changes with the file. Each write gets
the version it is based on, `base`. When the file has another one by then, reject with
`{ kind: "conflict" }`; otherwise write and answer with the new `fileVersion`. That is what keeps two
writers from overwriting each other. The editor reads the layout again after each write.

| Read | Answer |
|---|---|
| `layout` | The slides with their shapes, notes, text lines and empty placeholders. `lines`: the text lines of each slide as bytes in base64; without them a line of text is selected only as a whole. `digest`: a slide that keeps it is not fetched again |
| `firstSlides` | Optional: the first `count` slides of a deck that was not read yet, as a `layout` with `partial` set to the number of slides the whole deck is likely to have (a number, not the object of a Word layout). Without `partial` it is the whole deck. The editor shows them and asks for `layout`; until that is there nothing is edited, and a slide, a place or a text asked for beyond them is shown when it comes |
| `slide` | The display list of one slide of a version, as bytes |
| `layouts` | The layouts of the deck, and which one each slide has |
| `chartData`, `tableGrid` | The numbers of a chart; the column widths and row heights of a table |
| `textFormat` | The format at the caret or over a selection |

| Writes | Methods |
|---|---|
| Slides | `editSlides` (add, duplicate, delete, move: all in one write), `changeLayout`, `setNotes` |
| Undo | `revert`, which names the write by its `revisionId` |
| Text | `editText`, `createText` for a new box or an empty placeholder, `formatText`, `shiftLevels` |
| Shapes | `transformShape`, `reorderShape`, `duplicateShape`, `pasteShapes`, `deleteShape` |
| Pictures | `insertPicture`, `replaceImage` |
| Tables and charts | `insertTable`, `editTable`, `insertChart`, `setChartData` |

**Refusals.** Reject a write with a `SlideEditError`, or a `SlideTextError` for text and its format; the
editor shows a notice for it:

| `kind` | Meaning | The editor |
|---|---|---|
| `conflict` | The file has another version | draws it again and drops its undo steps |
| `busy` | Another writer holds the file | takes no edits for a few seconds |
| `refused` | This text cannot be edited; `reason` says why | says so; `noChange` shows nothing |
| `invalid`, `failed` | Anything else, with a `message` | shows the message |

For an edit a `.ppt` cannot hold, start the message with a code of the form `ppt_shape_unsupported`. The
editor then shows `refusalText`, or its own text, and offers the copy when `saveCopy` is set.

```ts
import type { SlideEditError } from "amba-office-vue/slides";

export function conflict(currentVersion: string): SlideEditError {
  return { kind: "conflict", message: "The file has changed.", currentVersion };
}
```

## Closing

Typed text and notes are written after a short pause, so a view that closes may still owe some.
`closing` (`DocumentClosing`, the same as the Word editor's) lets the host finish that:

| Member | What it does |
|---|---|
| `lastWrites(job, window)` | Runs `job.run()`, then keeps `job.owed()`, the text the file did not take. Must not reject. The component is often gone by then, so its events reach nobody. `window`: the window closes too |
| `onWindowClose(flush)` | Calls `flush` before the window closes and waits for its promise |
| `typedBy(typing)`, `leaving()` | The host keeps `typing`; `leaving()` returns `typing.leaving()` |
| `held()` | The last writes of this file from a view closed before, or `null`. A file opened again waits for them |
| `isOther()` | Another file is asked for in the same view while this one is still written. Always false with a `:key` per file |
| `offerKept(ready, lines)` | Once `ready()`, offers text kept earlier, unless `lines()`, the texts of the deck, have it |

The example hands on text that was not written but does not wait for a closing window. A host that
closes its own windows should fill in `onWindowClose`.

## Texts

The package has English texts, `slideMessages`. `slideText(key, params, messages)` takes yours first and
falls back to them:

```ts
import { slideText, type SlideMessages, type SlidePort, type SlideTextKey } from "amba-office-vue/slides";

const german: Partial<SlideMessages> = { slides_add: "Neue Folie" };

export const t: SlidePort<SlideTextKey>["t"] = (key, params) => slideText(key, params, german);
```

`Record<SlideTextKey, string>` in place of `Partial<SlideMessages>` makes a missing text a type error.
The format bar and the tips take their texts from `provideOfficeI18n` of the main entry.
Write keys with the Mac's signs (`⌘Z`): people on other systems are shown `Ctrl+Z`, also in your own texts.

## Fonts

Slides are drawn with the browser's fonts. To bring your own, give their loader once for the whole page;
the Word editor uses the same one:

```ts
import { installDocumentFonts } from "amba-office-vue/slides";

const loaded = new Set<() => void>();

installDocumentFonts({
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

`extras` gets a view of the editor: `layout`, `current`, `root()`, `go(slide)`, `userBusy()`, `locked()`
and `notice(key)`. It returns `marks` on the slide shown, `flashedSlides` (from 0) whose thumbnails get
the class `sdv-thumb--flashed`, `menuItems(slide, shape)` and `history`; `exposed` adds members to the
component. Slides are counted from 0 here:

```ts
import { computed, ref } from "vue";
import type { SlideExtras, SlideExtrasView } from "amba-office-vue/slides";

/** `changed`: the ids of the changed shapes of a slide. */
export function changedShapes(view: SlideExtrasView, changed: (slide: number) => Set<string>): SlideExtras {
  return {
    marks: computed(() => {
      const shapes = view.layout.value?.slides[view.current.value]?.shapes ?? [];
      return shapes.filter((s) => changed(view.current.value).has(s.id)).map((s) => ({ rect: s.rect, kind: "changed" }));
    }),
    flashedSlides: ref([]),
    menuItems: () => [],
    history: { view: ref(null), close: () => {}, undo: () => {} },
  };
}
```

`SlideMark` is the type of one mark: a `rect` in points, a `kind`, and if wanted a `text` to draw over the
place. `shapeKey` and `shapesOf` name the shapes of a slide the way the editor does.

A mark has the class `slide-mark--` and its `kind`; its look is yours:

```css
.slide-deck-viewer .slide-mark.slide-mark--changed {
  background: rgb(250 204 21 / 0.3);
}
```

The editor's own kinds are `find`, `current`, `ref`, `sel`, `shape`, `caret` and `edit`: choose other names.

## Theme

Colours come from the `--ao-*` variables of the main sheet, light and dark, see
[Theme](COMPONENTS.md#theme). `dist/slides.css` holds only the utilities the editor adds and sets no
variable. The slides keep their own colours in the dark theme. `slide-deck-viewer`, `slide-mark`,
`sdv-thumb` and the `data-testid`s are stable hooks.

## What it does not do

- It does not read or write files, and it brings no engine: `SlideHost` is yours to fill.
- It draws no right-click menu and no window around itself.
- It does not merge edits of several people. A second writer is noticed by the version, not combined.
- Undo ends with the view, and when another writer changes the file.
- It does not make new files, write the PDF, or run a slide show; animations are not played.
- Text inside charts and SmartArt is shown but not edited; the engine refuses, and the editor says why.
- A `.ppt` takes fewer edits than a `.pptx`: nothing can be inserted or duplicated in it.
- Server-side rendering is not supported: slides are drawn on canvases.
