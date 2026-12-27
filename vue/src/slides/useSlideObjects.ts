/**
 * The user's per-slide edits of the slide view: the shape selected by a click (Delete /
 * Backspace removes it), the shape menu's "Replace image…" and "Delete", the strip menu's layout
 * submenu, and the speaker notes save. The writes go to the port's host through
 * `useSlideEdits.runObject` (one undo step each, read-only while another writer has the file).
 */
import { ref, shallowRef, watch } from "vue";
import type { SlideTextKey } from "./slideMessages";
import type { SlideTextError, SlideLayouts, PptxSlideLayout, SlideShapeInfo } from "./types";
import type { DocumentMenuItem } from "../document/host";
import type { SlidePort } from "./port";
import { shapeBeneath } from "./slideArrange";
import { watchDeck } from "./slideDeckWatch";
import { shapeAt, shapesOf } from "./slideSelection";
import { frameOf, sameFrame, toEmuFrame, type EmuFrame, type XfrmFrame } from "./slideXfrm";
import { movedPlace } from "./useSlideChanges";
import type { useSlideEdits } from "./useSlideEdits";

export interface SlideObjectsOptions {
  edits: ReturnType<typeof useSlideEdits>;
  port: Pick<SlidePort, "host" | "file" | "PicturePicker">;
  layout: () => PptxSlideLayout | null;
  /** 0-based current slide. */
  current: () => number;
  t: (key: SlideTextKey, params?: Record<string, string | number>) => string;
  /** More right-click items for the shape (table rows and columns, copy, paste, arrange),
   * listed before "Delete"; `pt` is the slide point of the right-click. */
  extraShapeItems?: (shape: SlideShapeInfo, pt: { x: number; y: number } | null) => DocumentMenuItem[];
}

/** A shape while it is moved: the slide it is on (null: gone), its frame in the file as last shown, and
 * whether someone else changed that frame. */
export interface MovedShape {
  readonly shape: SlideShapeInfo;
  slide: number | null;
  frame: XfrmFrame | null;
  theirs: boolean;
}

/** The numeric `cNvPr` id of a listed shape, or null when it has none. */
export function numericId(shape: SlideShapeInfo): number | null {
  const n = Number(shape.id);
  return shape.id.trim() !== "" && Number.isInteger(n) && n > 0 ? n : null;
}

/** Placeholders, SmartArt and embedded objects cannot be duplicated (the host refuses them). */
export function canDuplicate(shape: SlideShapeInfo | null): boolean {
  return !!shape && !!shape.element && !["title", "subtitle", "placeholder", "smartart", "object", "ink"].includes(shape.element);
}

