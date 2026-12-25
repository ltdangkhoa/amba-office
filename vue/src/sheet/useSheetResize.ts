/**
 * Column and row resizing in the canvas grid's headers: over a header boundary the cursor becomes
 * `col-resize` / `row-resize`; a drag shows a guide line and the size ("Width: 8.43 (64 pixels)"),
 * the release writes it; a double-click fits the column to its widest displayed text or the row to
 * its content. With whole columns (rows) selected, every selected one is sized (a double-click fits
 * each of them). A width or height of 0 hides it, and the first hidden one right of (below) a
 * boundary is grabbed to show it again: dragged to a size, or double-clicked to fit (default width
 * when empty).
 *
 * The write goes through the editor's `send` (version check, busy refusal, one revision), joins its
 * undo stack, and the new sizes are painted at once until the reloaded layout holds them. Read-only
 * grids never resize, nor does a host without `SheetEditTransport.resize`; without `resizeDefault`
 * a drag on the whole sheet sizes the columns one by one and the dragged row only.
 *
 * Rapid resizes are coalesced: a resize made while another write is in flight is painted at once
 * and joins the next write instead of waiting or being refused; resizes that join the same write
 * are one undo step. ⌘Z puts the file back to that write's revision snapshot, falling back to
 * writing the old sizes when there is no revision; redo writes the sizes again.
 *
 * The flow lives in amba-office-render's headless `createResizeFlow`; this composable keeps the
 * DOM side (the element and window listeners, the cursor, focus, unmount), hands it the host's
 * writes and mirrors the flow's drag into Vue refs (`ResizeGuide` draws `guide`).
 */
import { computed, onBeforeUnmount, shallowRef, watch, type Ref, type ShallowRef } from "vue";
import { autofitRef, createResizeFlow, numbersOf, resizeGuide, type ResizeAxis } from "amba-office-render";
import type { CellRect, CellRef, OfficeLocale, SheetGeometry, TileStyle, ViewState } from "amba-office-render";
import { shownSize } from "../lib/shownSizes";
import type { SheetEditTransport, SheetTextKey } from "./sheetEditPorts";
import type { SheetEditor } from "./useSheetEditor";
import { fileMark } from "./useSheetStructure";

export interface SheetResizeOptions {
  /** The host's writes of the shown file. */
  edit: Pick<SheetEditTransport, "resize" | "resizeDefault" | "revertOwnerEdit">;
  geometry: ShallowRef<SheetGeometry | null>;
  view: Ref<ViewState>;
  scroller: Ref<HTMLElement | null>;
  sheetName: () => string | undefined;
  selection: () => CellRect | null;
  showFormulas: () => boolean;
  /** Whether the owner may write the file now (an editable format, nobody else writing it). */
  canResize: () => boolean;
  /** Whether a write is in flight (a resize waits for it). */
  saving: () => boolean;
  /** The grid's zoom (view pixels are sheet pixels at 100 %). */
  zoom?: () => number;
  grid: {
    previewSizes: (cols: Map<number, number>, rows: Map<number, number>) => { settle(v: string): void; drop(): void };
    textWidth: (style: TileStyle, text: string) => number;
    cellAt: (row: number, col: number) => CellRef | null;
    isLoaded: (row: number, col: number) => boolean;
    cellLoaded: (row: number, col: number) => Promise<CellRef | null>;
  };
  editor: Pick<SheetEditor, "send" | "record"> & Partial<Pick<SheetEditor, "outsideChanges" | "hold">>;
  /** Why a resize that had waited is not made. */
  notify?: (key: SheetTextKey) => void;
  /** The person's signs, for `size` of `label`; absent: a decimal point. */
  locale?: () => OfficeLocale;
  /** The tooltip while dragging: the width in characters or height in points, and pixels. */
  label: (axis: ResizeAxis, size: string, px: number) => string;
}

