/**
 * What the slide view tells its host about places, as the Word page view does:
 *
 * - `placeSelected`: the selection's place (`#s2:"…"`) after a drag, a double or triple click,
 *   Shift+click or a slide change; null once there is no selection.
 * - `requestContextMenu`: a right-click on the slide, Shift+F10 or the ContextMenu key. The
 *   place is the selection when there is one, else the shape under the pointer
 *   (`#s2:shape=Title 1`), else the slide (`#s2`); a right-click on a thumbnail is its slide.
 *   The text is the selection's, the shape's or the slide's; the items are the view's own
 *   (copy, find). The host adds its own.
 */
import { cutText } from "amba-office-render";
import { MENU_TEXT_CHARS } from "../text/limits";
import type { DocumentTarget, DocumentMenuRequest, DocumentMenuItem } from "../document/host";
import type { PptxSlideLayout, SlideShapeInfo } from "./types";
import { readingOrder, shapeAt, shapeKey, shapeText, slideText } from "./slideSelection";
import type { useSlideSelection } from "./useSlideSelection";

/** Clicks in a row closer than this (ms) count as a double or triple click. */
const MULTI_CLICK_MS = 500;

export function useSlidePlaces(o: {
  layout: () => PptxSlideLayout | null;
  current: () => number;
  /** CSS px per point of the main slide. */
  scale: () => number;
  /** The main slide's element (its top-left is the slide's origin). */
  slideEl: () => HTMLElement | null;
  focusRoot: () => void;
  selection: ReturnType<typeof useSlideSelection>;
  labels: () => { copy: string; find: string };
  /** The view's actions listed after copy and find (Export PDF). */
  extraItems?: () => DocumentMenuItem[];
  /** The user's actions on the shape under a right-click, listed first. */
  /** A press on the slide at slide point (x, y): the shape there is selected. */
  onPress?: (x: number, y: number, alt: boolean) => void;
  shapeItems?: (shape: SlideShapeInfo | null, pt: { x: number; y: number } | null) => DocumentMenuItem[];
  /** Null: the host has a find of its own. */
  openFind: (() => void) | null;
  /** Puts text on the clipboard. */
  copy: (text: string) => void;
  emitPlace: (place: DocumentTarget | null) => void;
  emitMenu: (req: DocumentMenuRequest) => void;
}) {
  const sel = o.selection;
  let lastEmitted: string | null = null;

  function emitPlace() {
    const place = sel.place.value;
    const key = place ? JSON.stringify(place) : null;
    if (key === lastEmitted) return;
    lastEmitted = key;
    o.emitPlace(place);
  }

  function pointOf(e: MouseEvent): { x: number; y: number } | null {
    const el = o.slideEl();
    if (!el) return null;
    const r = el.getBoundingClientRect();
    const s = o.scale() || 1;
    return { x: (e.clientX - r.left) / s, y: (e.clientY - r.top) / s };
  }

  // Pointer events carry no click count in every WebView: count clicks at one spot.
  let lastDown = { t: -Infinity, x: 0, y: 0, n: 0 };
  function clickCount(e: PointerEvent): number {
    const near = Math.hypot(e.clientX - lastDown.x, e.clientY - lastDown.y) <= 4;
    const n = near && e.timeStamp - lastDown.t <= MULTI_CLICK_MS ? (lastDown.n % 3) + 1 : 1;
    lastDown = { t: e.timeStamp, x: e.clientX, y: e.clientY, n };
    return n;
  }

  function onDragMove(e: PointerEvent) {
    const pt = pointOf(e);
    if (pt) sel.move(pt.x, pt.y);
  }
  function onDragEnd() {
    window.removeEventListener("pointermove", onDragMove);
    sel.end();
    emitPlace();
  }

  function onPointerDown(e: PointerEvent) {
    if (e.button !== 0) return;
    o.focusRoot();
    const pt = pointOf(e);
    if (!pt) return;
    o.onPress?.(pt.x, pt.y, e.altKey);
    const clicks = clickCount(e);
    if (clicks >= 2) {
      e.preventDefault();
      sel.selectAt(pt.x, pt.y, clicks as 2 | 3);
      emitPlace();
      return;
    }
    if (sel.start(pt.x, pt.y, e.shiftKey)) {
      e.preventDefault();
      window.addEventListener("pointermove", onDragMove);
      window.addEventListener("pointerup", onDragEnd, { once: true });
    } else emitPlace();
  }

  function cap(text: string) {
    const truncated = text.length > MENU_TEXT_CHARS;
    return { text: cutText(text, MENU_TEXT_CHARS), textTruncated: truncated };
  }

  function items(text: string): DocumentMenuItem[] {
    const out: DocumentMenuItem[] = [];
    const l = o.labels();
    if (text) out.push({ id: "copy", label: l.copy, icon: "mdi:content-copy", run: () => o.copy(text) });
    const { openFind } = o;
    if (openFind) out.push({ id: "find", label: l.find, icon: "mdi:magnify", run: () => openFind() });
    out.push(...(o.extraItems?.() ?? []));
    return out;
  }

  /** The place and text at a slide point (null: the slide itself). */
  function placeAt(pt: { x: number; y: number } | null): { place: DocumentTarget; text: string } | null {
    const l = o.layout();
    if (!l) return null;
    const slide = o.current();
    if (sel.place.value) return { place: sel.place.value, text: sel.text.value };
    const reading = readingOrder(l, slide);
    const shape = pt ? shapeAt(l, slide, pt.x, pt.y) : null;
    if (shape) return { place: { kind: "slide", slide: slide + 1, shape: shapeKey(l, slide, shape) }, text: shapeText(reading, shape.id) };
    return { place: { kind: "slide", slide: slide + 1 }, text: slideText(reading) };
  }

  function menuAt(x: number, y: number, at: { place: DocumentTarget; text: string }, extra: DocumentMenuItem[] = []) {
    o.emitMenu({ x, y, place: at.place, ...cap(at.text), items: [...extra, ...items(at.text)] });
  }

  function onContextMenu(e: MouseEvent) {
    e.preventDefault();
    const pt = pointOf(e);
    const at = placeAt(pt);
    const l = o.layout();
    const shape = l && pt ? shapeAt(l, o.current(), pt.x, pt.y) : null;
    if (at) menuAt(e.clientX, e.clientY, at, o.shapeItems?.(shape, pt) ?? []);
  }

  /** `extra`: the strip's slide actions, listed before copy and find. */
  function onThumbContextMenu(e: MouseEvent, slide: number, extra: DocumentMenuItem[] = []) {
    e.preventDefault();
    const l = o.layout();
    if (!l) return;
    menuAt(e.clientX, e.clientY, { place: { kind: "slide", slide: slide + 1 }, text: slideText(readingOrder(l, slide)) }, extra);
  }

  /** Shift+F10 / the ContextMenu key: the menu at the selection's start, else the slide's
   * top-left corner. */
  function openMenuFromKeyboard() {
    const el = o.slideEl();
    const r = el?.getBoundingClientRect();
    const at = placeAt(null);
    if (!r || !at) return;
    const s = o.scale() || 1;
    const first = sel.marks.value[0]?.rect;
    const x = r.left + (first ? first.x : 8) * s;
    const y = r.top + (first ? first.y + first.h : 8) * s;
    menuAt(x, y, at);
  }

  /** Keys of the view: ⌘C / Ctrl+C, Shift+F10 / ContextMenu, Escape; true when handled. */
  function onKey(e: KeyboardEvent): boolean {
    const mod = e.metaKey || e.ctrlKey;
    if (mod && e.key.toLowerCase() === "c" && sel.text.value) {
      e.preventDefault();
      o.copy(sel.text.value);
      return true;
    }
    if (e.key === "ContextMenu" || (e.key === "F10" && e.shiftKey)) {
      e.preventDefault();
      openMenuFromKeyboard();
      return true;
    }
    if (e.key === "Escape" && sel.range.value) {
      e.preventDefault();
      sel.clear();
      emitPlace();
      return true;
    }
    return false;
  }

  /** Another slide or another file: the selection does not follow. */
  function dropSelection() {
    if (!sel.sel.value) return;
    sel.clear();
    emitPlace();
  }

  function dispose() {
    window.removeEventListener("pointermove", onDragMove);
    window.removeEventListener("pointerup", onDragEnd);
  }

  return { onPointerDown, onContextMenu, onThumbContextMenu, onKey, dropSelection, dispose };
}