export function useSlideObjects(o: SlideObjectsOptions) {
  const layouts = shallowRef<SlideLayouts | null>(null);
  /** The shape (its id) a click selected on the current slide. */
  const selectedShape = ref<string | null>(null);
  /** The picture whose image the user is choosing (the picker is open). */
  const picking = ref<{ slide: number; shapeId: number } | null>(null);
  /** The chart whose data grid is open. */
  const chartEditing = ref<{ slide: number; shapeId: number } | null>(null);

  async function loadLayouts() {
    const host = o.port.host();
    if (!host || !o.edits.editable.value) {
      layouts.value = null;
      return;
    }
    try {
      layouts.value = await host.layouts();
    } catch {
      layouts.value = null;
    }
  }
  watch(
    () => [o.layout()?.fileVersion, o.edits.editable.value] as const,
    () => void loadLayouts(),
    { immediate: true },
  );
  /** The shapes whose new frame is not in the file yet. */
  const moving = new Set<MovedShape>();
  /** The shape an insert or a duplicate just added: it stays selected when the file is read again. */
  let keep: string | null = null;
  watch(
    () => [o.current(), o.layout()?.fileVersion] as const,
    ([slide], [was]) => {
      const id = selectedShape.value;
      const stays = id !== null && (keep === id || [...moving].some((m) => m.shape.id === id && m.slide === slide));
      if (slide === was && stays && shapeById(id)) return;
      selectedShape.value = null;
    },
  );

  /**
   * A press on the slide at slide point (x, y): selects the shape under it (none: clears).
   * With `alt` it selects the shape under the selected one instead, as PowerPoint does.
   */
  function pressAt(x: number, y: number, alt = false) {
    const l = o.layout();
    if (alt && l) {
      const id = shapeBeneath(shapesOf(l, o.current()), selectedShape.value, x, y);
      if (id !== null) return void (selectedShape.value = id);
    }
    const shape = l ? shapeAt(l, o.current(), x, y) : null;
    selectedShape.value = shape && numericId(shape) !== null ? shape.id : null;
  }

  function shapeById(id: string | null): SlideShapeInfo | null {
    return id ? (o.layout()?.slides[o.current()]?.shapes.find((s) => s.id === id) ?? null) : null;
  }

  async function deleteShape(shape: SlideShapeInfo | null): Promise<boolean> {
    const id = shape ? numericId(shape) : null;
    if (id === null || !o.edits.editable.value) return false;
    selectedShape.value = null;
    return o.edits.runObject((host, base, slide) => host.deleteShape(slide, id, base), [o.current()]);
  }

  // ─── A shape that is moved, until the file has its new frame ───
  /** Holds on to `shape` of the shown slide from the first change of its frame on. */
  function takeShape(shape: SlideShapeInfo): MovedShape {
    const m: MovedShape = { shape, slide: o.current(), frame: frameOf(shape), theirs: false };
    moving.add(m);
    return m;
  }
  const dropShape = (m: MovedShape) => void moving.delete(m);
  // Slides came, went or moved: it goes with its own.
  const deck = watchDeck(o, (to, foreign) => {
    for (const m of moving) {
      m.slide = m.slide === null ? null : to(m.slide);
      const frame = m.slide === null ? null : frameOf(o.layout()?.slides[m.slide]?.shapes.find((s) => s.id === m.shape.id) ?? null);
      const same = !!frame && !!m.frame && sameFrame(frame, m.frame);
      if (foreign && !same) m.theirs = true;
      m.frame = frame;
    }
  });
  watch(o.port.file.key, () => {
    moving.clear();
    deck.forget();
  });

  /** Writes the new frame (move, resize, rotate) of a shape taken before as one undo step: `change` of the
   * one the file has once the edits before it are done. True when written. */
  async function transformShape(m: MovedShape, change: (now: XfrmFrame) => XfrmFrame): Promise<boolean> {
    const id = numericId(m.shape);
    if (id === null) return dropShape(m), false;
    // Done again after an undo: the same frame.
    let done: { slide: number; frame: EmuFrame } | null = null;
    const from = m.slide ?? 0;
    try {
      return await o.edits.runObject(
        (host, base) => {
          // Someone else changed it, or it is gone.
          if (!done && (m.slide === null || !m.frame || m.theirs)) throw { kind: "conflict", message: "shape-changed" };
          done ??= { slide: m.slide! + 1, frame: toEmuFrame(change(m.frame!)) };
          return host.transformShape(done.slide, id, done.frame, base);
        },
        [from],
        undefined,
        undefined,
        { follows: () => movedPlace(m.slide ?? from, id, toEmuFrame(change(m.frame ?? frameOf(m.shape)!))) },
      );
    } finally {
      dropShape(m);
    }
  }

  /** Selects shape `id` once the deck shows it: the object an insert or a duplicate just added. */
  function selectNew(id: number) {
    const key = String(id);
    keep = key;
    selectedShape.value = key;
    setTimeout(() => {
      if (keep === key) keep = null;
    }, 0);
  }

  /** Copies `shape` (offset, new id, on top) and selects the copy; true when written. */
  async function duplicateShape(shape: SlideShapeInfo | null): Promise<boolean> {
    const id = shape ? numericId(shape) : null;
    if (id === null || !canDuplicate(shape) || !o.edits.canEdit.value) return false;
    if (o.edits.isPpt.value) {
      o.edits.notify("slides_ppt_insert_off", true);
      return false;
    }
    return o.edits.runObject(
      (host, base, slide) => host.duplicateShape(slide, id, base),
      [o.current()],
      (res) => res.shapeId != null && selectNew(res.shapeId),
    );
  }

  /** Delete / Backspace and ⌘D on the view with a shape selected; true when handled. */
  function handleKey(e: KeyboardEvent): boolean {
    const shape = shapeById(selectedShape.value);
    if (!shape || !o.edits.editable.value || e.altKey) return false;
    if ((e.metaKey || e.ctrlKey) && !e.shiftKey && e.key.toLowerCase() === "d") {
      void duplicateShape(shape);
      return true;
    }
    if (e.metaKey || e.ctrlKey || (e.key !== "Delete" && e.key !== "Backspace")) return false;
    void deleteShape(shape);
    return true;
  }

  function replaceImage(path: string) {
    const p = picking.value;
    picking.value = null;
    if (!p) return Promise.resolve(false);
    return o.edits.runObject((host, base, slide) => host.replaceImage(slide, p.shapeId, path, base), [p.slide - 1]);
  }

  /** "Replace image…" and "Edit data…" of `shape` on the slide shown. */
  function askPicture(shape: SlideShapeInfo) {
    picking.value = { slide: o.current() + 1, shapeId: Number(shape.id) };
  }
  function editChart(shape: SlideShapeInfo) {
    chartEditing.value = { slide: o.current() + 1, shapeId: Number(shape.id) };
  }

  /** The menu items of a right-click on `shape` (null: no shape under the pointer). */
  function shapeItems(shape: SlideShapeInfo | null, pt: { x: number; y: number } | null = null): DocumentMenuItem[] {
    const id = shape ? numericId(shape) : null;
    if (!shape || id === null || !o.edits.editable.value) return [];
    selectedShape.value = shape.id;
    const off = !o.edits.canEdit.value;
    // A .ppt cannot take a copied shape (the save refuses it): greyed out with the reason.
    const pptOff = o.edits.isPpt.value ? o.t("slides_ppt_insert_off") : undefined;
    const items: DocumentMenuItem[] = [];
    if (shape.kind === "picture" && o.port.PicturePicker) {
      items.push({ id: "shape-replace-image", label: o.t("slides_menu_replace_image"), icon: "mdi:image-edit-outline", disabled: off, run: () => askPicture(shape) });
    }
    if (shape.element === "chart") {
      items.push({ id: "shape-chart-data", label: o.t("slides_menu_chart_data"), icon: "mdi:table-edit", disabled: off, run: () => editChart(shape) });
    }
    if (canDuplicate(shape)) {
      items.push({ id: "shape-duplicate", label: o.t("slides_menu_duplicate_shape"), icon: "mdi:content-duplicate", disabled: off || o.edits.isPpt.value, hint: pptOff, run: () => void duplicateShape(shape) });
    }
    items.push(...(o.extraShapeItems?.(shape, pt) ?? []));
    items.push({ id: "shape-delete", label: o.t("slides_menu_delete_shape"), icon: "mdi:delete-outline", disabled: off, run: () => void deleteShape(shape) });
    return items;
  }

  /** The strip menu's "Layout" submenu for slide `slide` (0-based), the current one checked. */
  function layoutItem(slide: number, single: boolean): DocumentMenuItem[] {
    const l = layouts.value;
    if (!l?.layouts.length || !o.edits.editable.value) return [];
    const now = l.slideLayouts[slide] ?? 0;
    const off = !o.edits.canEdit.value || !single;
    return [
      {
        id: "slide-layout",
        label: o.t("slides_menu_layout"),
        icon: "mdi:view-dashboard-outline",
        disabled: off,
        run: () => {},
        children: l.layouts.map((x) => ({
          id: `slide-layout-${x.number}`,
          label: x.name,
          checked: x.number === now,
          disabled: off || x.number === now,
          run: () => void o.edits.runObject((host, base, at) => host.changeLayout(at, x.number, base), [slide]),
        })),
      },
    ];
  }

  /** Writes the notes of 0-based `slide` (a function gives them when it is their turn); true when written,
   * else `failed` says why not. */
  function saveNotes(slide: number, text: string | (() => string), failed?: (e: SlideTextError) => void): Promise<boolean> {
    return o.edits.runObject((host, base, at) => host.setNotes(at, typeof text === "string" ? text : text(), base), [slide], undefined, failed);
  }

  return { layouts, selectedShape, picking, chartEditing, pressAt, handleKey, deleteShape, duplicateShape, selectNew, takeShape, dropShape, transformShape, replaceImage, askPicture, editChart, shapeItems, layoutItem, saveNotes, shapeById };
}
