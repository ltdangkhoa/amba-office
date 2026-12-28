/**
 * Excel's fill handle in the canvas grid: the small square at the selection's bottom-right corner,
 * shown only when the owner may write the file now (an editable format, nobody else writing it, no
 * edit open or saving). Dragging it down, up, right or left outlines the cells to fill and shows
 * the value the far end will get; the release fills them through `SheetEditTransport.fill` (series
 * rules and formats are the host's), Ctrl or ⌥ held at the release toggling series and copy.
 * Pressing or releasing the key mid-drag updates the tooltip at once, which names the mode
 * ("Series" / "Copy") where toggling changes the result. A double-click fills down as far as the
 * data of the column beside the selection goes. The fill is one undo step: undo writes the cells
 * and their formats back.
 *
 * The rules live in amba-office-render's headless `createFillHandle`; this composable keeps the
 * DOM side (the window listeners during a drag, unmount), hands it the host's writes, mirrors the
 * model's state into Vue refs and derives the boxes and the tip.
 */
import { computed, onBeforeUnmount, shallowRef, type Ref, type ShallowRef } from "vue";
import { AUTOSCROLL_TICK_MS, autoScrollStep, createFillHandle, fillHandleBox, fillPreviewBoxes, fillTipAt, scrollEdges, type EditTable } from "amba-office-render";
import type { CellRect, CellRef, GridBox as Box, SheetGeometry, ViewState } from "amba-office-render";
import type { SheetEditTransport, SheetFileInfo, SheetTextKey } from "./sheetEditPorts";
import type { SheetEditor } from "./useSheetEditor";
import { fileMark } from "./useSheetStructure";

export interface SheetFillHandleOptions {
  /** The host's writes of the shown file. */
  edit: Pick<SheetEditTransport, "fill" | "previewFill" | "putCells" | "revertOwnerEdit">;
  file: Pick<SheetFileInfo, "has"> & Partial<Pick<SheetFileInfo, "key">>;
  geometry: ShallowRef<SheetGeometry | null>;
  view: Ref<ViewState>;
  selection: () => CellRect;
  sheetName: () => string | undefined;
  /** Whether the owner may fill now (editable, not read-only, no edit open or saving). */
  canFill: () => boolean;
  pointAt: (e: { clientX: number; clientY: number }) => { x: number; y: number };
  cellLoaded: (row: number, col: number) => Promise<CellRef | null>;
  selectRect: (r: CellRect) => void;
  /** The tooltip's mode label. */
  modeLabel: (mode: "series" | "copy") => string;
  /** Scrolls the grid (autoscroll while the drag is past the edge). */
  scrollTo?: (left: number, top: number) => void;
  /** The shown sheet's Excel tables: a double-click inside one stops at its last data row. */
  tables?: () => readonly EditTable[] | null | undefined;
  editor: Pick<SheetEditor, "send" | "record"> & Partial<Pick<SheetEditor, "outsideChanges">>;
  /** Why a fill that had begun is not made. */
  notify?: (key: SheetTextKey) => void;
}

export function useSheetFillHandle(o: SheetFillHandleOptions) {
  const model = createFillHandle({
    // They only run while the host has them (`canFill` of the shell), so the calls are there.
    transport: {
      fill: (...write) => o.edit.fill!(...write),
      previewFill: (...at) => o.edit.previewFill!(...at),
      putCells: (...write) => o.edit.putCells!(...write),
      revertOwnerEdit: (id, base) => o.edit.revertOwnerEdit(id, base),
    },
    writer: { send: (call) => o.editor.send(call), record: o.editor.record },
    geometry: () => o.geometry.value,
    view: () => o.view.value,
    selection: o.selection,
    sheetName: o.sheetName,
    fileMark: fileMark(o.file, o.editor),
    notify: (k) => o.notify?.(k),
    canFill: o.canFill,
    ready: () => o.file.has(),
    pointAt: o.pointAt,
    cellLoaded: o.cellLoaded,
    selectRect: o.selectRect,
    tables: o.tables,
  });
  // The model's state, mirrored: a new object after every change.
  const state = shallowRef(model.state());
  model.onChange((s) => (state.value = s));

  /** The handle's box (view pixels), null when the corner is out of view or filling is off. */
  const handle = computed<Box | null>(() => fillHandleBox(o.geometry.value, o.view.value, o.selection(), o.canFill));
  /** The outline of the range being filled. */
  const preview = computed<Box[]>(() => fillPreviewBoxes(o.geometry.value, o.view.value, state.value.drag?.target));
  /** Where the tooltip goes: past the outline's far corner. */
  const tipAt = computed(() => fillTipAt(preview.value, state.value.tip, o.modeLabel));

  function onDown(e: PointerEvent) {
    if (!model.pointerDown(e)) return;
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("keydown", onKey);
    window.addEventListener("keyup", onKey);
    window.addEventListener("blur", onBlur);
  }
  /** The last move of the drag, replayed after each autoscroll tick. */
  let last: { clientX: number; clientY: number; ctrlKey: boolean; altKey: boolean } | null = null;
  let timer: ReturnType<typeof setInterval> | null = null;
  function tick() {
    const geo = o.geometry.value;
    if (!last || !geo || !o.scrollTo || !model.dragging()) return stopScroll();
    const p = o.pointAt(last);
    const v = o.view.value;
    const { dx, dy } = autoScrollStep(p.x, p.y, scrollEdges(geo, v));
    if (!dx && !dy) return stopScroll();
    const left = Math.max(0, v.scrollLeft + dx);
    const top = Math.max(0, v.scrollTop + dy);
    if (left === v.scrollLeft && top === v.scrollTop) return;
    o.scrollTo(left, top);
    model.pointerMove(last);
  }
  function stopScroll() {
    if (timer) clearInterval(timer);
    timer = null;
  }
  const onMove = (e: PointerEvent) => {
    last = { clientX: e.clientX, clientY: e.clientY, ctrlKey: e.ctrlKey, altKey: e.altKey };
    model.pointerMove(e);
    const geo = o.geometry.value;
    if (!geo || !o.scrollTo) return;
    const p = o.pointAt(e);
    const { dx, dy } = autoScrollStep(p.x, p.y, scrollEdges(geo, o.view.value));
    if ((dx || dy) && !timer) timer = setInterval(tick, AUTOSCROLL_TICK_MS);
    else if (!dx && !dy) stopScroll();
  };
  const onKey = (e: KeyboardEvent) => model.key(e);
  const onBlur = () => model.blur();

  function detach() {
    stopScroll();
    last = null;
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    window.removeEventListener("keydown", onKey);
    window.removeEventListener("keyup", onKey);
    window.removeEventListener("blur", onBlur);
  }

  function onUp(e: PointerEvent) {
    detach();
    model.pointerUp(e);
  }

  /** Double-click: down to the last row of the data beside the selection (left, else right). */
  const onDblClick = (e: MouseEvent) => model.doubleClick(e);
  /** Fills `target` from `source` and records the undo step; true when written. */
  const fill = (src: CellRect, target: CellRect, toggle: boolean) => model.fill(src, target, toggle);

  onBeforeUnmount(() => {
    detach();
    model.cancel();
  });

  return { handle, preview, tip: tipAt, dragging: computed(() => !!state.value.drag), onDown, onDblClick, fill };
}
