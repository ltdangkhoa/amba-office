/**
 * Pictures, shapes and charts on the sheet as objects: a click selects the topmost one under the
 * pointer (outline and handles); Delete or Backspace removes it, a drag moves it, a handle resizes
 * it, the arrow keys nudge it. Each gesture is one write and one undo step.
 *
 * The rules live in amba-office-render's headless `createDrawingEdit`; this composable hands it the
 * host's calls and mirrors the selection into Vue refs. A selected chart also gets the chart tools
 * (`chart`), any other object its link entries (`link`). After a chart write the reloaded chart is
 * selected again.
 *
 * What the host cannot write is not shown: without `moveDrawing` and `deleteDrawing` objects can
 * only be selected, without `editChart` a chart has no tools, without `addChart` none is inserted, without `setDrawingLink` there are no
 * link entries.
 */
import { computed, onUnmounted, shallowRef, watch, type Ref } from "vue";
import { chartOrigin, createChartCreate, createChartEdit, createDrawingEdit, drawingAt, drawingLinkAt, type CellRect, type EditWriter, type GridChart, type SheetGeometry, type ViewState } from "amba-office-render";
import type { SheetEditTransport, SheetFileInfo, SheetTextKey, SheetTextParams } from "./sheetEditPorts";
import { sheetQuestions, type SheetQuestions } from "./sheetQuestions";
import { useSheetChartTools } from "./useSheetChartTools";
import { useSheetDrawingLinkEdit } from "./useSheetDrawingLinkEdit";
import { fileMark, type SheetStructureEditor } from "./useSheetStructure";

export interface SheetDrawingsOptions {
  editor: SheetStructureEditor;
  geometry: Readonly<Ref<SheetGeometry | null>>;
  view: Readonly<Ref<ViewState>>;
  /** The shown sheet's drawings, in paint order. */
  charts: Readonly<Ref<GridChart[]>>;
  /** The host's writes of the shown file. */
  edit: Pick<SheetEditTransport, "moveDrawing" | "deleteDrawing" | "setDrawingLink" | "editChart" | "addChart" | "revertOwnerEdit">;
  /** With `key`, a drag, a question or a dialog that was open is refused once another file is shown. */
  file: Pick<SheetFileInfo, "binaryExt"> & Partial<Pick<SheetFileInfo, "key">>;
  sheetName: () => string | undefined;
  /** The selected cells, which a new chart shows; without it there is no "Chart" to insert. */
  ranges?: () => readonly CellRect[];
  /** The filled cells around a cell, which a new chart of one cell shows and lies beside. */
  region?: (row: number, col: number) => Promise<CellRect | null>;
  /** The names of the workbook's sheets, for the link dialog. */
  sheetNames?: () => readonly string[];
  text: (key: SheetTextKey, params?: SheetTextParams) => string;
  notify: (key: SheetTextKey, params?: SheetTextParams, warn?: boolean) => void;
  /** The selection or its outline changed: paint again. */
  repaint: () => void;
  /** Asks for a title or a range; default: the package's own dialog. */
  ask?: Pick<SheetQuestions, "prompt">;
}