export function useSheetResize(o: SheetResizeOptions) {
  /** Read when asked: a host may offer the write for some formats only. */
  const canResize = () => !!o.edit.resize && o.canResize();

  function pointAt(e: { clientX: number; clientY: number }) {
    const el = o.scroller.value!;
    const rect = el.getBoundingClientRect();
    const z = o.zoom?.() ?? 1;
    return { x: (e.clientX - rect.left - el.clientLeft) / z, y: (e.clientY - rect.top - el.clientTop) / z };
  }

  function setCursor(c: string) {
    const el = o.scroller.value;
    if (el && el.style.cursor !== c) el.style.cursor = c;
  }

  const label: SheetResizeOptions["label"] = (axis, size, px) => o.label(axis, shownSize(size, numbersOf(o.locale?.()).decimal), px);
  const flow = createResizeFlow({
    transport: {
      // Writes only run while `canResize`, so the call is there.
      resize: (...write) => o.edit.resize!(...write),
      get resizeDefault() {
        return o.edit.resizeDefault && ((...write: Parameters<NonNullable<SheetEditTransport["resizeDefault"]>>) => o.edit.resizeDefault!(...write));
      },
      revertOwnerEdit: (id, base) => o.edit.revertOwnerEdit(id, base),
    },
    writer: { send: (call, shown) => o.editor.send(call, shown), record: o.editor.record, hold: o.editor.hold },
    geometry: () => o.geometry.value,
    view: () => o.view.value,
    sheetName: o.sheetName,
    fileMark: fileMark({}, o.editor),
    notify: (k) => o.notify?.(k),
    selection: o.selection,
    showFormulas: o.showFormulas,
    canResize,
    saving: o.saving,
    whenIdle: () =>
      new Promise<void>((resolve) => {
        const stop = watch(o.saving, (s) => {
          if (!s) {
            stop();
            resolve();
          }
        });
      }),
    ready: () => !!o.scroller.value,
    pointAt,
    // AutoFit reads cells only through `cellAt`: their `_x`/`?` blanks at their characters' widths.
    grid: { ...o.grid, cellAt: (row: number, col: number) => autofitRef(o.grid.cellAt(row, col)) },
    label,
    setCursor,
  });
  // The flow's drag, mirrored: a new object after every change.
  const state = shallowRef(flow.state());
  flow.onChange((s) => (state.value = s));

  /** The guide line (view pixels) and its tooltip while dragging. */
  const guide = computed(() => resizeGuide(state.value.drag, o.geometry.value?.mdw, label));

  const onHover = (e: PointerEvent) => flow.hover(e);
  const onLeave = () => flow.leave();

  function onDown(e: PointerEvent) {
    if (!flow.pointerDown(e)) return;
    o.scroller.value?.focus({ preventScroll: true });
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  }

  const onMove = (e: PointerEvent) => flow.pointerMove(e);

  function detach() {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
  }

  function onUp() {
    detach();
    flow.pointerUp();
  }

  const onDblClick = (e: MouseEvent) => flow.doubleClick(e);

  let attached: HTMLElement | null = null;
  function attach(el: HTMLElement | null) {
    if (attached) {
      attached.removeEventListener("pointermove", onHover);
      attached.removeEventListener("pointerleave", onLeave);
      attached.removeEventListener("pointerdown", onDown, true);
      attached.removeEventListener("dblclick", onDblClick, true);
    }
    attached = el;
    if (!el) return;
    el.addEventListener("pointermove", onHover);
    el.addEventListener("pointerleave", onLeave);
    // Capture: ahead of the grid's selection and cell-editor handlers on the same element.
    el.addEventListener("pointerdown", onDown, true);
    el.addEventListener("dblclick", onDblClick, true);
  }
  watch(o.scroller, attach, { immediate: true });
  // Busy or not editable: no resize cursor is left behind.
  watch(canResize, (ok) => {
    if (!ok) {
      detach();
      flow.disable();
    }
  });
  onBeforeUnmount(() => {
    attach(null);
    detach();
    flow.cancel();
  });

  return { guide, dragging: computed(() => !!state.value.drag), resizeTo: flow.resizeTo, autofit: flow.autofit, replay: flow.replay, pending: flow.pending };
}

export type SheetResize = ReturnType<typeof useSheetResize>;
