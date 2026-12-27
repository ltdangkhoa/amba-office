/**
 * Pointer handling of the Word page view (split out of WordPagesViewer): click, double/triple
 * click and drag selection on the pages, and the right-click place menu.
 */
import { onBeforeUnmount, type Ref } from "vue";
import { cutText, hitTest } from "amba-office-render";
import { MENU_TEXT_CHARS } from "../text/limits";
import type { WordPort, WordTarget, WordMenuRequest, WordMenuItem } from "./port";
import type { WordTextKey } from "./wordMessages";
import type { DocxPageLayout } from "./types";
import type { DisplayList } from "amba-office-render";
import { paragraphTexts } from "./wordDoc";
import type { useWordSelection } from "./useWordSelection";

const MULTI_CLICK_MS = 500;

export function useWordPointer(o: {
  bodyRef: Ref<HTMLElement | null>;
  scale: () => number;
  layout: () => DocxPageLayout | null;
  lists: () => Map<number, DisplayList>;
  selection: ReturnType<typeof useWordSelection>;
  /** Releases what was typed before the click moves the caret. */
  release: () => void;
  focusViewer: () => void;
  touchCaret: () => void;
  menuItems: (page: number, x: number, y: number) => WordMenuItem[];
  /** The edit items (Cut, Copy, Paste, Select all, formatting) of the menu. */
  editItems: () => WordMenuItem[];
  /** Null: the host has a find of its own. */
  openFind: (() => void) | null;
  /** The items in the groups of the host's menus. */
  groupMenu: WordPort["groupMenu"];
  t: (key: WordTextKey) => string;
  emitPlace: (place: WordTarget | null) => void;
  emitMenu: (req: WordMenuRequest) => void;
}) {
  const { selection } = o;

  function pointOf(e: MouseEvent, page: number): { x: number; y: number } | null {
    const el = o.bodyRef.value?.querySelector<HTMLElement>(`.wpv-page[data-page="${page}"]`);
    if (!el) return null;
    const r = el.getBoundingClientRect();
    return { x: (e.clientX - r.left) / o.scale(), y: (e.clientY - r.top) / o.scale() };
  }

  let dragPage = -1;
  // Clicks in a row at one spot (pointer events carry no click count in every WebView).
  let lastDown = { t: -Infinity, x: 0, y: 0, n: 0 };
  function clickCount(e: PointerEvent): number {
    const near = Math.hypot(e.clientX - lastDown.x, e.clientY - lastDown.y) <= 4;
    const n = near && e.timeStamp - lastDown.t <= MULTI_CLICK_MS ? (lastDown.n % 3) + 1 : 1;
    lastDown = { t: e.timeStamp, x: e.clientX, y: e.clientY, n };
    return n;
  }
  function onPagePointerDown(e: PointerEvent, page: number) {
    if (e.button !== 0) return;
    // The click moves the caret: what was typed is written.
    o.release();
    e.preventDefault();
    o.focusViewer();
    const pt = pointOf(e, page);
    if (!pt) return;
    const had = !!selection.place.value;
    const clicks = clickCount(e);
    if (clicks >= 2) {
      // Double click: the word; triple click: the paragraph.
      e.preventDefault();
      if (selection.selectAt(page, pt.x, pt.y, clicks as 2 | 3)) return o.emitPlace(selection.place.value);
      // Nothing to select there (a blank paragraph): the caret goes there, as with one click.
    }
    o.touchCaret();
    if (selection.start(page, pt.x, pt.y, e.shiftKey)) {
      dragPage = page;
      window.addEventListener("pointermove", onDragMove);
      window.addEventListener("pointerup", onDragEnd, { once: true });
    } else if (had) o.emitPlace(null);
  }
  /** The painted page under the pointer while dragging (the drag's page outside every page). */
  function pageUnder(e: PointerEvent): number {
    for (const el of o.bodyRef.value?.querySelectorAll<HTMLElement>(".wpv-page") ?? []) {
      const r = el.getBoundingClientRect();
      if (e.clientY >= r.top && e.clientY <= r.bottom) return Number(el.dataset.page);
    }
    return dragPage;
  }
  function onDragMove(e: PointerEvent) {
    if (dragPage < 0) return;
    const page = pageUnder(e);
    const pt = pointOf(e, page);
    if (pt) selection.move(page, pt.x, pt.y);
  }
  function onDragEnd() {
    window.removeEventListener("pointermove", onDragMove);
    dragPage = -1;
    selection.end();
    o.emitPlace(selection.place.value);
  }
  onBeforeUnmount(() => window.removeEventListener("pointermove", onDragMove));
  /** A click whose button is up again: the press `e`, without a drag after it. */
  function clickPage(e: PointerEvent, page: number) {
    onPagePointerDown(e, page);
    if (dragPage < 0) return;
    window.removeEventListener("pointerup", onDragEnd);
    onDragEnd();
  }

  function onPageContextMenu(e: MouseEvent, page: number) {
    e.preventDefault();
    const l = o.layout();
    if (!l) return;
    let place: WordTarget | null = null;
    let text = "";
    const at = pointOf(e, page);
    // A right click outside the selection moves the caret there first (as in Word).
    if (at && selection.range.value && !selection.containsPoint(page, at.x, at.y)) selection.collapse();
    if (at && !selection.range.value) {
      o.release();
      o.focusViewer();
      o.touchCaret();
      if (selection.start(page, at.x, at.y, false)) {
        selection.end();
        o.emitPlace(selection.place.value);
      }
    }
    if (selection.covers(page) && selection.place.value) {
      place = selection.place.value;
      text = selection.text.value.trim();
    } else {
      const list = o.lists().get(page);
      const pt = pointOf(e, page);
      const loc = list && pt ? hitTest(list, pt.x, selection.painted(page, pt.x, pt.y)) : null;
      if (loc?.kind === "textSpan") {
        place = { kind: "paragraph", paragraph: loc.paragraph + 1 };
        text = paragraphTexts(l).get(loc.paragraph)?.text ?? "";
      } else {
        place = { kind: "page", page: page + 1 };
      }
    }
    const items: WordMenuItem[] = [...o.editItems(), ...(at ? o.menuItems(page, at.x, selection.painted(page, at.x, at.y)) : [])];
    const { openFind } = o;
    if (openFind) items.push({ id: "find", label: o.t("canvas_menu_find"), icon: "mdi:magnify", run: () => openFind() });
    const truncated = text.length > MENU_TEXT_CHARS;
    o.emitMenu({ x: e.clientX, y: e.clientY, place, text: cutText(text, MENU_TEXT_CHARS), textTruncated: truncated, items: o.groupMenu(items), layout: "grouped" });
  }

  return { onPagePointerDown, clickPage, onPageContextMenu };
}
