/** The mouse while typing on a slide (`useSlideTyping`): the caret, the selection and the word under it. */
import type { Ref } from "vue";
import type { SlideParagraph } from "./slideText";
import { caretAt, onParagraph, type CaretAt } from "./slideTyping";
import type { TypingSession } from "./useSlideTyping";

/** Clicks in a row closer than this (ms) are a double or triple click. */
const MULTI_CLICK_MS = 500;
/** Slack around the box of a text that was not saved, points. */
const BOX_SLACK = 3;

export interface TypingPointerOptions {
  session: Ref<TypingSession | null>;
  /** The edited paragraph as the file shows it; null while the file has not caught up. */
  shown: () => SlideParagraph | null;
  locate: () => SlideParagraph | null;
  scale: () => number;
  slideEl: () => HTMLElement | null;
  current: () => number;
  /** Selects these code points of the text. */
  select: (a: number, b: number, side?: CaretAt["side"]) => void;
  /** Puts the keyboard in the textarea; `refill` gives it the session's text again. */
  focus: (refill?: boolean) => void;
  end: () => Promise<void>;
}

export function useSlideTypingPointer(o: TypingPointerOptions) {
  let lastDown = { t: -Infinity, x: 0, y: 0, n: 0 };
  let dragging = false;
  let anchor = 0;

  function pointOf(e: MouseEvent): { x: number; y: number } | null {
    const el = o.slideEl();
    if (!el) return null;
    const r = el.getBoundingClientRect();
    const s = o.scale() || 1;
    return { x: (e.clientX - r.left) / s, y: (e.clientY - r.top) / s };
  }

  /** On the box of a text that was not saved: it stays open, a press there goes back to it. */
  function onHeld(e: MouseEvent): boolean {
    const x = o.session.value;
    const pt = pointOf(e);
    if (!x?.held || !pt || x.slide !== o.current()) return false;
    const b = x.box;
    return pt.x >= b.x - BOX_SLACK && pt.x <= b.x + b.w + BOX_SLACK && pt.y >= b.y - BOX_SLACK && pt.y <= b.y + b.h + BOX_SLACK;
  }

  function onDragMove(e: PointerEvent) {
    const p = o.locate();
    const pt = pointOf(e);
    if (!dragging || !o.session.value || !p || !pt) return;
    const at = caretAt(p, pt.x, pt.y);
    o.select(anchor, at.offset, at.side);
    // The textarea keeps the focus.
  }
  function onDragEnd() {
    dragging = false;
    window.removeEventListener("pointermove", onDragMove);
  }

  /** The mouse button goes down on the slide: inside the edited paragraph the textarea keeps
   * the focus (the default would move it away and end editing). */
  function onMouseDown(e: MouseEvent) {
    const p = o.shown();
    const pt = pointOf(e);
    if ((p && pt && onParagraph(p, pt.x, pt.y)) || onHeld(e)) e.preventDefault();
  }

  /** A press on the slide in edit mode. Inside the edited paragraph it moves the caret (Shift
   * extends, a triple click selects the paragraph) and is handled (true); anywhere else it
   * ends editing and the view takes the press as usual (false). */
  function onPointerDown(e: PointerEvent): boolean {
    const x = o.session.value;
    if (!x || e.button !== 0) return false;
    if (onHeld(e)) {
      e.preventDefault();
      o.focus(true);
      return true;
    }
    const p = o.shown();
    const pt = pointOf(e);
    if (!p || !pt || !onParagraph(p, pt.x, pt.y)) {
      void o.end();
      return false;
    }
    e.preventDefault();
    const near = Math.hypot(e.clientX - lastDown.x, e.clientY - lastDown.y) <= 4;
    const n = near && e.timeStamp - lastDown.t <= MULTI_CLICK_MS ? (lastDown.n % 3) + 1 : 1;
    lastDown = { t: e.timeStamp, x: e.clientX, y: e.clientY, n };
    const at = caretAt(p, pt.x, pt.y);
    if (n === 3) {
      o.select(0, Array.from(x.text).length);
      return true;
    }
    if (n === 2) return true; // the double-click event selects the word
    anchor = e.shiftKey ? x.from : at.offset;
    o.select(anchor, at.offset, at.side);
    dragging = true;
    window.addEventListener("pointermove", onDragMove);
    window.addEventListener("pointerup", onDragEnd, { once: true });
    o.focus();
    return true;
  }

  function dispose() {
    window.removeEventListener("pointermove", onDragMove);
    window.removeEventListener("pointerup", onDragEnd);
  }

  return { pointOf, onHeld, onMouseDown, onPointerDown, dispose };
}
