/** What is drawn over the slide while typing on it (`useSlideTyping`): the marks, the typed text, the caret. */
import { computed, type Ref } from "vue";
import type { SlidePtRect } from "./types";
import type { SlideMark } from "./SlideCanvas.vue";
import { drawnChars, rangeRects, type SlideParagraph } from "./slideText";
import { caretRect } from "./slideTyping";
import type { TypingSession } from "./useSlideTyping";

export interface TypingDrawingOptions {
  session: Ref<TypingSession | null>;
  /** The file does not show what was typed yet. */
  stale: Ref<boolean>;
  locate: (x: TypingSession | null) => SlideParagraph | null;
  current: () => number;
}

const cpLen = (s: string) => Array.from(s).length;

export function useSlideTypingDrawing(o: TypingDrawingOptions) {
  const marks = computed<SlideMark[]>(() => {
    const x = o.session.value;
    if (!x || x.slide !== o.current()) return [];
    const out: SlideMark[] = [{ rect: x.box, kind: "edit" }];
    const p = o.stale.value ? null : o.locate(x);
    if (!p) return out;
    const n = cpLen(x.text);
    const a = Math.min(x.from, n);
    const b = Math.min(x.to, n);
    if (a !== b) out.push(...rangeRects(p, a, b).map((rect) => ({ rect, kind: "sel" as const })));
    else out.push({ rect: caretRect(p, a, x.side), kind: "caret" });
    return out;
  });

  /** The text overlay: before, selected and after the caret (shown while `stale`). */
  const overlay = computed(() => {
    const x = o.session.value;
    if (!x || x.slide !== o.current() || !o.stale.value) return null;
    const drawn = drawnChars(o.locate(x), x.text);
    const part = (a?: number, b?: number) => drawn.slice(a, b).join("");
    return { box: x.box, lineH: x.lineH, before: part(0, x.from), selected: part(x.from, x.to), after: part(x.to) };
  });

  /** Where the hidden textarea sits: at the caret (the IME's window opens there). */
  const inputPos = computed<SlidePtRect | null>(() => {
    const x = o.session.value;
    if (!x) return null;
    const p = o.stale.value ? null : o.locate(x);
    if (p) return caretRect(p, Math.min(x.to, cpLen(x.text)), x.side);
    return { x: x.box.x, y: x.box.y, w: 0, h: x.lineH };
  });

  return { marks, overlay, inputPos };
}
