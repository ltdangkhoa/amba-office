/**
 * Empty placeholders and new text boxes on a slide. The layout lists
 * the slide's empty text placeholders (`SlideInfo.placeholders`): its own shapes that have no
 * text, and layout placeholders it has no shape for. The view draws a faint prompt in each
 * ("Click to add title"; view only, never in the file or the PDF) and a click puts the
 * placeholder in typing mode with an empty paragraph; the first text writes the text body, or
 * creates the shape, as one undo step (`useSlideTyping.beginNew`). "Add text box" (the slide's
 * context menu and a toolbar button) starts a new text box the same way.
 */
import { computed } from "vue";
import type { SlideTextKey } from "./slideMessages";
import type { DocumentMenuItem } from "../document/host";
import type { PptxSlideLayout, SlidePlaceholderInfo } from "./types";
import { shapeAt } from "./slideSelection";
import type { useSlideEdits } from "./useSlideEdits";
import type { useSlideTyping } from "./useSlideTyping";

/** A new text box: size and font size, points. */
export const BOX_W = 320;
export const BOX_H = 36;
const BOX_FONT = 18;
const EMU = 12700;
/** The line height of a first line of text over its font size. */
const LINE = 1.2;

export interface SlidePlaceholderOptions {
  edits: ReturnType<typeof useSlideEdits>;
  typing: ReturnType<typeof useSlideTyping>;
  layout: () => PptxSlideLayout | null;
  current: () => number;
  slideEl: () => HTMLElement | null;
  /** CSS px per point of the main slide. */
  scale: () => number;
  selecting: () => boolean;
  t: (key: SlideTextKey) => string;
}

export function useSlidePlaceholders(o: SlidePlaceholderOptions) {
  /** The current slide's empty placeholders (none where the user cannot edit). */
  const list = computed<SlidePlaceholderInfo[]>(() => (o.edits.editable.value ? (o.layout()?.slides[o.current()]?.placeholders ?? []) : []));

  /** The prompt of a placeholder: the layout's own text, else the standard line for its role. */
  function prompt(ph: SlidePlaceholderInfo): string {
    if (ph.prompt) return ph.prompt;
    return o.t(ph.role === "title" ? "slides_ph_title" : ph.role === "subtitle" ? "slides_ph_subtitle" : "slides_ph_body");
  }

  /** The placeholder is the one being typed in (its prompt is hidden). */
  function isTyping(ph: SlidePlaceholderInfo): boolean {
    const x = o.typing.session.value;
    if (!x || x.slide !== o.current()) return false;
    return ph.shape !== null ? Number(ph.shape) === x.shape : x.pending?.kind === "placeholder" && x.pending.idx === ph.idx;
  }

  function begin(ph: SlidePlaceholderInfo): boolean {
    const lineH = (ph.size ?? BOX_FONT) * LINE;
    return o.typing.beginNew({
      shape: ph.shape !== null ? Number(ph.shape) : 0,
      spec: ph.shape !== null ? undefined : { kind: "placeholder", phType: ph.phType || null, idx: ph.idx },
      box: ph.rect,
      lineH,
    });
  }

  function pointOf(e: MouseEvent): { x: number; y: number } | null {
    const el = o.slideEl();
    if (!el) return null;
    const r = el.getBoundingClientRect();
    const s = o.scale() || 1;
    return { x: (e.clientX - r.left) / s, y: (e.clientY - r.top) / s };
  }

  /** A click on the slide: on an empty placeholder (and on no other shape) it starts typing there. */
  function onClick(e: MouseEvent): boolean {
    const l = o.layout();
    const pt = pointOf(e);
    if (!l || !pt || e.button !== 0 || e.detail > 1 || e.shiftKey || e.metaKey || e.ctrlKey || e.altKey || o.selecting()) return false;
    const inside = list.value.filter((p) => pt.x >= p.rect.x && pt.x <= p.rect.x + p.rect.w && pt.y >= p.rect.y && pt.y <= p.rect.y + p.rect.h);
    const ph = inside.sort((a, b) => a.rect.w * a.rect.h - b.rect.w * b.rect.h)[0];
    if (!ph) return false;
    const over = shapeAt(l, o.current(), pt.x, pt.y);
    if (over && over.id !== ph.shape) return false;
    return begin(ph);
  }

  /** Starts a new text box with its top-left corner at slide point `pt` (the slide's middle when
   * absent), kept inside the slide. */
  function addTextBox(pt?: { x: number; y: number } | null): boolean {
    const l = o.layout();
    if (!l) return false;
    const at = pt ?? { x: (l.width - BOX_W) / 2, y: (l.height - BOX_H) / 2 };
    const x = Math.round(Math.max(0, Math.min(at.x, l.width - BOX_W)));
    const y = Math.round(Math.max(0, Math.min(at.y, l.height - BOX_H)));
    return o.typing.beginNew({
      shape: 0,
      spec: { kind: "textBox", x: x * EMU, y: y * EMU, cx: BOX_W * EMU, cy: BOX_H * EMU },
      box: { x, y, w: BOX_W, h: BOX_H },
      lineH: BOX_FONT * LINE,
    });
  }

  /** The slide menu's item (listed with the shape's own). */
  function menuItems(pt: { x: number; y: number } | null): DocumentMenuItem[] {
    if (!o.edits.editable.value) return [];
    return [{ id: "slide-add-textbox", label: o.t("slides_menu_add_textbox"), icon: "mdi:textbox", disabled: !o.edits.canEdit.value, run: () => void addTextBox(pt) }];
  }

  return { list, prompt, isTyping, begin, onClick, addTextBox, menuItems };
}