export function useSheetDrawings(o: SheetDrawingsOptions) {
  // The calls are looked up when they are needed; each runs only while its tool is offered.
  const movable = () => !!o.edit.moveDrawing && !!o.edit.deleteDrawing && o.editor.editable.value;
  const revertOwnerEdit: SheetEditTransport["revertOwnerEdit"] = (id, base) => o.edit.revertOwnerEdit(id, base);
  const writer: EditWriter = { send: (call, shown, refused) => o.editor.send(call, shown, refused), record: o.editor.record, hold: o.editor.hold };
  /** Another file, or a change someone else made: a drag, a question or a dialog that was open is refused. */
  const mark = fileMark(o.file, o.editor);
  const core = createDrawingEdit<GridChart>({
    transport: {
      moveDrawing: (...write) => o.edit.moveDrawing!(...write),
      deleteDrawing: (...write) => o.edit.deleteDrawing!(...write),
      revertOwnerEdit,
    },
    writer,
    geometry: () => o.geometry.value,
    view: () => o.view.value,
    charts: () => o.charts.value,
    sheetName: o.sheetName,
    fileMark: mark,
    editable: movable,
    readOnly: () => o.editor.readOnly.value,
    editing: () => !!o.editor.editing.value,
    saving: () => o.editor.saving.value,
    notify: (key, params, warn) => o.notify(key, params, warn),
  });
  // The core's state, mirrored: a new object after every change.
  const mirror = shallowRef(core.state());
  core.onChange((s) => (mirror.value = s));

  const selected = computed(() => mirror.value.selected);
  /** The selected object at the box a drag or nudge gives (its outline); null otherwise. */
  const ghost = computed(() => mirror.value.ghost);

  const canEdit = () => o.editor.editable.value && !o.editor.readOnly.value && !o.editor.editing.value && !o.editor.saving.value;
  const chartEdit = createChartEdit({ transport: { editChart: (...write) => o.edit.editChart!(...write), revertOwnerEdit }, writer, sheetName: o.sheetName, fileMark: mark, canEdit, notify: (key) => o.notify(key, undefined, true) });
  /** The chart a chart write keeps selected through the reload it causes. */
  let keep: { is: (anchor: number) => boolean; sheet: string | undefined } | null = null;
  const chartCreate = createChartCreate({
    transport: { addChart: (...write) => o.edit.addChart!(...write), revertOwnerEdit },
    writer,
    sheetName: o.sheetName,
    ranges: () => o.ranges?.() ?? [],
    region: async (row, col) => (await o.region?.(row, col)) ?? null,
    geometry: () => o.geometry.value,
    view: () => o.view.value,
    canEdit,
    notify: (key) => o.notify(key, undefined, true),
  });
  const chart = useSheetChartTools({
    selected: () => selected.value,
    edit: chartEdit,
    offered: () => !!o.edit.editChart,
    sheetName: o.sheetName,
    canEdit,
    file: o.file,
    keep: (anchor) => (keep = { is: (a) => a === anchor, sheet: o.sheetName() }),
    insert: {
      offered: () => !!o.edit.addChart && !!o.ranges,
      /** The new chart is the one that was not there before: it is selected when it shows. */
      async add(type) {
        const before = new Set(o.charts.value.map((c) => c.anchor));
        keep = { is: (a) => !before.has(a), sheet: o.sheetName() };
        const done = await chartCreate.add(type);
        if (!done) keep = null;
        return done;
      },
    },
    ask: o.ask ?? sheetQuestions(),
    text: o.text,
    notify: o.notify,
  });

  /** The link entries and the link dialog of a shape, picture, connector or group. */
  const link = useSheetDrawingLinkEdit({
    transport: { setDrawingLink: (...write) => o.edit.setDrawingLink!(...write), revertOwnerEdit },
    writer,
    file: o.file,
    sheetName: o.sheetName,
    fileMark: mark,
    sheetNames: () => o.sheetNames?.() ?? [],
    editable: () => !!o.edit.setDrawingLink && o.editor.editable.value && !o.editor.readOnly.value,
    canEdit,
    notify: (key) => o.notify(key, undefined, true),
    text: o.text,
  });

  /** Selects drawing `c` again (its center, in the region that shows it). */
  function reselect(c: GridChart) {
    const geo = o.geometry.value;
    if (!geo) return;
    for (const reg of geo.regions(o.view.value)) {
      const at = chartOrigin(geo, reg, c);
      const x = Math.max(reg.x, Math.min(reg.x + reg.w - 1, at.x + c.width / 2));
      const y = Math.max(reg.y, Math.min(reg.y + reg.h - 1, at.y + c.height / 2));
      if (x >= at.x && x <= at.x + c.width && y >= at.y && y <= at.y + c.height && core.pick(x, y) && selected.value?.anchor === c.anchor) return;
    }
    core.clear();
  }
  // A new answer (another sheet, an edit) drops the selection; a chart write keeps its chart.
  watch(o.charts, (all) => {
    const k = keep;
    keep = null;
    link.close();
    const again = k && k.sheet === o.sheetName() ? all.find((c) => k.is(c.anchor) && c.kind === "chart") : undefined;
    if (again) reselect(again);
    else core.clear();
  });
  watch([selected, ghost], () => o.repaint());

  onUnmounted(() => core.dispose());

  return {
    selected,
    ghost,
    press: core.press,
    pick: core.pick,
    /** The linked object a plain click at (x, y) follows: null over the selected one or its handles. */
    linkAt: core.linkAt,
    /** The linked object at (x, y), selected or not. */
    linkedAt(x: number, y: number) {
      const geo = o.geometry.value;
      return geo ? drawingLinkAt(geo, o.view.value, o.charts.value, x, y) : null;
    },
    onMove: (e: PointerEvent, at: { x: number; y: number }) => core.move(at, { shift: e.shiftKey, alt: e.altKey }),
    onUp: core.up,
    dragging: core.dragging,
    remove: core.remove,
    /** Delete/Backspace removes the selected object, arrows nudge it, Esc lets it go; true when handled. */
    handleKey: (e: KeyboardEvent) => core.handleKey(e),
    clear: core.clear,
    /** The chart tools of the selected chart: menu, format-bar controls, prompts. */
    chart,
    /** The object menu: at view point `at` (right-click) or of the selected object (Shift+F10); null when it has none. */
    objectMenu(at: { x: number; y: number } | null) {
      if (at) return this.chartMenuAt(at.x, at.y);
      const sel = selected.value;
      return chart.selectedMenu() ?? (sel ? link.menuItems(sel) : null);
    },
    /** The link dialog and edits of a shape, picture, connector or group. */
    link,
    /** A right-click at view point (x, y): over a chart its chart menu, over another object its link items (the object is selected); else null. */
    chartMenuAt(x: number, y: number) {
      const geo = o.geometry.value;
      const hit = geo ? drawingAt(geo, o.view.value, o.charts.value, x, y) : null;
      if (!hit || hit.anchor < 0) return null;
      if (hit.kind === "chart" && !o.edit.editChart) return null;
      const items = hit.kind === "chart" ? chart.menuItems(hit) : link.menuItems(hit);
      if (items) core.pick(x, y);
      return items;
    },
  };
}

export type SheetDrawings = ReturnType<typeof useSheetDrawings>;
