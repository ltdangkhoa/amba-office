/**
 * What the tests in the running app read of a grid, a document or a deck: `window.__ambaCanvasGrids`,
 * `window.__ambaWordViewers` and `window.__ambaSlideViewers`, one entry for each mounted pane. Loaded in
 * dev builds only.
 */
import type { GridPerfSink } from "amba-office-render";
import { slideProbe, type ProbeView as SlideView } from "amba-office-vue/slides";
import type { OfficeDebug } from "amba-office-vue/tauri/internal";
import { wordProbe, type ProbeView as WordView } from "amba-office-vue/word";
import { reactive, watch, type Ref } from "vue";

interface Hooks {
  __ambaCanvasGrids?: object[];
  __ambaWordViewers?: object[];
  __ambaSlideViewers?: object[];
  __ambaMemStats?: () => Record<string, number>;
  __ambaGridPerf?: Omit<GridPerfSink, "layout"> & { layout?(l: object): void };
}
const hooks = () => window as unknown as Hooks;

/** How many views and layouts the garbage collector has not freed: none, some time after every file is closed. */
const alive: Record<string, number> = {};
// Newer than the TypeScript library here.
type Registry = { register(target: object, kind: string): void };
const freed = new (globalThis as unknown as { FinalizationRegistry: new (gone: (kind: string) => void) => Registry }).FinalizationRegistry((kind) => void alive[kind]--);
function track(kind: string, seen: object) {
  freed.register(seen, kind);
  alive[kind] = (alive[kind] ?? 0) + 1;
}
/** Counts a mounted view, by its ref of the layout, and every layout it shows. Returns `hide`, which ends that too. */
function counted(kind: string, layout: Readonly<Ref<object | null | undefined>>, hide: () => void): () => void {
  track(`live.${kind}View`, layout);
  const stop = watch(layout, (l) => l && track(`live.${kind}Layout`, l), { immediate: true, flush: "sync" });
  return () => (stop(), hide());
}
hooks().__ambaMemStats = () => ({ ...alive });

/** Shows the mounted grid of `shell` and its selected `drawing` to the tests; returns what hides it again. */
const showGrid: OfficeDebug["grid"] = (shell, drawing) => {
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
  return counted("grid", grid.layout, enter((hooks().__ambaCanvasGrids ??= []), entry));
};

function enter(all: object[], entry: object): () => void {
  all.push(entry);
  // The place stays, without the view: the tests count the entries, and a closed view must go.
  return () => void (all[all.indexOf(entry)] = {});
}

/** The files, by id, that a test says somebody else is working on. */
export const heldForTests = reactive(new Set<string>());

export const debug: OfficeDebug = {
  grid: showGrid,
  word: (view: object) => counted("word", (view as WordView).layout, enter((hooks().__ambaWordViewers ??= []), { ...view, probe: wordProbe(view as WordView) })),
  slides: (view: object) => counted("slides", (view as SlideView).layout, enter((hooks().__ambaSlideViewers ??= []), { ...view, probe: slideProbe(view as SlideView) })),
  held: (id) => heldForTests.has(id),
  // A layout names its file as the tests do.
  gridPerf: (file) => ({
    sink: () => (hooks().__ambaGridPerf as GridPerfSink | undefined) ?? null,
    layout: (l) => hooks().__ambaGridPerf?.layout?.({ ...l, path: `${file.folder}/${file.name}` }),
  }),
};
