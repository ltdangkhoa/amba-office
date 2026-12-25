/**
 * What the tests in the running app read of a grid, a document or a deck: `window.__ambaCanvasGrids`,
 * `window.__ambaWordViewers` and `window.__ambaSlideViewers`, one entry for each mounted pane. In dev
 * builds only.
 */
import type { GridChart, GridPerfSink, SheetTab } from "amba-office-render";
import type { SheetGridPort, SheetShell } from "amba-office-vue/sheet";
import { slideProbe, type ProbeView as SlideView } from "amba-office-vue/slides";
import { wordProbe, type ProbeView as WordView } from "amba-office-vue/word";
import { reactive } from "vue";
import type { StudioFile } from "./commands";

interface Hooks {
  __ambaCanvasGrids?: object[];
  __ambaWordViewers?: object[];
  __ambaSlideViewers?: object[];
  __ambaGridPerf?: Omit<GridPerfSink, "layout"> & { layout?(l: object): void };
}
const hooks = () => window as unknown as Hooks;

/** Shows the mounted grid of `shell` and its selected `drawing` to the tests; returns what hides it again. */
export function showGrid(shell: SheetShell<SheetTab>, drawing: () => GridChart | null): () => void {
  if (!import.meta.env.DEV) return () => {};
  const { grid, sel, editor } = shell;
  const entry = {
    el: shell.scroller.value,
    geometry: grid.geometry,
    view: grid.view,
    zoom: grid.zoom,
    frozenLoose: grid.frozenLoose,
    active: sel.active,
    range: sel.range,
    ranges: sel.ranges,
    usedRange: sel.usedRange,
    drawing,
    cellAt: grid.cellAt,
    scrollTo: grid.scrollTo,
    flush: grid.flush,
    stats: grid.frameStats,
    resetCold: grid.resetCold,
    fileVersion: () => grid.layout.value?.fileVersion,
    layoutComplete: () => grid.layout.value?.complete !== false,
    sheet: () => shell.currentSheet.value?.name,
    edits: () => ({ undo: editor.undoStack.value.length, redo: editor.redoStack.value.length, saving: editor.saving.value, commits: editor.commits.value, readOnly: editor.readOnly.value }),
  };
  return enter((hooks().__ambaCanvasGrids ??= []), entry);
}

/** Shows a mounted Word editor to the tests; returns what hides it again. */
export const showWord = (view: object): (() => void) => (import.meta.env.DEV ? enter((hooks().__ambaWordViewers ??= []), { ...view, probe: wordProbe(view as WordView) }) : () => {});

/** Shows a mounted slide editor to the tests; returns what hides it again. */
export const showSlides = (view: object): (() => void) => (import.meta.env.DEV ? enter((hooks().__ambaSlideViewers ??= []), { ...view, probe: slideProbe(view as SlideView) }) : () => {});

function enter(all: object[], entry: object): () => void {
  all.push(entry);
  // The place stays, without the view: the tests count the entries, and a closed view must go.
  return () => void (all[all.indexOf(entry)] = {});
}

/** The files, by id, that a test says somebody else is working on. */
export const heldForTests = reactive(new Set<string>());

/** Whether a test holds the file: its editor is then read-only, as in an app where others write too. */
export const isHeld = (id: string) => import.meta.env.DEV && heldForTests.has(id);

/** The recorder of the speed tests, when there is one. A layout names its file as the tests do. */
export function gridPerf(file: Pick<StudioFile, "name" | "folder">): SheetGridPort["perf"] {
  if (!import.meta.env.DEV) return undefined;
  const sink = () => (hooks().__ambaGridPerf as GridPerfSink | undefined) ?? null;
  return { sink, layout: (l) => hooks().__ambaGridPerf?.layout?.({ ...l, path: `${file.folder}/${file.name}` }) };
}
