# amba-office-vue components

Every component of [amba-office-vue](../README.md) with its props, events, ports and stable
class hooks. Start with the [README](../README.md) for the picture and a quick start.

**Contents:** [Overview](#overview) · [Component map](#component-map) · [Install and vendoring](#install-and-vendoring) ·
[Use](#use) · [Format bar](#format-bar) · [Toolbar with tabs](#toolbar-with-tabs) · [Sheet tabs](#sheet-tabs) · [Find and replace](#find-and-replace) ·
[Sort and filter](#sort-and-filter) · [Formula bar](#formula-bar) · [Grid controls](#grid-controls) ·
[Pivot tables](#pivot-tables) · [Notes and history](#notes-and-history) · [Password prompt](#password-prompt) ·
[Grid controller](#grid-controller) · [Sheet editor](#sheet-editor) · [Sheet editor parts](#sheet-editor-parts) · [Theme](#theme) · [Develop](#develop)

## Overview

Vue 3 UI primitives shared by the viewers and editors built on the
[amba-office](https://crates.io/crates/amba-office) crate: an offline `Icon`, a `HelpTip` ([?]
with an explanation), `Tooltip` parts, a `Switch`, the office format bar (`OfficeFormatBar`) and a spreadsheet grid's
sheet tabs, find and replace bars, AutoFilter and "Sort…" dialog, formula bar, small grid
controls and pivot views. Built on [Reka UI](https://reka-ui.com).

Styling uses Tailwind 4 utilities with the `ao:` prefix, compiled into one committed sheet,
`dist/amba-office-vue.css`. The sheet holds only the theme variables and the utilities the
components use: no reset or preflight, no element selectors, no cascade layers. A host keeps its
own reset (Tailwind 3 or 4, or none) and does not need Tailwind to use the package.

## Component map

![amba-office-vue component map](https://raw.githubusercontent.com/ltdangkhoa/amba-office/main/docs/img/vue-parts.svg)

Each component draws a port: refs it reads and calls it makes. amba-office-render's headless
cores, mirrored into refs, fit them:

```mermaid
flowchart LR
    subgraph R[amba-office-render · headless]
        direction TB
        cf[createCellFind<br/>createCellReplace]
        af[createAutoFilter<br/>createSortRange]
        st[createSheetTabs]
        se[createStructureEdit]
        pv[createPivotCreate<br/>createPivotFields]
        hl[createFormulaHintList]
    end
    subgraph V[amba-office-vue]
        direction TB
        CFB[CellFindBar<br/>CellReplaceBar]
        AFL[AutoFilterLayer<br/>SortDialog]
        STB[SheetTabBar]
        SD[StructureDialog]
        PV[PivotCreateDialog<br/>PivotFieldPanel]
        FH[FormulaHintPopup]
    end
    cf -- CellFindPort · CellReplacePort --> CFB
    af -- AutoFilterPort · SortDialogPort --> AFL
    st -- SheetTabsPort --> STB
    se -- StructureDialogPort --> SD
    pv -- PivotCreatePort · PivotFieldsPort --> PV
    hl -- FormulaHintListPort --> FH
```

## Install and vendoring

```sh
npm install amba-office-vue amba-office-render vue reka-ui
```

The package ships TypeScript and `.vue` sources (`src/`); a bundler with the Vue plugin (Vite,
`@vitejs/plugin-vue`) compiles them. Its types are declaration files (`types/`), so your strict
compiler options do not count for our sources, and plain `tsc` reads them too. Or vendor `src/` and `dist/` into your project.

## Use

```ts
// main.ts
import { createApp, ref } from "vue";
import "amba-office-vue/dist/amba-office-vue.css";
import { provideOfficeI18n, registerIconCollections } from "amba-office-vue";
import App from "./App.vue";

// Icons: the package registers the few icons it uses. Register your own Iconify subset
// (IconifyJSON collections) to draw other names; unknown names draw the fallback icon.
// Nothing is fetched from the network.
registerIconCollections(myCollections, { fallback: "mdi:shape-outline" });

const app = createApp(App);
// i18n: vi and en ship with the package; pass a ref to follow your app's language, and
// extra locales or replacement strings per locale (`{name}` placeholders are filled by the
// components).
const locale = ref("vi");
provideOfficeI18n(locale, { ja: { help_tip_label: "詳しい説明" } }, app);
app.mount("#app");
```

```vue
<script setup lang="ts">
import { ref } from "vue";
import { HelpTip, Icon, Switch } from "amba-office-vue";
const on = ref(false);
</script>

<template>
  <label>
    <Icon icon="mdi:help-circle-outline" width="16" />
    Follow
    <Switch v-model:checked="on" />
    <HelpTip text="Moves the view to each change as it happens." side="bottom" content-class="z-[60]" />
  </label>
</template>
```

Classes you pass (`class`, `content-class`) are merged with the component's defaults: a utility
that conflicts with a default (`z-[60]` against the tip's `ao:z-50`) replaces it, prefixed or not.

## Format bar

`OfficeFormatBar` draws the controls an adapter builds from a file's format readout and reports
what the user picked; the adapter turns `run(id, value)` into its own edit command.

```vue
<script setup lang="ts">
import { FONTS, OfficeFormatBar, type FormatControl } from "amba-office-vue";

const controls: FormatControl[] = [
  { kind: "select", id: "font", label: "Font", value: "Calibri", options: FONTS.map((f) => ({ value: f, label: f })), width: 124 },
  { kind: "toggle", id: "bold", icon: "mdi:format-bold", label: "Bold", shortcut: "⌘B", active: false },
  { kind: "button", id: "clear", icon: "mdi:format-clear", label: "Clear", secondary: true },
];
</script>

<template>
  <OfficeFormatBar :controls="controls" fit @run="(id, value) => apply(id, value)" />
</template>
```

Icons named by your controls come from the collections you register with
`registerIconCollections`; the bar's own (`mdi:dots-horizontal`, `mdi:menu-down`, `mdi:check`)
are built in. The `office-format-bar` and `fb-*` class names are stable hooks for host styles and
tests.

With `fit` the bar stays on one row and moves what has no room into its "more" menu, the right end first. A
control's `fold` changes that order: the lowest number goes first, equal numbers go together, `false` stays. With
`named` the menu is a list with the names of the commands.

## Toolbar with tabs

`OfficeToolTabs` is a row of tabs over the format bar of the open one. The Word, slide and sheet editors use it. A click opens a
tab, a double-click hides the commands, the arrow keys go from tab to tab. The `status` slot and the `end` commands
are shown with every tab.

```vue
<OfficeToolTabs
  :tabs="[
    { id: 'home', label: 'Home', controls: homeControls },
    { id: 'table', label: 'Table', controls: tableControls, context: true },
  ]"
  :end="[{ kind: 'button', id: 'find', icon: 'mdi:magnify', label: 'Find' }]"
  :setup="setup"
  @run="(id, value) => apply(id, value)"
  @done="focusDocument"
/>
```

A `context` tab comes and goes with the selection and never opens by itself. A tab without commands is not shown.

One [?] stands at the right end of the tabs: the `help` of the open tab, then the `help` of the toolbar.

`setup` is a `ToolbarSetup`, what a host changes in an editor's toolbar. Leave it out for the editor's own order:

| Part | What it does |
|---|---|
| `hide` | Ids of commands to leave out |
| `move` | By command id, a place: `{ tab, before }`. `before` is the id of another command; without it the command goes to the end of the tab |
| `add` | Commands of your own: a place, a `control` as in the format bar, and `run(value)`. Give it a `fold` if it should stay long in a narrow bar |

The place `tab: "end"` is right of the tabs, always shown; nothing folds there.

## Sheet tabs

`SheetTabBar` is a spreadsheet grid's tab row: "+", the sheet list, the tabs (the active one
raised, tab colours as a thin bar), rename in place, drag to move, the delete confirm with the
`#REF!` count, the unhide list and the tab colour palette. It draws a host model, a
`SheetTabsPort`: refs for the tabs (`visible`, `hidden`, `listed`, `names`, `activeName`,
`canEdit`) and calls for the changes (`add`, `insertAfter`, `rename`, `remove`, `duplicate`,
`move`, `hide`, `unhide`, `setColor`). The host also translates the reasons it owns (`nameProblem`
for its name rules, `offReason` for an edit the file's format cannot save) and shows `notice`s.
A new name the file does not take stays in its box (`rename` answers `false`). With `sheetsMark`,
which changes once another writer changed the file, that name leaves its tab then and goes only to
one the user picks: no format tells whether a sheet of the same name is still the same sheet.
amba-office-render's headless `createSheetTabs`, mirrored into refs, fits it.

```vue
<SheetTabBar
  :model="tabs"
  :busy-tip="busyText"
  @request-context-menu="(r) => openMenu(r.x, r.y, r.items)"
  @focus-grid="grid.focus()"
/>
```

A right-click asks the host to draw the menu (`requestContextMenu` with the items to run). The
`sheet-tabbar`, `sheet-tab`, `sheet-panel*` class names and the `data-testid`s are stable hooks.

The grid's focus is on a text field inside `canvas-scroller`, also while no cell is edited: input
methods work only in one, and get the first letter of a cell this way. The field
(`canvas-cell-standby`) is unseen and empty until text arrives; then the same element is the cell
editor (`canvas-cell-editor`). Give the grid the focus with `shell.focusGrid()` or by focusing the
scroller, and ask "is the focus in the grid" with `contains`. Keys pressed on a selected cell reach
the host with the scroller as their target.

## Find and replace

`CellFindBar` floats at the top right of a grid: the find box, the match count, ↑ ↓, ✕ and the
toggle of the replace row; put `CellReplaceBar` in its slot. Both draw host state through
`CellFindPort` and `CellReplacePort` (amba-office-render's `createCellFind` and
`createCellReplace`, mirrored into refs, fit them).

```vue
<CellFindBar v-if="find.shown.value" :find="find" :replace="replace" :editable="canEdit">
  <CellReplaceBar v-if="replace.open.value" :replace="replace" :find="find" @done="grid.focus()" />
</CellFindBar>
```

## Sort and filter

`AutoFilterLayer` goes in a grid's overlay: a ▾ button at the right edge of each header cell of a
filter (a funnel on a filtered column) and the open column's popover, kept inside the visible
grid (`view-width`, `view-height`). It draws an `AutoFilterPort`: `buttons` and `popover` refs and
the calls `openFor`, `close`, `apply`, `applyRule`, `clear` and `sortBy`. With `rules`, a
`FilterRuleModel`, a column also offers the rule form (conditions with And/Or; for numbers and dates between,
top 10, above/below average, date buckets; for a text, when the model has `textOps`, contains, begins with and ends with); the model's label keys are the package's
(`filter_op_eq`, `filter_dyn_month`, …) or amba-office-render's, which add a `canvas_` prefix.
`SortDialog` draws a `SortDialogPort` (`dialog`, `confirm`, `cancel`); it offers several columns when
`dialog.maxKeys` is over 1. amba-office-render's
`createAutoFilter`, `filterRuleDraft`/`filterRuleOf` with its `FILTER_*` lists, and
`createSortRange`, mirrored into refs, fit them.

```vue
<AutoFilterLayer :filter="filter" :view-width="w" :view-height="h" @done="grid.focus()" />
<SortDialog v-if="sort.dialog.value" :sort="sort" @done="grid.focus()" />
```

`other-note` replaces the popover's note for a criterion the host does not edit. The `ff-btn`,
`fp*`, `fr*` and `canvas-sort-*` class names and the `data-testid`s are stable hooks.

The views' own icons (`mdi:plus`, `mdi:menu`, `mdi:menu-down`, the chevrons, `mdi:cancel`,
`mdi:check`, `mdi:magnify`, `mdi:find-replace`, `mdi:close`, `mdi:filter`,
`mdi:filter-cog-outline`, `mdi:filter-remove-outline`, `mdi:sort-alphabetical-ascending` and
`-descending`) are built in; the tab menu's item icons are named for the host's menu to draw.

## Formula bar

`FormulaBar` is a spreadsheet's Name box, fx and formula box. It is read-only by default. With
`editable`, a focus in the box emits `begin` (start the active cell's edit session); while
`editing`, the box is a second view of the host's draft: it emits `input`, hands Enter, Tab, F4
and Esc (and ↑/↓ while `list-open`) to the host as `key`, and shows ✓/✗ (`commit`, `cancel`).
While `checking` (the committed text still waits for its check) every key goes to the host.
`runs` colours the references of a formula being edited; `dimmed` greys a spill's anchor
formula. With `navigable` the Name box takes a typed address and emits `goto` (0-based row and
column). The chevron grows the bar to five lines and its bottom edge drags to any height.

`FormulaHintPopup` draws a `FormulaHintListPort` under the field with the focus: `open`, `items`,
`index`, `hint`, `anchor` and `accept`. amba-office-render's `createFormulaHintList`, mirrored
into refs, fits it.

```vue
<FormulaBar :coordinate="addr" :value="text" editable :editing="editing" navigable :runs="runs"
  @begin="edit.open()" @input="(v) => (edit.draft = v)" @key="edit.onKey" @goto="grid.goto" />
<FormulaHintPopup :hints="hints" />
```

The `formula-*`, `cell-coord-*` and `fx-*` class names and the `data-testid`s are stable hooks.

## Grid controls

Small views of a spreadsheet grid, each over plain props or a small port:

- `ValidationDropdown`: the ▾ button of a list-validated cell (`box` in overlay pixels) and its
  list (`items`, `open`, `index`); it emits `toggle`, `pick` and `hover` and never takes the
  focus, so the host's grid keys drive it. The list flips above the cell near the bottom. Only the
  rows in view are drawn, so a list of 10,000 values opens like a short one.
- `ConfirmDialog`, shown with `askConfirm(question)`: a question over the window with OK alone, two
  answers, or three (Yes / No / Cancel). It resolves with `confirm`, `no` or `cancel`; Esc is Cancel.
  `destructive` starts it on Cancel.
- `PromptDialog`, shown with `askPrompt(question)`: a question answered with a text, and a check box
  with `check`. It resolves with `{ value, checked }`, or null on Cancel. Questions of `askPrompt`
  and `askConfirm` wait for each other.
- `NumberFormatDialog`: "More number formats". It previews the typed code through the host's
  `preview(code)` and checks it with `codeProblem(code)` (amba-office-render's
  `numberCodeProblem` fits); Enter or OK emits `apply`, Esc or Cancel `cancel`.
- `SelectionStatsBar`: Sum, Average, Count, Numerical count, Min and Max of the selection
  (`stats`, `shown`), a click copies a value (`copied`), the ⌄ menu emits `toggle`. Pass
  amba-office-render's `statText` as `stat-text` to write the stats as it does.
- `StructureDialog`: the Insert / Delete cells dialog over a `StructureDialogPort` (`dialog`,
  `dialogOptions`, `confirm`, `cancel`); amba-office-render's `createStructureEdit`, mirrored
  into refs, fits it. It emits `done` when it closes.
- `ContextMenu`: a context menu at `at` (client coordinates) with `items` (`ContextMenuItem`),
  inside the window. It takes the focus, gives it back, emits `close`, and then runs the picked
  item. `ContextMenuList` is its list, for a host with a menu box of its own: it emits `pick` and
  `closeAll`. `groupCellMenu(items, labels)` sorts a sheet's cell entries into submenus. The
  `data-item-id`s and the `context-menu-*` and `ctx-*` class names are stable hooks.
- `ZoomControl`: the zoom presets (`pct`, `options`, `tall`), emitting `set`.
- `ResizeGuide`: the dashed guide and size tip of a column or row resize (`guide`).

```vue
<ValidationDropdown :box="cellBox" :items="list" :open="open" :index="i" :view-width="w" :view-height="h"
  @toggle="toggle" @pick="pick" @hover="(n) => (i = n)" />
<StructureDialog v-if="structure.dialog.value" :structure="structure" @done="grid.focus()" />
<SelectionStatsBar :stats="stats" :shown="shown" :stat-text="statText" @toggle="toggleStat" @copied="(text) => rememberText(text, locale)" />
```

The `vd-*`, `canvas-numfmt-*`, `sel-stat*`, `canvas-structure-*`, `canvas-zoom-*` and `resize-*`
class names and the `data-testid`s are stable hooks.

## Pivot tables

- `PivotFieldPanel`: the PivotTable Fields pane, docked beside the grid. The source fields
  have checkboxes and a search box; chips drag between Filters, Columns, Rows and Values and
  reorder within one, or move with the keyboard (arrows, Delete, Enter or Space for the chip
  menu). The chip menu sets a value's aggregate and number format, groups a date (years,
  quarters, months) or a number (a step), and moves the chip. Layout, grand totals and "Defer
  layout update" sit at the bottom. It reads a `PivotFieldsPort` (`saved`, `state`,
  `deferred`, `change(fn)`, `apply`, `close`, `setDeferred`, and `model`, the moves on the
  state; amba-office-render's `pivotFieldModel` fits `model` as it is). A `saved.notice` locks
  the panel. It emits `done` when it closes.
- `PivotCreateDialog`: "Create pivot" over a `PivotCreatePort` (`dialog` with the source
  `range` and its `headers`, `confirm(choice)`, `cancel`): rows with a date grouping of the
  first one, columns, values with an aggregate, filters, and a new sheet or a cell of this
  sheet. Enter creates, Esc cancels; it emits `done`.

```vue
<PivotCreateDialog v-if="create.dialog.value" :create="create" @done="grid.focus()" />
<PivotFieldPanel v-if="fields.state.value" :fields="fields" @done="grid.focus()" />
```

The `pivot-panel`, `field*`, `zone*`, `chip*`, `menu-*`, `pivot-btn`, `canvas-pivot-dialog`,
`pivot-select` and `pivot-cell` class names and the `data-testid`s are stable hooks.

## Notes and history

- `NoteLayer`: what a grid draws over cells for cut, comment and link, in overlay pixels: the
  marching ants of a cut source (`cut`), the red corner of each noted cell (`corners`; `agent`
  adds a dot, `done` turns it grey) and the `popover` of one note with its thread (resolved:
  the first entry, "Resolved" and the reply count). `viewWidth` flips the popover to the left
  near the edge.
- `NoteDialog`: the note or link box (`dialog`, `cell`): the note's text, its thread with a
  reply field, Resolve / Reopen and Delete; or a link's address with Remove. ⌘/Ctrl+Enter saves
  a note (or sends the reply from the reply field), Enter saves a link, Esc cancels. It emits
  `save-comment`, `reply`, `resolve`, `delete-comment`, `save-link`, `remove-link`, `cancel`, and
  `typing` with the fields after every input. Hand `typing` to `useSheetCellActions().typing`: what is
  typed for one cell then waits for it while the box shows another cell, and a write of one field
  keeps the others. Text whose cell or note is another one by now goes to `onLost`: offer it to be
  copied. `cell` names the box's own cell (`dialog.row`, `dialog.col`), not the selected one.
- `PlaceHistory`: the recorded writes of one place (a cell, a paragraph, a shape), newest
  first, with who, when, the reason given and old → new (or what moved, resized or changed
  fill). Rows the host can undo get "Undo this change" with `canUndo` (`undo` event). Esc or ×
  emits `close`. `title`, `tip` and `empty` replace the default texts.

Host wording stays with the host, through a small action port:

- `HostAction` (`id`, `label`, `icon?`, `title?`, `disabled?`, `run(subject)`): the note
  popover's `actions` are drawn as links (`data-testid="canvas-note-<id>"`) and run with the
  shown note.
- `HostActor` (`kind`: `"user"`, `"agent"` or the host's own, `name`, `badge?`, `reason?`):
  `PlaceHistory`'s `actor(entry)` names each author; without it an owner is "You" and an agent
  is its source's label or "Agent". An `agent` kind takes the accent colour.
- `agentBadge` and `agentTip` name the chip on an agent's note entries (default "Agent", no tip).

```vue
<NoteLayer :cut="cut" :corners="corners" :popover="popover" :view-width="width"
  :actions="[{ id: 'history', label: 'Cell history', run: openHistory }]" agent-badge="Helper" />
<PlaceHistory v-if="history.box" :box="history.box" :actor="actorOf" @close="history.close()" />
```

The `grid-overlay`, `cut-ants`, `note-*`, `canvas-note-*`, `cell-history*`, `old`, `new`,
`done`, `live` and `muted` class names, `data-writer`, `data-agent`, `data-done` and the
`data-testid`s are stable hooks.

## Password prompt

`PasswordPrompt` asks for the password of a protected file, of any format. Props: `unlock`, the host's
call that opens the file with a password, and optionally `name`, the file's name shown in the box,
`autofocus`, and `text`, the host's own texts of the `office_password_*` keys. It emits `unlocked`; the
host then reads the file again. It emits `cancelled` on Cancel and Esc, and `focus()` puts the focus
into the field.

```vue
<PasswordPrompt
  :key="file.path"
  :name="file.name"
  autofocus
  :unlock="(password, signal) => host.unlock(file.path, password, signal)"
  @unlocked="reload"
/>
```

- The password goes to `unlock` and nowhere else: not into an event, a log or an error text. The field is
  emptied on every submit, on Cancel and when the prompt goes. Keep it that way on the host's side.
- `unlock` rejects with an `Error` or a string while the file stays closed. Its text is not shown; with
  `crypto_wrong_password` in it the prompt says that and waits for another one. With `crypto_unsupported`,
  `crypto_limit` or `crypto_corrupt` no password helps: the prompt becomes a note that says so, without a
  field. Else it says that the file could not be opened.
- `unlock` gets an `AbortSignal` too. It is aborted when the person cancels or the prompt goes; hand it on to
  what computes the key. The prompt does not wait for the answer of a try that was stopped.
- After 0.4 seconds the prompt says that it is still working.
- Cancel leaves a short note with a button that asks again.
- The `key` per file keeps what is half typed for one file from being offered for the next.

The `data-testid`s `office-password-*` are stable hooks.

## Grid controller

`useSheetGrid` runs a canvas spreadsheet grid: it reads the sheet's layout, loads the tiles
around the view, owns the scroll and the zoom, and paints at most once per frame. It has its own
entry, `amba-office-vue/sheet`, the only part of the package that imports amba-office-render (a
peer dependency); the main entry does not load it.

```vue
<script setup lang="ts">
import { ref } from "vue";
import { useSheetGrid, type SheetGridPort } from "amba-office-vue/sheet";

const props = defineProps<{ file: string; sheet: string }>();
const scroller = ref<HTMLElement | null>(null);
const canvas = ref<HTMLCanvasElement | null>(null);

const host: SheetGridPort = {
  fileKey: () => props.file,
  source: () => {
    const file = props.file; // bound here: a late tile still comes from this file
    return {
      layout: (sheet) => readLayout(file, sheet),
      tile: (sheet, r, locale) => readTile(file, sheet, r, locale),
      drawings: (sheet, locale) => readDrawings(file, sheet, locale),
    };
  },
  onSheetComplete: async () => () => {},
  fonts: { preload: async () => {}, onLoaded: () => () => {}, request: () => {} },
};

const grid = useSheetGrid({
  host,
  sheetName: () => props.sheet,
  locale: () => "en", // or { language: "en", numbers }: the signs of the person's region
  showFormulas: () => false,
  fileVersion: () => undefined,
  selection: () => null,
  scroller,
  canvas,
});
</script>
```

The host draws the scroll container (`scroller`) with a sticky `canvas` in it and a spacer of the
sheet's size (`grid.geometry`). Call `useSheetGrid` in `setup`.

`SheetGridPort`:

- `fileKey()` changes when another file is shown; `source()` is that file's reads, or null when
  there is none. The grid keeps using an answer after the file changed (a late tile), so bind
  the file in it.
- `source().layout` answers the crate's `sheet_layout_json` with `sheetIndex` and, when the file
  can change, `fileVersion`; `tile` the tile bytes; `drawings` its `sheet_drawings_json`.
- `tile` is asked with the layout's `fileVersion` as its last argument. When the file is another
  version by now, answer the cells it has, marked with the crate's `mark_other_version`: the grid shows
  them, reads the layout again, and places no typed text by them.
- `onSheetComplete(cb)` is for a host that answers a large sheet's head first (`complete: false`)
  and the whole layout later. Call `cb` only for the file shown when the event arrives.
- `fonts`: `preload` is awaited before a first paint, `request(cssFont)` starts loading a face,
  and `onLoaded(cb)` calls back when requested faces are in, so the grid measures and paints again.
- `perf`, `live` and `memory` are optional measuring hooks; leave them out in production.

`computedMarks: () => true` marks the cells whose value the crate computed because the file
stored none, and those whose saved value may be out of date (off by default). `numberTextMarks: () => true` marks the numbers that are stored as text. `fileVersion` is the host's version of the file: a change reads the
layout again, and the old cells stay painted until the new ones are loaded.

`useSheetZoom` adds Ctrl/⌘ + wheel, pinch and ⌘0; the chosen zoom is kept by the host's
`SheetZoomStore` (`key`, `load`, `save`). Create it before `useSheetGrid` and pass its `choice` as
`zoomChoice`. `useSheetWheel` and `delayedFlag` are the parts the controller itself uses.

## Sheet editor

`SheetEditor` is the assembled editor of the same entry, `amba-office-vue/sheet`: formula row,
canvas grid with its overlay and in-cell editor, find bar, notices and sheet tabs. `useSheetShell`
wires the parts below together over one port, `SheetShellPort`, and the component draws what it
returns.

```vue
<script setup lang="ts">
import { SheetEditor, useSheetShell, type SheetShellPort } from "amba-office-vue/sheet";

const props = defineProps<{ host: SheetShellPort; sheets: { name: string }[] }>();
const shell = useSheetShell({
  host: props.host,
  sheets: () => props.sheets,
  emptySheet: (name) => ({ name }),
  showFormulas: () => undefined,
});
shell.attach();
</script>

<template>
  <SheetEditor :shell="shell" />
</template>
```

Call `attach` once in `setup`, last, also without tools: the find bar, the formula row, the keys
and the reports to the host are made there. What a host adds goes in as `attach(tools)`:

| Tool | What it does |
|---|---|
| `keys` | Handlers asked before the editor's own keys, in the order `validation`, `sortFilter`, `drawings`, `spill`, `cellActions`, `editOps`; the menu key comes right after `validation`. Without `editOps` the paste keys still work |
| `replace` | The replace row; while it is open the find box searches through it |
| `validate`, `replayResize` | A check of a typed value; undo and redo of a column or row size |
| `pointer`, `hover`, `click` | Links and drawings under the pointer |
| `drawing`, `spilledFormula` | The selected drawing; the formula of a spilled cell |
| `canCut`, `menuItems`, `objectMenu` | Whether a cut may be marked; more entries of the cell menu; an object's own menu |

`SheetShellPort` holds the grid's port and zoom store (above), the ports of the parts (below) and:

- `fileVersion()`, `busy()`, `locked()`, `readOnlyFormat()`: the file's state, read reactively.
- `text(key, params)`, `refusalText(message)`, `locale()`, `mac`, `dark()`: texts and environment.
  `sheetText(key, params, messages)` is a ready `text`: it fills the placeholders and falls back to
  the package's English texts, `sheetMessages`, for a key that `messages` lacks.
  Texts name keys with the Mac's signs (`⌘Z`); a `text` of your own returns `systemKeys(text)` of the main
  entry, so that others read `Ctrl+Z`.
- `region(sheet, row, col)`: the filled region for select all, or null to walk the loaded tiles.
- `activeSheet`: where the shown sheet's index is kept.
- `placeKey(place)`, `groupMenu(items)`, `lockShownElsewhere()`: how places are compared, how the
  menu is grouped, and whether the host shows the lock badge itself.
- `viewer`: the file is only shown, without any bar, see [viewer](#viewer).
- Reports: `placeChanged`, `openMenu`, `cellEdited`, `openFailed`, `saveCopy`.

Slots, in the order they are drawn: `bar` (over the formula row), `chips` (at its right end; set
`has-chips` when there are any), `dialogs-first`, `find-extra` (in the find bar), `dialogs`,
`notice-action`, `overlay-back` (under the selection), `overlay-middle` (between the ranges and the
active cell), `overlay-front` (over the active cell), `dock` (beside the grid), `footer-end`
(after the tabs) and `footer-file` (at the right end of the footer, also in a viewer). Overlay content is placed in view pixels with `boxStyle`; `useSheetOverlayBoxes`
gives the boxes of a range. `canvas-sheet-viewer`, `canvas-scroller`, `sel-active`, `sel-range` and
the `data-testid`s are stable hooks.

### List validation, spills and computed values

Three tools of the same entry, each made from the shell and handed to `attach`:

```vue
<script setup lang="ts">
const validation = useSheetValidation(shell);
const spill = useSheetSpill(shell);
shell.attach({
  keys: { validation, spill },
  validate: validation.allows,
  spilledFormula: () => spill.spilledFormula.value,
});
const note = useSheetComputedNote(shell);
</script>

<template>
  <SheetEditor :shell="shell" :has-chips="!!note">
    <template #chips><ComputedValueChip v-if="note" :note="note" /></template>
    <template #overlay-middle><SheetSpillOutline :spill="spill" /></template>
    <template #overlay-front><SheetValidationList :shell="shell" :validation="validation" /></template>
  </SheetEditor>
</template>
```

- `useSheetValidation` offers the values of a cell's list rule and checks typed ones with Excel's
  alerts. The host answers `readValidationList` and `listAccepts` in its `SheetEditTransport`.
  Typing may go on while a check runs: the text is written once it is allowed, and comes back into
  its cell when it is not. Until then it is unsaved: `editor.checking` is true, or it counts in
  `editor.commits`.
- `useSheetSpill` outlines the spill the active cell is in and refuses Delete on a part of it. The
  host answers `readSpills`. `--ao-sheet-spill` sets the outline's colour.
- `useSheetComputedNote` explains a value the file does not store, and a saved one that may be out of
  date. Set the shell's `computedMarks` to mark such cells on the grid too. The label is also part of
  the active cell's name for screen readers.

### The toolbar

`useSheetTools` puts what a host has into the tabs of an `OfficeToolTabs`, and `SheetToolbar` draws it over the formula
row. Make it after `shell.attach`; every tool is optional, and a missing one has no command:

```vue
<script setup lang="ts">
shell.attach(tools);
const toolbar = useSheetTools({ shell, menuItems: tools.menuItems, format, sort, filter, chart: drawings.chart, numberCheck, refreshPivots: () => pivot.fileAction(), pdf, tidy });
</script>

<template>
  <SheetEditor :shell="shell">
    <template #bar><SheetToolbar :tools="toolbar" /></template>
  </SheetEditor>
</template>
```

| Tab | Commands |
|---|---|
| `home` | `undo` `redo` `painter`, `font` `size`, `bold` `italic` `underline` `strike` `fontColor` `fill`, `borders` `merge` `align` `valign` `wrap`, `number` `date` `thousands` `decimalsUp` `decimalsDown`, `cellStyle` `clear` `clearContents` |
| `insert` | `insertCells` `deleteCells`, `table` `pivot`, `comment` `link` |
| `data` | `sort` `filter`, `checkNumbers` `refreshPivots` `pivotFields`, `tidy` |
| `view` | `zoom`, `freeze`, `exportPdf` |
| `chart` | Only with a chart selected: `chart-title` `chart-axis` `chart-legend` `chart-type` `chart-data` |
| `end` | `find` |

- `menuItems` gives the entries of the cell menu, the same function as in `shell.attach`. Rows, cells, tables, the pivot,
  the comment, the link and the freeze run those entries, so the toolbar and the menu do the same.
- A file that is not edited has only View. While a write runs nothing turns grey: a command then says why nothing happens.
- `toolbar` of the shell's port hides, moves and adds commands ([how](#toolbar-with-tabs)). `hide: ["zoom"]` for a zoom in
  a header of your own. The `status` slot of `SheetToolbar` is shown beside the tabs. `testids` gives commands test ids of
  your own.
- The dialogs stay the host's, as with the tools below. A host that draws an `OfficeFormatBar` in the `bar` slot keeps it.

### Format bar, freeze panes, sizes and stats

Four tools that write or read through the calls of `SheetEditTransport`. Each call is optional: a
host without the calls of a tool does not show it. They take the parts they need instead of the
whole shell, so a host that draws its own editor can use them too:

```vue
<script setup lang="ts">
const { grid, sel, editor, scroller } = shell;
const sheetName = () => shell.currentSheet.value?.name;
const notify = (key: SheetTextKey, params?: SheetTextParams) => shell.showNotice(host.text(key, params));

const format = useSheetFormat({
  editor, edit: host.edit, file: host.file, sheetName, notify,
  locale: () => host.locale(),
  active: () => sel.active.value,
  selection: () => sel.range.value,
  selections: () => sel.ranges.value,
  fileVersion: () => grid.layout.value?.fileVersion,
  text: host.text,
});
</script>

<template>
  <OfficeFormatBar v-if="format.visible.value" fit :controls="format.controls.value"
    :disabled="format.disabled.value" @run="format.run" @done="shell.focusGrid()" />
</template>
```

| Tool | Calls | Draw it with |
|---|---|---|
| `useSheetFormat` | `readCellFormat` and `format`; `previewNumberFormat` for the sample in the code dialog | `OfficeFormatBar` (`controls`, `run`), `NumberFormatDialog` while `customCode` is not null (`previewCode`, `applyCustom`, `closeCustom`) |
| `useSheetFreeze` | `freeze` | `menuItems()` in the cell menu |
| `useSheetNumberText` | `numberText` | `menuItems()` in the cell menu; the shell's `numberTextMarks` draws the green corners |
| `useSheetHideLines` | `hideLines` | `menuItems()` in the cell menu; its `handleKey` (⌃9, ⌃0) as `keys.hideLines` of the tools |
| `useSheetCalculate`, part of the shell | `calculate`, and `valuesWait` in the layout | Nothing: `SheetEditor` has the sentence and the button in its footer, and F9 |
| `useSheetResize` | `resize`; `resizeDefault` for a drag with the whole sheet selected | `ResizeGuide` (`guide`) |
| `useSheetStats` | `readSelectionStats` | `SelectionStatsBar` while `visible` (`stats`, `shown`, `toggle`, and `copied` for its `@copied`) |

- `useSheetFormat`: each action is one write on every selected range and one undo step. Give its
  `handleKey` the grid's keys (⌘B, ⌘I, ⌘U, ⌘⇧! # $ %, Esc for the painter). The format painter
  applies to the next selection made with the pointer; a press on the bar itself never pastes.
  `sheetFormatControls(format, text, mod, lang)` builds the bar's controls alone. Their ids and
  order are stable, and the bar's `data-testid`s are made of them (`fb-bold`, `fb-number-percent`).
- `useSheetFreeze` takes the choices made by `useSheetFrozenView(sheetName)`. Make that before the
  grid and pass its `frozenView` to it: a file that cannot be written is frozen in this view only.
- `useSheetResize` listens on the `scroller` itself. With `locale` the size in its label has the person's decimal sign. Pass its `replay` to the shell as
  `replayResize`, for undo and redo. `label` words the tip (`canvas_resize_width`,
  `canvas_resize_height`).
- `useSheetStats` shows the stats of the loaded tiles at once and the host's exact ones after the
  selection rests. `exact: () => false` keeps the former, for a file the host cannot read this way.
  The user's pick of stats is kept in localStorage under `storageKey`; without one it lasts as long
  as the view.

### Sort, filter, replace, tables and the number check

These tools take the same parts as the ones above (`editor`, `edit`, `file`, getters, `text`,
`notify`), and a host without the calls of a tool does not show it.

| Tool | Calls | Draw it with |
|---|---|---|
| `useSheetSort` | `planSort` and `sort`; `sortLevels` to sort by several columns | `SortDialog` while `dialog` is not null (`confirm`, `cancel`) |
| `useSheetFilter` | `readFilters`, `readFilterValues` and `filter`; `planSort` and `sort` for the popover's sort | `AutoFilterLayer`: the returned model is its port |
| `useSheetSortFilter` | those of the two it is given | `menuItems()` in the cell menu, `barControls()` and `runBar` in the format bar |
| `useSheetReplace` | `replaceFind` and `replace` | `CellReplaceBar`; the shell's `replace` tool |
| `useSheetTableDesign` | the table writes, `editor.tables.design`; `planSort` finds the block around one cell | `menuItems()` in the cell menu |
| `useSheetNumberCheck` | `numberCheck` and `acceptRecalculated` | `SheetNumberCheckBar` while `open`; `marks` are the boxes of the marked cells, with their tips |

```ts
const sort = useSheetSort({ editor, edit: host.edit, file: host.file, sheetName, locale, selection, active, text: host.text, notify });
const filter = useSheetFilter({ editor, edit: host.edit, file: host.file, sort, sheetName, locale, fileVersion, geometry, view, selection, active, text: host.text, notify });
const { menuItems, barControls, runBar, handleKey } = useSheetSortFilter({ sort, filter, text: host.text });
```

- Every action is one write and one undo step. Undo reverts the revision, redo writes again.
- `useSheetSort` writes the editor's `saving` while it plans a quick sort, so it must be a ref that
  can be set.
- `useSheetFilter` reads the filters again when `file.key()`, the sheet or `fileVersion` changes.
  Give the `handleKey` of `useSheetSortFilter` (Ctrl+Shift+L) and of `useSheetTableDesign` (⌘T,
  Ctrl+T) the grid's keys.
- `useSheetReplace` takes over the search of `useSheetFind` while its row is open: pass its `search`
  there and put its `key` in the search's `scope`. `cap` is the most cells the host replaces in one
  call.
- `useSheetTableDesign` asks for ranges and before it converts a table. `ask` is the host's
  `SheetQuestions` (`confirm`, `prompt`, `promptCheck`); without it the package's own dialogs ask.
  `sheetTableItems` builds the entries that insert and delete a table's rows and columns, and asks
  through the same port.
- `useSheetNumberCheck` checks again after every write while its bar is open. The host draws `marks`
  over the grid.

### Drawings, charts, links, notes and pivot tables

These take the same parts again, and a host without the calls of a tool does not show it.

| Tool | Calls | Draw it with |
|---|---|---|
| `useSheetDrawings` | `moveDrawing` and `deleteDrawing`; `editChart` for `chart`; `setDrawingLink` for `link` | the shell's `drawing`, `objectMenu` and `keys.drawings`; `chart.barControls()` and `chart.runBar` in the format bar; `SheetDrawingLinkDialog` while `link.dialog` is not null |
| `useSheetLinks` | none | the shell's `pointer.drawingLink` (`press`); `jumpTo` for places in the file |
| `useSheetCellActions` | `readNotes` and `editNote`; `clearContents` | `NoteLayer` for the corners, the popover and the box; `menuItems()` in the cell menu |
| `useSheetPivot` | `listPivots` and `refreshPivot` | `menuItems()` in the cell menu, `fileAction()` in a menu of the host's |
| `useSheetPivotCreate` | `planSort` and `createPivot` | `PivotCreateDialog` while `dialog` is not null |
| `useSheetPivotFields` | `pivotPanel` and `editPivot` | `PivotFieldPanel`: the returned model is its port |

A refused pivot write, a listed pivot and a panel may carry a `code` and `params` beside the host's own
text. The tools then say the reason with the text of that code (`canvas_pivot_refusal_*`, see
`PIVOT_REFUSALS`); without a code, or with one they do not know, they show the host's text.

```ts
const drawings = useSheetDrawings({ editor, edit: host.edit, file: host.file, geometry, view, charts, sheetName, sheetNames, text: host.text, notify, repaint });
const links = useSheetLinks({ scroller, tabs, activeSheetIndex, ready, select, reveal, openUrl, pointAt, linkAt: drawings.linkAt, linkedAt: drawings.linkedAt, pick: drawings.press, enabled, text: host.text, warn });
const cells = useSheetCellActions({ editor, edit: host.edit, file: host.file, geometry, view, sheetName, selection, active, fileVersion, jump: links.jumpTo, openUrl, text: host.text, notify });
```

- **The package never opens a link.** `openUrl` gets the address as the file has it, from a drawing or
  a cell. The file may come from anyone, so check the address before you open it. When `openUrl`
  throws, the notice says that the link cannot be opened.
- A drag, a question and a dialog belong to the sheet and the file they were opened on. With another
  sheet shown the write still goes to the first one; after a change by someone else, or with another
  file shown, it is refused with `canvas_edit_conflict`.
- `useSheetDrawings` asks for chart titles and ranges. `ask` is the host's `prompt` (see
  `SheetQuestions`); without it the package's own dialog asks.
- `file.binaryExt()` turns the chart and link entries off with their reason; `file.name()` says which
  formats have notes and pivot tables.
- Entries of the host's own on a note go through `action(id, comment)` of `useSheetCellActions` and
  come back in `onAction` with the sheet and the cell.

### Cleaning the file and the PDF dialog

These take the same parts again, and a host without the calls of a tool does not show it.

| Tool | Calls | Draw it with |
|---|---|---|
| `useSheetTidy` | `tidyInfo` and `tidy` | `menuItems(text)` in a menu of the host's; `SheetTidyDialog` while `confirming`; `SheetTidyProgress` while `running` |
| `useSheetPdfExport` | `printLayout`, `printPage` and `exportPdf`; `savePageSetup` for "save to file" | `menuItems(text)` in a menu of the host's; `SheetPdfDialog` while `open` |

```ts
const tidy = useSheetTidy({ editor, edit: host.edit, file: host.file, sheetName, notify });
const pdf = useSheetPdfExport({ editor, edit: host.edit, file: host.file, sheetName, selection, locale, notify, onExported: (path, missingScripts) => host.tell(path) });
```

```vue
<SheetTidyProgress v-if="tidy.running.value" :phase="tidy.phase.value" :elapsed="tidy.elapsed.value" :text="text" />
<SheetTidyDialog v-if="tidy.confirming.value" v-model:include-own="tidy.includeOwn.value" v-bind="tidy.counts()"
  :has-own="(tidy.info.value?.ownFormatCells ?? 0) > 0" :text="text" @confirm="tidy.confirm()" @cancel="tidy.cancel()" />
<SheetPdfDialog v-if="pdf.open.value" :pdf="pdf" :sheet-names="names" :text="text" @close="focusGrid()" />
```

- Cleaning is offered only when `tidyInfo` says that the workbook is `bloated`. It is `disabled` while the
  grid is read-only for a time, and not offered on a file the host locks.
- Keep the grid read-only while `running` (`busy` of the shell's port). Hand the host's progress events
  of this file to `tidy.progress(phase)`; without them the first step stays marked.
- Cleaning, and the page setup of "save to file", are one write and one undo step each. After a change by
  someone else they are refused with `canvas_edit_conflict`; a PDF alone writes nothing into the workbook.
- The PDF dialog is about the sheet it was opened on, and closes when another file is shown. `exportPdf`
  says where the PDF is, for `onExported`; it answers null when the person gave up a save dialog, and
  the PDF dialog stays open.
- `printPage` answers a page as a display list (`decodeDisplayList` of amba-office-render). The preview is
  drawn with the fonts of `installDocumentFonts` (also in this entry), else with those of the system.

## Sheet editor parts

The same entry, `amba-office-vue/sheet`, has the parts `SheetEditor` is made of, for a host that
draws its own editor. Each is a composable to call in `setup`; the host draws the boxes, the inputs
and the menus from the refs it returns.

| Part | What it does |
|---|---|
| `useSheetSelection` | Active cell, ranges, movement keys |
| `useSheetPointer`, `useSheetKeys` | Pointer and keyboard of the grid; `useSheetKeys` sets which part gets a key first |
| `useSheetEditor` | In-cell editing, owner writes, undo and redo, tables that grow |
| `useSheetEditorView`, `useSheetFormulaPoint`, `useSheetFormulaHints` | The editor's box, references by click, the function list |
| `useSheetPaste`, `useSheetFillHandle`, `useSheetFind`, `useSheetTabs` | Paste and cut, fill, find, sheet tabs |
| `useSheetStructure` | Insert and delete rows, columns and cells: menu entries, keys, the dialog's port |
| `useSheetTools`, `SheetToolbar` | The toolbar with tabs, from the shell and the tools a host has ([above](#the-toolbar)) |
| `useSheetFormat`, `useSheetFreeze`, `useSheetHideLines`, `useSheetNumberText`, `useSheetResize`, `useSheetStats` | Format bar, freeze panes, hidden rows and columns, numbers stored as text, column and row sizes, stats of the selection ([above](#format-bar-freeze-panes-sizes-and-stats)) |
| `useSheetSort`, `useSheetFilter`, `useSheetReplace`, `useSheetTableDesign`, `useSheetNumberCheck` | Sort, filter, replace, table design, the check of stored numbers ([above](#sort-filter-replace-tables-and-the-number-check)) |
| `useSheetDrawings`, `useSheetLinks`, `useSheetCellActions`, `useSheetPivot`, `useSheetPivotCreate`, `useSheetPivotFields` | Drawings, charts, links, notes, pivot tables ([above](#drawings-charts-links-notes-and-pivot-tables)) |
| `useSheetTidy`, `useSheetPdfExport` | Cleaning the file, the PDF dialog ([above](#cleaning-the-file-and-the-pdf-dialog)) |
| `useSheetHostPorts` | Copy, and what the grid reports: the selected place and the menu request |
| `useSheetFormulaState`, `useSheetOverlayBoxes`, `useSheetNotice`, `useSheetEditGuard` | Formula bar state, selection boxes, the short notice, files that are only shown |

The parts know no file path and show no text of their own. The host supplies:

- `SheetEditTransport` (`edit`): the writes and reads. Each call acts on the file shown when it
  starts. A table call that is `undefined` means the format has no table writer; the parts read it
  at every call, so a getter works and the object must not be copied by spreading.
- `SheetFileInfo` (`file`): what the file is. `key()` is opaque and differs for each file.
- `SheetSearchPort`: a search one page at a time; `hostFindPages` turns it into `useSheetFind`'s
  `searchPage`.
- `SheetOwnCopyPort`: remembers the grid's own copy, so a paste in the same file keeps formulas.
- `notify(key, params)`: shows the text of a `SheetTextKey`. The texts are the host's; `sheetText` gives
  the English ones.
- `mac`: whether ⌘ (true) or Ctrl adds a range or a reference.

```ts
const editor = useSheetEditor({
  edit,
  file,
  sheetName: () => props.sheet,
  fileVersion: () => version.value,
  active: () => sel.active.value,
  cellAt: grid.cellAt,
  move: (dr, dc) => sel.move(dr, dc),
  reload,
  focusGrid: () => scroller.value?.focus(),
  notify: (key, params) => showNotice(text(key, params)),
});
```

Undo and redo last for the session; a new `fileVersion` the editor did not write itself ends them.

## Viewer

For an app that shows files between bars of its own. `viewer: true` in the port of any of the three editors (a value, a ref
or a getter) leaves the grid, the pages or the slide: no toolbar, formula row, find bar, notice about edits or [?]. What stays
is scrolling, selecting, copying, links and the keys that move. ⌘F is the app's. `{ navigator: true }` keeps the sheet
tabs, the slide strip or the side panel of a document. No call of the port that writes is made: a list says which ones read, and every
other is refused. Tab reaches the grid of a sheet and leaves it again; a screen reader is told the cell and its text. Whether it is a viewer is read when the editor is made; `navigator` may change later.

The app drives the file with `view`, a member of `WordEditor` and `SlideEditor` and of the shell of a sheet. It is there without
`viewer` too:

```ts
view.zoom.set(150);           // percent, fitted, step(1 | -1), fit() or null for a sheet
view.parts.go(2);             // sheets, pages or slides, from 0: count, current, names
view.find.search("total");    // query, count, more, current (-1: none), options, next(), previous(), clear()
const stop = view.onChange(() => show(view.zoom.percent, view.find.count));
```

The values are plain getters, read as they are now; in Vue they are reactive. A workbook is searched one sheet at a time.

## Theme

Every colour, size and shadow is a `--ao-*` CSS variable. Light values sit on `:root`; dark values
apply under `[data-theme="dark"]` or `.dark`, and `[data-theme="light"]` or `.light` switches a
subtree back. Override any of them after importing the sheet:

```css
:root {
  --ao-color-primary: rgb(5 150 105);
  --ao-radius-md: 0.25rem;
}
[data-theme="dark"] {
  --ao-color-primary: rgb(52 211 153);
}
```

The canvas of a sheet takes `--ao-sheet-header`, `--ao-sheet-header-text`, `--ao-sheet-header-line`,
`--ao-sheet-header-active`, `--ao-sheet-header-active-text`, `--ao-sheet-grid`, `--ao-sheet-frozen-line`,
`--ao-sheet-selection-fill` and `--ao-sheet-selection-line`. They are not set at first, and the grid has its own colours then.

The full list with the defaults is in `src/theme.css` (its `@theme` names gain the `ao-` prefix in
the compiled sheet, so `--color-primary` there is `--ao-color-primary`).

## Develop

```sh
npm ci
npm run typecheck   # vue-tsc --noEmit
npm run build:types # types/, the declaration files; `npm pack` runs it too
npm test            # vitest run (jsdom)
npm run build:css   # rebuild dist/amba-office-vue.css after changing classes or the theme
npm run check:css   # fails if the committed sheet is stale (CI runs it)
```
