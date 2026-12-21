# amba-office-vue components

Every component of [amba-office-vue](../README.md) with its props, events, ports and stable
class hooks. Start with the [README](../README.md) for the picture and a quick start.

**Contents:** [Overview](#overview) · [Component map](#component-map) · [Install and vendoring](#install-and-vendoring) ·
[Use](#use) · [Format bar](#format-bar) · [Sheet tabs](#sheet-tabs) · [Find and replace](#find-and-replace) ·
[Sort and filter](#sort-and-filter) · [Formula bar](#formula-bar) · [Grid controls](#grid-controls) ·
[Pivot tables](#pivot-tables) · [Notes and history](#notes-and-history) · [Theme](#theme) · [Develop](#develop)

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
npm install amba-office-vue vue reka-ui
```

The package ships TypeScript and `.vue` sources (`src/`); a bundler with the Vue plugin (Vite,
`@vitejs/plugin-vue`) compiles them. Or vendor `src/` and `dist/` into your project.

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

## Sheet tabs

`SheetTabBar` is a spreadsheet grid's tab row: "+", the sheet list, the tabs (the active one
raised, tab colours as a thin bar), rename in place, drag to move, the delete confirm with the
`#REF!` count, the unhide list and the tab colour palette. It draws a host model, a
`SheetTabsPort`: refs for the tabs (`visible`, `hidden`, `listed`, `names`, `activeName`,
`canEdit`) and calls for the changes (`add`, `insertAfter`, `rename`, `remove`, `duplicate`,
`move`, `hide`, `unhide`, `setColor`). The host also translates the reasons it owns (`nameProblem`
for its name rules, `offReason` for an edit the file's format cannot save) and shows `notice`s.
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
`FilterRuleModel`, a number or date column also offers the rule form (conditions with And/Or,
top 10, above/below average, date buckets); the model's label keys are the package's
(`filter_op_eq`, `filter_dyn_month`, …) or amba-office-render's, which add a `canvas_` prefix.
`SortDialog` draws a `SortDialogPort` (`dialog`, `confirm`, `cancel`). amba-office-render's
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
  focus, so the host's grid keys drive it. The list flips above the cell near the bottom.
- `NumberFormatDialog`: "More number formats". It previews the typed code through the host's
  `preview(code)` and checks it with `codeProblem(code)` (amba-office-render's
  `numberCodeProblem` fits); Enter or OK emits `apply`, Esc or Cancel `cancel`.
- `SelectionStatsBar`: Sum, Average, Count, Numerical count, Min and Max of the selection
  (`stats`, `shown`), a click copies a value (`copied`), the ⌄ menu emits `toggle`. Pass
  amba-office-render's `statText` as `stat-text` to write the stats as it does.
- `StructureDialog`: the Insert / Delete cells dialog over a `StructureDialogPort` (`dialog`,
  `dialogOptions`, `confirm`, `cancel`); amba-office-render's `createStructureEdit`, mirrored
  into refs, fits it. It emits `done` when it closes.
- `ZoomControl`: the zoom presets (`pct`, `options`, `tall`), emitting `set`.
- `ResizeGuide`: the dashed guide and size tip of a column or row resize (`guide`).

```vue
<ValidationDropdown :box="cellBox" :items="list" :open="open" :index="i" :view-width="w" :view-height="h"
  @toggle="toggle" @pick="pick" @hover="(n) => (i = n)" />
<StructureDialog v-if="structure.dialog.value" :structure="structure" @done="grid.focus()" />
<SelectionStatsBar :stats="stats" :shown="shown" :stat-text="statText" @toggle="toggleStat" />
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
  `save-comment`, `reply`, `resolve`, `delete-comment`, `save-link`, `remove-link`, `cancel`.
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

The full list with the defaults is in `src/theme.css` (its `@theme` names gain the `ao-` prefix in
the compiled sheet, so `--color-primary` there is `--ao-color-primary`).

## Develop

```sh
npm ci
npm run typecheck   # vue-tsc --noEmit
npm test            # vitest run (jsdom)
npm run build:css   # rebuild dist/amba-office-vue.css after changing classes or the theme
npm run check:css   # fails if the committed sheet is stale (CI runs it)
```
